//! The device login of the client CLI, after the OAuth 2.0 device authorization grant (RFC 8628).
//!
//! 1. The CLI calls `start` (`POST /api/v1/auth/device`) and gets a device code and a user code.
//! 2. The user opens `/device`, checks the user code, and approves or denies.
//! 3. The CLI calls `poll` (`POST /api/v1/auth/token`) every `INTERVAL` seconds. The first poll
//!    after the approval creates a product token with `api_tokens::create_token` and spends the
//!    device code.
//!
//! The table keeps the SHA-256 of the device code, never the code. No token value is stored: the
//! poll creates the token and gives its value one time. The device code has two parts: the first
//! 16 characters find the row, and the poll compares the hash of the whole code in constant time.

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::models::{DeviceAuthorization, DeviceAuthorizationStatus, User, UserId};
use crate::services::api_tokens::{self, INSTANCE_ADMIN, InvalidTokenRequest, NewToken};
use crate::services::local_rate_limit::{LocalLimit, LocalRateLimits};
use crate::services::two_factor::random_alphanumeric;
use crate::support::crypto::constant_time_eq;
use crate::support::transaction;

/// The seconds that a device code and its user code work.
pub const EXPIRES_IN: i64 = 600;

/// The minimum seconds between two polls of one device code.
pub const INTERVAL: i64 = 5;

/// The logins that one client address can start each minute.
pub const START_LIMIT: u32 = 10;

/// The polls that one client address can send each minute, for all its device codes.
pub const POLL_LIMIT: u32 = 60;

/// The wrong user codes that one user can enter each minute on the approval page.
pub const CODE_FAILURES: LocalLimit = LocalLimit::per_minute(5);

/// The characters of a user code: consonants only, so no character looks like another and no code
/// spells a word (RFC 8628 section 6.1).
pub const USER_CODE_ALPHABET: &[u8; 20] = b"BCDFGHJKLMNPQRSTVWXZ";

/// The characters of a user code, with no dash.
pub const USER_CODE_LENGTH: usize = 8;

const SELECTOR_LENGTH: usize = 16;
const DEVICE_CODE_LENGTH: usize = 48;

/// The message of the page for a user code that does not open a pending login.
pub const BAD_CODE: &str = "This code is not valid or it expired. Start the login again in the terminal.";

/// The message of the page for a user over the limit of wrong codes.
pub const TOO_MANY_CODES: &str = "Too many wrong codes. Wait one minute, then try again.";

/// A request that `start` refuses, with the RFC 6749 error code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartRefusal {
    InvalidRequest(String),
    InvalidScope(String),
}

/// A new login. The device code shows one time, to the client.
pub struct Started {
    pub authorization: DeviceAuthorization,
    pub device_code: String,
}

/// The debug text never holds the device code.
impl std::fmt::Debug for Started {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Started")
            .field("authorization", &self.authorization.id)
            .field("device_code", &"[redacted]")
            .finish()
    }
}

/// The answer to one poll.
#[derive(Debug)]
pub enum Poll {
    Pending,
    SlowDown,
    Denied,
    Expired,
    /// The code is not known, or a poll already got its token.
    InvalidGrant,
    Issued(Box<NewToken>),
}

/// Starts a login for a client. With no abilities, the token gets each product ability but
/// `issues:delete`. The abilities must be product abilities: an `instance_admin` token comes only from
/// the server CLI.
pub async fn start(
    client_name: Option<&str>,
    abilities: Option<&[String]>,
) -> laravel::Result<Result<Started, StartRefusal>> {
    let name = client_name.unwrap_or_default().trim();

    if name.is_empty() || name.chars().count() > 255 {
        return Ok(Err(StartRefusal::InvalidRequest(
            "Give a client_name of 1 to 255 characters.".into(),
        )));
    }

    let abilities = abilities.map_or_else(api_tokens::default_abilities, <[String]>::to_vec);

    if let Err(message) = check_abilities(&abilities) {
        return Ok(Err(StartRefusal::InvalidScope(message)));
    }

    let device_code = random_alphanumeric(DEVICE_CODE_LENGTH)?;
    let user_code = free_user_code().await?;
    let authorization = create!(DeviceAuthorization {
        device_code_selector: &device_code[..SELECTOR_LENGTH],
        device_code_hash: api_tokens::hash(&device_code),
        user_code: user_code,
        client_name: name,
        abilities: serde_json::to_string(&api_tokens::normalize(&abilities))?,
        status: DeviceAuthorizationStatus::Pending,
        expires_at: laravel::now().timestamp().checked_add(EXPIRES_IN.seconds())?,
    })
    .await?;

    Ok(Ok(Started {
        authorization,
        device_code,
    }))
}

