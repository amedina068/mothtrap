//! The key rules: which key has a secret (rule 3 of `docs/event-model.md`).
//! They are the same as the key rules of the Mothtrap SDKs, and the tests
//! read the same table of keys (`tests/fixtures/scrub/keys.json`).

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use super::text::compile;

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

/// The maximum length of a parent that `usual_in` reads. No usual parent is
/// longer.
pub(super) const MAX_PARENT: usize = 64;

/// The secret words that `default_rule` does not have.
static MORE_WORDS: LazyLock<Regex> =
    LazyLock::new(|| compile("(?:backup|recovery|verification|mfa|2_?fa|two_?factor|one_?time|login|sms)_?code"));

/// More short words that match only a whole part of the key.
const MORE_PART_WORDS: [&str; 3] = ["nip", "clabe", "totp"];

/// The text that a match of `MORE_WORDS` or `MORE_PART_WORDS` needs.
static MORE_HINT: LazyLock<Regex> = LazyLock::new(|| compile("(?i)code|nip|clabe|totp"));

/// The ends of a name that tells about a secret and holds none, for example
/// `token_type`.
const HARMLESS_ENDS: [&str; 9] = [
    "_type",
    "_provider",
    "_status",
    "_enabled",
    "_app",
    "_method",
    "_count",
    "_at",
    "_expires_in",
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
    /// The value becomes `[Filtered]`, but the rules look at each field of an object.
    NotObject,
    /// The value becomes `[Filtered]`.
    Yes,
}

/// The form of a key for the words: lowercase, with `_` in place of each `-`
/// and each space. So `X-Api-Key` and `Client Secret` match. A key that is
/// already in this form, for example `password_hash`, is not copied.
pub(super) fn normal_key(key: &str) -> Cow<'_, str> {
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
    key.chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase)
        .collect()
}

/// `normal_key` with `_` between the words of a camel case key. So `dbPass`
/// is `db_pass`. With `acronyms`, `DBPass` is also `db_pass`, but `CVCs` is
/// `cv_cs`, so a rule must read the two forms.
fn split_key(key: &str, acronyms: bool) -> String {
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
        Secret::Yes if is_harmless(key) => Secret::No,
        Secret::Yes if holder(key).is_some() => Secret::NotObject,
        Secret::Common if is_code_or_key(key) => {
            if with_parent(key, parent).is_some_and(|name| is_secret(&name)) {
                Secret::Yes
            } else if place == Place::Input || is_input(parent) {
                Secret::Common
            } else {
                Secret::No
            }
        }
        rule => rule,
    }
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

/// `session` or `auth` when the full name is one of them. PHP writes `$_SESSION`.
fn holder(name: &str) -> Option<&'static str> {
    let name = only_word(name);
    ["session", "auth"]
        .into_iter()
        .find(|holder| name.eq_ignore_ascii_case(holder))
}

/// True when the last part of the name has an end of `HARMLESS_ENDS`.
fn is_harmless(key: &str) -> bool {
    let split = split_key(key, true);
    let split = split.trim_end_matches(|c: char| !c.is_alphanumeric());
    let (before, name) = match split.rfind(['.', '[', ']']) {
        Some(at) => split.split_at(at + 1),
        None => ("", split),
    };
    let Some((start, end)) = HARMLESS_ENDS
        .iter()
        .find_map(|end| name.strip_suffix(end).map(|start| (start, *end)))
    else {
        return false;
    };
    let is_app = end != "_app" || start.rsplit('_').next().is_some_and(|word| APP_WORDS.contains(&word));
    // `password[login_type]` is a part of a password.
    is_app && !start.is_empty() && !is_secret(before)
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
    if parent.is_empty() || parent.len() > MAX_PARENT {
        return false;
    }
    let split = split_key(parent, true);
    let name = split
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .rsplit(['.', '[', ']', '$'])
        .next()
        .unwrap_or_default();
    INPUT_PARENTS.contains(&name) || name.ends_with("_query")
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
