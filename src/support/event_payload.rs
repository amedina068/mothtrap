//! The codec of `events.payload`: the normalized event as JSON, compressed with gzip. The Rust
//! ingest writes the column with the same format. `docs/event-model.md` describes the JSON.

use std::fmt;
use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use ingest_core::client::{self, Client};
use ingest_core::limits::MAX_TAGS;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// The most values of the free data of one event that a read builds. Each object, list, text,
/// number and boolean is one value. The free data is the data under [`FREE_KEYS`]. One value costs
/// up to 1 KB of memory for each read, so a stored event of 1 MiB with 500,000 numbers used about
/// 200 MB. A large real event, with 120 frames, their local variables and 100 breadcrumbs, has about
/// 7,000 values of free data.
pub const MAX_VALUES: usize = 50_000;

/// The keys of the event model that hold data with no fixed shape. The rest of an event is the
/// exceptions, the frames with their source lines and the breadcrumbs. The ingest limits their
/// number (`ingest_core::limits`), so a read builds all of them.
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
/// [`MAX_VALUES`] values. The first number that makes the free data fit applies.
const ITEM_CAPS: [usize; 8] = [10_000, 1_000, 250, 100, 30, 10, 3, 1];

/// The most items of one list outside the free data. It is more than each limit of the ingest, so
/// only a damaged payload reaches it.
const STRUCTURE_ITEMS: usize = 1_000;

/// The key of the note in an object that does not show each of its items.
const NOTE_KEY: &str = "[not shown]";

#[derive(Debug, thiserror::Error)]
pub enum PayloadError {
    #[error("The event payload is not gzip data.")]
    NotGzip,
    #[error("The event payload is not valid gzip data.")]
    BadGzip,
    #[error("The event payload is not valid JSON.")]
    BadJson,
    #[error("The event payload is not a JSON object.")]
    NotAnObject,
}

/// The event from the bytes of `events.payload`, with at most [`MAX_VALUES`] values of free data.
pub fn decode(bytes: &[u8]) -> Result<Map<String, Value>, PayloadError> {
    decode_with_omitted(bytes).map(|(event, _)| event)
}

/// [`decode`], and the number of values that the event does not show. The number is 0 for each
/// event with at most [`MAX_VALUES`] values of free data. In a larger event, a list or an object
/// that does not show each item has a note with the number of the other items. The stored event does
/// not change.
pub fn decode_with_omitted(bytes: &[u8]) -> Result<(Map<String, Value>, usize), PayloadError> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Err(PayloadError::NotGzip);
    }

    let mut json = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut json)
        .map_err(|_| PayloadError::BadGzip)?;

    match read_values(&json).map_err(|_| PayloadError::BadJson)? {
        (Value::Object(mut event), omitted) => {
            let more_tags = event.get_mut("tags").map_or(0, cap_tags);
            Ok((event, omitted + more_tags))
        }
        _ => Err(PayloadError::NotAnObject),
    }
}

/// Keeps the first `MAX_TAGS` tags with a note, and returns the number of the other tags. An event
/// that the ingest stored before the limit can have thousands of tags.
fn cap_tags(tags: &mut Value) -> usize {
    let Some(tags) = tags.as_object_mut().filter(|tags| tags.len() > MAX_TAGS) else {
        return 0;
    };

    // `read_values` can have put its own note here, for the tags that it did not build.
    let not_built = tags
        .shift_remove(NOTE_KEY)
        .and_then(|note| note.as_str()?.split(' ').next()?.parse().ok())
        .unwrap_or(0);
    let all = std::mem::take(tags);
    let more = all.len().saturating_sub(MAX_TAGS);
    *tags = all.into_iter().take(MAX_TAGS).collect();
    if more + not_built > 0 {
        tags.insert(NOTE_KEY.to_owned(), note(more + not_built));
    }

    more
}

