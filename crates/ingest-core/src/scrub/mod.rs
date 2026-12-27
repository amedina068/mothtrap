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
//! The names that default rule 3 does not filter are in
//! `projects.scrub_allow`. `projects.hide_emails` adds the rule for email
//! addresses.
//!
//! `tests/fixtures/scrub/filter-cases.json` has the cases of the default rules.
//! The next versions of the Mothtrap SDKs copy these rules and test the same
//! cases. An older SDK filters more names and addresses before it sends an event.
//! It does not filter the path of a webhook or the token of a bot, so these
//! rules must read each event. The key rules are in the module `keys`, and `route` has the names of the parts of a path. The
//! rules for a text are in `text`, `fields`, `json`, `logins`, `webhooks` and
//! `cards`.
//!
//! The grouping reads the message of some events. These texts for the hash keep
//! the rules of v0.10.0 (`Place::Hash`). Otherwise an error would leave its
//! issue, and each person with an address in a message would make an issue.
//!
//! The scrubber fails closed. If it cannot read the scrubbed event back
//! into the model, `scrub` returns an error, and the worker drops the
//! event. The worker never stores an event that the scrubber did not
//! finish.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use regex::{Regex, RegexBuilder};
use serde_json::{Map, Value};

use crate::limits::{
    MAX_BREADCRUMB_CATEGORY_CHARS, MAX_EXCEPTION_TYPE_CHARS, MAX_FREE_STRING_CHARS, MAX_LOGGER_CHARS,
    MAX_SERVER_NAME_CHARS, MAX_TRANSACTION_CHARS,
};
use crate::model::{Event, FILTERED, FrameNotes};
use crate::normalize::cut;
use crate::values::{NOTE_KEY, note_count};

mod cards;
mod fields;
mod json;
mod keys;
mod logins;
mod route;
mod text;
mod webhooks;
mod work;

use keys::{Facts, MAX_PARENT, Place, Secret, exact_key, normal_key};
use route::Part;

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
    /// The names of `projects.scrub_allow` in the form of `exact_key`.
    allowed: Vec<String>,
    /// `projects.hide_emails`: with the default rules, an email address becomes `[Filtered]`.
    hide_emails: bool,
}

impl Scrubber {
    /// `defaults` is `projects.scrub_defaults`. `rules` is the JSON of
    /// `projects.scrub_rules`.
    pub fn new(defaults: bool, rules: Option<&Value>) -> Self {
        let mut scrubber = Self {
            defaults,
            words: Vec::new(),
            patterns: Vec::new(),
            allowed: Vec::new(),
            hide_emails: false,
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

    /// Adds the JSON of `projects.scrub_allow`: a list of exact key names
    /// that default rule 3 does not filter. The text rules still apply to
    /// their values, and a key word of the project wins over the list. The
    /// scrubber ignores an item that it cannot read.
    #[must_use]
    pub fn with_allowed(mut self, names: Option<&Value>) -> Self {
        let names = names.and_then(Value::as_array).into_iter().flatten();
        self.allowed = names
            .filter_map(Value::as_str)
            .map(exact_key)
            .filter(|name| !name.is_empty())
            .collect();
        self
    }

    /// Sets the project switch "Hide email addresses".
    #[must_use]
    pub fn with_hidden_emails(mut self, hide: bool) -> Self {
        self.hide_emails = hide;
        self
    }

    /// True when the default rules filter the email addresses.
    pub fn hides_emails(&self) -> bool {
        self.hide_emails && self.defaults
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
            let texts = self.hash_texts(&mut event);
            let types: Vec<Option<String>> = event
                .hash_types_mut()
                .map(|(shown, for_hash)| for_hash.take().or_else(|| shown.clone()))
                .collect();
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
            for ((shown, for_hash), text) in event.hash_texts_mut().zip(texts) {
                *for_hash = text.filter(|text| text != shown);
            }
            for ((shown, for_hash), text) in event.hash_types_mut().zip(types) {
                *for_hash = text.filter(|text| Some(text) != shown.as_ref());
            }
            event
        };
        cut_body(&mut event);
        Ok(event)
    }

    /// The texts that the hash of the grouping can read, with the rules of
    /// v0.10.0. A text that already has one keeps it.
    fn hash_texts(&self, event: &mut Event) -> Vec<Option<String>> {
        if !self.defaults {
            // Only the rules of the project apply, and they are the same.
            return Vec::new();
        }
        let rules = self.rules(Place::Hash);
        event
            .hash_texts_mut()
            .map(|(text, for_hash)| for_hash.take().or_else(|| Some(rules.text(text, "").into_owned())))
            .collect()
    }

    fn rules(&self, place: Place) -> Rules<'_> {
        Rules {
            scrubber: self,
            place,
            hides_emails: self.hide_emails && self.defaults,
            in_answer: false,
            in_session: false,
            of_user: false,
        }
    }

