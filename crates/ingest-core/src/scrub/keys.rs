//! The key rules: which key has a secret (rule 3 of `docs/event-model.md`).
//! `USUAL_ENDS` and `USUAL_NAMES` are the two lists of names that hold no secret.
//! The next versions of the Mothtrap SDKs copy these rules. The tests read the
//! table of keys in `tests/fixtures/scrub/keys.json`.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::logins;
use super::text::compile;
use crate::values::note_count;

/// The words of the rules. A key that contains one of them is sensitive.
/// The words are in the form of `normal_key`.
///
/// `ssn` and `dsn` are also in usual names such as `className` and
/// `goods_name`. There, a vowel comes after them, because the next word starts
/// with `n`. So they match at the start of a part, before `url`, `enc` and `id`, and
/// before all that is not a vowel.
static WORDS: LazyLock<Regex> = LazyLock::new(|| {
    compile(concat!(
        "password|passwd|pwd|passphrase|passcode|contrase|secret|token|auth|credential|cookie|session|sessid",
        "|csrf|xsrf|jwt|bearer|signature|cvv|(?:api|access|private|encryption|license)_?key",
        "|(?:access|security|verification)_?code|recovery_?code|otpcode|credit_?card|card_?number",
        r"|(?:^|[^a-z0-9])[sd]sn|[sd]sn(?:url|enc|id|[^aeiou]|$)",
    ))
});

/// Each sensitive key has one of these texts, so a key with none of them
/// needs no more work.
static HINT: LazyLock<Regex> = LazyLock::new(|| {
    compile(concat!(
        "(?i)pass|pwd|contrase|secret|token|auth|cred|cookie|sess|csrf|xsrf|jwt|bearer|sig|dsn|cv[vc]|ssn",
        "|key|code|clave|card|otp|pin|sid|number",
    ))
});

/// Short words. They match only a whole part of the key. The parts are split
/// at `_`, `.`, `[` and `]`. So `otp_code` matches and `footprint` does not.
const PART_WORDS: [&str; 7] = ["sig", "otp", "pin", "sid", "cvc", "cvcs", "ccnumber"];

/// Short words that match only the last part of the key. So `db_pass`
/// matches, and `pass_rate` and `boarding_pass` do not.
const LAST_PART_WORDS: [&str; 2] = ["pass", "dbpass"];

/// The length of the longest word of `PART_WORDS` and `LAST_PART_WORDS`.
const LONGEST_WORD: usize = "ccnumber".len();

/// Very common words. They match only the whole key or its last part after
/// `.`, `[` or `]`. So `user[code]` matches and `status_code` does not.
const COMMON_WORDS: [&str; 3] = ["code", "key", "clave"];

/// The words of a password or a token. The other words are also usual words
/// before a colon, so the rule for `key: value` with no quotes uses only
/// these words and the words of the project.
const STRONG_WORDS: [&str; 15] = [
    "password",
    "passwd",
    "pwd",
    "passphrase",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
    "accesskey",
    "private_key",
    "privatekey",
    "encryption_key",
    "encryptionkey",
    "credential",
];

/// The words of a password. A password can have each character, and a token cannot.
const PASSWORD_WORDS: [&str; 8] = [
    "password",
    "passwd",
    "pwd",
    "passphrase",
    "passcode",
    "contrase",
    "secret",
    "credential",
];

/// The maximum length of a parent that the rules read. No usual parent is longer. Each child of an
/// object reads its parent again, so a longer parent counts as an empty text.
pub(super) const MAX_PARENT: usize = 64;

/// The longest key that can have a usual name. The value of a longer secret name is a secret.
const MAX_KEY: usize = 256;

/// The secret words that `default_rule` does not have.
static MORE_WORDS: LazyLock<Regex> =
    LazyLock::new(|| compile("(?:backup|recovery|verification|mfa|2_?fa|two_?factor|one_?time|login|sms)_?code"));

/// More short words that match only a whole part of the key.
const MORE_PART_WORDS: [&str; 3] = ["nip", "clabe", "totp"];

/// The text that a match of `MORE_WORDS` or `MORE_PART_WORDS` needs.
static MORE_HINT: LazyLock<Regex> = LazyLock::new(|| compile("(?i)code|nip|clabe|totp"));

/// The ends of a name that tells about a secret and holds none, for example
/// `token_type`. A long random value under such a name is still a secret.
const USUAL_ENDS: [&str; 45] = [
    "_type",
    "_provider",
    "_status",
    "_enabled",
    "_app",
    "_method",
    "_count",
    "_at",
    "_expires_in",
    "_driver",
    "_guard",
    "_guards",
    "_model",
    "_engine",
    "_backend",
    "_backends",
    "_path",
    "_policy",
    "_timeout",
    "_age",
    "_domain",
    "_expires",
    "_attempts",
    "_origins",
    "_hashers",
    "_validators",
    "_version",
    "_balance",
    "_color",
    "_position",
    "_label",
    "_header_name",
    "_cookie_name",
    "_defaults",
    "_generator",
    "_mode",
    "_source",
    "_strength",
    "_error",
    "_secure",
    "_length",
    "_ttl",
    "_expiration",
    "_algorithm",
    "_store",
];

/// The ends of `USUAL_ENDS` with a value of one form after each name, for example `token_ttl: 3600`.
const FORM_ENDS: [&str; 6] = ["_secure", "_length", "_ttl", "_expiration", "_algorithm", "_store"];

/// More names that hold no secret. The value of a name with the end `_id` or `_sid` can be random.
const USUAL_NAMES: [&str; 15] = [
    "auth_id",
    "auth_user_id",
    "tokenable_id",
    "token_id",
    "pin_id",
    "token_name",
    "secret_name",
    "account_sid",
    "message_sid",
    "token_url",
    "auth_url",
    "authorization_url",
    "call_sid",
    "tokenizer",
    "stop_token",
];

/// The word of a name with a number of tokens, for example `max_tokens` and `tokens_used`. The full
/// name `tokens` is a list of tokens.
const TOKENS: &str = "tokens";

/// The ends of a name with numbers, for example `token_usage` and `prompt_tokens_details`. The value
/// is a number or an object of numbers.
const USAGE_ENDS: [&str; 2] = ["_usage", "_tokens_details"];

/// The names of a mark in the text of a language model, for example `<|endoftext|>` and `[PAD]`.
const MARK_NAMES: [&str; 3] = ["eos_token", "bos_token", "pad_token"];

/// The names of a way to log in. The value is a usual word, for example `form_login`, or a list of
/// them.
const WORD_NAMES: [&str; 2] = ["authenticator", "authenticators"];

/// The name that a card service uses for the check of a code. `password_check` is a password.
const CARD_CHECK: &str = "cvc_check";

/// The values of `CARD_CHECK`.
const CHECKS: [&str; 4] = ["pass", "fail", "unavailable", "unchecked"];

/// The words of a value that a person selects or types. It does not look random.
static SELECTED_WORDS: LazyLock<Regex> =
    LazyLock::new(|| compile("password|passwd|pwd|passphrase|passcode|contrase|secret|cvv|cvc|code(?:_|$)"));

