//! The `state` of the GitHub browser flows: the manifest flow and the install step.
//!
//! The state is a random value that the session also keeps, with the user, the organization, the
//! purpose and a 10-minute life. A check takes the value out of the session, so a state works one
//! time only. A state of another session, another user or another organization fails. The value
//! compares in constant time.

use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use subtle::ConstantTimeEq;

use crate::models::{OrganizationId, UserId};

/// The life of a state.
pub const LIFETIME_SECONDS: i64 = 10 * 60;

/// The length of the random value.
const LENGTH: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pending {
    value: String,
    user_id: UserId,
    organization_id: Option<OrganizationId>,
    expires_at: i64,
    data: Value,
}

/// Makes a new state for the purpose, and keeps it in the session. A new state replaces an older
/// state of the same purpose.
pub fn issue(
    session: &Session,
    purpose: &str,
    user_id: UserId,
    organization_id: Option<OrganizationId>,
    data: Value,
) -> String {
    let value = laravel::str::random(LENGTH);
    session.put(
        &key(purpose),
        Pending {
            value: value.clone(),
            user_id,
            organization_id,
            expires_at: laravel::now().timestamp().as_second() + LIFETIME_SECONDS,
            data,
        },
    );

    value
}

/// Takes the state of the purpose out of the session. It gives the data of the state when the
/// value, the user and the organization match and the state did not expire.
pub fn take(
    session: &Session,
    purpose: &str,
    value: Option<&str>,
    user_id: UserId,
    organization_id: Option<OrganizationId>,
) -> Option<Value> {
    let pending: Pending = session.pull(&key(purpose))?;
    let value = value?;
    let same_value: bool = value.as_bytes().ct_eq(pending.value.as_bytes()).into();

    (same_value
        && pending.user_id == user_id
        && pending.organization_id == organization_id
        && pending.expires_at > laravel::now().timestamp().as_second())
    .then_some(pending.data)
}

/// A state that did not expire yet.
pub struct Peeked {
    pub value: String,
    pub data: Value,
    /// The seconds until the state expires.
    pub expires_in: i64,
}

/// The state of the purpose, with no check of the value and no change. The page of the manifest
/// form reads it.
pub fn peek(session: &Session, purpose: &str, user_id: UserId) -> Option<Peeked> {
    let pending: Pending = session.get(&key(purpose))?;
    let expires_in = pending.expires_at - laravel::now().timestamp().as_second();

    (pending.user_id == user_id && expires_in > 0).then_some(Peeked {
        value: pending.value,
        data: pending.data,
        expires_in,
    })
}

fn key(purpose: &str) -> String {
    format!("github_state.{purpose}")
}
