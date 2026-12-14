use laravel::model::model;
use laravel::time::Timestamp;

/// The PHP app kept reset tokens here. The framework keeps them in the cache store, so no code
/// writes this table now.
#[model]
pub struct PasswordResetToken {
    #[key]
    pub email: String,
    #[serde(skip)]
    pub token: String,
    pub created_at: Option<Timestamp>,
}
