//! The users of the instance for the CLI and the instance-admin MCP server, as `UserListCommand`
//! in the PHP app, and the one-time password reset link of `user:password`.

use std::collections::HashMap;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::cache;
use laravel::db::{self, FromRow, col};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{OrganizationId, Role, User, UserId};
use crate::services::app_url;
use crate::support::crypto;
use crate::support::like;
use crate::support::utc::iso8601;

/// How long a reset link works, as the reset links of the framework.
pub const RESET_MINUTES: i64 = 60;

/// Whether a user with this email (in any case) exists.
pub async fn has_account(email: &str) -> laravel::Result<bool> {
    let email = email.to_lowercase();

    User::query().filter(db::raw!("lower(email) = {email}")).exists().await
}

/// Whether another user than `user_id` has this email, in any case.
pub async fn has_another_account(email: &str, user_id: UserId) -> laravel::Result<bool> {
    let email = email.to_lowercase();

    User::query()
        .filter(db::raw!("lower(email) = {email}"))
        .filter(User::id.ne(user_id))
        .exists()
        .await
}

/// The user with this email. The case does not count, unless old data has the email two times with
/// other capital letters. Then only the exact email finds a user.
pub async fn find_by_email(email: &str) -> laravel::Result<Option<User>> {
    let lower = email.to_lowercase();
    let mut found = User::query()
        .filter(db::raw!("lower(email) = {lower}"))
        .limit(2)
        .get()
        .await?;

    if found.len() > 1 {
        return User::query().filter(User::email.eq(email)).first().await;
    }

    Ok(found.pop())
}

/// The user with this email, in any case, or the first owner when the email is empty.
pub async fn user_or_owner(email: Option<&str>) -> laravel::Result<Option<User>> {
    match email.filter(|email| !email.is_empty()) {
        Some(email) => find_by_email(email).await,
        None => {
            User::query()
                .filter(User::is_owner.eq(true))
                .order_by(User::id.asc())
                .first()
                .await
        }
    }
}

/// The members whose first login at the issuer cannot link, because Mothtrap did not verify the
/// email. An instance owner does not count, because the password works.
pub async fn count_without_a_link(issuer: &str) -> laravel::Result<u64> {
    User::query()
        .filter(User::email_verified_at.is_null() & User::is_owner.eq(false))
        .filter(db::raw!(
            "exists (select 1 from organization_user where organization_user.user_id = users.id)"
        ))
        .filter(db::raw!(
            "not exists (select 1 from user_identities where user_identities.user_id = users.id and user_identities.issuer = {issuer})"
        ))
        .count()
        .await
}

/// The users whose name or email holds the text, oldest first. `%` and `_` are plain text.
pub async fn search(text: &str, limit: Option<u64>) -> laravel::Result<Vec<User>> {
    let mut query = User::query();
    let text = text.trim();

    if !text.is_empty() {
        let pattern = like::contains(text);

        query = query.filter(
            db::raw!("lower(name) like {pattern} escape '!'") | db::raw!("lower(email) like {pattern} escape '!'"),
        );
    }

    query = query.order_by(User::id.asc());

    if let Some(limit) = limit {
        query = query.limit(limit);
    }

    query.get().await
}

#[derive(FromRow)]
struct Membership {
    user_id: UserId,
    id: OrganizationId,
    name: String,
    slug: String,
    role: Role,
}

/// The fields of each user: `{id, name, email, is_owner, email_verified, two_factor,
/// organizations, created_at}`.
pub async fn describe(users: &[User]) -> laravel::Result<Vec<Value>> {
    let ids: Vec<UserId> = users.iter().map(|user| user.id).collect();
    let mut organizations: HashMap<UserId, Vec<Value>> = HashMap::new();

    if !ids.is_empty() {
        let rows: Vec<Membership> = db::table("organization_user")
            .join(
                "organizations",
                col("organizations.id").eq(col("organization_user.organization_id")),
            )
            .select([
                "organization_user.user_id",
                "organizations.id",
                "organizations.name",
                "organizations.slug",
                "organization_user.role",
            ])
            .filter(col("organization_user.user_id").is_in(ids))
            .order_by(col("organizations.id").asc())
            .get()
            .await?;

        for row in rows {
            organizations.entry(row.user_id).or_default().push(json!({
                "id": row.id,
                "name": row.name,
                "slug": row.slug,
                "role": row.role.as_str(),
            }));
        }
    }

    Ok(users
        .iter()
        .map(|user| {
            json!({
                "id": user.id,
                "name": user.name,
                "email": user.email,
                "is_owner": user.is_owner,
                "email_verified": user.email_verified_at.is_some(),
                "two_factor": user.two_factor_confirmed_at.is_some(),
                "organizations": organizations.remove(&user.id).unwrap_or_default(),
                "created_at": user.created_at.map(iso8601),
            })
        })
        .collect())
}

/// Makes the password reset link of the "forgot password" page for the user, with no email. The
/// cache entry is the entry of the framework `Passwords`, so the reset page accepts the token one
/// time, for 60 minutes. A new link replaces the last one.
pub async fn reset_link(user: &User) -> laravel::Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).context("the system random source failed")?;
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let created = laravel::now().timestamp().as_millisecond();
    let entry = json!({ "hash": sign(&format!("{token}\n{}", user.email)), "created": created });

    cache::put(&reset_link_key(user.id), entry, RESET_MINUTES.minutes()).await?;

    let email: String = form_urlencoded::byte_serialize(user.email.as_bytes()).collect();

    Ok(app_url::to(&format!("/reset-password/{token}?email={email}")))
}

/// The cache key of the reset link in the framework `Passwords`.
fn reset_link_key(user_id: UserId) -> String {
    format!("password_reset:web:{user_id}")
}

/// Ends the open reset link of the user. A link from before a password change must not set another
/// password.
pub async fn end_reset_link(user_id: UserId) -> laravel::Result<()> {
    cache::forget(&reset_link_key(user_id)).await?;

    Ok(())
}

/// The hex HMAC-SHA256 of the value with the encryption key of `APP_KEY`.
fn sign(value: &str) -> String {
    crypto::hmac_sha256_hex(&crypto::app_key_bytes(), value.as_bytes())
}
