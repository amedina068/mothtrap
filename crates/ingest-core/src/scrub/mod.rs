//! The PII scrubber. It runs after the normalization and before the write.
//! `docs/event-model.md`, "PII rules", gives the default rules.
//!
//! The extra rules of a project are in `projects.scrub_rules`. The Laravel
//! app writes a JSON array of lowercase key words, for example
//! `["iban","phone"]`. A key whose normal form (`normal_key`) contains one
//! of the words gets `[Filtered]`, as in default rule 3.
//!
//! The scrubber also reads two object items:
//!
//! - `{"type": "key", "value": "iban"}`: the same as the word `"iban"`.
//! - `{"type": "pattern", "value": "ACC-[0-9]+"}`: each match of the regular
//!   expression in a string gets `[Filtered]`, in the places of default
//!   rule 4.
//!
//! The scrubber ignores an item that it cannot read.
//!
//! The default rules have the same key words and text rules as the
//! scrubber of the Mothtrap SDKs (`mothtrap-php/src/Scrubber.php`). The
//! text rules are in the module `text`.
//!
//! The scrubber fails closed. If it cannot read the scrubbed event back
//! into the model, `scrub` returns an error, and the worker drops the
//! event. The worker never stores an event that the scrubber did not
//! finish.

use std::borrow::Cow;

use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value};

use crate::limits::MAX_FREE_STRING_CHARS;
use crate::model::{Event, FILTERED, FrameNotes};
use crate::normalize::cut;

mod text;

/// The words of default rule 3. The scrubber compares them with the key
/// after `normal_key`.
const SENSITIVE_WORDS: [&str; 20] = [
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
    "auth",
    "credentials",
    "cookie",
    "session",
    "csrf",
    "xsrf",
    "private_key",
    "client_secret",
    "credit_card",
    "card_number",
    "cvv",
    "ssn",
];

/// More words of default rule 3, the same as `SDK_WORDS` of the SDKs. A
/// key that contains one of them is sensitive. `PHPSESSID` matches
/// `sessid`, and `SENTRY_DSN` matches `dsn`.
const SDK_WORDS: [&str; 5] = ["signature", "jwt", "bearer", "sessid", "dsn"];

/// Short words of default rule 3. They match only a whole part of the key.
/// The parts are split at `_`, `.`, `[` and `]`. So `otp_code` matches and
/// `footprint` does not.
const PART_WORDS: [&str; 4] = ["sig", "otp", "pin", "sid"];

/// Very common words of default rule 3. They match only the whole key or
/// its last part after `.`, `[` or `]`. So `user[code]` and `redis.key`
/// match, and `status_code` and `exit_code` do not.
const KEY_WORDS: [&str; 2] = ["code", "key"];

/// The headers of default rule 1.
const SENSITIVE_HEADERS: [&str; 4] = ["authorization", "proxy-authorization", "cookie", "set-cookie"];

/// The headers that hold a URL. They get the rules of `request.url`, for
/// example a reset token in the path of `Referer`.
const URL_HEADERS: [&str; 2] = ["referer", "origin"];

/// The maximum compiled size of one project pattern.
const PATTERN_SIZE_LIMIT: usize = 1 << 20;

/// The typed context fields that are not strings, as (context, key). A
/// sensitive key here cannot hold `[Filtered]`, so the scrubber removes
/// the field.
const TYPED_NOT_STRING: [(&str, &str); 2] = [("device", "simulator"), ("trace", "data")];

