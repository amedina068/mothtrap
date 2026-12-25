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
const TELLING_KEYS: [&str; 6] = [
    "state",
    "grant_type",
    "redirect_uri",
    "code_verifier",
    "content-type",
    "user-agent",
];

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

    TYPED + sdk + fingerprint + tags
}

/// One field of the event with free data.
enum Part<'a> {
    Object(&'a mut Object),
    List(&'a mut Vec<Value>),
    Value(&'a mut Value),
    Texts(&'a mut StringMap),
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
        let texts = [&mut request.headers, &mut request.cookies, &mut request.env];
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
            Self::Texts(texts) => 1 + texts.len(),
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
            (Self::Texts(texts), Value::Object(value)) => {
                *texts = value
                    .into_iter()
                    .filter_map(|(key, value)| match value {
                        Value::String(text) => Some((key, text)),
                        _ => None,
                    })
                    .collect();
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
            Self::Contexts(_) => Value::Null,
        }
    }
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
            // With the cap 0, the object has no other key that needs them.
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

    use super::{NOTE_KEY, limit_to, note, note_count, read};
    use crate::model::{Event, FILTERED};
    use crate::scrub::Scrubber;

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