/// More words of such a value that match only a whole part of the name.
const SELECTED_PARTS: [&str; 9] = ["pass", "dbpass", "pin", "otp", "totp", "nip", "clave", "senha", "mdp"];

/// The last words of a name that holds a secret in a session.
const SESSION_WORDS: [&str; 23] = [
    "senha",
    "mdp",
    "llave",
    "firma",
    "private",
    "signing",
    "seed",
    "mnemonic",
    "salt",
    "reset",
    "magic",
    "codes",
    "backup",
    "ticket",
    "nonce",
    "remember",
    "rememberme",
    "pat",
    "verifier",
    "assertion",
    "hmac",
    "recovery",
    "answer",
];

/// The last word of the name of an object with the messages or the rules of a validation. In it, a
/// sentence under `password` tells about the password.
const VALIDATIONS: [&str; 5] = ["errors", "rules", "messages", "validation", "failed"];

/// The names of `VALIDATIONS` with messages. There, a sentence can have two words.
const MESSAGES: [&str; 3] = ["errors", "messages", "validation"];

/// Names of the validation rules of Laravel, for example `required|min:8`.
const VALIDATION_RULES: [&str; 45] = [
    "required",
    "required_if",
    "required_unless",
    "required_with",
    "required_without",
    "nullable",
    "sometimes",
    "present",
    "filled",
    "prohibited",
    "bail",
    "string",
    "integer",
    "numeric",
    "boolean",
    "array",
    "date",
    "json",
    "file",
    "digits",
    "digits_between",
    "min",
    "max",
    "size",
    "between",
    "confirmed",
    "same",
    "different",
    "regex",
    "in",
    "not_in",
    "exists",
    "unique",
    "email",
    "url",
    "uuid",
    "ulid",
    "alpha",
    "alpha_num",
    "alpha_dash",
    "lowercase",
    "uppercase",
    "starts_with",
    "ends_with",
    "current_password",
];

/// The words before `_app` in the name of an app, for example `oauth_app`.
/// `password_app` is a password.
const APP_WORDS: [&str; 6] = ["auth", "oauth", "oauth2", "session", "authentication", "authorization"];

/// The fields of an object `session` or `auth` that hold the secret.
const HOLDER_FIELDS: [&str; 6] = ["value", "hash", "data", "payload", "basic", "digest"];

/// The names of an object with the parameters of a query or of a form.
const INPUT_PARENTS: [&str; 13] = [
    "query",
    "query_string",
    "querystring",
    "query_params",
    "search_params",
    "url_params",
    "form",
    "form_data",
    "post_data",
    "request_body",
    "_get",
    "_post",
    "_request",
];

/// The names of an object with the data of a request, or with the data of an answer. There, the
/// value of `code` tells if it is a code of one use.
const REQUEST_PARENTS: [&str; 6] = ["post", "get", "input", "params", "payload", "body"];

/// The last word of the name of an object with an answer or an error. In it, each `code` is a cause.
const ANSWERS: [&str; 6] = ["response", "responses", "error", "errors", "exception", "exceptions"];

/// The last word of the name of an object with a request. It can be in an object of `ANSWERS`.
const REQUESTS: [&str; 3] = ["request", "req", "config"];

/// The last word of the name of an object with tokens.
const TOKEN_PARENTS: [&str; 6] = ["token", "tokens", "jwt", "jwts", "oauth", "credentials"];

/// The names of a token in an object with tokens.
const TOKEN_FIELDS: [&str; 2] = ["access", "refresh"];

/// The place of a key or of a text. It selects the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// A text for the hash of the grouping. It gets the rules of v0.10.0, because the issues of the
    /// projects have these hashes. The rules for this place never change.
    Hash,
    /// The query of a URL, a form, a body, a header or a variable of the server. There, `code` can
    /// be a code of one use, and `key` can be an access key.
    Input,
    /// The data that the app writes, for example the context of a log line. There, `code` is often
    /// the cause of the error.
    Data,
}

/// What the key rules tell about a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Secret {
    /// The value stays. The text rules still apply to it.
    No,
    /// Only a word of `COMMON_WORDS` matches. In a text, `code: 5` is prose.
    Common,
    /// The value tells if it is a secret. `Facts` reads it.
    Unclear,
    /// The value becomes `[Filtered]`, but the rules look at each field of an object.
    NotObject,
    /// The value becomes `[Filtered]`.
    Yes,
}

/// The form of a key for the words: lowercase, with `_` in place of each `-`
/// and each space. So `X-Api-Key` and `Client Secret` match. A key that is
/// already in this form, for example `password_hash`, is not copied.
pub(super) fn normal_key(key: &str) -> Cow<'_, str> {
    #[cfg(test)]
    super::work::peak::count_step(key.len());
    let normal = |byte: u8| byte.is_ascii() && !byte.is_ascii_uppercase() && byte != b'-' && byte != b' ';
    if key.bytes().all(normal) {
        return Cow::Borrowed(key);
    }
    let lower = key.to_lowercase();
    if lower.contains(['-', ' ']) {
        Cow::Owned(lower.replace(['-', ' '], "_"))
    } else {
        Cow::Owned(lower)
    }
}

/// The form of a key for the allow list: `normal_key` with no `_`. So
/// `authProvider`, `auth-provider` and `auth_provider` are one name.
pub(super) fn exact_key(key: &str) -> String {
    #[cfg(test)]
    super::work::peak::count_step(key.len());
    key.chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// `normal_key` with `_` between the words of a camel case key. So `dbPass`
/// is `db_pass`. With `acronyms`, `DBPass` is also `db_pass`, but `CVCs` is
/// `cv_cs`, so a rule must read the two forms.
fn split_key(key: &str, acronyms: bool) -> String {
    #[cfg(test)]
    super::work::peak::count_step(key.len());
    let bytes = key.as_bytes();
    let at = |index: usize| bytes.get(index).copied().unwrap_or_default();
    let mut split = String::with_capacity(key.len() + 4);
    for (index, character) in key.char_indices() {
        if index > 0 && character.is_ascii_uppercase() {
            let before = at(index - 1);
            let word = before.is_ascii_lowercase() || before.is_ascii_digit();
            if word || (acronyms && before.is_ascii_uppercase() && at(index + 1).is_ascii_lowercase()) {
                split.push('_');
            }
        }
        split.push(character);
    }
    match normal_key(&split) {
        Cow::Owned(normal) => normal,
        Cow::Borrowed(_) => split,
    }
}

/// True when the key contains one of the key words of the project.
pub(super) fn has_word(key: &str, words: &[String]) -> bool {
    if words.is_empty() {
        return false;
    }
    let has = |form: &str| words.iter().any(|word| form.contains(word.as_str()));
    has(&normal_key(key)) || (key.bytes().any(|byte| byte.is_ascii_uppercase()) && has(&split_key(key, true)))
}

/// The default rule for a key in a place. `parent` is the key of the object
/// that has this key, or an empty text.
pub(super) fn rule(key: &str, parent: &str, place: Place) -> Secret {
    if place == Place::Hash {
        return default_rule(key, parent);
    }
    let parent = if parent.len() > MAX_PARENT { "" } else { parent };
    if let Some(holder) = holder(parent) {
        let is_index = !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit());
        if is_index {
            // `auth: {"0": "ana", "1": "hunter2"}` is a list in PHP.
            return Secret::Yes;
        }
        let name = only_word(key);
        let holds = |field: &&str| name.eq_ignore_ascii_case(field);
        if HOLDER_FIELDS.iter().any(holds) || (holder == "session" && holds(&"id")) {
            return Secret::NotObject;
        }
    }
    let mut rule = default_rule(key, parent);
    if rule != Secret::Yes && MORE_HINT.is_match(key) && has_more_word(key) {
        rule = Secret::Yes;
    }
    match rule {
        Secret::Yes if key.len() > MAX_KEY => Secret::Yes,
        Secret::Yes if is_under(key, parent, &VALIDATIONS) || usual(key).is_some() => Secret::Unclear,
        Secret::Yes if holder(key).is_some() => Secret::NotObject,
        Secret::Common if is_code_or_key(key) => {
            if with_parent(key, parent).is_some_and(|name| is_secret(&name)) {
                Secret::Yes
            } else if place == Place::Input {
                Secret::Common
            } else if is_code(key) && is_request(parent) {
                Secret::Unclear
            } else if is_input(parent) {
                Secret::Common
            } else {
                Secret::No
            }
        }
        Secret::No if is_token_field(key, parent) => Secret::Unclear,
        rule => rule,
    }
}