/// The scrubber cannot give a valid event. The worker must drop the event.
#[derive(Debug, thiserror::Error)]
pub enum ScrubError {
    /// The event cannot become a JSON value.
    #[error("the scrubber cannot read the event")]
    Read(#[source] serde_json::Error),
    /// The scrubbed value does not match the model.
    #[error("the scrubbed event does not match the model")]
    Model(#[source] serde_json::Error),
}

/// The rules for one project.
#[derive(Debug, Clone, Default)]
pub struct Scrubber {
    defaults: bool,
    words: Vec<String>,
    patterns: Vec<Regex>,
}

impl Scrubber {
    /// `defaults` is `projects.scrub_defaults`. `rules` is the JSON of
    /// `projects.scrub_rules`.
    pub fn new(defaults: bool, rules: Option<&Value>) -> Self {
        let mut scrubber = Self {
            defaults,
            words: Vec::new(),
            patterns: Vec::new(),
        };
        let Some(Value::Array(items)) = rules else {
            return scrubber;
        };
        for item in items {
            let (kind, value) = match item {
                Value::String(word) => ("key", word.as_str()),
                Value::Object(map) => (
                    map.get("type").and_then(Value::as_str).unwrap_or_default(),
                    map.get("value").and_then(Value::as_str).unwrap_or_default(),
                ),
                _ => continue,
            };
            if value.is_empty() {
                continue;
            }
            match kind {
                "key" => scrubber.words.push(normal_key(value).into_owned()),
                "pattern" => {
                    if let Ok(regex) = RegexBuilder::new(value).size_limit(PATTERN_SIZE_LIMIT).build() {
                        scrubber.patterns.push(regex);
                    }
                }
                _ => {}
            }
        }
        scrubber
    }

    /// The default rules only.
    pub fn defaults() -> Self {
        Self::new(true, None)
    }

    /// Returns the scrubbed event. Then it cuts a string `request.data` to
    /// `MAX_FREE_STRING_CHARS`: the normalization keeps the full string, so
    /// that the scrubber can read a long JSON or form body.
    ///
    /// # Errors
    ///
    /// Returns `ScrubError` when the scrubbed event does not match the
    /// model. The caller must drop the event. It must not store the input.
    pub fn scrub(&self, mut event: Event) -> Result<Event, ScrubError> {
        event = if !self.defaults && self.words.is_empty() && self.patterns.is_empty() {
            event
        } else {
            let mut value = serde_json::to_value(&event).map_err(ScrubError::Read)?;
            let notes: Vec<FrameNotes> = event
                .frames_mut()
                .map(|frame| std::mem::take(&mut frame.notes))
                .collect();
            drop(event);
            self.scrub_value(&mut value);
            let mut event = read_back(value)?;
            // The JSON has no notes. The scrubber keeps each frame and the order of the frames.
            for (frame, notes) in event.frames_mut().zip(notes) {
                frame.notes = notes;
            }
            event
        };
        cut_body(&mut event);
        Ok(event)
    }

    fn scrub_value(&self, event: &mut Value) {
        let Some(root) = event.as_object_mut() else {
            return;
        };

        if let Some(Value::Object(message)) = root.get_mut("message") {
            for key in ["formatted", "message"] {
                if let Some(value) = message.get_mut(key) {
                    self.text_value(value);
                }
            }
            if let Some(params) = message.get_mut("params") {
                self.deep(params);
            }
        }

        if let Some(values) = root
            .get_mut("exception")
            .and_then(|e| e.get_mut("values"))
            .and_then(Value::as_array_mut)
        {
            for exception in values {
                if let Some(value) = exception.get_mut("value") {
                    self.text_value(value);
                }
                if let Some(Value::Object(mechanism)) = exception.get_mut("mechanism") {
                    if let Some(description) = mechanism.get_mut("description") {
                        self.text_value(description);
                    }
                    if let Some(data) = mechanism.get_mut("data") {
                        self.deep(data);
                    }
                }
                if let Some(stacktrace) = exception.get_mut("stacktrace") {
                    self.frames(stacktrace);
                }
            }
        }
        if let Some(stacktrace) = root.get_mut("stacktrace") {
            self.frames(stacktrace);
        }

        if let Some(Value::Array(crumbs)) = root.get_mut("breadcrumbs") {
            for crumb in crumbs {
                if let Some(message) = crumb.get_mut("message") {
                    self.text_value(message);
                }
                if let Some(data) = crumb.get_mut("data") {
                    self.deep(data);
                    self.crumb_url(data);
                }
            }
        }

        if let Some(data) = root.get_mut("user").and_then(|u| u.get_mut("data")) {
            self.deep(data);
        }

        if let Some(Value::Object(request)) = root.get_mut("request") {
            self.request(request);
        }

        if let Some(extra) = root.get_mut("extra") {
            self.deep(extra);
        }

        if let Some(Value::Object(contexts)) = root.get_mut("contexts") {
            for (name, context) in contexts.iter_mut() {
                let Value::Object(context) = context else {
                    continue;
                };
                let mut removed = Vec::new();
                for (key, value) in context.iter_mut() {
                    let typed_id = name == "trace" && matches!(key.as_str(), "trace_id" | "span_id" | "parent_span_id");
                    if typed_id {
                        continue;
                    }
                    let not_string = TYPED_NOT_STRING.contains(&(name.as_str(), key.as_str()));
                    if not_string && self.sensitive_key(key) {
                        removed.push(key.clone());
                    } else {
                        self.entry(key, value);
                    }
                }
                for key in removed {
                    context.shift_remove(&key);
                }
            }
        }
    }

    fn frames(&self, stacktrace: &mut Value) {
        if let Some(frames) = stacktrace.get_mut("frames").and_then(Value::as_array_mut) {
            for frame in frames {
                if let Some(vars) = frame.get_mut("vars") {
                    self.deep(vars);
                }
            }
        }
    }

    fn request(&self, request: &mut Map<String, Value>) {
        if let Some(Value::Object(headers)) = request.get_mut("headers") {
            for (name, value) in headers.iter_mut() {
                let lower = name.to_ascii_lowercase();
                if self.defaults && SENSITIVE_HEADERS.contains(&lower.as_str()) {
                    *value = Value::String(FILTERED.into());
                } else {
                    self.entry(name, value);
                    if URL_HEADERS.contains(&lower.as_str())
                        && let Value::String(url) = value
                        && let Cow::Owned(scrubbed) = self.url(url)
                    {
                        *url = scrubbed;
                    }
                }
            }
        }
        if self.defaults
            && let Some(Value::Object(cookies)) = request.get_mut("cookies")
        {
            for value in cookies.values_mut() {
                *value = Value::String(FILTERED.into());
            }
        }
        let form = request
            .get("headers")
            .and_then(Value::as_object)
            .and_then(|headers| {
                headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            })
            .and_then(|(_, value)| value.as_str())
            .is_some_and(|value| {
                value
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("application/x-www-form-urlencoded")
            });
        match request.get_mut("data") {
            Some(Value::String(body)) => {
                if let Some(scrubbed) = self.body_string(body, form) {
                    *body = scrubbed;
                }
            }
            Some(value) => self.deep(value),
            None => {}
        }
        if let Some(value) = request.get_mut("env") {
            self.deep(value);
        }
        if let Some(Value::String(query)) = request.get_mut("query_string")
            && let Cow::Owned(scrubbed) = self.query_string(query)
        {
            *query = scrubbed;
        }
        if let Some(Value::String(url)) = request.get_mut("url")
            && let Cow::Owned(scrubbed) = self.url(url)
        {
            *url = scrubbed;
        }
    }

    /// Scrubs a body that the SDK sent as a string, for example
    /// `email=a&password=b` from a Node.js app with Express. A JSON object or
    /// array gets the rules of `deep` and stays a string. A form body
    /// (`form` is true for `application/x-www-form-urlencoded`) or a string
    /// of `k=v&k=v` pairs gets the rules of `query_string`. Other text gets
    /// rule 4 only. It returns `None` when the string does not change.
    ///
    /// A JSON body that does not parse, for example a body that the SDK
    /// cut, gets `filter_json_keys` and then rule 4.
    fn body_string(&self, body: &str, form: bool) -> Option<String> {
        let trimmed = body.trim_start();
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            if let Ok(mut value) = serde_json::from_str::<Value>(body) {
                self.deep(&mut value);
                return serde_json::to_string(&value).ok();
            }
            let filtered = self.filter_json_keys(body);
            return match self.text(&filtered) {
                Cow::Owned(scrubbed) => Some(scrubbed),
                Cow::Borrowed(_) => match filtered {
                    Cow::Owned(filtered) => Some(filtered),
                    Cow::Borrowed(_) => None,
                },
            };
        }
        if form || is_pairs(body) {
            return match self.query_string(body) {
                Cow::Owned(scrubbed) => Some(scrubbed),
                Cow::Borrowed(_) => None,
            };
        }
        match self.text(body) {
            Cow::Owned(scrubbed) => Some(scrubbed),
            Cow::Borrowed(_) => None,
        }
    }

    /// Applies rule 3 to JSON text that does not parse. Each `"key": value`
    /// with a sensitive key gets `"key": "[Filtered]"`. The value can be a
    /// string, an object, an array or a scalar, and it can end at the end
    /// of the text with no closing quote or bracket.
    fn filter_json_keys<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let bytes = text.as_bytes();
        let mut output: Option<String> = None;
        let mut copied = 0;
        let mut index = 0;
        while index < bytes.len() {
            if bytes.get(index) != Some(&b'"') {
                index += 1;
                continue;
            }
            let key_end = json_string_end(bytes, index);
            let colon = skip_space(bytes, key_end);
            if bytes.get(colon) != Some(&b':') {
                index = key_end;
                continue;
            }
            let key = text.get(index..key_end).map(json_key).unwrap_or_default();
            if !self.sensitive_key(&key) {
                index = colon + 1;
                continue;
            }
            let value_start = skip_space(bytes, colon + 1);
            let value_end = json_value_end(bytes, value_start);
            let out = output.get_or_insert_with(|| String::with_capacity(text.len()));
            out.push_str(text.get(copied..value_start).unwrap_or_default());
            out.push('"');
            out.push_str(FILTERED);
            out.push('"');
            copied = value_end;
            index = value_end.max(value_start + 1);
        }
        match output {
            Some(mut out) => {
                out.push_str(text.get(copied..).unwrap_or_default());
                Cow::Owned(out)
            }
            None => Cow::Borrowed(text),
        }
    }

