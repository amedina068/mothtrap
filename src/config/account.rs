use laravel::config::Section;
use laravel::time::ExactDuration;

/// The account settings: password confirmation and login links.
#[derive(Debug, Clone, Section)]
pub struct Account {
    /// How long a password confirmation stays valid. `AUTH_PASSWORD_TIMEOUT` is in seconds. The
    /// PHP default is 3 hours.
    #[env("AUTH_PASSWORD_TIMEOUT", seconds, default = 10800)]
    pub password_timeout: ExactDuration,
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use laravel::config::Env;

    use super::Account;

    #[test]
    fn the_password_timeout_is_in_seconds() {
        let defaults = Env::from_iter::<[(&str, &str); 0]>([]);
        assert_eq!(
            *Account::from_env(&defaults).password_timeout,
            Duration::from_secs(10_800)
        );

        let env = Env::from_iter([("AUTH_PASSWORD_TIMEOUT", "900")]);
        assert_eq!(*Account::from_env(&env).password_timeout, Duration::from_secs(900));
        assert!(env.validate().is_ok());
    }

    #[test]
    fn a_password_timeout_that_is_not_a_number_of_seconds_is_an_error() {
        for value in ["-1", "abc"] {
            let env = Env::from_iter([("AUTH_PASSWORD_TIMEOUT", value)]);
            let _ = Account::from_env(&env);

            let error = env.validate().unwrap_err().to_string();
            assert!(error.contains("AUTH_PASSWORD_TIMEOUT"), "{value}: {error}");
        }
    }
}