/// True for `access` and `refresh` in an object with tokens.
fn is_token_field(key: &str, parent: &str) -> bool {
    let name = only_word(key);
    TOKEN_FIELDS.iter().any(|field| name.eq_ignore_ascii_case(field))
        && (holder(parent).is_some() || ends_with_word(parent, &TOKEN_PARENTS))
}

/// What a key with the rule `Unclear` tells about its value. The rules read the key one time, and
/// then each item of a long list needs only these facts.
#[derive(Clone, Copy)]
#[expect(clippy::struct_excessive_bools, reason = "each fact answers its own question")]
pub(super) struct Facts {
    /// The key is longer than each usual key, so its value is a secret.
    is_long: bool,
    usual: Option<Usual>,
    in_validation: bool,
    in_messages: bool,
    is_code: bool,
    in_input: bool,
    /// The rules look at the fields of an object with this name.
    is_holder: bool,
    /// The object also has `state`, as the answer of an OAuth server has.
    has_state: bool,
}

impl Facts {
    pub(super) fn of(key: &str, parent: &str, has_state: bool) -> Self {
        let is_long = key.len() > MAX_KEY;
        let (key, parent) = if is_long { ("", "") } else { (key, parent) };
        Self {
            is_long,
            usual: usual(key),
            in_validation: is_under(key, parent, &VALIDATIONS),
            in_messages: is_under(key, parent, &MESSAGES),
            is_code: is_code(key),
            in_input: is_input(parent),
            is_holder: holder(key).is_some(),
            has_state,
        }
    }

    /// Tells if a text or a number is a secret.
    pub(super) fn is_secret_text(self, value: &str) -> bool {
        #[cfg(test)]
        super::work::peak::count_step(value.len() + 1);
        if self.is_long {
            return true;
        }
        if self.in_validation && (is_message(value) || (self.in_messages && is_short_message(value))) {
            return false;
        }
        match self.usual {
            Some(Usual::Id) => return false,
            Some(Usual::Count | Usual::Usage) => return !is_count(value),
            Some(Usual::Word) => return !is_usual_word(value),
            Some(Usual::Mark) => return !(is_mark(value) || is_usual_word(value)),
            Some(Usual::Check) => return !CHECKS.contains(&value),
            Some(Usual::Text) => return is_long_token(value),
            Some(Usual::Form(form)) => return !form.has(value),
            None if self.in_validation => return true,
            None => {}
        }
        if !self.is_code {
            return is_token(value);
        }
        if self.has_state {
            return true;
        }
        if self.in_input {
            // The names of `INPUT_PARENTS` are not the names of an answer.
            return !is_cause(value);
        }
        let is_one_time = (4..=8).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit());
        is_one_time || is_token(value)
    }

    /// Tells if an object is a secret. `None` tells that the rules must read the object.
    pub(super) fn is_secret_object(self) -> Option<bool> {
        if self.is_long {
            return Some(true);
        }
        match self.usual {
            // The rules read the fields of `session_store: {"driver": "redis"}`.
            _ if self.is_holder => Some(false),
            Some(Usual::Usage | Usual::Form(_)) => None,
            Some(Usual::Count | Usual::Word | Usual::Mark | Usual::Check) => Some(true),
            Some(Usual::Id | Usual::Text) => Some(false),
            None if self.is_code => Some(self.in_input),
            None => Some(self.in_validation),
        }
    }

    /// Tells if a value is a secret. In a list, each item counts.
    pub(super) fn holds_secret(self, value: &Value) -> bool {
        match value {
            Value::Null | Value::Bool(_) => false,
            Value::Number(number) => self.is_secret_text(&number.to_string()),
            Value::String(text) => self.is_secret_text(text),
            Value::Array(items) => {
                // The event lost items of the list, and one of them can be a secret.
                let is_cut = items.last().is_some_and(is_note);
                (is_cut && self.usual != Some(Usual::Id)) || items.iter().any(|item| self.holds_secret(item))
            }
            Value::Object(_) => self.is_secret_object().unwrap_or_else(|| {
                // The rules below read each field, and the event can have lost the one that is a secret.
                has_note(value)
                    || match self.usual {
                        Some(Usual::Form(form)) => !form.has_fields(value),
                        _ => !has_only_numbers(value),
                    }
            }),
        }
    }
}

/// True for the note of a list or an object that lost items (`values::limit`).
fn is_note(value: &Value) -> bool {
    value.as_str().and_then(note_count).is_some()
}

/// True for a value with a note, at all depths.
fn has_note(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.values().any(has_note),
        Value::Array(items) => items.iter().any(has_note),
        value => is_note(value),
    }
}

/// True for a number and for an object of numbers, at all depths.
fn has_only_numbers(value: &Value) -> bool {
    match value {
        Value::Null | Value::Number(_) => true,
        Value::Object(map) => map.values().all(has_only_numbers),
        _ => false,
    }
}

/// The form of a value that tells about a password. A person selects a password, so it does not look
/// random. The value stays only when it has the form that the end of the name tells.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `password_enabled: 1`
    Flag,
    /// `password_attempts: 3`
    Number,
    /// `password_updated_at: 2026-12-24`
    Date,
    /// `token_ttl: 1h` and `tokens_reset: 2026-12-24T10:40:00Z`
    Time,
    /// `password_type: bcrypt`
    Word,
    /// `password_algorithm: argon2id`
    Algorithm,
    /// `session_store: redis`
    Store,
    /// `password_hashers: ["app.auth.Hasher"]`
    Class,
    /// `password_path: /run/secrets/db`
    Path,
    /// `password_domain: auth.example.com`
    Host,
    /// `password_version: 3`
    Version,
    /// `pin_color: #ff0000`
    Color,
    /// `password_label: Your password`
    Label,
    /// `password_error: The password is too short.`
    Sentence,
}

