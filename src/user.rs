use std::sync::Arc;

use uzers::{User, Users};

/// Returns whether the process is running as root.
///
/// This uses the effective UID, so both a direct root login and `sudo` are
/// treated the same way.
pub fn is_root<U>(users: &U) -> bool
where
    U: Users,
{
    users.get_effective_uid() == 0
}

/// Returns the user the process is effectively running as.
pub fn current_user<U>(users: &U) -> Option<Arc<User>>
where
    U: Users,
{
    users.get_user_by_uid(users.get_effective_uid())
}

#[cfg(test)]
mod tests {
    use super::*;

    use uzers::mock::{MockUsers, User};

    #[test]
    fn test_is_root() {
        let users = MockUsers::with_current_uid(1000);

        assert!(!is_root(&users));
    }

    #[test]
    fn test_is_root_root() {
        let users = MockUsers::with_current_uid(0);

        assert!(is_root(&users));
    }

    #[test]
    fn test_current_user() {
        let mut users = MockUsers::with_current_uid(1000);
        users.add_user(User::new(1000, "alice", 1000));

        let user = current_user(&users).expect("current user should be known");

        assert_eq!(user.name(), std::ffi::OsStr::new("alice"));
        assert_eq!(user.uid(), 1000);
    }

    #[test]
    fn test_current_user_unknown() {
        let users = MockUsers::with_current_uid(1000);

        assert!(current_user(&users).is_none());
    }
}
