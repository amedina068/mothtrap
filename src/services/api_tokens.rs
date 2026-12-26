//! The API tokens of the REST API and the MCP servers, in the format of Laravel Sanctum 4, so the
//! tokens of the PHP app keep working.
//!
//! - The plain token is `<id>|<random>`. The random part is 40 letters and digits and the CRC32 of
//!   them as 8 hex characters.
//! - `personal_access_tokens.token` holds the SHA-256 of the random part, as hex.
//! - `abilities` is a JSON list. A stored list that is empty or `["*"]` has every product ability.
//!
//! `instance_admin` is not a product ability. It opens only `/mcp/admin`. Only the CLI makes it,
//! only for an owner, alone, and for 7 days or less.

use std::collections::HashMap;

use laravel::model::create;
use laravel::time::{Span, Timestamp, ToSpan};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::models::{PersonalAccessToken, User, UserId};
use crate::services::two_factor::random_alphanumeric;
use crate::support::crypto::constant_time_eq;
use crate::support::utc::iso8601;

pub const ISSUES_READ: &str = "issues:read";
pub const ISSUES_WRITE: &str = "issues:write";
/// The delete of an issue and the stop of a discard. `issues:write` does not give it.
pub const ISSUES_DELETE: &str = "issues:delete";
pub const PROJECTS_READ: &str = "projects:read";
pub const PROJECTS_WRITE: &str = "projects:write";
pub const RELEASES_READ: &str = "releases:read";
pub const RELEASES_WRITE: &str = "releases:write";

/// The product abilities, in the order that the CLI shows them.
pub const PRODUCT: [&str; 7] = [
    ISSUES_READ,
    ISSUES_WRITE,
    ISSUES_DELETE,
    PROJECTS_READ,
    PROJECTS_WRITE,
    RELEASES_READ,
    RELEASES_WRITE,
];

/// The abilities of the token that `mcp:connect --token=new` makes for an agent. The agent can read
/// the errors and change the issues. It cannot delete an issue, change a project or write a release,
/// so a hostile text in an event cannot make it do that.
pub const AGENT: [&str; 4] = [ISSUES_READ, ISSUES_WRITE, PROJECTS_READ, RELEASES_READ];

pub const INSTANCE_ADMIN: &str = "instance_admin";
pub const ADMIN_MAX_DAYS: i64 = 7;
pub const ADMIN_DEFAULT_DAYS: i64 = 1;

/// The morph type of a user token, as the PHP app stores it.
pub const USER_TYPE: &str = "App\\Models\\User";

/// The longest bearer token that the guard reads. A Sanctum token is far shorter.
const MAX_TOKEN_LENGTH: usize = 512;

/// The longest token id. An `i64` has 19 digits.
const MAX_ID_DIGITS: usize = 19;

/// A stored token and the user that owns it. The auth middleware puts one in the request.
#[derive(Debug, Clone)]
pub struct ApiToken {
    pub token: PersonalAccessToken,
    pub abilities: Vec<String>,
    pub user: User,
}

impl ApiToken {
    /// True when the token can use the product ability. A token with an empty list or `*` can use
    /// each product ability. An admin token can use none.
    pub fn allows(&self, ability: &str) -> bool {
        allows(&self.abilities, ability)
    }

    /// True when the token allows at least one product ability.
    pub fn is_product_token(&self) -> bool {
        PRODUCT.iter().any(|ability| self.allows(ability))
    }

    /// True for an owner token that names `instance_admin` and expires 7 days (plus 1 minute) or
    /// less after its creation. A `*` token is not an admin token.
    pub fn is_instance_admin(&self) -> bool {
        let (Some(expires_at), Some(created_at)) = (self.token.expires_at, self.token.created_at) else {
            return false;
        };

        self.abilities.iter().any(|ability| ability == INSTANCE_ADMIN)
            && self.user.is_owner
            && expires_at <= admin_limit(created_at)
    }
}