    fn scrub_value(&self, event: &mut Value) {
        let Some(root) = event.as_object_mut() else {
            return;
        };
        let data = self.rules(Place::Data);

        if let Some(Value::Object(message)) = root.get_mut("message") {
            for key in ["formatted", "message"] {
                if let Some(value) = message.get_mut(key) {
                    data.text_value(value);
                }
            }
            if let Some(params) = message.get_mut("params") {
                data.deep(params, "");
            }
        }

        if let Some(values) = root
            .get_mut("exception")
            .and_then(|e| e.get_mut("values"))
            .and_then(Value::as_array_mut)
        {
            for exception in values {
                if let Some(value) = exception.get_mut("value") {
                    data.text_value(value);
                }
                if let Some(Value::Object(mechanism)) = exception.get_mut("mechanism") {
                    if let Some(description) = mechanism.get_mut("description") {
                        data.text_value(description);
                    }
                    if let Some(fields) = mechanism.get_mut("data") {
                        data.deep(fields, "");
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
                    data.text_value(message);
                }
                if let Some(fields) = crumb.get_mut("data") {
                    data.deep(fields, "");
                    self.crumb_url(fields);
                }
            }
        }

        if let Some(fields) = root.get_mut("user").and_then(|u| u.get_mut("data")) {
            data.of_user().deep(fields, "");
        }

        if let Some(Value::Object(tags)) = root.get_mut("tags") {
            data.tags(tags);
        }

        let transaction = root.get("transaction").and_then(Value::as_str).map(str::to_owned);
        if let Some(Value::Object(request)) = root.get_mut("request") {
            self.request(request, transaction.as_deref().unwrap_or_default());
        }

        if let Some(extra) = root.get_mut("extra") {
            data.deep(extra, "");
        }

        if let Some(Value::Object(contexts)) = root.get_mut("contexts") {
            for (name, context) in contexts.iter_mut() {
                let Value::Object(context) = context else {
                    continue;
                };
                let mut removed = Vec::new();
                let data = data.under(name);
                let has_state = context.contains_key(STATE);
                for (key, value) in context.iter_mut() {
                    let typed_id = name == "trace" && matches!(key.as_str(), "trace_id" | "span_id" | "parent_span_id");
                    if typed_id {
                        continue;
                    }
                    let not_string = TYPED_NOT_STRING.contains(&(name.as_str(), key.as_str()));
                    if not_string && data.is_secret(key) {
                        removed.push(key.clone());
                    } else {
                        data.entry(key, value, name, has_state);
                    }
                }
                for key in removed {
                    context.shift_remove(&key);
                }
                data.hide_names(context);
            }
            data.hide_names(contexts);
        }

        if data.hides_emails {
            hide_emails_in_names(root);
        }
    }

    fn frames(&self, stacktrace: &mut Value) {
        let data = self.rules(Place::Data);
        if let Some(frames) = stacktrace.get_mut("frames").and_then(Value::as_array_mut) {
            for frame in frames {
                if let Some(vars) = frame.get_mut("vars") {
                    data.deep(vars, "");
                }
            }
        }
    }

    /// `transaction` can be the template of the route.
    fn request(&self, request: &mut Map<String, Value>, transaction: &str) {
        let input = self.rules(Place::Input);
        if let Some(Value::Object(headers)) = request.get_mut("headers") {
            for (name, value) in headers.iter_mut() {
                let lower = name.to_ascii_lowercase();
                if self.defaults && SENSITIVE_HEADERS.contains(&lower.as_str()) {
                    filter_text(value);
                } else {
                    input.entry(name, value, "", false);
                    if URL_HEADERS.contains(&lower.as_str())
                        && let Value::String(url) = value
                        && let Cow::Owned(scrubbed) = self.url(url, "")
                    {
                        *url = scrubbed;
                    }
                }
            }
            input.hide_names(headers);
        }
        if self.defaults
            && let Some(Value::Object(cookies)) = request.get_mut("cookies")
        {
            for (name, value) in cookies.iter_mut() {
                let is_note = name == NOTE_KEY && value.as_str().and_then(note_count).is_some();
                if !is_note {
                    filter_text(value);
                }
            }
            input.hide_names(cookies);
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
            Some(value) => input.deep(value, ""),
            None => {}
        }
        if let Some(value) = request.get_mut("env") {
            input.deep(value, "");
        }
        if let Some(Value::String(query)) = request.get_mut("query_string")
            && let Cow::Owned(scrubbed) = self.query_string(query)
        {
            *query = scrubbed;
        }
        if let Some(Value::String(url)) = request.get_mut("url")
            && let Cow::Owned(scrubbed) = self.url(url, transaction)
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
    /// cut, gets `json::keys` and then rules 5 and 4. A body that parses also
    /// gets these rules on its keys, and rule 4 on its numbers.
    fn body_string(&self, body: &str, form: bool) -> Option<String> {
        let input = self.rules(Place::Input);
        let trimmed = body.trim_start();
        if trimmed.starts_with(['{', '[']) && !trimmed.starts_with(FILTERED) {
            if let Ok(mut value) = serde_json::from_str::<Value>(body) {
                input.deep(&mut value, "");
                if self.defaults {
                    self.keys_and_numbers(&mut value, "");
                }
                let json = serde_json::to_string(&value).ok()?;
                // The body can have each line of a private key in its own
                // string.
                return if self.defaults && json.contains("PRIVATE KEY") {
                    Some(text::private_keys(&json).into_owned())
                } else {
                    Some(json)
                };
            }
            return match text::replace(json::keys(body, "", true, 0, input), |body| input.text(body, "")) {
                Cow::Owned(scrubbed) => Some(scrubbed),
                Cow::Borrowed(_) => None,
            };
        }
        if form || is_pairs(body) {
            return match self.query_string(body) {
                Cow::Owned(scrubbed) => Some(scrubbed),
                Cow::Borrowed(_) => None,
            };
        }
        match input.text(body, "") {
            Cow::Owned(scrubbed) => Some(scrubbed),
            Cow::Borrowed(_) => None,
        }
    }

    /// Applies the text rules to each key and rule 4 to each number of JSON
    /// text that is a body. So a token as a key does not stay. `parent` is the
    /// key that has the value.
    fn keys_and_numbers(&self, value: &mut Value, parent: &str) {
        let input = self.rules(Place::Input);
        match value {
            Value::Object(map) => {
                for (key, value) in map.iter_mut() {
                    self.keys_and_numbers(value, key);
                }
                rename_keys(map, |key| input.text(key, ""));
            }
            Value::Array(items) => {
                for item in items {
                    self.keys_and_numbers(item, parent);
                }
            }
            Value::Number(number) => {
                let is_phone = keys::is_phone_id(parent);
                if matches!(cards::filter_cards(&number.to_string(), is_phone, false), Cow::Owned(_)) {
                    *value = Value::String(FILTERED.into());
                }
            }
            _ => {}
        }
    }

    /// Applies the `query_string` rules to the query of a URL. With the
    /// default rules, rule 6 applies to the part before the query: the
    /// login of the user info, the parameters of the route with a secret name
    /// and the token-like path parts become `[Filtered]`, and rule 5 and rule 4
    /// apply to each path part. The rules also apply to a fragment with a path or
    /// with parameters. A URL that does not change is not copied.
    ///
    /// `transaction` can be the template of the route.
    fn url<'a>(&self, url: &'a str, transaction: &str) -> Cow<'a, str> {
        let query = url.find('?').map_or(url.len(), |at| at + 1);
        text::replace(self.long_password(url, query), |url| self.url_parts(url, transaction))
    }