impl Form {
    /// The form of the value for an end of `USUAL_ENDS`.
    fn of(end: &str) -> Self {
        match end {
            "_enabled" | "_secure" => Self::Flag,
            "_ttl" | "_expiration" => Self::Time,
            "_algorithm" => Self::Algorithm,
            "_store" => Self::Store,
            "_length" | "_count" | "_attempts" | "_age" | "_timeout" | "_expires_in" | "_balance" => Self::Number,
            "_at" | "_expires" => Self::Date,
            "_hashers" | "_validators" | "_backend" | "_backends" | "_model" | "_engine" | "_generator" => Self::Class,
            "_path" => Self::Path,
            "_domain" => Self::Host,
            "_version" => Self::Version,
            "_color" => Self::Color,
            "_label" => Self::Label,
            "_error" => Self::Sentence,
            _ => Self::Word,
        }
    }

    fn has(self, value: &str) -> bool {
        /// The longest word, for example `authentication`.
        const LONGEST: usize = 14;
        if ["", "true", "false", "null"].contains(&value) {
            return true;
        }
        let digits = |text: &str, length: usize| {
            (1..=length).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
        };
        let is_word = || value.len() <= LONGEST && value.bytes().all(|byte| byte.is_ascii_lowercase());
        match self {
            Self::Flag => ["0", "1", "yes", "no", "on", "off", "auto"].contains(&value),
            Self::Number => is_count(value),
            Self::Date => is_date(value),
            Self::Time => is_count(value) || is_duration(value) || is_date(value),
            Self::Algorithm => is_word() || ALGORITHMS.iter().any(|name| value.eq_ignore_ascii_case(name)),
            Self::Word => is_word(),
            Self::Store => STORES.contains(&value) || is_class(value),
            Self::Class => is_word() || is_class(value),
            Self::Path => {
                value.starts_with(['/', '~', '.']) && value.matches('/').nth(1).is_some() && is_readable(value)
            }
            Self::Host => logins::is_host(value.trim_start_matches('.')),
            Self::Version => value
                .strip_prefix('v')
                .unwrap_or(value)
                .split('.')
                .all(|part| digits(part, 3)),
            Self::Color => {
                let is_hex =
                    |text: &str| matches!(text.len(), 3 | 6) && text.bytes().all(|byte| byte.is_ascii_hexdigit());
                is_word() || value.strip_prefix('#').is_some_and(is_hex)
            }
            Self::Label => {
                let is_name = |word: &str| !word.is_empty() && word.chars().all(char::is_alphabetic);
                let is_text = value.starts_with(char::is_uppercase) && value.contains(' ');
                is_word() || (is_text && value.split(' ').all(is_name))
            }
            Self::Sentence => is_message(value) || is_short_message(value),
        }
    }

    /// True for an object with only small numbers, usual words and values of this form, for example
    /// `password_policy: {"min": 8}`.
    fn has_fields(self, value: &Value) -> bool {
        match value {
            Value::Null | Value::Bool(_) => true,
            Value::Number(number) => {
                number.is_f64() || number.as_i64().is_some_and(|number| number.unsigned_abs() < 1000)
            }
            Value::String(text) => self.has(text) || Self::Class.has(text),
            Value::Array(items) => items.iter().all(|item| self.has_fields(item)),
            Value::Object(map) => map.values().all(|value| self.has_fields(value)),
        }
    }
}

/// The names of a store for the sessions.
const STORES: [&str; 16] = [
    "array",
    "cache",
    "cookie",
    "cookies",
    "database",
    "db",
    "dynamodb",
    "file",
    "files",
    "memcached",
    "memory",
    "mongodb",
    "mysql",
    "postgres",
    "redis",
    "sqlite",
];

/// The names of an algorithm that have a digit.
const ALGORITHMS: [&str; 20] = [
    "argon2",
    "argon2i",
    "argon2d",
    "argon2id",
    "pbkdf2",
    "pbkdf2_sha256",
    "md5",
    "sha1",
    "sha256",
    "sha384",
    "sha512",
    "sha-256",
    "sha-512",
    "hs256",
    "hs384",
    "hs512",
    "rs256",
    "rs512",
    "es256",
    "ed25519",
];

/// True for `6m0s`, `1.5s`, `20ms` and `7 days`.
fn is_duration(value: &str) -> bool {
    /// The most digits of a number in a duration.
    const DIGITS: usize = 6;
    const UNITS: [&str; 14] = [
        "ms", "s", "m", "h", "d", "w", "second", "seconds", "minute", "minutes", "hour", "hours", "day", "days",
    ];
    let mut rest = value;
    for _ in 0..4 {
        let number = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let (number, after) = rest.split_at(number);
        let after = after.strip_prefix(' ').unwrap_or(after);
        let unit = after.find(|c: char| !c.is_ascii_lowercase()).unwrap_or(after.len());
        let (unit, after) = after.split_at(unit);
        if number.is_empty() || number.len() > DIGITS || !UNITS.contains(&unit) {
            return false;
        }
        if after.is_empty() {
            return true;
        }
        rest = after;
    }
    false
}

/// True for a mark in the text of a language model: `<|endoftext|>`, `</s>` and `[PAD]`.
fn is_mark(value: &str) -> bool {
    /// The longest text in a mark.
    const LONGEST: usize = 32;
    let part = |open: char, close: char| value.strip_prefix(open).and_then(|text| text.strip_suffix(close));
    part('<', '>').or_else(|| part('[', ']')).is_some_and(|text| {
        let is_mark = |byte: u8| byte.is_ascii_alphabetic() || b"_|/ ".contains(&byte);
        (1..=LONGEST).contains(&text.len()) && text.bytes().all(is_mark) && !is_long_token(text)
    })
}

/// True for a text with no white space and no random part.
fn is_readable(value: &str) -> bool {
    !value.contains(char::is_whitespace) && !is_long_token(value)
}

/// True for the name of a class with its module: `accounts.User` and `App\\Models\\User`.
fn is_class(value: &str) -> bool {
    let is_name = |name: &str| {
        name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    value.contains(['.', '\\']) && value.split(['.', '\\']).all(is_name) && is_readable(value)
}

/// True for `2026-12-24`, also with a time, and for the seconds, the milliseconds or the
/// microseconds since 1970.
fn is_date(value: &str) -> bool {
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, part) = value.split_once('.').unwrap_or((value, "0"));
    if is_digits(whole) && is_digits(part) {
        return whole.starts_with('1') && matches!(whole.len(), 10 | 13 | 16);
    }
    let (Some(day), Some(time)) = (value.get(..10), value.get(10..)) else {
        return false;
    };
    let is_day = day.bytes().enumerate().all(|(index, byte)| match index {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    });
    is_day
        && time.len() <= 30
        && (time.is_empty() || time.starts_with(['T', ' ']))
        && time
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b"T :.+-ZUC".contains(&byte))
}

