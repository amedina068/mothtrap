//! The limit for the free data of one event: at most [`MAX_VALUES`] values. The free data is the
//! data with no fixed shape. Each object, list, text, number and boolean in it is one value.
//!
//! The browser key of a project is public, and 500,000 numbers of 1 MiB compress to 1 KB. So a small
//! upload can make the worker and each read of the event do much work. The ingest applies the limit
//! at the end of the normalization ([`limit`]), before the scrubber. An event that the server stored
//! before this limit gets it at each read ([`read`]). The two use the same rule and the same notes:
//!
//! - Each list and each object keeps its first items. The first number of `ITEM_CAPS` that makes the
//!   free data fit applies to all of them.
//! - A list or an object that lost items has a note with their number ([`note`]).

use std::collections::BTreeMap;
use std::fmt;

use serde::de::value::{MapDeserializer, SeqDeserializer};
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Error, Map, Value};

use crate::model::{Event, Object, StringMap};
use crate::normalize::mothtrap::SERVER_CONTEXT;

/// The most values of the free data of one event, with the notes. One value costs up to 1 KB of
/// memory for each read. A large real event, with 120 frames, their local variables and 100
/// breadcrumbs, has about 7,000 values of free data.
pub const MAX_VALUES: usize = 50_000;

/// The keys of the event model that hold data with no fixed shape. The rest of an event is the
/// exceptions, the frames with their source lines and the breadcrumbs. The ingest limits their
/// number (`limits`), so a read builds all of them.
const FREE_KEYS: [&str; 12] = [
    "extra",
    "contexts",
    "user",
    "request",
    "tags",
    "modules",
    "vars",
    "data",
    "params",
    "fingerprint",
    "sdk",
    "debug_meta",
];

/// The most items of one list or object of the free data, in an event with more than
/// [`MAX_VALUES`] values. The first number that makes the free data fit applies. With 0, a list or
/// an object is only a note, so the last number always fits.
const ITEM_CAPS: [usize; 9] = [10_000, 1_000, 250, 100, 30, 10, 3, 1, 0];

/// The most items of one list outside the free data. It is more than each limit of the ingest, so
/// only a damaged payload reaches it.
const STRUCTURE_ITEMS: usize = 1_000;

/// The names of contexts that an event keeps, also with a smaller cap. The server reads some of
/// them, for example the job of a queue.
const KEPT_CONTEXTS: usize = 100;

/// The key of the note in an object that does not have each of its items.
pub const NOTE_KEY: &str = "[not shown]";

/// The end of a note.
const NOTE_END: &str = " more items are not shown";

/// The keys that tell about the other keys of their object. An object that loses items keeps them,
/// because a rule of the scrubber or the parser of the user agent reads them.
const TELLING_KEYS: [&str; 5] = ["state", "grant_type", "redirect_uri", "code_verifier", "user-agent"];

/// The header with the type of the body. The headers of a request keep it with each cap, also with 0:
/// a body that is a text stays, and the scrubber reads its type here. The headers can have 2,048 forms
/// of this name in uppercase and lowercase at most, so the last cap still fits.
const BODY_TYPE: &str = "content-type";

/// The note for the items that a list or an object does not have.
pub fn note(more: usize) -> Value {
    Value::String(format!("{more}{NOTE_END}"))
}

/// The number of a note, or `None` for another text.
pub fn note_count(text: &str) -> Option<usize> {
    let count = text.strip_suffix(NOTE_END)?;
    let is_number = count.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| count.parse().ok()).flatten()
}

/// The value of the JSON text of an event, with at most [`MAX_VALUES`] values of free data, and the
/// number of values that it does not have.
///
/// # Errors
///
/// Returns the error of the parser when the text is not JSON.
pub fn read(json: &[u8]) -> serde_json::Result<(Value, usize)> {
    // A value has 2 bytes or more, so a short text cannot have too many of them.
    if json.len() <= 2 * MAX_VALUES {
        return Ok((serde_json::from_slice(json)?, 0));
    }

    let walk = |cap: usize, keep: bool| -> serde_json::Result<(Value, Count)> {
        let mut count = Count::default();
        let mut deserializer = serde_json::Deserializer::from_slice(json);
        let value = Capped {
            cap,
            keep,
            free: false,
            count: &mut count,
        }
        .deserialize(&mut deserializer)?;
        deserializer.end()?;
        Ok((value, count))
    };

    // The count builds nothing.
    let all = walk(usize::MAX, false)?.1.values;
    if all <= MAX_VALUES {
        return Ok((serde_json::from_slice(json)?, 0));
    }
    let cap = fitting_cap(MAX_VALUES, |cap| walk(cap, false).map(|(_, count)| count))?;
    let (value, count) = walk(cap, true)?;

    Ok((value, all.saturating_sub(count.values)))
}