/// The latest expiry of an admin token made at `created_at`: 7 days and 1 minute later.
fn admin_limit(created_at: Timestamp) -> Timestamp {
    created_at
        .checked_add((ADMIN_MAX_DAYS * 24).hours().minutes(1))
        .unwrap_or(created_at)
}

/// True when the ability list allows the product ability.
pub fn allows(abilities: &[String], ability: &str) -> bool {
    if !PRODUCT.contains(&ability) {
        return false;
    }

    abilities.is_empty() || abilities.iter().any(|item| item == "*" || item == ability)
}

/// Adds the implied read abilities and sorts the list in the order of `PRODUCT`.
pub fn normalize(abilities: &[String]) -> Vec<String> {
    let has = |ability: &str| abilities.iter().any(|item| item == ability);

    PRODUCT
        .iter()
        .filter(|ability| {
            has(ability)
                || (**ability == ISSUES_READ && (has(ISSUES_WRITE) || has(ISSUES_DELETE)))
                || (**ability == PROJECTS_READ && has(PROJECTS_WRITE))
                || (**ability == RELEASES_READ && has(RELEASES_WRITE))
        })
        .map(|ability| (*ability).to_owned())
        .collect()
}

/// Reads the `abilities` column. NULL is an empty list. Text that is not a JSON list of strings is
/// `None`, and the guard refuses that token.
pub fn parse_abilities(column: Option<&str>) -> Option<Vec<String>> {
    let Some(text) = column else {
        return Some(Vec::new());
    };

    match serde_json::from_str::<serde_json::Value>(text).ok()? {
        serde_json::Value::Null => Some(Vec::new()),
        serde_json::Value::Array(items) => items.into_iter().map(|item| item.as_str().map(str::to_owned)).collect(),
        _ => None,
    }
}

/// Splits `<id>|<secret>` strictly: the id is 1 to 19 digits, the secret is printable ASCII and
/// not empty, and the whole token is at most 512 bytes. Any other text is `None`.
pub fn split_token(token: &str) -> Option<(i64, &str)> {
    if token.len() > MAX_TOKEN_LENGTH {
        return None;
    }

    let (id, secret) = token.split_once('|')?;

    if id.is_empty() || id.len() > MAX_ID_DIGITS || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    if secret.is_empty() || !secret.bytes().all(|byte| byte.is_ascii_graphic()) {
        return None;
    }

    Some((id.parse().ok()?, secret))
}

pub fn hash(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.as_bytes()))
}

/// The token of a bearer value, with its user, when the token exists, matches, has not expired,
/// belongs to a user that exists, and has an ability list that parses. Writes `last_used_at` at
/// most one time each minute.
pub async fn authenticate(bearer: &str) -> laravel::Result<Option<ApiToken>> {
    let Some((id, secret)) = split_token(bearer) else {
        return Ok(None);
    };
    let Some(mut token) = PersonalAccessToken::find(id).await? else {
        return Ok(None);
    };

    if token.tokenable_type != USER_TYPE || !constant_time_eq(token.token.as_bytes(), hash(secret).as_bytes()) {
        return Ok(None);
    }

    let now = laravel::now().timestamp();

    if token.expires_at.is_some_and(|expires_at| expires_at <= now) {
        return Ok(None);
    }

    let Some(abilities) = parse_abilities(token.abilities.as_deref()) else {
        return Ok(None);
    };
    let Some(user) = User::find(UserId::new(token.tokenable_id)).await? else {
        return Ok(None);
    };

    if needs_last_used_write(token.last_used_at, now) {
        laravel::model::update!(token {
            last_used_at: Some(now)
        })
        .await?;
    }

    Ok(Some(ApiToken { token, abilities, user }))
}

/// The minimum time between two writes of `last_used_at` for one token. The ingest keys use the
/// same time. A write on each request made one more commit for each API and MCP request.
pub const LAST_USED_WRITE_SECONDS: i64 = 60;

