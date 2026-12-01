use std::{collections::HashSet, sync::Arc};

use eyre::{eyre, Result};
use uzers::{os::unix::UserExt, User, Users};

use crate::{user, Profile};

/// Describes which profiles should be cleaned.
///
/// The flags are additive: `home_manager` and `system` add profiles to the
/// selected users, while `users` replaces the implicit "current user" selection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// Users whose profiles should be cleaned.
    ///
    /// An empty list means the user running the process.
    pub users: Vec<String>,
    /// Whether the home-manager profile of every selected user should be cleaned.
    pub home_manager: bool,
    /// Whether the system profile should be cleaned.
    pub system: bool,
    /// Whether this is a dry run.
    ///
    /// Deleting the system profile requires root, reading it does not, so the
    /// root check is skipped during a dry run.
    pub dry_run: bool,
}

impl Selection {
    /// Resolves the selection into the list of profiles to process.
    ///
    /// # Errors
    ///
    /// Returns an error if
    ///
    /// * the current user cannot be determined,
    /// * a requested user does not exist,
    /// * a non-root user requests another user's profile, or
    /// * a non-root user requests the system profile outside of a dry run.
    pub fn resolve<U>(&self, users: &U) -> Result<Vec<Profile>>
    where
        U: Users,
    {
        let current = user::current_user(users)
            .ok_or_else(|| eyre!("could not determine the current user"))?;
        let is_root = user::is_root(users);

        let selected = if self.users.is_empty() {
            vec![current]
        } else {
            self.selected_users(users, &current, is_root)?
        };

        if self.system && !self.dry_run && !is_root {
            return Err(eyre!(
                "cleaning the system profile requires root, use --dry-run to inspect it without root"
            ));
        }

        let mut profiles = Vec::with_capacity(selected.len() * 2 + 1);
        for user in &selected {
            profiles.push(Profile::for_user(user));
            if self.home_manager {
                if user.home_dir().as_os_str().is_empty() {
                    tracing::warn!(
                        user = %user.name().to_string_lossy(),
                        "user has no home directory, skipping home-manager profile"
                    );
                } else {
                    profiles.push(Profile::home_manager(user));
                }
            }
        }

        if self.system {
            profiles.push(Profile::system());
        }

        Ok(profiles)
    }