/// True for a key in an object with one of the names: `password` and `password.required` in
/// `errors`, and `errors.password`.
fn is_under(key: &str, parent: &str, names: &[&str]) -> bool {
    let before = key.rsplit(['.', '[', ']']).filter(|name| !name.is_empty()).nth(1);
    ends_with_word(parent, names) || before.is_some_and(|name| ends_with_word(name, names))
}

/// True for the message or the rule of a validation: a text with 3 or more words, or
/// `required|min:8`.
pub(super) fn is_message(value: &str) -> bool {
    if value.split_whitespace().nth(2).is_some() {
        return !is_long_token(value);
    }
    let mut is_known = false;
    for rule in value.split('|') {
        let (name, options) = rule.split_once(':').unwrap_or((rule, ""));
        // `min:8` and `same:new_password`, and not `in:Verano2026!`.
        let is_option = |option: &str| {
            let has = |matches: fn(&u8) -> bool| option.as_bytes().iter().any(matches);
            !(has(u8::is_ascii_digit) && has(u8::is_ascii_alphabetic))
        };
        let is_rule = if name == "regex" {
            options.starts_with('/')
        } else {
            options.split(',').all(is_option)
        };
        if name.is_empty() || !is_rule || !name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_') {
            return false;
        }
        is_known |= VALIDATION_RULES.contains(&name);
    }
    is_known
}

/// True for a message of two words: `Too short` and `Session expired.`. A text with a digit or a
/// symbol can be a password.
pub(super) fn is_short_message(value: &str) -> bool {
    let text = value.strip_suffix('.').unwrap_or(value);
    let mut words = text.split(' ');
    let is_word = |word: &str| !word.is_empty() && word.chars().all(char::is_alphabetic);
    words.next().is_some_and(is_word)
        && words.next().is_some_and(is_word)
        && words.next().is_none()
        && text.starts_with(char::is_uppercase)
        && !is_long_token(text)
}

/// True for one or more usual words: `LOGIN`, `form_login` and `LOGIN PLAIN`. A random text has a
/// digit or a long word.
fn is_usual_word(value: &str) -> bool {
    /// The letters of `Authenticator`.
    const LONGEST: usize = 13;
    is_words(value)
        && !value.contains(|c: char| c.is_ascii_digit())
        && split_key(value, true)
            .split(['_', '.'])
            .all(|word| word.len() <= LONGEST)
}

/// True for a number of tokens, also as a text, for example in a tag.
fn is_count(value: &str) -> bool {
    /// The most digits of a number of tokens.
    const DIGITS: usize = 12;
    let digits = value.strip_prefix('-').unwrap_or(value);
    let is_number = |byte: u8| byte.is_ascii_digit() || byte == b'.';
    (1..=DIGITS).contains(&digits.len()) && digits.bytes().all(is_number)
}

/// The changes between a letter and a digit in a text.
fn changes(text: &str) -> usize {
    let is_change = |pair: &&[u8]| matches!(pair, [a, b] if a.is_ascii_digit() != b.is_ascii_digit());
    text.as_bytes().windows(2).filter(is_change).count()
}

/// True for a text that has a long part with letters and digits in no order. The name of a class,
/// for example `PBKDF2SHA1PasswordHasher`, and a UUID do not have one.
fn is_long_token(value: &str) -> bool {
    let kind = |byte: &u8| (byte.is_ascii_digit(), byte.is_ascii_uppercase());
    value.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| {
        let least = match part.len() {
            0..16 => return false,
            16..32 => 5,
            _ => 3,
        };
        // In random text, small letters, capitals and digits change at each second character.
        let bytes = part.as_bytes().windows(2);
        let kinds = bytes.filter(|pair| matches!(pair, [a, b] if kind(a) != kind(b)));
        changes(part) >= least || kinds.count() * 5 >= part.len() * 2
    })
}

/// Tells if the value of a parameter of a route is a secret. `before` is the part of the path before
/// it.
pub(super) fn is_secret_part(name: &str, before: &str, value: &str, rule: Secret) -> bool {
    let exact = exact_key(name);
    let is_id = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
    match rule {
        Secret::No => false,
        Secret::Unclear => Facts::of(name, before, false).is_secret_text(value),
        // `/pins/44` is a pin on a map, and `/unlock/4821` is a secret.
        Secret::Yes if exact == "pin" && before.eq_ignore_ascii_case("pins") => !is_id,
        // `/api/{key}`.
        Secret::Yes => true,
        Secret::Common | Secret::NotObject => match exact.as_str() {
            // The id of a record: `/courses/12/sessions/88`.
            "session" | "key" if is_id => false,
            "key" => !is_words(value),
            _ => true,
        },
    }
}

/// True for a name that a person wrote: `site_name`, `siteName` and `blue-mug-2`.
fn is_words(value: &str) -> bool {
    let has = |matches: fn(&u8) -> bool| value.as_bytes().iter().any(matches);
    // Random letters have capitals in no order, so their words are short.
    let is_mixed = has(u8::is_ascii_lowercase) && has(u8::is_ascii_uppercase);
    let letters = if is_mixed { 3..=20 } else { 1..=20 };
    value.len() <= MAX_PARENT
        && has(u8::is_ascii_alphabetic)
        && split_key(value, true).split(['_', '.']).all(|word| {
            let is_number = (1..=4).contains(&word.len()) && word.bytes().all(|byte| byte.is_ascii_digit());
            is_number || (letters.contains(&word.len()) && word.bytes().all(|byte| byte.is_ascii_alphabetic()))
        })
}

/// True for the form of a token: no white space, and letters and digits in no order. A word with a
/// number, for example `E1001`, `HTTP_404` or `v1beta1`, is not a token.
fn is_token(value: &str) -> bool {
    /// The changes between a letter and a digit in one part of a random text.
    const CHANGES: usize = 3;
    let is_part = |byte: u8| byte.is_ascii_alphanumeric();
    let has = |matches: fn(&u8) -> bool| value.as_bytes().iter().any(matches);
    if value.len() < 8
        || !has(u8::is_ascii_digit)
        || !has(u8::is_ascii_alphabetic)
        || !value.bytes().all(|byte| is_part(byte) || b"._~+/=|-".contains(&byte))
    {
        return false;
    }
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part.len() >= 6 && changes(part) >= CHANGES)
}

/// True for the cause of an error: two or more words, for example `card_declined` and `E_TIMEOUT`.
fn is_cause(value: &str) -> bool {
    let is_word = |word: &str| {
        let rest = word.get(1..).unwrap_or_default();
        let is_lower = rest.bytes().all(|byte| byte.is_ascii_lowercase());
        let is_upper = word.bytes().all(|byte| byte.is_ascii_uppercase());
        word.starts_with(|c: char| c.is_ascii_alphabetic()) && (is_lower || is_upper)
    };
    value.len() <= MAX_PARENT && value.contains(['_', '-', '.']) && value.split(['_', '-', '.']).all(is_word)
}