    /// The parts of a URL before and after its first `#`.
    fn url_parts<'a>(&self, url: &'a str, transaction: &str) -> Cow<'a, str> {
        let Some((rest, fragment)) = url.split_once('#') else {
            return self.path_and_query(url, transaction);
        };
        let (scrubbed, new_fragment) = (self.path_and_query(rest, transaction), self.fragment(fragment));
        if matches!((&scrubbed, &new_fragment), (Cow::Borrowed(_), Cow::Borrowed(_))) {
            return Cow::Borrowed(url);
        }
        Cow::Owned(format!("{scrubbed}#{new_fragment}"))
    }

    /// A URL with no fragment, or a fragment with a path. The two have the same
    /// rules. `url` does not call itself for a fragment, so a text with many
    /// `#` does not fill the stack.
    fn path_and_query<'a>(&self, url: &'a str, transaction: &str) -> Cow<'a, str> {
        let (path, query) = match url.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (url, None),
        };
        let new_path = if self.defaults {
            self.path(path, transaction)
        } else {
            Cow::Borrowed(path)
        };
        let Some(query) = query else {
            return new_path;
        };
        let query = self.query_string(query);
        if matches!((&new_path, &query), (Cow::Borrowed(_), Cow::Borrowed(_))) {
            return Cow::Borrowed(url);
        }
        Cow::Owned(format!("{new_path}?{query}"))
    }

    /// The path of a URL with its scheme and its host.
    fn path<'a>(&self, url: &'a str, transaction: &str) -> Cow<'a, str> {
        let input = self.rules(Place::Input);
        let (host, path) = url.split_at(text::path_start(url));
        let is_secret = |name: &str, before: &str, value: &str| {
            input.has_project_word(name) || keys::is_secret_part(name, before, value, input.rule(name, before))
        };
        let parts = route::parts(transaction, path, is_secret);
        let is_filtered = |(part, value): (&Part, &str)| *part == Part::Secret && !fields::is_plain_text(value);
        let mut url = Cow::Borrowed(url);
        if parts.iter().zip(path.split('/')).any(is_filtered) {
            let values: Vec<&str> = parts
                .iter()
                .zip(path.split('/'))
                .map(|(part, value)| if is_filtered((part, value)) { FILTERED } else { value })
                .collect();
            url = Cow::Owned(format!("{host}{}", values.join("/")));
        }
        let is_usual = |index: usize| parts.get(index) == Some(&Part::Usual);
        text::replace(url, |url| {
            text::url_path(url, input, is_usual, &|part| input.text(part, "").into_owned())
        })
    }

    /// The fragment of a URL. It can have a route of the page (`#/reset?token=x`)
    /// or parameters (`#access_token=x`).
    fn fragment<'a>(&self, fragment: &'a str) -> Cow<'a, str> {
        if !self.defaults {
            return Cow::Borrowed(fragment);
        }
        if fragment.contains('?') || fragment.starts_with(['/', '!']) {
            self.path_and_query(fragment, "")
        } else if fragment.contains('=') {
            self.query_string(fragment)
        } else {
            self.rules(Place::Input).text(fragment, "")
        }
    }

    /// Applies the `request.url` rules to `data.url` of a fetch, xhr, or
    /// http breadcrumb, and the `query_string` rules to `data["http.query"]`.
    fn crumb_url(&self, data: &mut Value) {
        if let Some(Value::String(url)) = data.get_mut("url")
            && let Cow::Owned(scrubbed) = self.url(url, "")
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

    /// Filters a password that has `&` or `#` and then an `@`: `password=a&b#c@db.test`. The pairs
    /// start at the index. The password goes to the end of the part with the last `@`.
    fn long_password<'a>(&self, text: &'a str, start: usize) -> Cow<'a, str> {
        let Some(last) = text.rfind('@').filter(|_| self.defaults) else {
            return Cow::Borrowed(text);
        };
        let input = self.rules(Place::Input);
        let mut index = start;
        for pair in text.get(start..).unwrap_or_default().split('&') {
            let end = index + pair.len();
            if let Some((name, value)) = pair.split_once('=')
                && keys::is_password(name)
                && !fields::is_plain_text(value)
            {
                let name = form_urlencoded::parse(name.as_bytes()).next();
                if name.is_some_and(|(name, _)| input.is_secret_pair(&name, value)) {
                    let is_long = last > end || value.contains('#');
                    let value = end - value.len();
                    if !is_long || last < value {
                        break;
                    }
                    let rest = text.get(last..).unwrap_or_default();
                    let rest = rest.find(['&', '#']).and_then(|at| rest.get(at..)).unwrap_or_default();
                    let before = text.get(..value).unwrap_or_default();
                    return Cow::Owned(format!("{before}{FILTERED}{rest}"));
                }
            }
            index = end + 1;
        }
        Cow::Borrowed(text)
    }

    /// Applies rule 3 to the keys and rule 4 to the values of `k=v` pairs
    /// joined by `&`. A query that does not change is not copied.
    fn query_string<'a>(&self, query: &'a str) -> Cow<'a, str> {
        text::replace(self.long_password(query, 0), |query| self.pairs(query))
    }

    /// The pairs of a query, one by one.
    fn pairs<'a>(&self, query: &'a str) -> Cow<'a, str> {
        let input = self.rules(Place::Input);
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
            if input.hides_emails
                && let Cow::Owned(name) = text::emails(key)
            {
                changed = true;
                scrubbed.push_str(&name);
            } else {
                scrubbed.push_str(key);
            }
            let stays = fields::is_plain_text(value.unwrap_or_default()) && !input.has_project_word(&decoded_key);
            if !stays && input.is_secret_pair(&decoded_key, value.unwrap_or_default()) {
                changed |= value != Some(FILTERED);
                scrubbed.push('=');
                scrubbed.push_str(FILTERED);
            } else if let Some(value) = value {
                let text = input.text(value, "");
                scrubbed.push('=');
                if matches!(text, Cow::Owned(_)) {
                    changed = true;
                    scrubbed.push_str(&text);
                } else if self.defaults && self.encoded_secret(value) {
                    // For example `Bearer%20abc.def-123456`: the decoded
                    // value has a token.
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
    /// decode, for example the login of a URL. The rules of `text` find it.
    fn encoded_secret(&self, value: &str) -> bool {
        if !value.contains(['%', '+']) {
            return false;
        }
        let decoded: String = form_urlencoded::parse(format!("={value}").as_bytes())
            .next()
            .map(|(_, decoded)| decoded.into_owned())
            .unwrap_or_default();
        decoded != value && matches!(self.rules(Place::Input).text(&decoded, ""), Cow::Owned(_))
    }
}

/// The key that is next to `code` in the answer of an OAuth server.
const STATE: &str = "state";

/// The rules of a project for one place of an event.
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool tells its own fact about the value"
)]
struct Rules<'a> {
    scrubber: &'a Scrubber,
    place: Place,
    /// An email address becomes `[Filtered]`.
    hides_emails: bool,
    /// The value is in an answer or in an error, for example in `response`. There, `code` is the
    /// cause.
    in_answer: bool,
    /// The value is in an object such as `session`, at each depth.
    in_session: bool,
    /// The value is in `user.data`. The app gives it on purpose.
    of_user: bool,
}

