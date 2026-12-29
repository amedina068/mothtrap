use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::UserId;

/// The identity of a user at an identity provider. The pair of `issuer` and `subject` is unique,
/// and a user has at most one identity of each issuer.
#[model(table = "user_identities")]
pub struct UserIdentity {
    pub id: i64,
    pub user_id: UserId,
    pub issuer: String,
    /// The `sub` of the provider. It never changes, but the email can change.
    pub subject: String,
    pub created_at: Option<Timestamp>,
    pub last_login_at: Option<Timestamp>,
}

impl UserIdentity {
    pub async fn find_by_subject(issuer: &str, subject: &str) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::issuer.eq(issuer) & Self::subject.eq(subject))
            .first()
            .await
    }

    /// The identity of the user at the issuer. A user has at most one.
    pub async fn of_user(user_id: UserId, issuer: &str) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::user_id.eq(user_id) & Self::issuer.eq(issuer))
            .first()
            .await
    }

    pub async fn exists_for(user_id: UserId, issuer: &str) -> laravel::Result<bool> {
        Ok(Self::of_user(user_id, issuer).await?.is_some())
    }
}