/// Tells if the object with this name is in an answer. `None` tells that the name does not change it.
pub(super) fn answers(name: &str) -> Option<bool> {
    if ends_with_word(name, &ANSWERS) {
        Some(true)
    } else if ends_with_word(name, &REQUESTS) {
        Some(false)
    } else {
        None
    }
}

/// True when the last word of the name is one of the words: `response` in `apiResponse`.
fn ends_with_word(name: &str, words: &[&str]) -> bool {
    if name.len() > MAX_PARENT {
        return false;
    }
    let end = name.trim_end_matches(|c: char| !c.is_ascii_alphabetic()).as_bytes();
    let ends = |word: &&str| {
        let start = end.len().checked_sub(word.len());
        start.is_some_and(|start| {
            end.get(start..)
                .is_some_and(|end| end.eq_ignore_ascii_case(word.as_bytes()))
        })
    };
    // This check needs no copy of the name, and most names do not pass it.
    if !words.iter().any(ends) {
        return false;
    }
    let split = split_key(name, true);
    let last = split
        .trim_end_matches(|c: char| !c.is_ascii_lowercase())
        .rsplit(|c: char| !c.is_ascii_lowercase())
        .next()
        .unwrap_or_default();
    words.contains(&last)
}

/// True when the full name is a secret name.
fn is_secret(name: &str) -> bool {
    default_rule(name, "") == Secret::Yes || has_more_word(name)
}

fn has_more_word(key: &str) -> bool {
    let split = split_key(key, true);
    MORE_WORDS.is_match(&split)
        || split
            .split(['_', '.', '[', ']'])
            .map(|part| only_word(part).trim_end_matches(|c: char| c.is_ascii_digit()))
            .any(|part| MORE_PART_WORDS.contains(&part))
}

/// `session` or `auth` when the full name is one of them, or a store of one of them. PHP writes
/// `$_SESSION`.
fn holder(name: &str) -> Option<&'static str> {
    const HOLDERS: [(&str, &str); 6] = [
        ("session", "session"),
        ("auth", "auth"),
        ("sessionStore", "session"),
        ("session_store", "session"),
        ("authStore", "auth"),
        ("auth_store", "auth"),
    ];
    let word = only_word(name);
    let holder = HOLDERS.iter().find(|(name, _)| word.eq_ignore_ascii_case(name));
    holder.map(|(_, holder)| *holder)
}

/// True for the name of an object whose fields the rules read, although the name is a secret name.
pub(super) fn is_holder(name: &str) -> bool {
    holder(name).is_some()
}

/// True for a name that ends with a word of `SESSION_WORDS`. In a session, it holds a secret.
pub(super) fn is_session_secret(key: &str) -> bool {
    let start = key.len().saturating_sub(MAX_PARENT);
    let start = (start..key.len())
        .find(|&start| key.is_char_boundary(start))
        .unwrap_or_default();
    let end = key.get(start..).unwrap_or_default();
    // Laravel writes `remember_web_` and a SHA-1.
    let is_hash = |text: &str| text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    let end = end
        .rsplit_once('_')
        .filter(|(_, last)| is_hash(last))
        .map_or(end, |(start, _)| start);
    let name = end.trim_end_matches(|c: char| !c.is_ascii_alphabetic());
    for word in ["me", "web"] {
        if ends_with_word(name, &[word]) {
            // `remember_me` and `rememberMe`
            return ends_with_word(name.get(..name.len() - word.len()).unwrap_or_default(), &["remember"]);
        }
    }
    ends_with_word(name, &SESSION_WORDS)
}

/// What a usual name tells about its value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Usual {
    /// A number of tokens. All other values are secrets.
    Count,
    /// A number or an object of numbers.
    Usage,
    /// A usual word.
    Word,
    /// A mark such as `<s>`, or a usual word.
    Mark,
    /// The id of a record. It can be random.
    Id,
    /// The answer to a check of a card.
    Check,
    /// A text that is not random.
    Text,
    /// The key tells about a password.
    Form(Form),
}

/// The kind of a usual name. It is `None` for a name that can hold a secret.
fn usual(key: &str) -> Option<Usual> {
    let split = split_key(key, true);
    let split = split.trim_end_matches(|c: char| !c.is_alphanumeric());
    usual_name(split).or_else(|| {
        // `session.timeout` is `session_timeout`. The dot is not a part of the names of an id.
        let is_dotted = split.contains('.') && !split.contains(['[', ']']);
        let is_id = |kind: &Usual| !matches!(kind, Usual::Id);
        usual_name(&split.replace('.', "_")).filter(|kind| is_dotted && is_id(kind))
    })
}

/// The kind of a name in the form of `split_key`.
fn usual_name(split: &str) -> Option<Usual> {
    let (before, name) = match split.rfind(['.', '[', ']']) {
        Some(at) => split.split_at(at + 1),
        None => ("", split),
    };
    let ends = |end: &str| {
        name.strip_suffix(end)
            .filter(|start| !start.is_empty())
            .is_some_and(|start| {
                end != "_app" || start.rsplit('_').next().is_some_and(|word| APP_WORDS.contains(&word))
            })
    };
    let has_tokens = name != TOKENS && name.split('_').any(|part| part == TOKENS);
    let kind = if name == CARD_CHECK {
        Usual::Check
    } else if USAGE_ENDS.into_iter().any(ends) {
        Usual::Usage
    } else if has_tokens && (ends("_tokens") || !is_selected(name)) {
        let is_reset = !is_selected(name) && name.split('_').any(|part| part == "reset");
        if is_reset {
            Usual::Form(Form::Time)
        } else {
            Usual::Count
        }
    } else if MARK_NAMES.contains(&name) {
        Usual::Mark
    } else if WORD_NAMES.contains(&name) {
        Usual::Word
    } else if USUAL_NAMES.contains(&name) {
        if name.ends_with("id") { Usual::Id } else { Usual::Text }
    } else {
        let end = USUAL_ENDS.into_iter().find(|end| ends(end))?;
        if is_selected(name) || FORM_ENDS.contains(&end) {
            Usual::Form(Form::of(end))
        } else {
            Usual::Text
        }
    };
    // `password[login_type]` is a part of a password.
    (!is_secret(before)).then_some(kind)
}

/// True for the name of a value that a person selects or types: a password, a PIN or a code of one
/// use. A person also selects many secrets. The name has the form of `split_key`.
fn is_selected(name: &str) -> bool {
    SELECTED_WORDS.is_match(name)
        || name
            .split('_')
            .map(|part| part.trim_end_matches(|c: char| c.is_ascii_digit()))
            .any(|part| SELECTED_PARTS.contains(&part))
}

/// The last part of a key: `code` in `user[code]`.
fn last_name(key: &str) -> &str {
    key.rsplit(['.', '[', ']'])
        .map(only_word)
        .find(|name| !name.is_empty())
        .unwrap_or_default()
}

/// True for the names `code` and `key`, also as the last part of a key.
pub(super) fn is_code_or_key(key: &str) -> bool {
    let name = last_name(key);
    name.eq_ignore_ascii_case("code") || name.eq_ignore_ascii_case("key")
}