/// The value of the JSON text, and the number of values that it does not have.
fn read_values(json: &[u8]) -> serde_json::Result<(Value, usize)> {
    // A value has 2 bytes or more, so a short text cannot have too many of them.
    if json.len() <= 2 * MAX_VALUES {
        return Ok((serde_json::from_slice(json)?, 0));
    }

    // The count builds nothing.
    let count = |cap: usize| -> serde_json::Result<usize> { walk(json, cap, false).map(|(_, values)| values) };
    let all = count(usize::MAX)?;
    if all <= MAX_VALUES {
        return Ok((serde_json::from_slice(json)?, 0));
    }

    let mut cap = 0;
    for next in ITEM_CAPS {
        cap = next;
        if count(cap)? <= MAX_VALUES {
            break;
        }
    }
    let (value, shown) = walk(json, cap, true)?;

    Ok((value, all.saturating_sub(shown)))
}

/// Reads the JSON text with at most `cap` items in each list and object of the free data. Returns
/// the value, or `null` when `keep` is false, and the number of values of free data that it read.
fn walk(json: &[u8], cap: usize, keep: bool) -> serde_json::Result<(Value, usize)> {
    let mut values = 0;
    let mut deserializer = serde_json::Deserializer::from_slice(json);
    let value = Capped {
        cap,
        keep,
        free: false,
        values: &mut values,
    }
    .deserialize(&mut deserializer)?;
    deserializer.end()?;

    Ok((value, values))
}

/// The reader of one value of [`walk`].
struct Capped<'a> {
    cap: usize,
    keep: bool,
    /// The value is in the free data.
    free: bool,
    values: &'a mut usize,
}

impl Capped<'_> {
    /// The reader of an item of this value.
    fn item(&mut self, free: bool) -> Capped<'_> {
        Capped {
            cap: self.cap,
            keep: self.keep,
            free,
            values: self.values,
        }
    }

    fn scalar(&self, value: impl FnOnce() -> Value) -> Value {
        if self.keep { value() } else { Value::Null }
    }

    fn most_items(&self) -> usize {
        if self.free { self.cap } else { STRUCTURE_ITEMS }
    }
}

fn note(more: usize) -> Value {
    Value::String(format!("{more} more items are not shown"))
}

impl<'de> DeserializeSeed<'de> for Capped<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        if self.free {
            *self.values += 1;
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
        if self.keep && more > 0 {
            items.push(note(more));
        }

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
        while object.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {
            more += 1;
        }
        if self.keep && more > 0 {
            items.insert(NOTE_KEY.to_owned(), note(more));
        }

        Ok(Value::Object(items))
    }
}

/// `message.formatted` of the event: the log message after the parameters are put in.
pub fn formatted_message(event: &Map<String, Value>) -> Option<&Value> {
    event.get("message").and_then(|message| message.get("formatted"))
}

/// The one-line text of the event: `Type: value` of the exception that the app raised last, with
/// no empty part, or else the log message. The MCP `list-events` tool shows it.
pub fn summary(event: &Map<String, Value>) -> Option<String> {
    let exceptions = event
        .get("exception")
        .and_then(|exception| exception.get("values"))
        .and_then(Value::as_array);

    if let Some(last) = exceptions.and_then(|values| values.last()) {
        let text = |key: &str| last.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let joined = format!("{}: {}", text("type"), text("value"));
        let trimmed = joined.trim_matches([':', ' ']);

        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }

    formatted_message(event).and_then(Value::as_str).map(str::to_owned)
}

/// The bytes to write into `events.payload`, with gzip level 6 as the ingest writes them.
pub fn encode(event: &Value) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::new(6));
    encoder
        .write_all(json(event).as_bytes())
        .expect("writing to memory succeeds");
    encoder.finish().expect("writing to memory succeeds")
}

/// The JSON text of the event, before compression. `events.payload_size` is its length in bytes.
pub fn json(event: &Value) -> String {
    serde_json::to_string(event).expect("a JSON value always serializes")
}

/// The columns of `events` with the names of the client. They are also the keys of `issue_clients`.
pub const CLIENT_KEYS: [&str; 3] = ["browser", "os", "device"];