fn check_abilities(abilities: &[String]) -> Result<(), String> {
    if abilities.is_empty() {
        return Err("Give at least one ability.".into());
    }

    if abilities.iter().any(|ability| ability == INSTANCE_ADMIN) {
        return Err(
            "The device login cannot give an instance_admin token. Run mothtrap token:create on the server.".into(),
        );
    }

    api_tokens::check_product_abilities(abilities).map_err(|InvalidTokenRequest(message)| message)
}

/// Answers one poll of a device code. Each poll writes `last_polled_at`. A poll less than
/// `INTERVAL` seconds after the last one gets `SlowDown`. The first poll after the approval
/// creates the token and spends the code.
pub async fn poll(device_code: &str) -> laravel::Result<Poll> {
    let Some(authorization) = find_by_device_code(device_code).await? else {
        return Ok(Poll::InvalidGrant);
    };
    let now = laravel::now().timestamp();

    if authorization.status == DeviceAuthorizationStatus::Used {
        return Ok(Poll::InvalidGrant);
    }

    if authorization.is_expired(now) {
        return Ok(Poll::Expired);
    }

    let too_fast = authorization
        .last_polled_at
        .is_some_and(|last| now.as_second() - last.as_second() < INTERVAL);
    update!(DeviceAuthorization::query().filter(DeviceAuthorization::id.eq(authorization.id)) {
        last_polled_at: Some(now)
    })
    .await?;

    if too_fast {
        return Ok(Poll::SlowDown);
    }

    match authorization.status {
        DeviceAuthorizationStatus::Pending => Ok(Poll::Pending),
        DeviceAuthorizationStatus::Denied => Ok(Poll::Denied),
        DeviceAuthorizationStatus::Used => Ok(Poll::InvalidGrant),
        DeviceAuthorizationStatus::Approved => issue(&authorization).await,
    }
}

/// The row of a device code. The selector finds the row, and the hash of the whole code must match
/// in constant time.
async fn find_by_device_code(device_code: &str) -> laravel::Result<Option<DeviceAuthorization>> {
    if device_code.len() != DEVICE_CODE_LENGTH || !device_code.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Ok(None);
    }

    let found = DeviceAuthorization::query()
        .filter(DeviceAuthorization::device_code_selector.eq(&device_code[..SELECTOR_LENGTH]))
        .first()
        .await?;

    Ok(found.filter(|authorization| {
        constant_time_eq(
            authorization.device_code_hash.as_bytes(),
            api_tokens::hash(device_code).as_bytes(),
        )
    }))
}