/// True for the name `code`.
pub(super) fn is_code(key: &str) -> bool {
    last_name(key).eq_ignore_ascii_case("code")
}

/// The name of the parent and the last part of the key: `api_key` for `key`
/// in `api`, and for `api.key`.
fn with_parent(key: &str, parent: &str) -> Option<String> {
    let mut names = key
        .rsplit(['.', '[', ']'])
        .map(only_word)
        .filter(|name| !name.is_empty());
    let name = names.next()?;
    let before = names.next().unwrap_or_else(|| last_name(parent));
    (!before.is_empty() && before.len() <= MAX_PARENT).then(|| format!("{before}_{name}"))
}

/// True for the name of an object with the parameters of a query or a form.
pub(super) fn is_input(parent: &str) -> bool {
    is_parent(parent, |name| INPUT_PARENTS.contains(&name) || name.ends_with("_query"))
}

/// True for the name of an object with the data of a request.
pub(super) fn is_request(parent: &str) -> bool {
    is_input(parent) || is_parent(parent, |name| REQUEST_PARENTS.contains(&name))
}

/// Compares the last part of the name of an object: `body` in `request.body`.
fn is_parent(parent: &str, matches: impl Fn(&str) -> bool) -> bool {
    if parent.is_empty() || parent.len() > MAX_PARENT {
        return false;
    }
    let split = split_key(parent, true);
    let name = split
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .rsplit(['.', '[', ']', '$'])
        .next()
        .unwrap_or_default();
    matches(name)
}

/// True for the name of the number of a phone. It can pass the check of a card.
pub(super) fn is_phone_id(name: &str) -> bool {
    name.len() <= MAX_PARENT
        && split_key(name, true)
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|part| part == "imei")
}

/// The default rule of v0.10.0 for a key. `rule` starts with it. The hashes
/// of the grouping need it, so it never changes.
pub(super) fn default_rule(key: &str, parent: &str) -> Secret {
    if !HINT.is_match(key) {
        return Secret::No;
    }
    let split = split_key(key, true);
    let mut rule = words_rule(&normal_key(key), &split);
    if rule == Secret::No && key.bytes().any(|byte| byte.is_ascii_uppercase()) {
        // `CVCs` is one word, and `sID` and `pIN` are also one word.
        rule = words_rule("", &split_key(key, false));
        if rule == Secret::No {
            rule = words_rule("", &split_key(&join_short(key), true));
        }
    }
    if rule == Secret::Common && usual_in(parent, &normal_key(key)) {
        return Secret::No;
    }
    rule
}

/// True when the key ends with a word of `STRONG_WORDS` or of the project.
pub(super) fn is_strong(key: &str, words: &[String]) -> bool {
    let normal = normal_key(key);
    let end = normal.strip_suffix('s').unwrap_or(&normal);
    STRONG_WORDS
        .iter()
        .copied()
        .chain(words.iter().map(String::as_str))
        .any(|word| normal.ends_with(word) || end.ends_with(word))
}

/// True when the key contains a word of `STRONG_WORDS` or of the project.
pub(super) fn has_strong(key: &str, words: &[String]) -> bool {
    let normal = normal_key(key);
    STRONG_WORDS.iter().any(|word| normal.contains(word)) || words.iter().any(|word| normal.contains(word.as_str()))
}

/// True for the name of a password.
pub(super) fn is_password(key: &str) -> bool {
    let normal = normal_key(key);
    PASSWORD_WORDS.iter().any(|word| normal.contains(word)) || ends_with_word(key, &LAST_PART_WORDS)
}

/// The rule for the two forms of a key.
fn words_rule(normal: &str, split: &str) -> Secret {
    let normal = without_usual_words(normal, false);
    let split = without_usual_words(split, true);
    if WORDS.is_match(&normal) || WORDS.is_match(&split) {
        return Secret::Yes;
    }
    let mut before = "";
    let mut last = "";
    for part in split
        .split(['_', '.', '[', ']'])
        .map(only_word)
        .filter(|part| !part.is_empty())
    {
        let word = part.trim_end_matches(|c: char| c.is_ascii_digit());
        let pair = matches!(
            (last, word.strip_suffix('s').unwrap_or(word)),
            ("pass", "code" | "word" | "phrase") | ("cc", "number")
        );
        if pair || PART_WORDS.contains(&word) {
            return Secret::Yes;
        }
        if !word.is_empty() {
            before = last;
            last = word;
        }
    }
    if LAST_PART_WORDS.contains(&last) && !(last == "pass" && before == "boarding") {
        return Secret::Yes;
    }
    let mut names = split
        .rsplit(['.', '[', ']'])
        .map(only_word)
        .filter(|name| !name.is_empty());
    let name = names.next().unwrap_or_default();
    if COMMON_WORDS.contains(&name) && !usual_in(names.next().unwrap_or_default(), name) {
        return Secret::Common;
    }
    Secret::No
}

/// The part of a key with no symbol around it: `$pin` in PHP is `pin`.
fn only_word(part: &str) -> &str {
    part.trim_matches(|c: char| !c.is_alphanumeric())
}

/// True when a word of `COMMON_WORDS` is usual in this parent, for example
/// `code` in `country`, in `errors` and in `paymentError`.
fn usual_in(parent: &str, name: &str) -> bool {
    if parent.is_empty() || parent.len() > MAX_PARENT {
        return false;
    }
    let split = split_key(parent, true);
    let last = split
        .rsplit(|c: char| !c.is_ascii_lowercase())
        .next()
        .unwrap_or_default();
    match name {
        "code" => matches!(
            last,
            "country"
                | "countries"
                | "currency"
                | "currencies"
                | "postal"
                | "zip"
                | "error"
                | "errors"
                | "status"
                | "exception"
        ),
        "key" => matches!(last, "sort" | "cache"),
        _ => false,
    }
}

/// A word of one small letter and then capitals is one word: `sID` is `sid`.
fn join_short(key: &str) -> String {
    let mut joined = String::with_capacity(key.len());
    for word in key.split_inclusive(|c: char| !c.is_ascii_alphabetic()) {
        let mut letters = word.bytes();
        let small = letters.next().is_some_and(|byte| byte.is_ascii_lowercase());
        let capital = letters.next().is_some_and(|byte| byte.is_ascii_uppercase());
        let rest = word.trim_start_matches(|c: char| c.is_ascii_lowercase());
        let end = rest.trim_start_matches(|c: char| c.is_ascii_uppercase());
        let one_word = !end.contains(|c: char| c.is_ascii_uppercase());
        if small && capital && one_word {
            joined.push_str(&word.to_ascii_lowercase());
        } else {
            joined.push_str(word);
        }
    }
    joined
}