impl Rules<'_> {
    /// The same rules for the parameters of a query or a form.
    fn of_input(self) -> Self {
        Self {
            place: Place::Input,
            ..self
        }
    }

    /// The rules for `user.data`: a phone number with `+` is not a card number.
    fn of_user(self) -> Self {
        Self { of_user: true, ..self }
    }

    /// The rules for the value of the object with this name.
    fn under(self, name: &str) -> Self {
        Self {
            in_answer: keys::answers(name).unwrap_or(self.in_answer),
            in_session: self.in_session || keys::is_holder(name),
            ..self
        }
    }

    /// Filters the email addresses in the names of the keys. No value goes away.
    fn hide_names(self, map: &mut Map<String, Value>) {
        if self.hides_emails {
            rename_keys(map, text::emails);
        }
    }

    /// Applies rule 3 to the keys and rule 4 to the strings, at all depths.
    ///
    /// The walk is recursive. The normalization cuts each free-form value at
    /// `MAX_DEPTH` levels, and a body string that the scrubber parses comes
    /// from `serde_json`, which refuses more than 128 levels. So the depth
    /// has a limit, and the stack cannot overflow.
    ///
    /// `parent` is the key that has the value. An array gives its own key to
    /// its items.
    fn deep(self, value: &mut Value, parent: &str) {
        match value {
            Value::Object(map) => {
                let is_oauth =
                    self.place == Place::Data && fields::OAUTH_NAMES.iter().any(|name| map.contains_key(*name));
                let has_state = map.contains_key(STATE);
                for (key, value) in map.iter_mut() {
                    if is_oauth && keys::is_code(key) {
                        self.of_input().entry(key, value, parent, has_state);
                    } else {
                        self.entry(key, value, parent, has_state);
                    }
                }
                self.hide_names(map);
            }
            Value::Array(items) => {
                for item in items {
                    self.deep(item, parent);
                }
            }
            Value::String(text) => {
                if let Cow::Owned(scrubbed) = self.text(text, parent) {
                    *text = scrubbed;
                }
            }
            _ => {}
        }
    }

    /// Applies the rules to a key with its value. `has_state` is true when the object has `STATE`.
    fn entry(self, key: &str, value: &mut Value, parent: &str, has_state: bool) {
        let rule = match self.rule(key, parent) {
            Secret::Unclear if Facts::of(key, parent, has_state).holds_secret(value) => Secret::Yes,
            Secret::Unclear => Secret::No,
            rule => rule,
        };
        let is_walked = rule == Secret::No || (rule == Secret::NotObject && value.is_object());
        if is_walked {
            // A list in PHP can be an object with the keys `0`, `1` and more.
            let is_list = key.bytes().all(|byte| byte.is_ascii_digit());
            // Each item gets the name of its parent, so a long name is an empty text.
            let parent = match key {
                _ if is_list => parent,
                key if key.len() > MAX_PARENT => "",
                key => key,
            };
            let has_fields = match &*value {
                Value::Object(_) | Value::Array(_) => true,
                // JSON text.
                Value::String(text) => text.contains('{'),
                _ => false,
            };
            if has_fields {
                self.under(parent).deep(value, parent);
            } else {
                self.deep(value, parent);
            }
        } else if !is_plain(value) || self.has_project_word(key) {
            *value = Value::String(FILTERED.into());
        }
    }

    /// The rules for the tags. An email address in a tag always stays, because
    /// the search and the filters of the issues read it.
    fn tags(self, tags: &mut Map<String, Value>) {
        let rules = Self {
            hides_emails: false,
            ..self
        };
        for (key, value) in tags.iter_mut() {
            rules.entry(key, value, "", false);
        }
    }

    /// Rule 3 for a key. `parent` is the key of the object that has this key,
    /// or an empty text.
    ///
    /// A key word of the project wins over the allow list, and the allow list
    /// wins over the default rules.
    fn rule(self, key: &str, parent: &str) -> Secret {
        if self.has_project_word(key) {
            return Secret::Yes;
        }
        if !self.scrubber.defaults {
            return Secret::No;
        }
        let mut rule = keys::rule(key, parent, self.place);
        if self.in_session && self.place != Place::Hash && keys::is_session_secret(key) {
            rule = Secret::Yes;
        }
        if rule == Secret::Unclear && self.in_answer && keys::is_code(key) {
            return Secret::No;
        }
        if rule != Secret::No && self.scrubber.allowed.contains(&exact_key(key)) {
            return Secret::No;
        }
        rule
    }

    /// Rule 3 for a key in a text. The rules do not look at the fields of an
    /// object that is not JSON.
    fn text_rule(self, key: &str) -> Secret {
        match self.rule(key, "") {
            Secret::NotObject => Secret::Yes,
            rule => rule,
        }
    }

    fn is_secret(self, key: &str) -> bool {
        self.rule(key, "") != Secret::No
    }

    /// `is_secret` for a key with its value.
    fn is_secret_pair(self, key: &str, value: &str) -> bool {
        match self.rule(key, "") {
            Secret::Unclear => Facts::of(key, "", false).is_secret_text(value),
            rule => rule != Secret::No,
        }
    }

    /// True when the key has a key word of the project. Such a key has no value
    /// that stays.
    fn has_project_word(self, key: &str) -> bool {
        keys::has_word(key, &self.scrubber.words)
    }

    /// True when the key ends with a word such as `password`, or with a key
    /// word of the project.
    fn is_strong(self, key: &str) -> bool {
        keys::is_strong(key, &self.scrubber.words)
    }

    /// True when the key is sensitive and contains a word such as `password`.
    fn has_strong(self, key: &str) -> bool {
        keys::has_strong(key, &self.scrubber.words) && matches!(self.text_rule(key), Secret::Yes | Secret::Unclear)
    }

    fn text_value(self, value: &mut Value) {
        if let Value::String(text) = value
            && let Cow::Owned(scrubbed) = self.text(text, "")
        {
            *text = scrubbed;
        }
    }

    /// Applies rule 5, rule 4 and the project patterns to one string. `parent`
    /// is the key that has the string.
    fn text<'t>(self, text: &'t str, parent: &str) -> Cow<'t, str> {
        let mut result = if self.scrubber.defaults {
            let is_query = self.place == Place::Data
                && text.contains('=')
                && keys::is_request(parent)
                && is_pairs(text)
                && (keys::is_input(parent) || self.has_secret_code(text, parent));
            let rules = if is_query { self.of_input() } else { self };
            text::values(text, parent, rules)
        } else {
            Cow::Borrowed(text)
        };
        for pattern in &self.scrubber.patterns {
            if pattern.is_match(&result) {
                result = Cow::Owned(pattern.replace_all(&result, FILTERED).into_owned());
            }
        }
        result
    }

    /// True when a `code` in the pairs of a query is a code of one use.
    fn has_secret_code(self, text: &str, parent: &str) -> bool {
        !self.in_answer
            && text
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .any(|(key, value)| keys::is_code(key) && Facts::of(key, parent, false).is_secret_text(value))
    }
}