/// True when the stored `last_used_at` is missing, is in the future, or is 60 seconds old or more.
fn needs_last_used_write(stored: Option<Timestamp>, now: Timestamp) -> bool {
    stored.is_none_or(|stored| {
        let age = now.as_second() - stored.as_second();
        !(0..LAST_USED_WRITE_SECONDS).contains(&age)
    })
}

/// A rule of the token rules that a request breaks. The message is for the caller.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InvalidTokenRequest(pub String);

/// A new token and its plain text, which nobody can read again.
#[derive(Clone)]
pub struct NewToken {
    pub token: PersonalAccessToken,
    pub plain_text: String,
}

/// The debug text shows the token row and `[redacted]` in place of the plain text, so a log of the
/// value never holds the secret.
impl std::fmt::Debug for NewToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NewToken")
            .field("token", &self.token)
            .field("plain_text", &"[redacted]")
            .finish()
    }
}

/// The abilities of a new token when the caller gives none: each product ability but `issues:delete`.
/// A person cannot undo a delete, and many of these tokens go to an agent. So the caller must name it.
pub fn default_abilities() -> Vec<String> {
    PRODUCT
        .iter()
        .filter(|ability| **ability != ISSUES_DELETE)
        .map(|ability| (*ability).to_owned())
        .collect()
}

/// The JSON of a new token for the CLI and the MCP admin tool: the fields of `describe_with`
/// and `value`, the plain text that shows one time.
pub fn created_json(created: &NewToken, owner: &User) -> laravel::Result<serde_json::Value> {
    let mut token = serde_json::to_value(describe_with(&created.token, Some(owner)))?;
    token["value"] = serde_json::Value::String(created.plain_text.clone());

    Ok(token)
}

/// Creates a token after the checks of `ApiTokens::create` in the PHP app.
pub async fn create_token(
    user: &User,
    name: &str,
    abilities: &[String],
    expires_at: Option<Timestamp>,
) -> laravel::Result<Result<NewToken, InvalidTokenRequest>> {
    let name = name.trim();
    let mut list: Vec<String> = Vec::new();

    for ability in abilities
        .iter()
        .map(|ability| ability.trim())
        .filter(|ability| !ability.is_empty())
    {
        if !list.iter().any(|item| item == ability) {
            list.push(ability.to_owned());
        }
    }

    if name.is_empty() || name.chars().count() > 255 {
        return Ok(Err(InvalidTokenRequest(
            "The token name must have 1 to 255 characters.".into(),
        )));
    }

    if list.is_empty() {
        return Ok(Err(InvalidTokenRequest("Give at least one ability.".into())));
    }

    let allowed: Vec<&str> = PRODUCT.iter().copied().chain([INSTANCE_ADMIN]).collect();
    let unknown: Vec<&str> = list
        .iter()
        .map(String::as_str)
        .filter(|ability| !allowed.contains(ability))
        .collect();

    if !unknown.is_empty() {
        return Ok(Err(InvalidTokenRequest(format!(
            "Unknown ability: {}. Use one of: {}.",
            unknown.join(", "),
            allowed.join(", ")
        ))));
    }

    let now = laravel::now().timestamp();

    if expires_at.is_some_and(|expires_at| expires_at < now) {
        return Ok(Err(InvalidTokenRequest("The expiry must be in the future.".into())));
    }

    let (list, expires_at) = if list.iter().any(|ability| ability == INSTANCE_ADMIN) {
        match check_admin_token(user, &list, expires_at, now) {
            Ok(expires_at) => (list, Some(expires_at)),
            Err(error) => return Ok(Err(error)),
        }
    } else {
        (normalize(&list), expires_at)
    };

    Ok(Ok(insert(user, name, &list, expires_at).await?))
}