/// Creates the token of an approved login for the user that approved it. The UPDATE from
/// `approved` to `used` comes first, so two polls at the same time make one token only.
async fn issue(authorization: &DeviceAuthorization) -> laravel::Result<Poll> {
    let Some(user_id) = authorization.user_id else {
        return Ok(Poll::Denied);
    };
    let Some(user) = User::find(user_id).await? else {
        return Ok(Poll::Denied);
    };
    let abilities = authorization.ability_list();

    let issued = transaction::write(async |_| {
        let claimed = update!(DeviceAuthorization::query().filter(
            DeviceAuthorization::id.eq(authorization.id)
                & DeviceAuthorization::status.eq(DeviceAuthorizationStatus::Approved)
        ) {
            status: DeviceAuthorizationStatus::Used
        })
        .await?;

        if claimed == 0 {
            return Ok(None);
        }

        let created = api_tokens::create_token(
            &user,
            &authorization.client_name,
            &abilities,
            authorization.token_expires_at,
        )
        .await?
        .map_err(|InvalidTokenRequest(message)| laravel::Error::msg(message))?;
        update!(DeviceAuthorization::query().filter(DeviceAuthorization::id.eq(authorization.id)) {
            token_id: Some(created.token.id)
        })
        .await?;

        Ok(Some(created))
    })
    .await?;

    let Some(created) = issued else {
        return Ok(Poll::InvalidGrant);
    };

    tracing::info!(
        user_id = user.id.get(),
        device_authorization_id = authorization.id,
        token_id = created.token.id,
        "A device login got its API token."
    );

    Ok(Poll::Issued(Box::new(created)))
}

/// Why the approval page refuses a user code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeRefusal {
    /// No pending login has this code.
    NotFound,
    /// The user entered too many wrong codes in the last minute.
    TooMany,
}

impl CodeRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::NotFound => BAD_CODE,
            Self::TooMany => TOO_MANY_CODES,
        }
    }
}

/// The pending login of a user code that a user entered. A code that opens no pending login counts
/// in the limit of wrong codes of the user. Over the limit, each code is refused.
pub async fn find_pending(
    limits: &LocalRateLimits,
    user_id: UserId,
    input: &str,
) -> laravel::Result<Result<DeviceAuthorization, CodeRefusal>> {
    let key = format!("device-code-failures:{user_id}");

    if limits.check(&key, CODE_FAILURES).is_err() {
        return Ok(Err(CodeRefusal::TooMany));
    }

    let found = match normalize_user_code(input) {
        Some(code) => {
            DeviceAuthorization::query()
                .filter(
                    DeviceAuthorization::user_code.eq(code)
                        & DeviceAuthorization::status.eq(DeviceAuthorizationStatus::Pending)
                        & DeviceAuthorization::expires_at.gt(laravel::now().timestamp()),
                )
                .first()
                .await?
        }
        None => None,
    };

    match found {
        Some(authorization) => Ok(Ok(authorization)),
        None => {
            limits.hit(&key, CODE_FAILURES);
            Ok(Err(CodeRefusal::NotFound))
        }
    }
}

/// Approves a pending login for the user. The token gets the expiry that the user chose. False
/// when the login is no longer pending.
pub async fn approve(
    authorization: &DeviceAuthorization,
    user: &User,
    token_expires_at: Option<Timestamp>,
) -> laravel::Result<bool> {
    let changed = update!(DeviceAuthorization::query().filter(still_pending(authorization)) {
        status: DeviceAuthorizationStatus::Approved,
        user_id: Some(user.id),
        token_expires_at: token_expires_at,
    })
    .await?;

    if changed > 0 {
        tracing::info!(
            user_id = user.id.get(),
            device_authorization_id = authorization.id,
            "The user approved a device login."
        );
    }

    Ok(changed > 0)
}

/// Denies a pending login. False when the login is no longer pending.
pub async fn deny(authorization: &DeviceAuthorization, user: &User) -> laravel::Result<bool> {
    let changed = update!(DeviceAuthorization::query().filter(still_pending(authorization)) {
        status: DeviceAuthorizationStatus::Denied,
        user_id: Some(user.id),
    })
    .await?;

    if changed > 0 {
        tracing::info!(
            user_id = user.id.get(),
            device_authorization_id = authorization.id,
            "The user denied a device login."
        );
    }

    Ok(changed > 0)
}

