#![cfg(not(tarpaulin_include))]

use std::io;
use std::{env, future::Future, process::Stdio};

use chrono::{prelude::*, Duration};
use clap::{CommandFactory, Parser};
use clap_complete::generate;
use eyre::{OptionExt, Result};
use futures::future::try_join_all;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tracing::Instrument;
use tracing_subscriber::FmtSubscriber;
use uzers::UsersCache;

use janitor::{interface::NJParser, option, Generation, GenerationSet, Job, Selection};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[tokio::main]
async fn main() -> Result<()> {
    let args = <NJParser as Parser>::parse();

    if let Some(shell) = args.completions {
        let mut app = <NJParser as CommandFactory>::command();
        generate(shell, &mut app, "janitor", &mut io::stdout());
        return Ok(());
    }

    // Configure and initialize logging
    FmtSubscriber::builder()
        .with_span_events((&args).into())
        .with_max_level(&args)
        .init();

    if args.verbosity > 3 {
        tracing::warn!(
            verbosity = args.verbosity,
            "Verbosity above 3 does not change anything"
        );
    }

    let selection = Selection {
        users: args.user.clone(),
        home_manager: args.home_manager,
        system: args.system,
        dry_run: args.dry_run,
    };
    let profile_paths = selection.resolve(&UsersCache::new())?;
    tracing::debug!(?selection, ?profile_paths, "resolved profile selection");

    // Configure thresholds and "print welcome"
    let now = Utc::now().naive_utc();
    let dur = match args.by_count_only {
        true => Duration::zero(),
        false => Duration::days(args.keep_days),
    };
    let keep_since = now - dur;
    let keep_at_least = option::optional(!args.by_age_only, args.keep_at_least);
    tracing::info!(
        start_time = %now,
        %keep_since,
        keep_at_least = args.keep_at_least,
        profiles = ?profile_paths,
        version = VERSION,
        "Starting janitor"
    );

    try_join_all(
        profile_paths
            .iter()
            .map(|path| {
                Job::new(
                    path,
                    keep_since,
                    keep_at_least.unwrap_or(1),
                    args.dry_run,
                    (),
                )
            })
            .map(get_generations)
            .map(get_to_delete)
            .map(run_delete)
            .collect::<Vec<_>>(),
    )
    .instrument(tracing::info_span!("processing_profiles"))
    .await?;

    if args.gc {
        perform_gc(args.verbosity > 0).await?;
    };

    Ok(())
}

#[tracing::instrument]
async fn perform_gc(verbose: bool) -> Result<()> {
    let mut cmd = Command::new("nix-store");
    cmd.args(["--verbose", "--gc"]);
    cmd.stderr(Stdio::piped());
    cmd.stdout(Stdio::piped());

    let mut child = cmd.spawn()?;

    let stderr = child
        .stderr
        .take()
        .ok_or_eyre("chid did not have a handle to stderr")?;

    let stdout = child
        .stdout
        .take()
        .ok_or_eyre("child did not have a handle to stdout")?;

    let mut stderr_reader = BufReader::new(stderr).lines();
    let mut stdout_reader = BufReader::new(stdout).lines();

    // Ensure child runs in the tokio runtime and is able to proceed, while we
    // await its output
    let (tx, mut rx) = mpsc::channel(1);
    tokio::spawn(async move {
        let status = child.wait().await;
        tx.send(status).await.unwrap();
    });

    let status = {
        loop {
            tokio::select! {
                maybe_line = stderr_reader.next_line() => process_stderr_line(maybe_line)?,
                maybe_line = stdout_reader.next_line() => process_stdout_line(maybe_line)?,
                Some(status) = rx.recv() => { break status?; },
            }
        }
    };

    if !status.success() {
        return Err(eyre::eyre!("nix-store --gc failed: {status}"));
    }

    tracing::info!("nix-store --gc completed successfully");

    Ok(())
}