/// Applies the limit to a normalized event, and returns the number of values that the event lost.
/// An event with at most [`MAX_VALUES`] values of free data does not change. A read then has nothing
/// more to cut.
///
/// The parts that the grouping reads do not change: the fingerprint, the messages, the exceptions
/// and the frames. The tags and the SDK have their own limits.
pub fn limit(event: &mut Event) -> usize {
    limit_to(event, MAX_VALUES)
}

fn limit_to(event: &mut Event, max: usize) -> usize {
    let mut all = 0;
    parts(event, &mut |part| all += part.values());
    let most = max - other_values(event).min(max / 2);
    if all <= most {
        return 0;
    }

    let count = |cap: usize| {
        let mut count = Count::default();
        parts(event, &mut |part| part.count(cap, &mut count));
        Ok::<Count, Error>(count)
    };
    let cap = fitting_cap(most, count).unwrap_or_default();
    let mut count = Count::default();
    parts(event, &mut |part| part.cut(cap, &mut count));

    all.saturating_sub(count.values)
}

/// The values that a read counts and that [`limit`] does not cut. The hash needs each part of the
/// fingerprint, so an event can have more of them than the limit.
fn other_values(event: &Event) -> usize {
    // The fields with a type, for example the URL of the request and the name of the browser.
    const TYPED: usize = 100;

    let sdk = event.sdk.as_ref().map_or(0, |sdk| {
        let integrations = sdk.integrations.as_ref().map_or(0, Vec::len);
        // A package has a name and a version.
        integrations + 3 * sdk.packages.as_ref().map_or(0, Vec::len)
    });
    let fingerprint = event.fingerprint.as_ref().map_or(0, Vec::len);
    let tags = event.tags.as_ref().map_or(0, StringMap::len);
    // An image has a type, a file and a debug id.
    let images = event.debug_meta.as_ref().map_or(0, |meta| 4 * meta.images.len());

    TYPED + sdk + fingerprint + tags + images
}