/// Denies each `pending` and `approved` login of a user, for example after a password reset. The
/// next poll of each login gets `access_denied` and no token. Only an approved login has a user,
/// so a login that nobody approved does not change. Returns the number of rows.
pub async fn deny_all_of_user(user_id: UserId) -> laravel::Result<u64> {
    let denied = update!(DeviceAuthorization::query().filter(
        DeviceAuthorization::user_id.eq(user_id)
            & DeviceAuthorization::status.is_in([
                DeviceAuthorizationStatus::Pending,
                DeviceAuthorizationStatus::Approved
            ])
    ) {
        status: DeviceAuthorizationStatus::Denied
    })
    .await?;

    if denied > 0 {
        tracing::info!(
            user_id = user_id.get(),
            denied,
            "A password reset denied the open device logins of the user."
        );
    }

    Ok(denied)
}

fn still_pending(authorization: &DeviceAuthorization) -> laravel::db::Condition {
    DeviceAuthorization::id.eq(authorization.id)
        & DeviceAuthorization::status.eq(DeviceAuthorizationStatus::Pending)
        & DeviceAuthorization::expires_at.gt(laravel::now().timestamp())
}

/// Deletes the expired logins. A spent login is expired 10 minutes after its start too. The token
/// of a spent login stays. Returns the number of rows.
pub async fn prune() -> laravel::Result<u64> {
    DeviceAuthorization::query()
        .filter(DeviceAuthorization::expires_at.lt(laravel::now().timestamp()))
        .delete()
        .await
}

/// The user code in the form `BCDF-GHJK`.
pub fn display_user_code(code: &str) -> String {
    if code.len() == USER_CODE_LENGTH {
        format!("{}-{}", &code[..4], &code[4..])
    } else {
        code.to_owned()
    }
}

/// Reads a user code as a person types it: the case, the dash and the spaces do not count. `None`
/// when the code has the wrong length or a character that no user code has.
pub fn normalize_user_code(input: &str) -> Option<String> {
    let code: String = input
        .chars()
        .filter(|character| !matches!(character, '-' | ' '))
        .map(|character| character.to_ascii_uppercase())
        .collect();
    let valid = code.len() == USER_CODE_LENGTH && code.bytes().all(|byte| USER_CODE_ALPHABET.contains(&byte));

    valid.then_some(code)
}

/// A random user code that no row has.
async fn free_user_code() -> laravel::Result<String> {
    for _ in 0..10 {
        let code = random_user_code()?;
        let taken = DeviceAuthorization::query()
            .filter(DeviceAuthorization::user_code.eq(&code))
            .exists()
            .await?;

        if !taken {
            return Ok(code);
        }
    }

    Err(laravel::Error::msg("no free user code after 10 tries"))
}

fn random_user_code() -> laravel::Result<String> {
    let mut code = String::with_capacity(USER_CODE_LENGTH);
    let mut buffer = [0_u8; 32];

    while code.len() < USER_CODE_LENGTH {
        getrandom::fill(&mut buffer).context("the system random source failed")?;

        // 240 is the largest multiple of 20 below 256, so each character is equally likely.
        for byte in buffer.iter().filter(|byte| **byte < 240) {
            if code.len() == USER_CODE_LENGTH {
                break;
            }
            code.push(char::from(
                USER_CODE_ALPHABET[usize::from(*byte) % USER_CODE_ALPHABET.len()],
            ));
        }
    }

    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_code_reads_as_a_person_types_it() {
        assert_eq!(normalize_user_code("bcdf-ghjk"), Some("BCDFGHJK".into()));
        assert_eq!(normalize_user_code(" BCDF GHJK "), Some("BCDFGHJK".into()));
        assert_eq!(normalize_user_code("BCDFGHJK"), Some("BCDFGHJK".into()));
        assert_eq!(normalize_user_code("BCDF-GHJ"), None);
        assert_eq!(normalize_user_code("AAAA-0000"), None);
        assert_eq!(normalize_user_code("BCDF-GHJKL"), None);
        assert_eq!(normalize_user_code(""), None);
    }

    #[test]
    fn a_random_user_code_uses_only_the_alphabet() {
        for _ in 0..100 {
            let code = random_user_code().expect("random bytes");
            assert_eq!(normalize_user_code(&code), Some(code.clone()));
        }
        assert_eq!(display_user_code("BCDFGHJK"), "BCDF-GHJK");
    }
}