/// The browser, the system and the device in the `User-Agent` header of the request of the event.
pub fn client(payload: &Map<String, Value>) -> Client {
    let headers = payload.get("request").and_then(|request| request.get("headers"));
    headers
        .and_then(Value::as_object)
        .and_then(|headers| headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("user-agent")))
        .and_then(|(_, value)| value.as_str())
        .map(client::parse)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{MAX_VALUES, decode, decode_with_omitted, encode, summary};

    fn values(value: &Value) -> usize {
        1 + match value {
            Value::Array(items) => items.iter().map(values).sum(),
            Value::Object(items) => items.values().map(values).sum(),
            _ => 0,
        }
    }

    /// An event with `extra.v` = the JSON value, and 250 frames and 100 breadcrumbs.
    fn large(value: &Value) -> Value {
        let frames: Vec<Value> = (0..250).map(|n| json!({ "function": format!("f{n}") })).collect();
        let breadcrumbs: Vec<Value> = (0..100).map(|n| json!({ "message": format!("m{n}") })).collect();

        json!({
            "exception": { "values": [{ "type": "E", "stacktrace": { "frames": frames } }] },
            "breadcrumbs": breadcrumbs,
            "extra": { "v": value, "after": "kept" },
            "sdk": { "name": "mothtrap.test" },
        })
    }

    /// Each shape of a large event of 1 MiB gives at most `MAX_VALUES` values and the notes. The
    /// frames, the breadcrumbs and the other sections stay.
    #[test]
    fn a_read_builds_a_bounded_number_of_values() {
        let shapes = [
            ("numbers", json!(vec![1; 400_000])),
            ("empty objects", json!(vec![json!({}); 250_000])),
            ("one-key objects", json!(vec![json!({ "": 1 }); 100_000])),
            ("lists of one", json!(vec![json!([1]); 200_000])),
            (
                "many keys",
                Value::Object((0..80_000).map(|n| (format!("k{n}"), json!(1))).collect()),
            ),
            // Many lists that are each under the first number of items.
            ("lists of lists", json!(vec![vec![1; 1_000]; 400])),
            (
                "deep lists",
                (0..9).fold(json!(1), |inner, _| {
                    json!([inner.clone(), inner.clone(), inner.clone(), inner])
                }),
            ),
        ];

        for (name, value) in shapes {
            let event = large(&value);
            let (read, omitted) = decode_with_omitted(&encode(&event)).expect("the event");
            let read = Value::Object(read);

            assert!(omitted > 0, "{name}");
            assert!(
                values(&read) <= MAX_VALUES + MAX_VALUES / 4,
                "{name}: {}",
                values(&read)
            );
            assert_eq!(read["exception"], event["exception"], "{name}");
            assert_eq!(read["breadcrumbs"], event["breadcrumbs"], "{name}");
            assert_eq!(read["extra"]["after"], "kept", "{name}");
            assert_eq!(read["sdk"], event["sdk"], "{name}");
        }
    }

    /// The limit counts values, not bytes, and only the free data. An event with long texts, with
    /// `MAX_VALUES` values of free data, or with each frame that the ingest permits, is complete.
    #[test]
    fn an_event_at_the_limit_is_complete() {
        // `extra`, `v`, `after`, `sdk` and `sdk.name` are 5 values of free data.
        let exact = large(&json!(vec![1; MAX_VALUES - 5]));
        let texts = large(&json!(vec!["t".repeat(1_000); 900]));
        let frame = json!({ "function": "f", "lineno": 1, "pre_context": ["a", "b", "c", "d", "e"] });
        let exception = json!({ "type": "E", "stacktrace": { "frames": vec![frame; 250] } });
        let frames = json!({ "exception": { "values": vec![exception; 10] } });

        for event in [exact, texts, frames] {
            let (read, omitted) = decode_with_omitted(&encode(&event)).expect("the event");

            assert_eq!(omitted, 0);
            assert_eq!(Value::Object(read), event);
        }

        let (_, omitted) = decode_with_omitted(&encode(&large(&json!(vec![1; MAX_VALUES - 4])))).expect("the event");
        assert!(omitted > 0);
    }

    #[test]
    fn a_cut_list_and_a_cut_object_say_how_many_items_they_do_not_show() {
        let object: Map<String, Value> = (0..20_000).map(|n| (format!("k{n}"), json!(1))).collect();
        let event = json!({ "extra": { "list": vec![1; 60_000], "object": object } });

        let read = Value::Object(decode(&encode(&event)).expect("the event"));

        assert_eq!(read["extra"]["list"].as_array().map(Vec::len), Some(10_001));
        assert_eq!(read["extra"]["list"][10_000], "50000 more items are not shown");
        assert_eq!(read["extra"]["object"]["[not shown]"], "10000 more items are not shown");
        assert_eq!(read["extra"]["object"]["k9999"], 1);
    }

    fn event(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    #[test]
    fn the_summary_is_the_last_exception_or_the_message() {
        let chained = event(json!({"exception": {"values": [
            {"type": "PDOException", "value": "gone away"},
            {"type": "QueryException", "value": "SQLSTATE[HY000]"},
        ]}}));
        assert_eq!(summary(&chained).as_deref(), Some("QueryException: SQLSTATE[HY000]"));

        let no_value = event(json!({"exception": {"values": [{"type": "TypeError"}]}}));
        assert_eq!(summary(&no_value).as_deref(), Some("TypeError"));

        let empty = event(json!({"exception": {"values": [{}]}, "message": {"formatted": "x"}}));
        assert_eq!(summary(&empty), None);

        let log = event(json!({"message": {"formatted": "Disk is 91% full"}}));
        assert_eq!(summary(&log).as_deref(), Some("Disk is 91% full"));
        assert_eq!(summary(&Map::new()), None);
    }

    /// The tests of the codec on the shared fixtures. They moved here from
    /// `crates/ingest-core`, which had a second codec that nothing used.
    mod fixtures {
        use std::fs;
        use std::path::{Path, PathBuf};

        use ingest_core::model::Event;
        use serde_json::Value;

        use super::super::{PayloadError, decode, encode, json};

        fn fixtures(folder: &str) -> PathBuf {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(folder)
        }

        fn events() -> Vec<(String, Value)> {
            let mut events: Vec<(String, Value)> = fs::read_dir(fixtures("events"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
                .map(|path| {
                    let name = path.file_name().unwrap().to_string_lossy().into_owned();
                    (name, serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap())
                })
                .collect();
            events.sort_by(|a, b| a.0.cmp(&b.0));
            events
        }

        fn message_only() -> Event {
            serde_json::from_str(&fs::read_to_string(fixtures("events").join("message-only.json")).unwrap()).unwrap()
        }

        fn decode_event(bytes: &[u8]) -> Event {
            serde_json::from_value(Value::Object(decode(bytes).unwrap())).unwrap()
        }

        #[test]
        fn each_fixture_survives_the_codec() {
            let events = events();
            assert!(events.len() >= 8);
            for (name, event) in events {
                let bytes = encode(&event);
                assert_eq!(bytes.get(..2), Some(&[0x1f, 0x8b][..]), "{name} is not gzip");
                assert_eq!(Value::Object(decode(&bytes).unwrap()), event, "{name}");
                // `events.payload_size` is the size of the JSON before compression.
                assert_eq!(json(&event).len(), serde_json::to_vec(&event).unwrap().len(), "{name}");
            }
        }

        #[test]
        fn decode_reads_the_payload_that_php_wrote() {
            let bytes = fs::read(fixtures("payload").join("message-only.v0.2.0.json.gz")).unwrap();
            assert_eq!(decode_event(&bytes), message_only());
        }

        #[test]
        fn the_committed_rust_payload_is_current() {
            let bytes = fs::read(fixtures("payload").join("message-only.rust.json.gz")).unwrap();
            assert_eq!(decode_event(&bytes), message_only());
        }

        /// Writes `tests/fixtures/payload/message-only.rust.json.gz`. Run it with
        /// `cargo test --lib -- --ignored write_the_rust_golden_payload` after a change to the codec.
        #[test]
        #[ignore = "it writes the golden payload"]
        fn write_the_rust_golden_payload() {
            let event = serde_json::to_value(message_only()).unwrap();
            fs::write(fixtures("payload").join("message-only.rust.json.gz"), encode(&event)).unwrap();
        }

        #[test]
        fn decode_refuses_bytes_that_are_not_gzip() {
            assert!(matches!(
                decode(br#"{"event_id": "not compressed"}"#),
                Err(PayloadError::NotGzip)
            ));
        }
    }
}
