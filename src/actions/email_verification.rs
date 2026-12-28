//! Marks the email of a user as verified, after the person opened the link of the verification
//! mail.
//!
//! The framework compares the link with the user that it read before, and then updates the row by
//! its id. Another request can change the email between the two steps, and the new email then counts
//! as verified. Single sign-on links an account by its verified email, so this module compares and
//! updates under the lock of the row.

use sha1::{Digest as _, Sha1};

use crate::models::{User, UserId};
use crate::support::crypto::constant_time_eq;
use crate::support::transaction;

/// Verifies the email when `hash` is the hash of the current email. Else it changes nothing and
/// returns false. A second use of the link returns true.
pub async fn verify(user_id: UserId, hash: &str) -> laravel::Result<bool> {
    let hash = hash.to_owned();

    transaction::write(async move |_| {
        let user = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first()
            .await?;
        let Some(user) = user.filter(|user| is_hash_of(&hash, &user.email)) else {
            return Ok(false);
        };

        if user.email_verified_at.is_some() {
            return Ok(true);
        }

        let verified = User::query()
            .filter(User::id.eq(user_id) & User::email.eq(&user.email))
            .update()
            .email_verified_at(laravel::now())
            .await?;

        Ok(verified == 1)
    })
    .await
}

/// The framework makes the link with the SHA-1 of the email. The signature of the link protects it,
/// so the hash only connects the link to the address.
fn is_hash_of(hash: &str, email: &str) -> bool {
    constant_time_eq(hash.as_bytes(), hex::encode(Sha1::digest(email.as_bytes())).as_bytes())
}