    /// Applies the `query_string` rules to the query of a URL. With the
    /// default rules, rule 6 applies to the part before the query: the
    /// password of the user info and the token-like path parts become
    /// `[Filtered]`, and rule 5 and rule 4 apply to each path part. The
    /// fragment stays. A URL that does not change is not copied.
    fn url<'a>(&self, url: &'a str) -> Cow<'a, str> {
        let (rest, fragment) = match url.split_once('#') {
            Some((rest, fragment)) => (rest, Some(fragment)),
            None => (url, None),
        };
        let (path, query) = match rest.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (rest, None),
        };
        let path = if self.defaults {
            text::url_path(path, &|key| self.sensitive_key(key), &|part| {
                self.text(part).into_owned()
            })
        } else {
            Cow::Borrowed(path)
        };
        let query = query.map(|query| self.query_string(query));
        let query_changed = matches!(query, Some(Cow::Owned(_)));
        if matches!(path, Cow::Borrowed(_)) && !query_changed {
            return Cow::Borrowed(url);
        }
        let mut scrubbed = String::with_capacity(url.len() + FILTERED.len());
        scrubbed.push_str(&path);
        if let Some(query) = query {
            scrubbed.push('?');
            scrubbed.push_str(&query);
        }
        if let Some(fragment) = fragment {
            scrubbed.push('#');
            scrubbed.push_str(fragment);
        }
        Cow::Owned(scrubbed)
    }

    /// Applies the `request.url` rules to `data.url` of a fetch, xhr, or
    /// http breadcrumb, and the `query_string` rules to `data["http.query"]`.
    fn crumb_url(&self, data: &mut Value) {
        if let Some(Value::String(url)) = data.get_mut("url")
            && let Cow::Owned(scrubbed) = self.url(url)
        {
            *url = scrubbed;
        }
        if let Some(Value::String(query)) = data.get_mut("http.query") {
            let scrubbed = match query.strip_prefix('?') {
                Some(rest) => match self.query_string(rest) {
                    Cow::Owned(rest) => Some(format!("?{rest}")),
                    Cow::Borrowed(_) => None,
                },
                None => match self.query_string(query) {
                    Cow::Owned(scrubbed) => Some(scrubbed),
                    Cow::Borrowed(_) => None,
                },
            };
            if let Some(scrubbed) = scrubbed {
                *query = scrubbed;
            }
        }
    }

    /// Applies rule 3 to the keys and rule 4 to the strings, at all depths.
    ///
    /// The walk is recursive. The normalization cuts each free-form value at
    /// `MAX_DEPTH` levels, and a body string that the scrubber parses comes
    /// from `serde_json`, which refuses more than 128 levels. So the depth
    /// has a limit, and the stack cannot overflow.
    fn deep(&self, value: &mut Value) {
        match value {
            Value::Object(map) => {
                for (key, value) in map.iter_mut() {
                    self.entry(key, value);
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.deep(item);
                }
            }
            Value::String(_) => self.text_value(value),
            _ => {}
        }
    }

    fn entry(&self, key: &str, value: &mut Value) {
        if self.sensitive_key(key) {
            *value = Value::String(FILTERED.into());
        } else {
            self.deep(value);
        }
    }

    fn sensitive_key(&self, key: &str) -> bool {
        let key = normal_key(key);
        (self.defaults && default_sensitive(&key)) || self.words.iter().any(|word| key.contains(word.as_str()))
    }

    fn text_value(&self, value: &mut Value) {
        if let Value::String(text) = value
            && let Cow::Owned(scrubbed) = self.text(text)
        {
            *text = scrubbed;
        }
    }

    /// Applies rule 5, rule 4 and the project patterns to one string.
    fn text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let mut result = if self.defaults {
            match text::values(text, &|key| self.sensitive_key(key)) {
                Cow::Borrowed(text) => filter_cards(text),
                Cow::Owned(text) => {
                    let cards = match filter_cards(&text) {
                        Cow::Owned(cards) => Some(cards),
                        Cow::Borrowed(_) => None,
                    };
                    Cow::Owned(cards.unwrap_or(text))
                }
            }
        } else {
            Cow::Borrowed(text)
        };
        for pattern in &self.patterns {
            if pattern.is_match(&result) {
                result = Cow::Owned(pattern.replace_all(&result, FILTERED).into_owned());
            }
        }
        result
    }

    /// Applies rule 3 to the keys and rule 4 to the values of `k=v` pairs
    /// joined by `&`. A query that does not change is not copied.
    fn query_string<'a>(&self, query: &'a str) -> Cow<'a, str> {
        let mut scrubbed = String::with_capacity(query.len());
        let mut changed = false;
        for (index, pair) in query.split('&').enumerate() {
            if index > 0 {
                scrubbed.push('&');
            }
            let (key, value) = match pair.split_once('=') {
                Some((key, value)) => (key, Some(value)),
                None => (pair, None),
            };
            let decoded_key = form_urlencoded::parse(key.as_bytes())
                .next()
                .map_or(Cow::Borrowed(key), |(decoded, _)| decoded);
            scrubbed.push_str(key);
            if self.sensitive_key(&decoded_key) {
                changed |= value != Some(FILTERED);
                scrubbed.push('=');
                scrubbed.push_str(FILTERED);
            } else if let Some(value) = value {
                let text = self.text(value);
                scrubbed.push('=');
                if matches!(text, Cow::Owned(_)) {
                    changed = true;
                    scrubbed.push_str(&text);
                } else if self.defaults && self.encoded_secret(value) {
                    // For example `ana%40example.com`: the decoded value
                    // has an email.
                    changed = true;
                    scrubbed.push_str(FILTERED);
                } else {
                    scrubbed.push_str(value);
                }
            }
        }
        if changed {
            Cow::Owned(scrubbed)
        } else {
            Cow::Borrowed(query)
        }
    }

    /// True when a percent-encoded query value has a secret after the
    /// decode, for example an email or a JWT. The rules of `text` find it.
    fn encoded_secret(&self, value: &str) -> bool {
        if !value.contains(['%', '+']) {
            return false;
        }
        let decoded: String = form_urlencoded::parse(format!("={value}").as_bytes())
            .next()
            .map(|(_, decoded)| decoded.into_owned())
            .unwrap_or_default();
        decoded != value && matches!(self.text(&decoded), Cow::Owned(_))
    }
}