    fn selected_users<U>(&self, users: &U, current: &User, is_root: bool) -> Result<Vec<Arc<User>>>
    where
        U: Users,
    {
        let mut seen = HashSet::new();
        let mut selected = Vec::with_capacity(self.users.len());

        for name in &self.users {
            let Some(user) = users.get_user_by_name(name) else {
                return Err(eyre!("user '{name}' does not exist"));
            };

            if !is_root && user.uid() != current.uid() {
                return Err(eyre!("cleaning the profile of user '{name}' requires root"));
            }

            if seen.insert(user.uid()) {
                selected.push(user);
            }
        }

        Ok(selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use uzers::mock::MockUsers;

    fn users() -> MockUsers {
        let mut users = MockUsers::with_current_uid(1000);
        users.add_user(User::new(1000, "alice", 1000).with_home_dir("/home/alice"));
        users.add_user(User::new(1001, "bob", 1001).with_home_dir("/home/bob"));
        users
    }

    fn root_users() -> MockUsers {
        let mut users = MockUsers::with_current_uid(0);
        users.add_user(User::new(0, "root", 0).with_home_dir("/root"));
        users.add_user(User::new(1000, "alice", 1000).with_home_dir("/home/alice"));
        users.add_user(User::new(1001, "bob", 1001).with_home_dir("/home/bob"));
        users
    }

    fn paths(profiles: &[Profile]) -> Vec<String> {
        profiles
            .iter()
            .map(|p| p.as_ref().display().to_string())
            .collect()
    }

    #[test]
    fn defaults_to_current_user_profile_only() {
        let profiles = Selection::default().resolve(&users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec!["/nix/var/nix/profiles/per-user/alice/profile"]
        );
    }

    #[test]
    fn root_defaults_to_root_profile_only() {
        let profiles = Selection::default().resolve(&root_users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec!["/nix/var/nix/profiles/per-user/root/profile"]
        );
    }

    #[test]
    fn home_manager_adds_profile_for_current_user() {
        let selection = Selection {
            home_manager: true,
            ..Selection::default()
        };

        let profiles = selection.resolve(&users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec![
                "/nix/var/nix/profiles/per-user/alice/profile",
                "/home/alice/.local/state/nix/profiles/home-manager",
            ]
        );
    }

    #[test]
    fn home_manager_is_skipped_without_home_directory() {
        let mut users = MockUsers::with_current_uid(1000);
        users.add_user(User::new(1000, "alice", 1000).with_home_dir(""));

        let selection = Selection {
            home_manager: true,
            ..Selection::default()
        };

        let profiles = selection.resolve(&users).unwrap();

        assert_eq!(
            paths(&profiles),
            vec!["/nix/var/nix/profiles/per-user/alice/profile"]
        );
    }

    #[test]
    fn explicit_user_replaces_default() {
        let selection = Selection {
            users: vec!["bob".to_owned()],
            home_manager: true,
            ..Selection::default()
        };

        let profiles = selection.resolve(&root_users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec![
                "/nix/var/nix/profiles/per-user/bob/profile",
                "/home/bob/.local/state/nix/profiles/home-manager",
            ]
        );
    }

    #[test]
    fn multiple_users_are_cleaned() {
        let selection = Selection {
            users: vec!["alice".to_owned(), "bob".to_owned()],
            ..Selection::default()
        };

        let profiles = selection.resolve(&root_users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec![
                "/nix/var/nix/profiles/per-user/alice/profile",
                "/nix/var/nix/profiles/per-user/bob/profile",
            ]
        );
    }

    #[test]
    fn home_manager_applies_to_all_selected_users() {
        let selection = Selection {
            users: vec!["alice".to_owned(), "bob".to_owned()],
            home_manager: true,
            ..Selection::default()
        };

        let profiles = selection.resolve(&root_users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec![
                "/nix/var/nix/profiles/per-user/alice/profile",
                "/home/alice/.local/state/nix/profiles/home-manager",
                "/nix/var/nix/profiles/per-user/bob/profile",
                "/home/bob/.local/state/nix/profiles/home-manager",
            ]
        );
    }

    #[test]
    fn duplicate_users_are_deduplicated() {
        let selection = Selection {
            users: vec!["alice".to_owned(), "alice".to_owned()],
            ..Selection::default()
        };

        let profiles = selection.resolve(&root_users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec!["/nix/var/nix/profiles/per-user/alice/profile"]
        );
    }

    #[test]
    fn unknown_user_is_an_error() {
        let selection = Selection {
            users: vec!["charlie".to_owned()],
            ..Selection::default()
        };

        let error = selection.resolve(&root_users()).unwrap_err();

        assert_eq!(error.to_string(), "user 'charlie' does not exist");
    }

    #[test]
    fn own_user_is_allowed_without_root() {
        let selection = Selection {
            users: vec!["alice".to_owned()],
            ..Selection::default()
        };

        assert!(selection.resolve(&users()).is_ok());
    }

    #[test]
    fn other_user_requires_root() {
        let selection = Selection {
            users: vec!["bob".to_owned()],
            ..Selection::default()
        };

        let error = selection.resolve(&users()).unwrap_err();

        assert_eq!(
            error.to_string(),
            "cleaning the profile of user 'bob' requires root"
        );
    }

    #[test]
    fn system_adds_system_profile_as_root() {
        let selection = Selection {
            users: vec!["bob".to_owned()],
            system: true,
            ..Selection::default()
        };

        let profiles = selection.resolve(&root_users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec![
                "/nix/var/nix/profiles/per-user/bob/profile",
                "/nix/var/nix/profiles/system",
            ]
        );
    }

    #[test]
    fn system_requires_root() {
        let selection = Selection {
            system: true,
            ..Selection::default()
        };

        let error = selection.resolve(&users()).unwrap_err();

        assert_eq!(
            error.to_string(),
            "cleaning the system profile requires root, use --dry-run to inspect it without root"
        );
    }

    #[test]
    fn system_allows_dry_run_without_root() {
        let selection = Selection {
            system: true,
            dry_run: true,
            ..Selection::default()
        };

        let profiles = selection.resolve(&users()).unwrap();

        assert_eq!(
            paths(&profiles),
            vec![
                "/nix/var/nix/profiles/per-user/alice/profile",
                "/nix/var/nix/profiles/system",
            ]
        );
    }
}
