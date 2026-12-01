# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [unreleased] - unreleased

### Added

- ([#44]) `--home-manager` to also clean the selected users' home-manager
  profiles
- ([#66]) `--system` to also clean the system profile
- ([#44]) `--user <NAME>` to clean another user's profiles instead of the
  invoking user's, repeatable for multiple users
- `Selection` to resolve the requested profile set, exported by the library

[#44]: https://github.com/NobbZ/nix-janitor/issues/44
[#66]: https://github.com/NobbZ/nix-janitor/issues/66

### Changed

- ([#44], [#66]) `janitor` now only cleans the invoking user's per-user profile
  by default. Use `--home-manager` and/or `--system` to additionally clean
  those profiles.
- ([#44]) Running as root or via `sudo` is now handled identically: `SUDO_USER`
  is ignored and root is treated as root. Use `--user` to target other users.
- Home directories are resolved through the user database instead of assuming
  `/home/$USER`, so profiles in custom homes (including `/root`) are found.
- Unhandled `nix-store --gc` output is now logged at debug level with clearer wording

### Deprecated

_nothing_

### Removed

- `Profile::all()` and the `Profile<U>` generic were removed in favor of
  `Profile::for_user`, `Profile::home_manager`, `Profile::system` and
  `Selection`.

### Fixed

- ([#44]) `sudo janitor` no longer cleans the invoking user's profiles. Cleaning
  them again requires `--user "$SUDO_USER"` explicitly.
- Report a failed `nix-store --gc` as an error with a non-zero exit code instead
  of logging success afterwards
- Recognize `nix-store --gc` output from both old and new Nix versions, which
  changed the hard-linking note wording in 2.33 and path quoting in 2.34

### Migration

- `janitor` → `janitor --home-manager` to keep cleaning the home-manager profile
- `sudo janitor` → `sudo janitor --system --home-manager --user "$SUDO_USER"`
  to keep the previous behaviour
- Root installations that relied on the implicit system profile cleanup need
  `--system`, for example `sudo janitor --system --gc`

### Security

_nothing_

## [0.3.3] - 2024-11-30

### Added

- ([#63]) Fix an error that could happen on missing profiles

[#63]: https://github.com/NobbZ/nix-janitor/pull/63

### Changed

_nothing_

### Deprecated

_nothing_

### Removed

_nothing_

### Fixed

_nothing_

### Security

_nothing_

## [0.3.1] - 2024-05-26

### Added

- ([#60]) Add CLI flag for generating shell completions

[#60]: https://github.com/NobbZ/nix-janitor/pull/60

### Changed

_nothing_

### Deprecated

_nothing_

### Removed

_nothing_

### Fixed

_nothing_

### Security

_nothing_

## [0.3.0] - 2024-05-26

### Added

- ([#38], [#45]) CLI flag for deleting only by age, and ignore count
- ([#41], [#53]) Perform an actual garbage collection (on request)
- ([#39], [#55]) CLI flag for deleting only by count, and ignore age
- ([#46], [#58]) CLI flag for dry runs

[#38]: https://github.com/NobbZ/nix-janitor/issues/38
[#39]: https://github.com/NobbZ/nix-janitor/issues/39
[#41]: https://github.com/NobbZ/nix-janitor/issues/41
[#46]: https://github.com/NobbZ/nix-janitor/issues/46
[#45]: https://github.com/NobbZ/nix-janitor/pull/45
[#53]: https://github.com/NobbZ/nix-janitor/pull/53
[#55]: https://github.com/NobbZ/nix-janitor/pull/55
[#58]: https://github.com/NobbZ/nix-janitor/pull/58

### Changed

_nothing_

### Deprecated

_nothing_

### Removed

_nothing_

### Fixed

- ([#54]) Fix an issue where high verbosity resulted in the wrong spans being logged
- ([#57]) Fix a potential issue when profile paths do not exist

[#54]: https://github.com/NobbZ/nix-janitor/pull/54
[#57]: https://github.com/NobbZ/nix-janitor/pull/57

### Security

_nothing_

## [0.2.0] - 2024-05-20

### Added

- (#32) CLI flags to override the default keep
- (#32) CLI flags to control verbosity

### Changed

_nothing_

### Deprecated

_nothing_

### Removed

_nothing_

### Fixed

_nothing_

### Security

- (#36) replace insecure dependency `users` with `uzers`
- (#36) drop `is-root` in favor of a oneliner implementing the same feature