/// Default rule 3 for a key in the form of `normal_key`.
fn default_sensitive(key: &str) -> bool {
    SENSITIVE_WORDS.iter().chain(&SDK_WORDS).any(|word| key.contains(word))
        || key.split(['_', '.', '[', ']']).any(|part| PART_WORDS.contains(&part))
        || key
            .rsplit(['.', '[', ']'])
            .find(|part| !part.is_empty())
            .is_some_and(|last| KEY_WORDS.contains(&last))
}

/// Reads the event back into the model after the scrubber changed it.
fn read_back(value: Value) -> Result<Event, ScrubError> {
    serde_json::from_value(value).map_err(ScrubError::Model)
}

/// Cuts a string `request.data` to `MAX_FREE_STRING_CHARS`, after the
/// scrubber read the full string.
fn cut_body(event: &mut Event) {
    if let Some(Value::String(body)) = event.request.as_mut().and_then(|request| request.data.as_mut())
        && body.chars().nth(MAX_FREE_STRING_CHARS).is_some()
    {
        *body = cut(body, MAX_FREE_STRING_CHARS);
    }
}

/// The index after the JSON string that starts at `start` (a `"`). A
/// string with no closing quote ends at the end of the text.
fn json_string_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start + 1;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'\\' => index += 2,
            b'"' => return index + 1,
            _ => index += 1,
        }
    }
    bytes.len()
}

/// The index after the JSON value that starts at `start`. An object or an
/// array ends at its closing bracket, or at the end of the text. A scalar
/// ends before `,`, `}`, `]` or white space.
fn json_value_end(bytes: &[u8], start: usize) -> usize {
    match bytes.get(start) {
        None => start,
        Some(b'"') => json_string_end(bytes, start),
        Some(b'{' | b'[') => {
            let mut depth = 0_usize;
            let mut index = start;
            while let Some(&byte) = bytes.get(index) {
                match byte {
                    b'"' => {
                        index = json_string_end(bytes, index);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            return index + 1;
                        }
                    }
                    _ => {}
                }
                index += 1;
            }
            bytes.len()
        }
        Some(_) => {
            let mut index = start;
            while let Some(&byte) = bytes.get(index) {
                if matches!(byte, b',' | b'}' | b']') || byte.is_ascii_whitespace() {
                    break;
                }
                index += 1;
            }
            index
        }
    }
}

/// The index of the first byte at or after `start` that is not white space.
fn skip_space(bytes: &[u8], start: usize) -> usize {
    let mut index = start;
    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    index
}

/// The text of a JSON key, from the key with its quotes. A key with escapes
/// is decoded. A key that does not decode keeps its raw text.
fn json_key(quoted: &str) -> String {
    serde_json::from_str::<String>(quoted).unwrap_or_else(|_| quoted.trim_matches('"').to_owned())
}

/// True when the text is `k=v` pairs joined by `&`: each part has `=`, and
/// each key is not empty and has no white space.
fn is_pairs(text: &str) -> bool {
    !text.is_empty()
        && text.split('&').all(|pair| {
            pair.split_once('=')
                .is_some_and(|(key, _)| !key.is_empty() && !key.contains(char::is_whitespace))
        })
}

/// The form of a key for rule 3: lowercase, with `_` in place of each `-`
/// and each space. So `X-Api-Key` and `Client Secret` match. A key that is
/// already in this form, for example `password_hash`, is not copied.
fn normal_key(key: &str) -> Cow<'_, str> {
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