fn check_admin_token(
    user: &User,
    abilities: &[String],
    expires_at: Option<Timestamp>,
    now: Timestamp,
) -> Result<Timestamp, InvalidTokenRequest> {
    if abilities.len() > 1 {
        return Err(InvalidTokenRequest(
            "An instance_admin token cannot carry other abilities. Create a second token for the product.".into(),
        ));
    }

    if !user.is_owner {
        return Err(InvalidTokenRequest(format!(
            "Only an owner can hold an instance_admin token. {} is not an owner.",
            user.email
        )));
    }

    let expires_at = expires_at.unwrap_or_else(|| now.checked_add((ADMIN_DEFAULT_DAYS * 24).hours()).unwrap_or(now));

    if expires_at > admin_limit(now) {
        return Err(InvalidTokenRequest(format!(
            "An instance_admin token must expire in {ADMIN_MAX_DAYS} days or less."
        )));
    }

    Ok(expires_at)
}

/// Writes the row and returns `<id>|<secret>`.
async fn insert(
    user: &User,
    name: &str,
    abilities: &[String],
    expires_at: Option<Timestamp>,
) -> laravel::Result<NewToken> {
    let entropy = random_alphanumeric(40)?;
    let secret = format!("{entropy}{:08x}", crc32fast::hash(entropy.as_bytes()));
    let abilities = serde_json::to_string(abilities)?;
    let token = create!(PersonalAccessToken {
        tokenable_type: USER_TYPE,
        tokenable_id: user.id.get(),
        name: name,
        token: hash(&secret),
        abilities: Some(abilities),
        expires_at: expires_at,
    })
    .await?;
    let plain_text = format!("{}|{secret}", token.id);

    Ok(NewToken { token, plain_text })
}

/// Reads `never`, a duration (`30d`, `12h`, `45m`) or a date.
pub fn parse_expiry(value: Option<&str>) -> Result<Option<Timestamp>, InvalidTokenRequest> {
    let value = value.unwrap_or("").trim();

    if value.is_empty() || value.eq_ignore_ascii_case("never") {
        return Ok(None);
    }

    let compact: String = value.chars().filter(|character| !character.is_whitespace()).collect();

    if let Some(unit) = compact.chars().last().map(|unit| unit.to_ascii_lowercase()) {
        let amount = &compact[..compact.len() - unit.len_utf8()];

        if matches!(unit, 'd' | 'h' | 'm') && !amount.is_empty() && amount.bytes().all(|byte| byte.is_ascii_digit()) {
            let amount: i64 = amount.parse().map_err(|_| bad_expiry(value))?;
            // `ToSpan` panics on a value over the range of a span, so the input uses the `try_`
            // forms.
            let span = match unit {
                'd' => Span::new().try_hours(amount.saturating_mul(24)),
                'h' => Span::new().try_hours(amount),
                _ => Span::new().try_minutes(amount),
            }
            .map_err(|_| bad_expiry(value))?;

            return laravel::now()
                .timestamp()
                .checked_add(span)
                .map(Some)
                .map_err(|_| bad_expiry(value));
        }
    }

    parse_date(value).map(Some).ok_or_else(|| bad_expiry(value))
}

fn bad_expiry(value: &str) -> InvalidTokenRequest {
    InvalidTokenRequest(format!(
        "The expiry \"{value}\" is not valid. Use never, a duration like 30d, 12h or 45m, or a date."
    ))
}

/// A date (`2026-12-31`), a date and time in UTC (`2026-12-31 10:00`, `2026-12-31T10:00:00`), or a
/// time with an offset (RFC 3339).
fn parse_date(value: &str) -> Option<Timestamp> {
    use laravel::time::{civil, tz};

    if let Ok(timestamp) = value.parse::<Timestamp>() {
        return Some(timestamp);
    }

    for format in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(datetime) = civil::DateTime::strptime(format, value) {
            return tz::Offset::UTC.to_timestamp(datetime).ok();
        }
    }

    let date = civil::Date::strptime("%Y-%m-%d", value).ok()?;

    tz::Offset::UTC
        .to_timestamp(date.to_datetime(civil::Time::midnight()))
        .ok()
}