/// True for a message or a rule of a validation, and for a list of them.
fn is_message(value: &Value) -> bool {
    match value {
        Value::String(text) => keys::is_message(text) || keys::is_short_message(text),
        Value::Array(items) => !items.is_empty() && items.iter().all(is_message),
        _ => false,
    }
}

/// Filters the email addresses in the names that the app gives to an event, to an error and to a
/// breadcrumb. `[Filtered]` can be longer than an address, so each name keeps its maximum length.
fn hide_emails_in_names(event: &mut Map<String, Value>) {
    let hide = |value: &mut Value, max: usize| {
        if let Value::String(text) = value
            && let Cow::Owned(hidden) = text::emails(text)
        {
            *text = cut(&hidden, max);
        }
    };
    for (name, max) in [
        ("transaction", MAX_TRANSACTION_CHARS),
        ("logger", MAX_LOGGER_CHARS),
        ("server_name", MAX_SERVER_NAME_CHARS),
    ] {
        if let Some(value) = event.get_mut(name) {
            hide(value, max);
        }
    }
    let exceptions = event
        .get_mut("exception")
        .and_then(|list| list.get_mut("values"))
        .and_then(Value::as_array_mut);
    for exception in exceptions.into_iter().flatten() {
        if let Some(value) = exception.get_mut("type") {
            hide(value, MAX_EXCEPTION_TYPE_CHARS);
        }
    }
    let crumbs = event.get_mut("breadcrumbs").and_then(Value::as_array_mut);
    for crumb in crumbs.into_iter().flatten() {
        if let Some(value) = crumb.get_mut("category") {
            hide(value, MAX_BREADCRUMB_CATEGORY_CHARS);
        }
    }
}