/// Rule 4: a run of 13 to 19 digits that passes the Luhn check becomes
/// `[Filtered]`. One space or one hyphen between two digits is part of the
/// run.
pub fn filter_cards(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    let mut output: Option<String> = None;
    let mut copied = 0;
    let mut i = 0;
    while let Some(&first) = bytes.get(i) {
        if !first.is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        // The digits of the run. A run of more than 19 digits is not a card
        // number, so the scanner counts its digits but keeps only 20.
        let mut digits = [0_u8; 20];
        let mut count = 0_usize;
        let mut end = i;
        while let Some(&byte) = bytes.get(end) {
            if byte.is_ascii_digit() {
                if let Some(slot) = digits.get_mut(count) {
                    *slot = byte - b'0';
                }
                count += 1;
                end += 1;
            } else if (byte == b' ' || byte == b'-') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
                end += 1;
            } else {
                break;
            }
        }
        if (13..=19).contains(&count) && luhn(digits.get(..count).unwrap_or_default()) {
            let out = output.get_or_insert_with(|| String::with_capacity(text.len()));
            out.push_str(&text[copied..start]);
            out.push_str(FILTERED);
            copied = end;
        }
        i = end;
    }
    match output {
        Some(mut out) => {
            out.push_str(&text[copied..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(text),
    }
}

fn luhn(digits: &[u8]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, &digit)| {
            let digit = u32::from(digit);
            if index % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 { doubled - 9 } else { doubled }
            } else {
                digit
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn card_numbers_are_filtered() {
        assert_eq!(filter_cards("card 4111111111111111 ok"), "card [Filtered] ok");
        assert_eq!(filter_cards("4242-4242-4242-4242"), "[Filtered]");
        assert_eq!(filter_cards("4242 4242 4242 4242."), "[Filtered].");
        // The Luhn check fails.
        assert_eq!(filter_cards("4111111111111112"), "4111111111111112");
        // Too short.
        assert_eq!(filter_cards("order 1042"), "order 1042");
        // Two separators break the run.
        assert_eq!(filter_cards("4111  1111111111111"), "4111  1111111111111");
    }

    fn event(json: Value) -> Event {
        let Value::Object(fields) = json else {
            panic!("the test event is not an object");
        };
        let mut base = json!({
            "event_id": "f0e1d2c3-b4a5-4968-8776-655443322110",
            "timestamp": "2026-12-11T10:40:00.000000Z",
            "received_at": "2026-12-11T10:40:00.120000Z",
            "platform": "php",
            "level": "error",
            "source": {"protocol": "sentry", "endpoint": "envelope"},
        });
        for (key, value) in fields {
            base[key] = value;
        }
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn the_default_rules_match_the_pii_fixture() {
        let raw = event(json!({
            "message": {"formatted": "Card 4111 1111 1111 1111 failed"},
            "request": {
                "query_string": "token=abc&page=2",
                "headers": {"Authorization": "Bearer x", "X-Csrf-Token": "y", "Accept": "a"},
                "cookies": {"theme": "dark"},
                "data": {"user": {"password": "p", "email": "ana@example.com"}, "amount": 4_111_111_111_111_111u64},
            },
            "extra": {"client_secret": "s", "retry": 1},
            "user": {"email": "ana@example.com", "data": {"session_id": "1"}},
            "contexts": {"billing": {"stripe_secret": "x", "plan": "pro"}},
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        assert_eq!(scrubbed["message"]["formatted"], "Card [Filtered] failed");
        assert_eq!(scrubbed["request"]["query_string"], "token=[Filtered]&page=2");
        assert_eq!(scrubbed["request"]["headers"]["Authorization"], FILTERED);
        assert_eq!(scrubbed["request"]["headers"]["X-Csrf-Token"], FILTERED);
        assert_eq!(scrubbed["request"]["headers"]["Accept"], "a");
        assert_eq!(scrubbed["request"]["cookies"]["theme"], FILTERED);
        assert_eq!(scrubbed["request"]["data"]["user"]["password"], FILTERED);
        // Rule 5: an email in a string of the request data.
        assert_eq!(scrubbed["request"]["data"]["user"]["email"], FILTERED);
        // Rule 4 does not apply to numbers.
        assert_eq!(scrubbed["request"]["data"]["amount"], 4_111_111_111_111_111_u64);
        assert_eq!(scrubbed["extra"]["client_secret"], FILTERED);
        assert_eq!(scrubbed["extra"]["retry"], 1);
        // The fields of `user` other than `user.data` stay.
        assert_eq!(scrubbed["user"]["email"], "ana@example.com");
        assert_eq!(scrubbed["user"]["data"]["session_id"], FILTERED);
        assert_eq!(scrubbed["contexts"]["billing"]["stripe_secret"], FILTERED);
        assert_eq!(scrubbed["contexts"]["billing"]["plan"], "pro");
    }

    #[test]
    fn hyphens_spaces_and_case_do_not_hide_a_key() {
        let raw = event(json!({
            "request": {"headers": {
                "X-Api-Key": "k1",
                "X-Access-Key": "k2",
                "X-Session-Id": "k3",
                "X-XSRF-TOKEN": "k4",
                "Accept": "a",
            }},
            "extra": {
                "api-key": "k5",
                "access-key": "k6",
                "private-key": "k7",
                "client-secret": "k8",
                "Client Secret": "k9",
                "PRIVATE KEY": "k10",
                "page": "2",
            },
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        for header in ["X-Api-Key", "X-Access-Key", "X-Session-Id", "X-XSRF-TOKEN"] {
            assert_eq!(scrubbed["request"]["headers"][header], FILTERED, "{header}");
        }
        assert_eq!(scrubbed["request"]["headers"]["Accept"], "a");
        for key in [
            "api-key",
            "access-key",
            "private-key",
            "client-secret",
            "Client Secret",
            "PRIVATE KEY",
        ] {
            assert_eq!(scrubbed["extra"][key], FILTERED, "{key}");
        }
        assert_eq!(scrubbed["extra"]["page"], "2");
    }

    #[test]
    fn a_project_word_matches_with_hyphens_and_spaces() {
        let rules = json!(["phone_number"]);
        let raw = event(json!({"extra": {"Phone-Number": "555-0100", "phone number": "555-0101"}}));

        let scrubbed = serde_json::to_value(Scrubber::new(true, Some(&rules)).scrub(raw).unwrap()).unwrap();

        assert_eq!(scrubbed["extra"]["Phone-Number"], FILTERED);
        assert_eq!(scrubbed["extra"]["phone number"], FILTERED);
    }

    #[test]
    fn the_query_of_the_request_url_is_scrubbed() {
        let raw = event(json!({
            "request": {"url": "https://shop.example.com/cart/42?api-key=abc&page=2#top"},
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        assert_eq!(
            scrubbed["request"]["url"],
            "https://shop.example.com/cart/42?api-key=[Filtered]&page=2#top"
        );
    }

    #[test]
    fn the_query_of_a_breadcrumb_url_is_scrubbed() {
        // Fetch, xhr, and http breadcrumbs keep the query in data.url.
        let raw = event(json!({
            "breadcrumbs": [
                {"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "http", "category": "fetch", "data": {
                    "method": "GET",
                    "url": "https://api.example.com/v1/me?access_token=abc&page=2#top",
                    "status_code": 200,
                }},
                {"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "http", "category": "http", "data": {
                    "url": "/callback?code=1&client_secret=s",
                    "http.query": "?token=abc&page=2",
                }},
                {"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "navigation",
                 "data": {"from": "/a", "to": "/b"}},
            ],
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();
        let crumbs = &scrubbed["breadcrumbs"];

        assert_eq!(
            crumbs[0]["data"]["url"],
            "https://api.example.com/v1/me?access_token=[Filtered]&page=2#top"
        );
        assert_eq!(crumbs[0]["data"]["status_code"], 200);
        // `code` is the whole key, so it is sensitive (an OAuth code).
        assert_eq!(
            crumbs[1]["data"]["url"],
            "/callback?code=[Filtered]&client_secret=[Filtered]"
        );
        assert_eq!(crumbs[1]["data"]["http.query"], "?token=[Filtered]&page=2");
        assert_eq!(crumbs[2]["data"]["to"], "/b");
    }

    #[test]
    fn tags_the_user_id_and_the_transaction_stay() {
        // Grouping and search need these values. docs/event-model.md
        // records this decision.
        let raw = event(json!({
            "transaction": "/reset-password/a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8",
            "tags": {"session": "abc", "api_key": "k", "customer": "ana@example.com"},
            "user": {"id": "token-42", "email": "ana@example.com"},
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        assert_eq!(
            scrubbed["transaction"],
            "/reset-password/a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8"
        );
        assert_eq!(scrubbed["tags"]["session"], "abc");
        assert_eq!(scrubbed["tags"]["api_key"], "k");
        assert_eq!(scrubbed["tags"]["customer"], "ana@example.com");
        assert_eq!(scrubbed["user"]["id"], "token-42");
        assert_eq!(scrubbed["user"]["email"], "ana@example.com");
    }

    #[test]
    fn the_default_words_include_the_secret_words() {
        for word in [
            "secret",
            "access_key",
            "private_key",
            "client_secret",
            "session",
            "csrf",
            "xsrf",
        ] {
            assert!(SENSITIVE_WORDS.contains(&word), "{word}");
        }
    }

    #[test]
    fn a_form_body_string_is_scrubbed_as_pairs() {
        // A Node.js app with Express can send the form body as a string.
        let raw = event(json!({
            "request": {
                "method": "POST",
                "headers": {"Content-Type": "application/x-www-form-urlencoded"},
                "data": "email=ana%40example.com&password=hunter2-secret",
            },
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        // The decoded email matches rule 5, so the value is filtered.
        assert_eq!(scrubbed["request"]["data"], "email=[Filtered]&password=[Filtered]");
    }

    #[test]
    fn a_body_string_with_pairs_or_json_is_scrubbed() {
        // No content type, but the string is `k=v&k=v` pairs.
        let raw = event(json!({"request": {"data": "user=ana&api-key=k1&card=4111111111111111"}}));
        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();
        assert_eq!(
            scrubbed["request"]["data"],
            "user=ana&api-key=[Filtered]&card=[Filtered]"
        );

        // A JSON string stays a string, with the parsed object scrubbed.
        let raw = event(json!({"request": {
            "headers": {"content-type": "application/json"},
            "data": "{\"user\":\"ana\",\"password\":\"p\"}",
        }}));
        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();
        assert_eq!(
            scrubbed["request"]["data"],
            "{\"user\":\"ana\",\"password\":\"[Filtered]\"}"
        );

        // Free text is not pairs. Only the card rule applies.
        let raw = event(json!({"request": {"data": "total = 5 & password later"}}));
        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();
        assert_eq!(scrubbed["request"]["data"], "total = 5 & password later");
    }

    #[test]
    fn the_sdk_key_words_match() {
        let scrubber = Scrubber::defaults();
        // Substring words.
        for key in ["x_signature", "jwt", "Bearer-Token", "PHPSESSID", "SENTRY_DSN"] {
            assert!(scrubber.sensitive_key(key), "{key}");
        }
        // Whole part words, split at `_`, `.`, `[` and `]`.
        for key in ["sig", "otp_code", "user.pin", "user[sid]", "X-Sig"] {
            assert!(scrubber.sensitive_key(key), "{key}");
        }
        for key in ["design", "footprint", "spinner", "inside", "signal", "opinion"] {
            assert!(!scrubber.sensitive_key(key), "{key}");
        }
        // The whole key or its last part only.
        for key in ["code", "Key", "user[code]", "redis.key", "params[key]"] {
            assert!(scrubber.sensitive_key(key), "{key}");
        }
        for key in [
            "status_code",
            "exit_code",
            "postcode",
            "keyboard",
            "monkey",
            "code.function",
            "key_count",
        ] {
            assert!(!scrubber.sensitive_key(key), "{key}");
        }
        // With the defaults off, the SDK words do not apply.
        assert!(!Scrubber::new(false, None).sensitive_key("otp"));
    }

    #[test]
    fn the_sdk_key_words_apply_in_each_place() {
        let raw = event(json!({
            "request": {
                "query_string": "code=abc&page=2",
                "headers": {"X-Signature": "s1", "Accept": "a"},
                "env": {"SENTRY_LARAVEL_DSN": "https://k@o.example/1"},
            },
            "extra": {"otp": "123456", "pin": "1234", "status_code": 500, "user": {"key": "k"}},
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        assert_eq!(scrubbed["request"]["query_string"], "code=[Filtered]&page=2");
        assert_eq!(scrubbed["request"]["headers"]["X-Signature"], FILTERED);
        assert_eq!(scrubbed["request"]["headers"]["Accept"], "a");
        assert_eq!(scrubbed["request"]["env"]["SENTRY_LARAVEL_DSN"], FILTERED);
        assert_eq!(scrubbed["extra"]["otp"], FILTERED);
        assert_eq!(scrubbed["extra"]["pin"], FILTERED);
        assert_eq!(scrubbed["extra"]["status_code"], 500);
        assert_eq!(scrubbed["extra"]["user"]["key"], FILTERED);
    }

    #[test]
    fn the_fields_that_the_dashboard_reads_stay() {
        let raw = event(json!({
            "exception": {"values": [{
                "type": "E",
                "value": "Request failed with status 500",
                "mechanism": {"type": "generic", "handled": false, "data": {"function": "setTimeout"}},
            }]},
            "breadcrumbs": [
                {"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "http", "data": {
                    "method": "POST", "url": "https://api.example.com/v1/charges", "status_code": 402,
                }},
                {"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "navigation",
                 "data": {"from": "/cart", "to": "/checkout/77"}},
            ],
            "contexts": {"trace": {"op": "http.server", "data": {
                "code.function": "store", "http.response.status_code": 500,
            }}},
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw.clone()).unwrap()).unwrap();

        assert_eq!(scrubbed, serde_json::to_value(raw).unwrap());
    }

    #[test]
    fn the_text_rules_apply_to_free_text() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiI0MiJ9.c2lnbmF0dXJl";
        let key = format!("mts_{}", "0123456789abcdef".repeat(2));
        let raw = event(json!({
            "message": {"formatted": format!("Login failed: password=hunter2 key {key}")},
            "exception": {"values": [{
                "type": "QueryException",
                "value": "SQLSTATE[23000]: Duplicate entry 'ana@example.com' for key 'users_email_unique'",
            }]},
            "breadcrumbs": [{"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "default",
                "message": format!("GET /me with Authorization: Bearer {jwt}")}],
            "extra": {"hash": "$2y$10$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ012", "plan": "pro"},
            "request": {"url": format!("https://shop.example.com/me?t={jwt}&page=2")},
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        assert_eq!(
            scrubbed["message"]["formatted"],
            "Login failed: password=[Filtered] key [Filtered]"
        );
        assert_eq!(
            scrubbed["exception"]["values"][0]["value"],
            "SQLSTATE[23000]: Duplicate entry '[Filtered]' for key 'users_email_unique'"
        );
        assert_eq!(
            scrubbed["breadcrumbs"][0]["message"],
            "GET /me with Authorization: Bearer [Filtered]"
        );
        assert_eq!(scrubbed["extra"]["hash"], FILTERED);
        assert_eq!(scrubbed["extra"]["plan"], "pro");
        // A JWT in the query of a URL, under a key that is not sensitive.
        assert_eq!(
            scrubbed["request"]["url"],
            "https://shop.example.com/me?t=[Filtered]&page=2"
        );
    }

    #[test]
    fn token_like_path_parts_of_a_url_are_filtered() {
        let token = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8";
        let uuid = "0f9c3b52-7a1e-4d3c-9b8a-1c2d3e4f5a6b";
        let raw = event(json!({
            "request": {
                "url": format!("https://ana:hunter2@shop.example.com/reset/{token}?page=2#top"),
                "headers": {"Referer": format!("https://shop.example.com/verify/{token}/{uuid}")},
            },
            "breadcrumbs": [
                {"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "http",
                 "data": {"url": format!("/invite/{token}")}},
                {"timestamp": "2026-12-11T10:39:59.000000Z", "level": "info", "type": "http",
                 "data": {"url": format!("/orders/{uuid}/items/42")}},
            ],
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        assert_eq!(
            scrubbed["request"]["url"],
            "https://ana:[Filtered]@shop.example.com/reset/[Filtered]?page=2#top"
        );
        assert_eq!(
            scrubbed["request"]["headers"]["Referer"],
            format!("https://shop.example.com/verify/[Filtered]/{uuid}")
        );
        assert_eq!(scrubbed["breadcrumbs"][0]["data"]["url"], "/invite/[Filtered]");
        // A UUID and a short id stay.
        assert_eq!(
            scrubbed["breadcrumbs"][1]["data"]["url"],
            format!("/orders/{uuid}/items/42")
        );

        // With the defaults off, the path stays.
        let raw = event(json!({"request": {"url": format!("https://shop.example.com/reset/{token}")}}));
        let scrubbed = serde_json::to_value(Scrubber::new(false, None).scrub(raw).unwrap()).unwrap();
        assert_eq!(
            scrubbed["request"]["url"],
            format!("https://shop.example.com/reset/{token}")
        );
    }

    #[test]
    fn a_url_with_nothing_to_filter_is_not_copied() {
        let scrubber = Scrubber::defaults();
        for url in [
            "https://shop.example.com/checkout/77?page=2#top",
            "/orders/0f9c3b52-7a1e-4d3c-9b8a-1c2d3e4f5a6b",
            "https://example.com",
        ] {
            assert!(matches!(scrubber.url(url), Cow::Borrowed(_)), "{url}");
        }
    }

    #[test]
    fn a_free_form_cookie_key_is_filtered() {
        let raw = event(json!({
            "extra": {"cookie": "laravel_session=abc", "request_cookies": {"a": "1"}},
            "contexts": {"client": {"cookie_enabled": true}},
        }));

        let scrubbed = serde_json::to_value(Scrubber::defaults().scrub(raw).unwrap()).unwrap();

        assert_eq!(scrubbed["extra"]["cookie"], FILTERED);
        assert_eq!(scrubbed["extra"]["request_cookies"], FILTERED);
        assert_eq!(scrubbed["contexts"]["client"]["cookie_enabled"], FILTERED);
    }

    #[test]
    fn project_rules_add_to_the_defaults() {
        let rules = json!([{"type": "key", "value": "IBAN"}, {"type": "pattern", "value": "ACC-[0-9]+"}, "nickname"]);
        let raw = event(json!({
            "message": {"formatted": "Account ACC-1234 is locked"},
            "extra": {"iban_code": "DE00", "nickname": "ana", "password": "p"},
        }));

        let scrubbed = serde_json::to_value(Scrubber::new(true, Some(&rules)).scrub(raw.clone()).unwrap()).unwrap();
        assert_eq!(scrubbed["message"]["formatted"], "Account [Filtered] is locked");
        assert_eq!(scrubbed["extra"]["iban_code"], FILTERED);
        assert_eq!(scrubbed["extra"]["nickname"], FILTERED);
        assert_eq!(scrubbed["extra"]["password"], FILTERED);

        // With the defaults off, only the project rules apply.
        let scrubbed = serde_json::to_value(Scrubber::new(false, Some(&rules)).scrub(raw).unwrap()).unwrap();
        assert_eq!(scrubbed["extra"]["iban_code"], FILTERED);
        assert_eq!(scrubbed["extra"]["password"], "p");
    }

    #[test]
    fn the_app_shape_is_a_list_of_key_words() {
        // `projects.scrub_rules` as the Laravel app writes it.
        let rules: Value = serde_json::from_str(r#"["iban","phone"]"#).unwrap();
        let raw = event(json!({
            "extra": {"IBAN": "DE00", "user": {"phone_number": "555-0100"}, "plan": "pro"},
            "request": {"data": {"mobile_phone": "555-0101"}},
        }));

        let scrubbed = serde_json::to_value(Scrubber::new(true, Some(&rules)).scrub(raw).unwrap()).unwrap();
        assert_eq!(scrubbed["extra"]["IBAN"], FILTERED);
        assert_eq!(scrubbed["extra"]["user"]["phone_number"], FILTERED);
        assert_eq!(scrubbed["extra"]["plan"], "pro");
        assert_eq!(scrubbed["request"]["data"]["mobile_phone"], FILTERED);
    }

    #[test]
    fn a_bad_project_rule_is_ignored() {
        let rules = json!([{"type": "pattern", "value": "("}, 42, {"type": "other", "value": "x"}]);
        let scrubber = Scrubber::new(false, Some(&rules));
        assert_eq!(scrubber.words, Vec::<String>::new());
        assert!(scrubber.patterns.is_empty());
    }

    /// The event of a mobile SDK with a device and a trace context.
    fn mobile_event() -> Event {
        event(json!({
            "request": {"headers": {"Authorization": "Bearer x", "Accept": "a"}},
            "extra": {"password": "hunter2", "plan": "pro"},
            "contexts": {
                "device": {"name": "Pixel", "simulator": true},
                "trace": {
                    "trace_id": "abcdef0123456789abcdef0123456789",
                    "op": "http.server",
                    "data": {"route": "/pay"},
                },
            },
        }))
    }

    #[test]
    fn a_project_word_in_a_typed_bool_field_does_not_skip_the_scrubber() {
        // `sim` is a part of `simulator`, an `Option<bool>` field.
        let rules = json!(["sim"]);
        let scrubbed = Scrubber::new(true, Some(&rules)).scrub(mobile_event()).unwrap();
        let json = serde_json::to_value(&scrubbed).unwrap();

        assert_eq!(json["extra"]["password"], FILTERED);
        assert_eq!(json["request"]["headers"]["Authorization"], FILTERED);
        assert_eq!(json["contexts"]["device"]["name"], "Pixel");
        assert!(json["contexts"]["device"].get("simulator").is_none());
    }

    #[test]
    fn a_project_word_in_a_typed_object_field_does_not_skip_the_scrubber() {
        // `data` is an `Option<Object>` field of the trace context.
        let rules = json!(["data"]);
        let scrubbed = Scrubber::new(true, Some(&rules)).scrub(mobile_event()).unwrap();
        let json = serde_json::to_value(&scrubbed).unwrap();

        assert_eq!(json["extra"]["password"], FILTERED);
        assert_eq!(json["request"]["headers"]["Authorization"], FILTERED);
        assert_eq!(json["contexts"]["trace"]["op"], "http.server");
        assert_eq!(
            json["contexts"]["trace"]["trace_id"],
            "abcdef0123456789abcdef0123456789"
        );
        assert!(json["contexts"]["trace"].get("data").is_none());
    }

    #[test]
    fn a_value_that_does_not_match_the_model_is_an_error() {
        let mut value = serde_json::to_value(mobile_event()).unwrap();
        value["contexts"]["device"]["simulator"] = json!(FILTERED);

        assert!(matches!(read_back(value), Err(ScrubError::Model(_))));
    }

    fn v1_event(raw: &Value) -> Event {
        let received = crate::normalize::Received {
            event_id: "f0e1d2c3-b4a5-4968-8776-655443322110".into(),
            received_at: crate::time::parse_text("2026-12-11T10:40:00Z").unwrap(),
            client_ip: None,
            endpoint: crate::model::Endpoint::Batch,
        };
        crate::normalize::mothtrap::normalize(raw, &crate::normalize::mothtrap::Batch::default(), &received).unwrap()
    }

    #[test]
    fn a_json_body_longer_than_the_string_limit_is_scrubbed_before_the_cut() {
        // An SDK can send a JSON body as a string.
        let body = json!({"password": "hunter2", "note": "n".repeat(2000)}).to_string();
        let raw = json!({"request": {"headers": {"content-type": "application/json"}, "body": body}});

        let scrubbed = Scrubber::defaults().scrub(v1_event(&raw)).unwrap();
        let data = scrubbed.request.unwrap().data.unwrap();
        let data = data.as_str().unwrap();

        assert!(!data.contains("hunter2"), "{data}");
        assert!(data.starts_with(r#"{"password":"[Filtered]","note":"nnn"#), "{data}");
        assert_eq!(data.chars().count(), MAX_FREE_STRING_CHARS);
        assert!(data.ends_with("..."));
    }

    #[test]
    fn a_long_body_is_cut_also_with_no_rules() {
        let raw = json!({"request": {"body": "x".repeat(2000)}});

        let scrubbed = Scrubber::new(false, None).scrub(v1_event(&raw)).unwrap();
        let data = scrubbed.request.unwrap().data.unwrap();

        assert_eq!(data.as_str().unwrap().chars().count(), MAX_FREE_STRING_CHARS);
    }

    #[test]
    fn a_json_body_that_does_not_parse_has_its_sensitive_keys_filtered() {
        // The SDK cut the body, so the JSON has no end.
        let raw = event(json!({"request": {"data":
            r#"{"user": "ana", "password" : "hun\"ter2", "auth": {"token": "t1", "n": [1, "}"]}, "api_key": 42, "card": "4111111111111111", "client_secret": "s3cr"#
        }}));

        let scrubbed = Scrubber::defaults().scrub(raw).unwrap();
        let data = scrubbed.request.unwrap().data.unwrap();

        assert_eq!(
            data,
            r#"{"user": "ana", "password" : "[Filtered]", "auth": "[Filtered]", "api_key": "[Filtered]", "card": "[Filtered]", "client_secret": "[Filtered]""#
        );
    }

    #[test]
    fn filter_json_keys_leaves_text_with_no_sensitive_key() {
        let scrubber = Scrubber::defaults();
        assert!(matches!(
            scrubber.filter_json_keys(r#"{"a": "b", "c": [1, 2"#),
            Cow::Borrowed(_)
        ));
        assert_eq!(
            scrubber.filter_json_keys(r#"{"password": 1}"#),
            r#"{"password": "[Filtered]"}"#
        );
        assert_eq!(scrubber.filter_json_keys(r#"{"token":"#), r#"{"token":"[Filtered]""#);
    }

    #[test]
    fn message_params_and_the_mechanism_description_are_scrubbed() {
        let rules = json!([{"type": "pattern", "value": "ACC-[0-9]+"}]);
        let raw = event(json!({
            "message": {
                "formatted": "Charge failed",
                "message": "Charge %s failed for %s",
                "params": ["4111 1111 1111 1111", {"password": "p", "id": 7}, "ACC-1234"],
            },
            "exception": {"values": [{
                "type": "E",
                "mechanism": {"type": "generic", "description": "Card 4111111111111111 for ACC-99"},
            }]},
        }));

        let scrubbed = serde_json::to_value(Scrubber::new(true, Some(&rules)).scrub(raw).unwrap()).unwrap();

        assert_eq!(
            scrubbed["message"]["params"],
            json!([FILTERED, {"password": FILTERED, "id": 7}, FILTERED])
        );
        assert_eq!(
            scrubbed["exception"]["values"][0]["mechanism"]["description"],
            "Card [Filtered] for [Filtered]"
        );
    }
}
