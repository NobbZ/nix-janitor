use std::path::{Path, PathBuf};

use uzers::{os::unix::UserExt, User};

/// Represents a Nix profile path.
///
/// This wraps a [std::path::PathBuf] to provide a named type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Profile(PathBuf);

impl Profile {
    /// Creates a new Profile from the given path.
    ///
    /// # Arguments
    ///
    /// * `path` - The path to the profile.
    ///
    /// # Examples
    ///
    /// ```
    /// use janitor::Profile;
    ///
    /// let profile = Profile::new("/foo/bar");
    /// ```
    pub fn new<P: Into<PathBuf>>(path: P) -> Self {
        Self(path.into())
    }

    /// Returns the per-user profile of the given user.
    ///
    /// # Examples
    ///
    /// ```
    /// # use uzers::mock::User;
    /// use janitor::Profile;
    ///
    /// let user = User::new(1000, "alice", 1000);
    /// let profile = Profile::for_user(&user);
    /// assert_eq!(profile.as_ref(), std::path::Path::new("/nix/var/nix/profiles/per-user/alice/profile"));
    /// ```
    pub fn for_user(user: &User) -> Self {
        Self(PathBuf::from(format!(
            "/nix/var/nix/profiles/per-user/{}/profile",
            user.name().to_string_lossy()
        )))
    }

    /// Returns the home-manager profile of the given user, if it exists.
    pub fn home_manager(user: &User) -> Self {
        Self(
            user.home_dir()
                .join(".local/state/nix/profiles/home-manager"),
        )
    }

    /// Returns the system profile.
    pub fn system() -> Self {
        Self(PathBuf::from("/nix/var/nix/profiles/system"))
    }
}

impl AsRef<Path> for Profile {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
mod test {
    use super::*;

    use uzers::mock::User;

    #[test]
    fn new() {
        let path = PathBuf::from("/some/profile");
        let profile = Profile::new(&path);

        assert_eq!(profile.as_ref(), path);
    }

    #[test]
    fn for_user_profile() {
        let user = User::new(1000, "alice", 1000);

        let profile = Profile::for_user(&user);

        assert_eq!(
            profile.as_ref(),
            Path::new("/nix/var/nix/profiles/per-user/alice/profile")
        );
    }

    #[test]
    fn home_manager_profile() {
        let mut user = User::new(1000, "alice", 1000);
        user = user.with_home_dir("/home/alice");

        let profile = Profile::home_manager(&user);

        assert_eq!(
            profile.as_ref(),
            Path::new("/home/alice/.local/state/nix/profiles/home-manager")
        );
    }

    #[test]
    fn home_manager_profile_root() {
        let mut user = User::new(0, "root", 0);
        user = user.with_home_dir("/root");

        let profile = Profile::home_manager(&user);

        assert_eq!(
            profile.as_ref(),
            Path::new("/root/.local/state/nix/profiles/home-manager")
        );
    }

    #[test]
    fn system_profile() {
        assert_eq!(
            Profile::system().as_ref(),
            Path::new("/nix/var/nix/profiles/system")
        );
    }
}