/// One field of the event with free data.
enum Part<'a> {
    Object(&'a mut Object),
    List(&'a mut Vec<Value>),
    Value(&'a mut Value),
    Texts(&'a mut StringMap),
    /// The headers of the request.
    Headers(&'a mut StringMap),
    Contexts(&'a mut BTreeMap<String, Object>),
}

/// Calls `each` with each field of the event that has free data.
fn parts(event: &mut Event, each: &mut impl FnMut(Part<'_>)) {
    let mut object = |object: &mut Option<Object>| {
        if let Some(object) = object {
            each(Part::Object(object));
        }
    };
    object(&mut event.extra);
    if let Some(user) = &mut event.user {
        object(&mut user.data);
    }
    for crumb in event.breadcrumbs.iter_mut().flatten() {
        object(&mut crumb.data);
    }
    for exception in event.exception.iter_mut().flat_map(|list| &mut list.values) {
        if let Some(mechanism) = &mut exception.mechanism {
            object(&mut mechanism.data);
        }
    }
    for frame in event.frames_mut() {
        object(&mut frame.vars);
    }
    if let Some(contexts) = &mut event.contexts {
        let named = [&mut contexts.os, &mut contexts.runtime, &mut contexts.browser];
        for context in named.into_iter().flatten() {
            each(Part::Object(&mut context.other));
        }
        if let Some(device) = &mut contexts.device {
            each(Part::Object(&mut device.other));
        }
        if let Some(trace) = &mut contexts.trace {
            each(Part::Object(&mut trace.other));
            if let Some(data) = &mut trace.data {
                each(Part::Object(data));
            }
        }
        each(Part::Contexts(&mut contexts.other));
    }
    if let Some(params) = event.message.as_mut().and_then(|message| message.params.as_mut()) {
        each(Part::List(params));
    }
    if let Some(request) = &mut event.request {
        if let Some(headers) = &mut request.headers {
            each(Part::Headers(headers));
        }
        let texts = [&mut request.cookies, &mut request.env];
        for texts in texts.into_iter().flatten() {
            each(Part::Texts(texts));
        }
        if let Some(data) = &mut request.data {
            each(Part::Value(data));
        }
    }
    if let Some(modules) = &mut event.modules {
        each(Part::Texts(modules));
    }
}

impl Part<'_> {
    /// The number of values.
    fn values(&self) -> usize {
        match self {
            Self::Object(object) => object_values(object),
            Self::List(list) => 1 + list.iter().map(values).sum::<usize>(),
            Self::Value(value) => values(value),
            Self::Texts(texts) | Self::Headers(texts) => 1 + texts.len(),
            Self::Contexts(contexts) => 1 + contexts.values().map(object_values).sum::<usize>(),
        }
    }

    /// Adds the numbers that the field has with this cap.
    fn count(&self, cap: usize, count: &mut Count) {
        if let Self::Contexts(contexts) = self {
            count.values += 1;
            for context in contexts.values().take(cap.max(KEPT_CONTEXTS)) {
                capped(context, cap, false, count);
            }
            count.notes += 2 * usize::from(contexts.len() > cap.max(KEPT_CONTEXTS));
        } else {
            self.with_cap(cap, false, count);
        }
    }

    /// Cuts the field.
    fn cut(self, cap: usize, count: &mut Count) {
        let value = match self {
            Self::Contexts(contexts) => return cut_contexts(contexts, cap, count),
            _ => self.with_cap(cap, true, count),
        };
        match (self, value) {
            (Self::Object(object), Value::Object(value)) => *object = value,
            (Self::List(list), Value::Array(value)) => *list = value,
            (Self::Value(old), value) => *old = value,
            (Self::Texts(texts), Value::Object(value)) => *texts = string_map(value).collect(),
            (Self::Headers(headers), Value::Object(value)) => {
                headers.retain(|name, _| is_body_type(name));
                headers.extend(string_map(value));
            }
            _ => {}
        }
    }

    fn with_cap(&self, cap: usize, keep: bool, count: &mut Count) -> Value {
        match self {
            Self::Object(object) => capped(&**object, cap, keep, count),
            Self::List(list) => capped(SeqDeserializer::new(list.iter()), cap, keep, count),
            Self::Value(value) => capped(&**value, cap, keep, count),
            Self::Texts(texts) => {
                let texts = texts.iter().map(|(key, text)| (key.as_str(), text.as_str()));
                capped(MapDeserializer::new(texts), cap, keep, count)
            }
            Self::Headers(headers) => {
                let others = headers.iter().filter(|(name, _)| !is_body_type(name));
                let others: Vec<(&str, &str)> = others.map(|(name, text)| (name.as_str(), text.as_str())).collect();
                count.values += headers.len() - others.len();
                capped(MapDeserializer::new(others.into_iter()), cap, keep, count)
            }
            Self::Contexts(_) => Value::Null,
        }
    }
}

fn is_body_type(name: &str) -> bool {
    name.eq_ignore_ascii_case(BODY_TYPE)
}

/// The texts of an object.
fn string_map(object: Object) -> impl Iterator<Item = (String, String)> {
    object.into_iter().filter_map(|(key, value)| match value {
        Value::String(text) => Some((key, text)),
        _ => None,
    })
}

/// Cuts each context. A context is an object, so the note for the other contexts is an object too.
fn cut_contexts(contexts: &mut BTreeMap<String, Object>, cap: usize, count: &mut Count) {
    let server = contexts.remove(SERVER_CONTEXT);
    let all = std::mem::take(contexts);
    let more = all.len().saturating_sub(cap.max(KEPT_CONTEXTS));
    count.values += 1;
    for (name, context) in all.into_iter().take(cap.max(KEPT_CONTEXTS)) {
        if let Value::Object(context) = capped(&context, cap, true, count) {
            contexts.insert(name, context);
        }
    }
    if more > 0 {
        let note = Map::from_iter([(NOTE_KEY.to_owned(), note(more))]);
        contexts.insert(NOTE_KEY.to_owned(), note);
    }
    if let Some(server) = server {
        count.values += object_values(&server);
        contexts.insert(SERVER_CONTEXT.to_owned(), server);
    }
}

fn values(value: &Value) -> usize {
    match value {
        Value::Object(object) => object_values(object),
        Value::Array(list) => 1 + list.iter().map(values).sum::<usize>(),
        _ => 1,
    }
}

fn object_values(object: &Object) -> usize {
    1 + object.values().map(values).sum::<usize>()
}

/// What an event has after a cut.
#[derive(Clone, Copy, Default)]
struct Count {
    /// The values of free data, with no notes.
    values: usize,
    notes: usize,
}

/// The first number of [`ITEM_CAPS`] with at most `most` values and notes.
fn fitting_cap<E>(most: usize, mut count: impl FnMut(usize) -> Result<Count, E>) -> Result<usize, E> {
    for cap in ITEM_CAPS {
        let count = count(cap)?;
        if count.values + count.notes <= most {
            return Ok(cap);
        }
    }
    Ok(0)
}

/// Free data with at most `cap` items in each list and object. A value in memory has no JSON errors.
fn capped<'de>(data: impl Deserializer<'de, Error = Error>, cap: usize, keep: bool, count: &mut Count) -> Value {
    let reader = Capped {
        cap,
        keep,
        free: true,
        count,
    };
    reader.deserialize(data).unwrap_or_default()
}

/// The reader of one value, with at most `cap` items in each list and object of the free data. With
/// no `keep`, it only counts, and each value is `null`.
struct Capped<'a> {
    cap: usize,
    keep: bool,
    /// The value is in the free data.
    free: bool,
    count: &'a mut Count,
}

impl Capped<'_> {
    /// The reader of an item of this value.
    fn item(&mut self, free: bool) -> Capped<'_> {
        Capped {
            cap: self.cap,
            keep: self.keep,
            free,
            count: self.count,
        }
    }

    fn scalar(&self, value: impl FnOnce() -> Value) -> Value {
        if self.keep { value() } else { Value::Null }
    }

    fn most_items(&self) -> usize {
        if self.free { self.cap } else { STRUCTURE_ITEMS }
    }

    /// The note for the other items of a list or an object.
    fn note(&mut self, more: usize) -> Option<Value> {
        if more == 0 {
            return None;
        }
        self.count.notes += usize::from(self.free);
        self.keep.then(|| note(more))
    }
}

impl<'de> DeserializeSeed<'de> for Capped<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        if self.free {
            self.count.values += 1;
        }

        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Capped<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(self.scalar(|| Value::Bool(value)))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(self.scalar(|| Value::from(value)))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(self.scalar(|| Value::from(value)))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(self.scalar(|| Value::from(value)))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(self.scalar(|| Value::from(value)))
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut list: A) -> Result<Value, A::Error> {
        let (most, free) = (self.most_items(), self.free);
        let mut items = Vec::new();
        let mut read = 0;
        while read < most {
            let Some(item) = list.next_element_seed(self.item(free))? else {
                return Ok(Value::Array(items));
            };
            if self.keep {
                items.push(item);
            }
            read += 1;
        }

        let mut more = 0;
        while list.next_element::<IgnoredAny>()?.is_some() {
            more += 1;
        }
        items.extend(self.note(more));

        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut object: A) -> Result<Value, A::Error> {
        let most = self.most_items();
        let mut items = Map::new();
        let mut read = 0;
        while read < most {
            let Some(key) = object.next_key::<String>()? else {
                return Ok(Value::Object(items));
            };
            let free = self.free || FREE_KEYS.contains(&key.as_str());
            let item = object.next_value_seed(self.item(free))?;
            if self.keep {
                items.insert(key, item);
            }
            read += 1;
        }

        let mut more = 0;
        while let Some(telling) = object.next_key_seed(TellingKey)? {
            // With the cap 0, this object has no other key, and they tell only about its other keys.
            let Some(key) = telling.filter(|_| self.free && self.cap > 0) else {
                object.next_value::<IgnoredAny>()?;
                more += 1;
                continue;
            };
            let mut item = self.item(true);
            item.cap = 0;
            let item = object.next_value_seed(item)?;
            if self.keep {
                items.insert(key, item);
            }
        }
        if let Some(note) = self.note(more) {
            items.insert(NOTE_KEY.to_owned(), note);
        }

        Ok(Value::Object(items))
    }
}