/// Gives a new name to each key that `rename` changes. The order stays. If two keys get the same
/// name, the second one becomes `[Filtered] 2`, so no value goes away.
fn rename_keys(map: &mut Map<String, Value>, rename: impl Fn(&str) -> Cow<'_, str>) {
    let is_new = |key: &str| matches!(rename(key), Cow::Owned(_));
    if !map.keys().any(|key| is_new(key)) {
        return;
    }
    let mut used: HashSet<String> = map.keys().filter(|key| !is_new(key)).cloned().collect();
    let mut counts: HashMap<String, usize> = HashMap::new();
    *map = std::mem::take(map)
        .into_iter()
        .map(|(key, value)| {
            let Cow::Owned(name) = rename(&key) else {
                return (key, value);
            };
            let count = counts.entry(name.clone()).or_insert(1);
            let mut unique = name.clone();
            while !used.insert(unique.clone()) {
                *count += 1;
                unique = format!("{name} {count}");
            }
            (unique, value)
        })
        .collect();
}

/// True for a value that is never a secret: `null`, `true`, `false` and an
/// empty value.
fn is_plain(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) => true,
        Value::Number(_) => false,
        Value::String(text) => fields::is_plain_text(text),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
    }
}

/// Filters the value of a cookie or of a header with a login. Only an empty
/// text stays.
fn filter_text(value: &mut Value) {
    if value.as_str() != Some("") {
        *value = Value::String(FILTERED.into());
    }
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

/// True when the text is `k=v` pairs joined by `&`: each part has `=`, and
/// each key is not empty and has no white space.
fn is_pairs(text: &str) -> bool {
    !text.is_empty()
        && text.split('&').all(|pair| {
            pair.split_once('=')
                .is_some_and(|(key, _)| !key.is_empty() && !key.contains(char::is_whitespace))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        // An email address tells who has the error.
        assert_eq!(scrubbed["request"]["data"]["user"]["email"], "ana@example.com");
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
    fn the_user_and_the_transaction_stay() {
        // Grouping and search need these values. docs/event-model.md
        // records this decision. An address in a tag also stays with the switch.
        let raw = event(json!({
            "transaction": "/reset-password/a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8",
            "tags": {"session": "abc", "api_key": "k", "customer": "ana@example.com"},
            "user": {"id": "token-42", "email": "ana@example.com"},
        }));

        let scrubber = Scrubber::defaults().with_hidden_emails(true);
        let scrubbed = serde_json::to_value(scrubber.scrub(raw).unwrap()).unwrap();

        assert_eq!(
            scrubbed["transaction"],
            "/reset-password/a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8"
        );
        assert_eq!(scrubbed["tags"]["session"], FILTERED);
        assert_eq!(scrubbed["tags"]["api_key"], FILTERED);
        assert_eq!(scrubbed["tags"]["customer"], "ana@example.com");
        assert_eq!(scrubbed["user"]["id"], "token-42");
        assert_eq!(scrubbed["user"]["email"], "ana@example.com");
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

        for (hide, expected) in [
            (false, "email=ana%40example.com&password=[Filtered]"),
            (true, "email=[Filtered]&password=[Filtered]"),
        ] {
            let scrubber = Scrubber::defaults().with_hidden_emails(hide);
            let scrubbed = serde_json::to_value(scrubber.scrub(raw.clone()).unwrap()).unwrap();
            assert_eq!(scrubbed["request"]["data"], expected);
        }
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
        let input = scrubber.rules(Place::Input);
        // Substring words.
        for key in ["x_signature", "jwt", "Bearer-Token", "PHPSESSID", "SENTRY_DSN"] {
            assert!(input.is_secret(key), "{key}");
        }
        // Whole part words, split at `_`, `.`, `[` and `]`.
        for key in ["sig", "otp_code", "user.pin", "user[sid]", "X-Sig"] {
            assert!(input.is_secret(key), "{key}");
        }
        for key in ["design", "footprint", "spinner", "inside", "signal", "opinion"] {
            assert!(!input.is_secret(key), "{key}");
        }
        // The whole key or its last part only.
        for key in ["code", "Key", "user[code]", "redis.key", "params[key]"] {
            assert!(input.is_secret(key), "{key}");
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
            assert!(!input.is_secret(key), "{key}");
        }
        // With the defaults off, the SDK words do not apply.
        assert!(!Scrubber::new(false, None).rules(Place::Input).is_secret("otp"));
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
        assert_eq!(scrubbed["extra"]["user"]["key"], "k");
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
            "SQLSTATE[23000]: Duplicate entry 'ana@example.com' for key 'users_email_unique'"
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
    fn a_url_with_many_fragments_does_not_fill_the_stack() {
        let scrubber = Scrubber::defaults();
        let url = format!("https://a.test/{}?token=hunter2", "#/a".repeat(100_000));
        let scrubbed = scrubber.url(&url, "");
        assert!(scrubbed.ends_with("?token=[Filtered]"));
    }

    #[test]
    fn a_url_with_nothing_to_filter_is_not_copied() {
        let scrubber = Scrubber::defaults();
        for url in [
            "https://shop.example.com/checkout/77?page=2#top",
            "/orders/0f9c3b52-7a1e-4d3c-9b8a-1c2d3e4f5a6b",
            "https://example.com",
        ] {
            assert!(matches!(scrubber.url(url, ""), Cow::Borrowed(_)), "{url}");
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
        assert_eq!(scrubbed["contexts"]["client"]["cookie_enabled"], true);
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
            user_agent: None,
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
            r#"{"user": "ana", "password" : "[Filtered]", "auth": {"token": "[Filtered]", "n": [1, "}"]}, "api_key": "[Filtered]", "card": "[Filtered]", "client_secret": "[Filtered]""#
        );
    }

    #[test]
    fn json_text_with_no_sensitive_key_is_not_copied() {
        let scrubber = Scrubber::defaults();
        let keys = |text| json::keys(text, "", true, 0, scrubber.rules(Place::Input));
        assert!(matches!(keys(r#"{"a": "b", "c": [1, 2"#), Cow::Borrowed(_)));
        assert_eq!(keys(r#"{"password": 1}"#), r#"{"password": "[Filtered]"}"#);
        assert_eq!(keys(r#"{"token":"#), r#"{"token":"[Filtered]""#);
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