/// The public fields of a token. Never the hash.
#[derive(Debug, Clone, Serialize)]
pub struct TokenDescription {
    pub id: i64,
    pub name: String,
    pub user: Option<TokenUser>,
    pub abilities: Vec<String>,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenUser {
    pub id: UserId,
    pub email: String,
}

/// The fields of `ApiTokens::describe()`.
pub async fn describe(token: &PersonalAccessToken) -> laravel::Result<TokenDescription> {
    let user = if token.tokenable_type == USER_TYPE {
        User::find(UserId::new(token.tokenable_id)).await?
    } else {
        None
    };

    Ok(describe_with(token, user.as_ref()))
}

/// Like `describe`, with the user already read. A list that does not parse shows as empty.
pub fn describe_with(token: &PersonalAccessToken, user: Option<&User>) -> TokenDescription {
    TokenDescription {
        id: token.id,
        name: token.name.clone(),
        user: user.map(|user| TokenUser {
            id: user.id,
            email: user.email.clone(),
        }),
        abilities: parse_abilities(token.abilities.as_deref()).unwrap_or_default(),
        last_used_at: token.last_used_at.map(iso8601),
        expires_at: token.expires_at.map(iso8601),
        created_at: token.created_at.map(iso8601),
    }
}

/// Deletes each token of a user, for example after a password reset. Returns the number of
/// tokens.
pub async fn revoke_all_of_user(user_id: UserId) -> laravel::Result<u64> {
    let deleted = PersonalAccessToken::query()
        .filter(PersonalAccessToken::tokenable_type.eq(USER_TYPE) & PersonalAccessToken::tokenable_id.eq(user_id.get()))
        .delete()
        .await?;

    Ok(deleted)
}

/// The tokens of one user, newest first.
pub async fn of_user(user_id: UserId) -> laravel::Result<Vec<PersonalAccessToken>> {
    PersonalAccessToken::query()
        .filter(PersonalAccessToken::tokenable_type.eq(USER_TYPE) & PersonalAccessToken::tokenable_id.eq(user_id.get()))
        .order_by(PersonalAccessToken::id.desc())
        .get()
        .await
}

/// One token of one user. `None` when the token does not exist or belongs to another user.
pub async fn find_of_user(user_id: UserId, id: i64) -> laravel::Result<Option<PersonalAccessToken>> {
    PersonalAccessToken::query()
        .filter(
            PersonalAccessToken::id.eq(id)
                & PersonalAccessToken::tokenable_type.eq(USER_TYPE)
                & PersonalAccessToken::tokenable_id.eq(user_id.get()),
        )
        .first()
        .await
}

/// Refuses each ability that is not a product ability. The dashboard uses it: only the CLI on the
/// server can make an `instance_admin` token.
pub fn check_product_abilities(abilities: &[String]) -> Result<(), InvalidTokenRequest> {
    if abilities.iter().any(|ability| ability == INSTANCE_ADMIN) {
        return Err(InvalidTokenRequest(
            "The dashboard cannot create an instance_admin token. Run mothtrap token:create on the server.".into(),
        ));
    }

    let unknown: Vec<&str> = abilities
        .iter()
        .map(String::as_str)
        .filter(|ability| !PRODUCT.contains(ability))
        .collect();

    if !unknown.is_empty() {
        return Err(InvalidTokenRequest(format!(
            "Unknown ability: {}. Use one of: {}.",
            unknown.join(", "),
            PRODUCT.join(", ")
        )));
    }

    Ok(())
}

/// Deletes one token. False when no token has this id.
pub async fn revoke(id: i64) -> laravel::Result<bool> {
    match PersonalAccessToken::find(id).await? {
        Some(token) => {
            token.delete().await?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The fields of each token, oldest first. `user_id` limits the list to the tokens of one user.
pub async fn describe_tokens(user_id: Option<UserId>) -> laravel::Result<Vec<serde_json::Value>> {
    let mut query = PersonalAccessToken::query();

    if let Some(user_id) = user_id {
        query = query.filter(
            PersonalAccessToken::tokenable_type.eq(USER_TYPE) & PersonalAccessToken::tokenable_id.eq(user_id.get()),
        );
    }

    let tokens = query.order_by(PersonalAccessToken::id.asc()).get().await?;
    let mut user_ids: Vec<UserId> = tokens
        .iter()
        .filter(|token| token.tokenable_type == USER_TYPE)
        .map(|token| UserId::new(token.tokenable_id))
        .collect();
    user_ids.sort_unstable();
    user_ids.dedup();
    let users: HashMap<UserId, User> = if user_ids.is_empty() {
        HashMap::new()
    } else {
        User::query()
            .filter(User::id.is_in(user_ids))
            .get()
            .await?
            .into_iter()
            .map(|user| (user.id, user))
            .collect()
    };

    tokens
        .iter()
        .map(|token| {
            let user = (token.tokenable_type == USER_TYPE)
                .then(|| users.get(&UserId::new(token.tokenable_id)))
                .flatten();

            Ok(serde_json::to_value(describe_with(token, user))?)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn a_write_ability_adds_its_read_ability_in_product_order() {
        assert_eq!(
            normalize(&list(&["releases:read", "projects:write", "issues:write"])),
            list(&[
                "issues:read",
                "issues:write",
                "projects:read",
                "projects:write",
                "releases:read"
            ])
        );
    }

    #[test]
    fn issues_delete_adds_issues_read_only_and_the_default_does_not_have_it() {
        assert_eq!(
            normalize(&list(&["issues:delete"])),
            list(&["issues:read", "issues:delete"])
        );
        assert!(!allows(&list(&[ISSUES_WRITE]), ISSUES_DELETE));
        assert!(allows(&[], ISSUES_DELETE));
        assert_eq!(default_abilities().len(), PRODUCT.len() - 1);
        assert!(!default_abilities().iter().any(|ability| ability == ISSUES_DELETE));
    }

    #[test]
    fn releases_write_adds_releases_read() {
        assert_eq!(
            normalize(&list(&["releases:write"])),
            list(&["releases:read", "releases:write"])
        );
        assert!(allows(&[], RELEASES_WRITE));
    }

    #[test]
    fn an_empty_or_star_list_allows_each_product_ability_only() {
        assert!(allows(&[], ISSUES_WRITE));
        assert!(allows(&list(&["*"]), RELEASES_READ));
        assert!(!allows(&list(&["*"]), INSTANCE_ADMIN));
        assert!(!allows(&list(&[INSTANCE_ADMIN]), ISSUES_READ));
        assert!(!allows(&list(&[ISSUES_READ]), ISSUES_WRITE));
    }

    #[test]
    fn the_token_split_is_strict() {
        assert_eq!(split_token("12|abc"), Some((12, "abc")));
        assert_eq!(split_token("abc"), None);
        assert_eq!(split_token("|abc"), None);
        assert_eq!(split_token("1a|abc"), None);
        assert_eq!(split_token("-1|abc"), None);
        assert_eq!(split_token("12|"), None);
        assert_eq!(split_token("12|a b"), None);
        assert_eq!(split_token("99999999999999999999|abc"), None);
        assert_eq!(split_token(&format!("1|{}", "a".repeat(600))), None);
    }

    #[test]
    fn the_abilities_column_parses_strictly() {
        assert_eq!(parse_abilities(None), Some(vec![]));
        assert_eq!(parse_abilities(Some("[]")), Some(vec![]));
        assert_eq!(parse_abilities(Some("[\"*\"]")), Some(list(&["*"])));
        assert_eq!(parse_abilities(Some("not json")), None);
        assert_eq!(parse_abilities(Some("[1]")), None);
        assert_eq!(parse_abilities(Some("\"issues:read\"")), None);
    }

    #[test]
    fn the_hash_is_sha256_hex() {
        assert_eq!(
            hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