/// Reads the name of a key. It copies only a name of [`TELLING_KEYS`].
struct TellingKey;

impl<'de> DeserializeSeed<'de> for TellingKey {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl Visitor<'_> for TellingKey {
    type Value = Option<String>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a key")
    }

    fn visit_str<E>(self, key: &str) -> Result<Self::Value, E> {
        let is_telling = TELLING_KEYS.iter().any(|telling| key.eq_ignore_ascii_case(telling));
        Ok(is_telling.then(|| key.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{BODY_TYPE, MAX_VALUES, NOTE_KEY, limit_to, note, note_count, parts, read};
    use crate::model::{Event, FILTERED};
    use crate::scrub::Scrubber;

    /// About 4 seconds in a debug build. For a change of the rules, use 10,000 in a release build.
    const RANDOM_EVENTS: usize = 60;

    fn event(field: &str, data: &Value) -> Event {
        let mut event = json!({
            "event_id": "f0e1d2c3-b4a5-4968-8776-655443322110",
            "timestamp": "2026-12-24T10:40:00.000000Z",
            "received_at": "2026-12-24T10:40:00.120000Z",
            "platform": "php",
            "level": "error",
            "source": { "protocol": "rustybar", "endpoint": "batch" },
        });
        event[field] = data.clone();
        serde_json::from_value(event).expect("an event")
    }

    /// Fails when the cut event shows a value that the complete event hides.
    fn assert_hides(full: &Value, cut: &Value, name: &str) {
        match (full, cut) {
            (_, Value::String(text)) if text == FILTERED || note_count(text).is_some() => {}
            (Value::Object(full), Value::Object(cut)) => {
                for (key, value) in cut.iter().filter(|(key, _)| *key != NOTE_KEY) {
                    assert_hides(&full[key], value, name);
                }
            }
            (Value::Array(full), Value::Array(cut)) => {
                for (full, cut) in full.iter().zip(cut) {
                    assert_hides(full, cut, name);
                }
            }
            _ => assert_eq!(full, cut, "{name}"),
        }
    }

    /// Adds items to each object and list, before and after its own items.
    fn with_more(value: &Value, items: usize, before: bool) -> Value {
        match value {
            Value::Object(map) => {
                let own = map
                    .iter()
                    .map(|(key, value)| (key.clone(), with_more(value, items, before)));
                let more = (0..items).map(|n| (format!("more{n}"), json!(n)));
                let map: Map<String, Value> = if before {
                    more.chain(own).collect()
                } else {
                    own.chain(more).collect()
                };
                Value::Object(map)
            }
            Value::Array(list) => {
                let own = list.iter().map(|value| with_more(value, items, before));
                let more = (0..items).map(|_| json!("ok"));
                Value::Array(if before {
                    more.chain(own).collect()
                } else {
                    own.chain(more).collect()
                })
            }
            other => other.clone(),
        }
    }

    /// The scrubber hides the same secrets in an event that lost values. Each case that the server
    /// and the SDKs share gets more items, and then different limits.
    #[test]
    fn a_cut_event_shows_no_value_that_the_complete_event_hides() {
        let cases = include_str!("../../../tests/fixtures/scrub/filter-cases.json");
        let cases: Vec<Value> = serde_json::from_str(cases).expect("the cases");
        let scrubber = Scrubber::defaults();
        let scrub = |event: Event| serde_json::to_value(scrubber.scrub(event).expect("an event")).expect("JSON");
        let mut cuts = 0;
        for case in cases {
            let (name, input) = (case["name"].as_str().expect("a name"), &case["input"]);
            for (items, before) in [(0, false), (5, false), (5, true), (40, false), (40, true)] {
                let input = with_more(input, items, before);
                let data = match case["place"].as_str().expect("a place") {
                    "extra" => ("extra", input),
                    "context" => ("contexts", json!({ "app": input })),
                    "user.data" => ("user", json!({ "data": input })),
                    "request.data" => ("request", json!({ "data": input })),
                    _ => continue,
                };
                let full = scrub(event(data.0, &data.1));
                for max in [4, 10, 30, 100, 300] {
                    let mut cut = event(data.0, &data.1);
                    cuts += usize::from(limit_to(&mut cut, max) > 0);
                    assert_hides(&full, &scrub(cut), name);
                }
            }
        }
        assert!(cuts > 1_000, "{cuts}");
    }

    /// A random number generator with no dependency (xorshift).
    struct Random(u64);

    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 >> 33).expect("31 bits") % end
        }

        fn of<'a>(&mut self, items: &[&'a str]) -> &'a str {
            items[self.below(items.len())]
        }

        fn key(&mut self) -> String {
            const KEYS: [&str; 34] = [
                "code",
                "state",
                "grant_type",
                "code_verifier",
                "redirect_uri",
                "password",
                "password_error",
                "secret_error",
                "pin_error",
                "otp_error",
                "password_errors",
                "token",
                "tokens",
                "token_ttl",
                "token_type",
                "password_policy",
                "password_type",
                "password_updated_at",
                "session",
                "session_store",
                "auth",
                "key",
                "key_ids",
                "payload",
                "response",
                "errors",
                "input",
                "driver",
                "id",
                "0",
                "1",
                "first",
                "user name",
                "Content-Type",
            ];
            match self.below(12) {
                // Longer than each limit of the key rules.
                0 => format!("{}{}", self.of(&KEYS), "_x".repeat([30, 40, 130, 600][self.below(4)])),
                1 => format!("other{}", self.below(50)),
                _ => self.of(&KEYS).to_owned(),
            }
        }

        fn scalar(&mut self) -> Value {
            const TEXTS: [&str; 16] = [
                "ok",
                "first",
                "letmeinplease",
                "Zq91xTb7Lm44Rt29Kc83",
                "The password is too short.",
                "invalid",
                "required",
                "redis",
                "2026-12-24",
                "123456",
                "ana@example.com",
                "code=a1b2c3&state=5",
                "password=hunter2",
                r#"{"password_error":{"a":"letmeinplease"}}"#,
                "App.Auth.Hasher",
                "",
            ];
            match self.below(6) {
                0 => json!(self.below(2_000)),
                1 => json!(self.below(2) == 0),
                _ => json!(self.of(&TEXTS)),
            }
        }

        /// Only the lowest levels are long, so an event stays small.
        fn items(&mut self, depth: usize) -> usize {
            [1, 2, 3, 14, 40][self.below(if depth < 2 { 5 } else { 3 })]
        }

        fn value(&mut self, depth: usize) -> Value {
            let items = self.items(depth);
            match self.below(if depth == 0 { 1 } else { 4 }) {
                0 => self.scalar(),
                1 => Value::Array((0..items).map(|_| self.value(depth - 1)).collect()),
                _ => self.object(depth - 1),
            }
        }

        fn object(&mut self, depth: usize) -> Value {
            let items = self.items(depth);
            // Sometimes, most values are equal, so only one item tells that the object is a secret.
            let equal = (self.below(2) == 0).then(|| self.scalar());
            let object: Map<String, Value> = (0..items)
                .map(|n| match &equal {
                    Some(value) if n > 0 && self.below(6) > 0 => (format!("f{n}"), value.clone()),
                    _ => (self.key(), self.value(depth)),
                })
                .collect();
            Value::Object(object)
        }

        fn texts(&mut self) -> Value {
            let items = [1, 4, 40][self.below(3)];
            let mut texts: Map<String, Value> = (0..items)
                .map(|_| (self.key(), json!(self.scalar().as_str().unwrap_or("5"))))
                .collect();
            if self.below(2) == 0 {
                texts.remove("Content-Type");
                texts.insert("content-type".into(), json!("application/x-www-form-urlencoded"));
            }
            Value::Object(texts)
        }

        /// The fields of an event with free data in all places.
        fn fields(&mut self) -> Vec<(&'static str, Value)> {
            const BODIES: [&str; 5] = [
                "user name=1&pass%77ord=CanaryZq91xx&x&code=7003593",
                "a b&token=Zq91xTb7Lm44Rt29Kc83",
                "code=7003593",
                r#"{"password_error":{"first":"letmeinplease"}}"#,
                "The payment failed",
            ];
            let body = if self.below(2) == 0 {
                json!(self.of(&BODIES))
            } else {
                self.value(3)
            };
            let trace = json!({ "trace_id": "0af7651916cd43dd8448eb211c80319c", "data": self.object(2) });
            let mut contexts = json!({ "app": self.object(3), "session": self.object(2), "trace": trace });
            for name in ["device", "os", "trace"] {
                let Value::Object(mut more) = self.object(2) else {
                    continue;
                };
                more.extend(contexts[name].as_object().cloned().unwrap_or_default());
                // This field of the model is a boolean.
                more.insert("simulator".into(), json!(true));
                contexts[name] = Value::Object(more);
            }
            let crumb = |data: Value| json!({ "timestamp": "2026-12-24T10:39:59.000000Z", "level": "info", "type": "http", "data": data });
            let frames = json!({ "frames": [{ "in_app": true, "vars": self.object(3) }] });
            vec![
                ("extra", self.object(4)),
                ("contexts", contexts),
                ("user", json!({ "data": self.object(3) })),
                (
                    "request",
                    json!({ "headers": self.texts(), "cookies": self.texts(), "env": self.texts(), "data": body }),
                ),
                ("breadcrumbs", json!([crumb(self.object(2)), crumb(self.object(2))])),
                (
                    "exception",
                    json!({ "values": [{ "type": "E", "stacktrace": frames }] }),
                ),
                (
                    "message",
                    json!({ "formatted": "m", "params": [self.value(3), self.value(2)] }),
                ),
            ]
        }
    }

    /// The same rule as in `a_cut_event_shows_no_value_that_the_complete_event_hides`, for random
    /// events with free data in each place, with long keys, and with each cap down to 0.
    #[test]
    fn a_random_cut_shows_no_value_that_the_complete_event_hides() {
        let mut random = Random(88_172_645_463_325_252);
        let scrubber = Scrubber::defaults();
        let scrub = |event: Event| serde_json::to_value(scrubber.scrub(event).expect("an event")).expect("JSON");
        for number in 0..RANDOM_EVENTS {
            let mut fields = random.fields();
            // With fewer fields, one field gets the larger caps too.
            while fields.len() > 1 && random.below(2) == 0 {
                fields.remove(random.below(fields.len()));
            }
            let mut event = event("logger", &json!("random"));
            let mut value = serde_json::to_value(&event).expect("JSON");
            for (name, field) in fields {
                value[name] = field;
            }
            event = serde_json::from_value(value).expect("an event");
            let full = scrub(event.clone());
            for max in [4, 40, 150, 400, 1_000] {
                let mut cut = event.clone();
                limit_to(&mut cut, max);
                assert_hides(&full, &scrub(cut), &format!("event {number}, limit {max}"));
            }
        }
    }

    /// An object under an unclear key is a secret when one of its fields is. The event can have lost
    /// this field, also at a lower level.
    #[test]
    fn a_cut_object_under_an_unclear_key_is_a_secret() {
        let mut fields: Map<String, Value> = (0..12).map(|n| (format!("f{n}"), json!("ok"))).collect();
        fields.shift_insert(0, "first".into(), json!("letmeinplease"));
        fields.insert("zz".into(), json!("Zq91xTb7Lm44Rt29Kc83"));
        for key in ["password_error", "secret_error", "pin_error", "otp_error"] {
            for data in [
                json!(fields),
                json!({ "a": fields }),
                json!([fields]),
                json!({ "a": [fields] }),
            ] {
                let mut cut = event("extra", &json!({ key: data }));
                assert!(limit_to(&mut cut, 24) > 0);
                let cut = Scrubber::defaults().scrub(cut).expect("an event");
                let extra = serde_json::to_string(&cut.extra).expect("JSON");
                assert!(!extra.contains("letmeinplease"), "{key}: {extra}");
            }
        }
    }

    /// A form body is a text, so it stays with each cap. The filter reads its type in the headers.
    #[test]
    fn a_form_body_keeps_its_type_with_the_last_cap() {
        let body = "user name=1&pass%77ord=CanaryZq91xx&x&code=7003593";
        let mut request = json!({ "headers": { "CONTENT-type": "application/x-www-form-urlencoded" }, "data": body });
        for n in 0..40 {
            request["headers"][format!("a{n}")] = json!("1");
        }
        let mut cut = event("request", &request);
        assert!(limit_to(&mut cut, 4) > 0);

        let request = Scrubber::defaults()
            .scrub(cut)
            .expect("an event")
            .request
            .expect("the request");

        let body = request.data.expect("the body").to_string();
        assert!(!body.contains("CanaryZq91xx"), "{body}");
        let headers: Vec<String> = request.headers.expect("the headers").into_keys().collect();
        assert_eq!(headers, ["CONTENT-type", NOTE_KEY]);
    }

    /// The last cap keeps only the notes, so each event fits.
    #[test]
    fn many_small_objects_fit_too() {
        let chain = (0..4).fold(
            json!({ "state": 1, "a": 1 }),
            |inner, _| json!({ "a": inner, "state": 1, "b": 1 }),
        );
        let frames = vec![json!({ "in_app": true, "vars": chain }); 250];
        let exception = json!({ "type": "E", "stacktrace": { "frames": frames } });
        let mut event = event("exception", &json!({ "values": vec![exception; 10] }));

        assert!(limit_to(&mut event, 6_000) > 0);

        let vars = event
            .frames_mut()
            .next()
            .and_then(|frame| frame.vars.clone())
            .expect("the vars");
        assert_eq!(Value::Object(vars), json!({ NOTE_KEY: "3 more items are not shown" }));
    }

    /// The last cap fits also with each form of `Content-Type`, in the headers and in other places.
    #[test]
    fn many_forms_of_the_body_type_fit_too() {
        let names = (0..2_048_u32).map(|form| {
            let mut bit = 0;
            let letters = BODY_TYPE.chars().map(|letter| {
                if letter == '-' {
                    return letter;
                }
                bit += 1;
                if form & (1 << (bit - 1)) == 0 {
                    letter
                } else {
                    letter.to_ascii_uppercase()
                }
            });
            letters.collect::<String>()
        });
        let headers: Map<String, Value> = names.map(|name| (name, json!("text/plain"))).collect();
        assert_eq!(headers.len(), 2_048);
        let few: Map<String, Value> = headers.clone().into_iter().take(30).collect();
        let deep = (0..4).fold(
            json!(few),
            |inner, _| json!({ "a": inner, "Content-Type": 1, "state": 1 }),
        );
        let frames = vec![json!({ "in_app": true, "vars": deep }); 250];
        let exception = json!({ "type": "E", "stacktrace": { "frames": frames } });
        let mut event = event("request", &json!({ "headers": headers }));
        event.exception = serde_json::from_value(json!({ "values": vec![exception; 10] })).expect("the exceptions");

        // `limit` keeps at least the half of its number for the free data.
        assert!(limit_to(&mut event, MAX_VALUES) > 0);
        let json = serde_json::to_vec(&event).expect("JSON");
        assert_eq!(read(&json).expect("the event").1, 0);

        assert!(limit_to(&mut event, 2 * 7_200) > 0);
        let mut values = 0;
        parts(&mut event, &mut |part| values += part.values());
        assert!(values <= 7_200, "{values}");
        let headers = event.request.and_then(|request| request.headers).expect("the headers");
        assert_eq!(headers.len(), 2_048);
    }

    #[test]
    fn a_note_tells_its_number() {
        assert_eq!(note(5), json!("5 more items are not shown"));
        assert_eq!(note_count("390000 more items are not shown"), Some(390_000));
        for text in [
            "more items are not shown",
            " more items are not shown",
            "x5 more items are not shown",
            "5",
        ] {
            assert_eq!(note_count(text), None, "{text}");
        }
    }

    #[test]
    fn a_text_that_is_not_json_is_an_error() {
        assert!(read(b"{").is_err());
        assert!(read("[".repeat(200_000).as_bytes()).is_err());
    }
}