/// Nix used to quote paths with single quotes, while Nix >= 2.34 uses double
/// quotes (via `PathFmt`). Strip either style so old and new output parse the
/// same way.
fn unquote(s: &str) -> &str {
    let quotes = &['\'', '"'][..];
    s.strip_prefix(quotes)
        .and_then(|s| s.strip_suffix(quotes))
        .unwrap_or(s)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GcEvent<'a> {
    WaitingForLock,
    FindingRoots,
    DeletingGarbage,
    DeletingUnusedLinks,
    HardLinkingSaves(&'a str),
    DeletingPath(&'a str),
    RemovingStaleRootsFile(&'a str),
    RemovingStaleLink { auto_root: &'a str, target: &'a str },
    DeletingHardlink(&'a str),
}

/// Classifies a line of `nix-store --gc` stderr. Unknown lines yield `None`.
fn parse_stderr_line(line: &str) -> Option<GcEvent<'_>> {
    if line == "waiting for the big garbage collector lock..." {
        Some(GcEvent::WaitingForLock)
    } else if line == "finding garbage collector roots..." {
        Some(GcEvent::FindingRoots)
    } else if line == "deleting garbage..." {
        Some(GcEvent::DeletingGarbage)
    } else if line == "deleting unused links..." {
        Some(GcEvent::DeletingUnusedLinks)
    } else if let Some(saved) = line
        // Nix < 2.33
        .strip_prefix("note: currently hard linking saves ")
        // Nix >= 2.33
        .or_else(|| line.strip_prefix("note: hard linking is currently saving "))
    {
        Some(GcEvent::HardLinkingSaves(saved))
    } else if let Some(rest) = line
        // Nix quotes the path with `'` before 2.34 and with `"` afterwards, so
        // match the unquoted prefix and let `unquote` handle the actual quoting.
        .strip_prefix("deleting unused link ")
    {
        Some(GcEvent::DeletingHardlink(unquote(rest)))
    } else if let Some(rest) = line.strip_prefix("removing stale temporary roots file ") {
        Some(GcEvent::RemovingStaleRootsFile(unquote(rest)))
    } else if let Some(rest) = line.strip_prefix("removing stale link from ") {
        // Nix < 2.34: `removing stale link from '<auto root>' to '<target>'`
        // Nix >= 2.34: `removing stale link from "<auto root>" to "<target>"`
        let (auto_root, target) = rest.split_once(" to ")?;
        Some(GcEvent::RemovingStaleLink {
            auto_root: unquote(auto_root),
            target: unquote(target),
        })
    } else {
        line.strip_prefix("deleting ")
            .map(|rest| GcEvent::DeletingPath(unquote(rest)))
    }
}

fn process_stderr_line(maybe_line: Result<Option<String>, io::Error>) -> Result<()> {
    let Some(line) = maybe_line? else {
        return Ok(());
    };

    match parse_stderr_line(&line) {
        Some(GcEvent::WaitingForLock) => {
            tracing::debug!("waiting for the big garbage collector lock")
        }
        Some(GcEvent::FindingRoots) => tracing::debug!("finding garbage collector roots"),
        Some(GcEvent::DeletingGarbage) => tracing::info!("start deleting garbage"),
        Some(GcEvent::DeletingUnusedLinks) => tracing::info!("deleting unused links"),
        Some(GcEvent::HardLinkingSaves(saved)) => tracing::info!(%saved, "hard linking saves"),
        Some(GcEvent::DeletingPath(path)) => tracing::debug!(%path, "deleting path"),
        Some(GcEvent::RemovingStaleRootsFile(path)) => {
            tracing::debug!(%path, "removing stale temporary roots file")
        }
        Some(GcEvent::RemovingStaleLink { auto_root, target }) => {
            tracing::debug!(%auto_root, %target, "removing stale link")
        }
        Some(GcEvent::DeletingHardlink(path)) => tracing::debug!(%path, "deleting hardlink"),
        None => tracing::debug!(stderr = %line, "ignoring unhandled nix-store --gc line"),
    }

    Ok(())
}

fn process_stdout_line(maybe_line: Result<Option<String>, io::Error>) -> Result<()> {
    if let Some(line) = maybe_line? {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            &[deleted, "store", "paths", "deleted,", size, unit, "freed"] => {
                let freed = format!("{} {}", size, unit);
                tracing::info!(%deleted, %freed, "completed collection");
            }
            _ => {
                tracing::debug!(stdout = %line, "ignoring unhandled nix-store --gc line");
            }
        }
    };

    Ok(())
}

#[tracing::instrument]
async fn get_generations(job: Job<()>) -> Result<Job<GenerationSet>> {
    let path = job.path();

    if !path.exists() {
        tracing::warn!(?path, "profile does not exist, skipping");
        return Ok(job.set_data(Default::default()));
    }

    let output = Command::new("nix-env")
        .arg("--list-generations")
        .arg("--profile")
        .arg(path)
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?
        .wait_with_output()
        .instrument(tracing::info_span!("nix-env"))
        .await?;

    if !output.status.success() {
        return Err(eyre::eyre!(
            "nix-env failed: {stdout}",
            stdout = std::str::from_utf8(output.stderr.as_ref())?
        ));
    }

    let parsed = Generation::parse_many(std::str::from_utf8(output.stdout.as_ref())?)?.into();

    Ok(job.set_data(parsed))
}

#[tracing::instrument(skip(job), fields(path))]
async fn get_to_delete(
    job: impl Future<Output = Result<Job<GenerationSet>>>,
) -> Result<Job<GenerationSet>> {
    let job = job.await?;
    let path = job.path();
    tracing::Span::current().record("path", path.to_str());

    let keep_since = job.keep_since();
    let keep_at_least = job.keep_at_least();

    let to_delete = job.data().generations_to_delete(keep_at_least, keep_since);

    Ok(job.set_data(to_delete))
}

#[tracing::instrument(skip(job), fields(path))]
async fn run_delete(job: impl Future<Output = Result<Job<GenerationSet>>>) -> Result<Job<()>> {
    let job = job.await?;
    let path = job.path();
    tracing::Span::current().record("path", path.to_str());

    if job.data().is_empty() {
        tracing::info!("jobset empty, skipping");
        return Ok(job.set_data(()));
    }

    let ids: Vec<_> = job
        .data()
        .iter()
        .map(|g| g.id)
        .map(|id| id.to_string())
        .collect();

    tracing::info!(?path, ?ids, "deleting generations");

    if !job.dry_run() {
        let output = Command::new("nix-env")
            .arg("--profile")
            .arg(path)
            .arg("--delete-generations")
            .args(&ids)
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?
            .wait_with_output()
            .instrument(tracing::info_span!("delete_generations"))
            .await?;

        if !output.status.success() {
            return Err(eyre::eyre!(
                "nix-env failed: {stderr}",
                stderr = std::str::from_utf8(output.stderr.as_ref())?
            ));
        }
    }
    tracing::info!(?path, ?ids, "deleted generations");

    Ok(job.set_data(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::hard_linking(
        "note: currently hard linking saves 24.2 GiB",
        "note: hard linking is currently saving 24.2 GiB",
        GcEvent::HardLinkingSaves("24.2 GiB")
    )]
    #[case::unused_link(
        "deleting unused link '/nix/store/.links/abc'",
        "deleting unused link \"/nix/store/.links/abc\"",
        GcEvent::DeletingHardlink("/nix/store/.links/abc")
    )]
    #[case::deleting_path(
        "deleting '/nix/store/abc-foo'",
        "deleting \"/nix/store/abc-foo\"",
        GcEvent::DeletingPath("/nix/store/abc-foo")
    )]
    #[case::stale_roots_file(
        "removing stale temporary roots file '/nix/var/nix/temproots/1'",
        "removing stale temporary roots file \"/nix/var/nix/temproots/1\"",
        GcEvent::RemovingStaleRootsFile("/nix/var/nix/temproots/1")
    )]
    #[case::stale_link(
        "removing stale link from '/nix/var/nix/gcroots/auto/abc' to '/home/user/result'",
        "removing stale link from \"/nix/var/nix/gcroots/auto/abc\" to \"/home/user/result\"",
        GcEvent::RemovingStaleLink {
            auto_root: "/nix/var/nix/gcroots/auto/abc",
            target: "/home/user/result",
        },
    )]
    fn old_and_new_nix_stderr_lines_parse_the_same(
        #[case] old: &str,
        #[case] new: &str,
        #[case] expected: GcEvent<'_>,
    ) {
        assert_eq!(parse_stderr_line(old), Some(expected.clone()), "{old}");
        assert_eq!(parse_stderr_line(new), Some(expected), "{new}");
    }

    #[test]
    fn unhandled_stderr_lines_are_ignored() {
        assert_eq!(parse_stderr_line("some future nix message"), None);
    }
}