/// Puts `_` in place of the usual words that contain a word of the rules:
/// `author` but not `authorize`, `secretary`, `possession`, and a number of
/// tokens or of session minutes. The other parts of the key still obey the
/// rules, for example `author_token`, `authorssn` and `authorspin`.
///
/// `split` is true for the form with a border at each capital. Only that form
/// shows where a word ends: `secretaryName` stays, and `secretaryname` does
/// not.
fn without_usual_words(key: &str, split: bool) -> Cow<'_, str> {
    let mut output: Option<String> = None;
    let mut copied = 0;
    let mut start = 0;
    while let Some(found) = key.get(start..).and_then(|rest| rest.find(['a', 'p', 's', 't'])) {
        let at = start + found;
        let rest = key.get(at..).unwrap_or_default();
        let in_word = split
            && key
                .as_bytes()
                .get(..at)
                .and_then(<[u8]>::last)
                .is_some_and(u8::is_ascii_lowercase);
        let length = author(rest)
            .or_else(|| count_of(rest))
            .or_else(|| other_word(rest, in_word))
            .or_else(|| secretary(rest, split));
        let Some(length) = length else {
            start = at + 1;
            continue;
        };
        let out = output.get_or_insert_with(|| String::with_capacity(key.len()));
        out.push_str(key.get(copied..at).unwrap_or_default());
        out.push('_');
        start = at + length;
        copied = start;
    }
    match output {
        Some(mut out) => {
            out.push_str(key.get(copied..).unwrap_or_default());
            Cow::Owned(out)
        }
        None => Cow::Borrowed(key),
    }
}

/// The length of `author`, `authors`, `authored`, `authoring`, `authority`
/// or `authorship` at the start of the text.
fn author(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("author")?;
    let verb = rest.strip_prefix('_').unwrap_or(rest);
    if verb.starts_with("is") || verb.starts_with("iz") {
        return None;
    }
    let end = ["ship", "ity", "ing", "ed", "s"]
        .into_iter()
        .find(|end| rest.strip_prefix(end).is_some_and(ends_word));
    Some("author".len() + end.map_or(0, str::len))
}

/// True when a word ends here: no letter comes next, or a short word of the
/// rules comes next, as in `authorspin`.
///
/// It reads no more than the longest of these words, because a key can have
/// `author` many times.
fn ends_word(rest: &str) -> bool {
    let word = rest
        .bytes()
        .take(LONGEST_WORD + 1)
        .take_while(u8::is_ascii_lowercase)
        .count();
    #[cfg(test)]
    super::work::peak::count_key(word + 1);
    let word = rest.get(..word).unwrap_or_default();
    word.is_empty()
        || PART_WORDS.contains(&word)
        || LAST_PART_WORDS.contains(&word)
        || (word == "cc" && rest.starts_with("cc_number"))
}

/// The length of `token_count`, `session_minutes` and the same forms at the
/// start of the text. The number must be the end of a name.
fn count_of(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("token").or_else(|| text.strip_prefix("session"))?;
    let rest = rest.strip_prefix('s').unwrap_or(rest);
    let rest = rest.strip_prefix('_').unwrap_or(rest);
    let rest = ["count", "limit", "lifetime", "minutes", "seconds"]
        .into_iter()
        .find_map(|word| rest.strip_prefix(word))?;
    (rest.is_empty() || rest.starts_with(']')).then(|| text.len() - rest.len())
}

/// The length of `authentic`, `possession`, or `assess` before `id`, at the
/// start of the text. `authenticated` is about a login. `in_word` tells that a
/// letter comes before the text, as in `canvassessid`.
fn other_word(text: &str, in_word: bool) -> Option<usize> {
    if let Some(rest) = text.strip_prefix("authentic") {
        return (!rest.starts_with('a')).then_some("authentic".len());
    }
    if text.starts_with("possession") {
        return Some("possession".len());
    }
    (!in_word && text.starts_with("assessid")).then_some("assess".len())
}

/// The length of `secretary`, `secretaria`, `secretario`, `secretariat` or a
/// plural of them at the start of the text. With `border`, no letter can come
/// after the word.
fn secretary(text: &str, border: bool) -> Option<usize> {
    let rest = text.strip_prefix("secretar")?;
    let end = ["y", "ies", "iats", "iat", "ias", "ia", "ios", "io"]
        .into_iter()
        .find(|end| {
            rest.strip_prefix(end)
                .is_some_and(|rest| !border || !rest.starts_with(|c: char| c.is_ascii_lowercase()))
        })?;
    Some("secretar".len() + end.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_forms_of_a_key() {
        assert_eq!(normal_key("X-Api Key"), "x_api_key");
        assert_eq!(exact_key("Auth-Provider_id"), "authproviderid");
        assert_eq!(split_key("userOTPCode", true), "user_otp_code");
        assert_eq!(split_key("CVCs", true), "cv_cs");
        assert_eq!(split_key("CVCs", false), "cvcs");
        assert_eq!(split_key("sha256Key", true), "sha256_key");
        assert_eq!(join_short("user_sID"), "user_sid");
        assert_eq!(join_short("someId"), "someId");
    }

    #[test]
    fn a_usual_word_goes_away_and_the_other_parts_stay() {
        for (key, expected) in [
            ("author_id", "__id"),
            ("authority", "_"),
            ("authorssn", "_ssn"),
            ("authorspin", "_pin"),
            ("authorizacion", "authorizacion"),
            ("author_ization", "author_ization"),
            ("token_count", "_"),
            ("token_count_x", "token_count_x"),
            ("user[tokens_limit]", "user[_]"),
            ("authenticity", "_ity"),
            ("authenticated", "authenticated"),
            ("possession_token", "__token"),
            ("assessid", "_id"),
            ("canvassessid", "canvassessid"),
            ("secretarias", "_"),
            ("secretary_name", "__name"),
            ("secretaryname", "secretaryname"),
        ] {
            assert_eq!(without_usual_words(key, true), expected, "{key}");
        }
    }

    #[test]
    fn the_form_with_no_split_does_not_show_the_end_of_a_word() {
        for (key, expected) in [("secretaryname", "_name"), ("riskassessid", "risk_id")] {
            assert_eq!(without_usual_words(key, false), expected, "{key}");
        }
    }

    #[test]
    fn a_common_word_is_not_like_a_secret() {
        assert_eq!(default_rule("code", ""), Secret::Common);
        assert_eq!(default_rule("user[code]", ""), Secret::Common);
        assert_eq!(default_rule("code", "errors"), Secret::No);
        assert_eq!(default_rule("password", "errors"), Secret::Yes);
        assert_eq!(default_rule("status_code", ""), Secret::No);
    }

    /// `HINT` is only a fast check. It must not hide a key from the rules.
    #[test]
    fn the_hint_has_each_word() {
        let words = "password passwd pwd passphrase passcode contrase secret token auth credential cookie session \
            sessid csrf xsrf jwt bearer signature dsn cvv ssn api_key access_key private_key encryption_key license_key \
            access_code security_code verification_code recovery_code otpcode creditcard card_number";
        let short = PART_WORDS.iter().chain(&LAST_PART_WORDS).chain(&COMMON_WORDS).copied();
        for word in words.split_whitespace().chain(short).chain(["cc_number", "pass_word"]) {
            assert!(HINT.is_match(word), "{word}");
            assert!(HINT.is_match(&word.to_uppercase()), "{word}");
            assert_ne!(default_rule(word, ""), Secret::No, "{word}");
        }
    }
}
