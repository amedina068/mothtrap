use laravel::config::Section;

/// The account settings: password confirmation and login links.
#[derive(Debug, Clone, Section)]
pub struct Account {
    /// How long a password confirmation stays valid, in seconds. The PHP default is 3 hours.
    #[env("AUTH_PASSWORD_TIMEOUT", default = 10800)]
    pub password_timeout: i64,
}
