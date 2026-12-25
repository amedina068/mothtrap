//! The normalization of the SDK input into the model of
//! `docs/event-model.md`. `mothtrap` reads an event item of the protocol v1
//! with the helpers of this module.

pub mod mothtrap;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};

use crate::limits::{
    KEEP_OLDEST_FRAMES, MAX_CONTEXT_LINE_CHARS, MAX_CONTEXT_LINES, MAX_CONTEXT_VALUE_CHARS, MAX_DEPTH,
    MAX_FINGERPRINT_PART_CHARS, MAX_FRAMES, MAX_FREE_STRING_CHARS, MAX_PLATFORM_CHARS, MAX_SDK_NAME_CHARS,
    MAX_SDK_PACKAGE_NAME_CHARS, MAX_SDK_VERSION_CHARS, MAX_TAG_KEY_CHARS, MAX_TAG_VALUE_CHARS, MAX_TAGS, MAX_URL_CHARS,
};
use crate::model::{
    Contexts, DeviceContext, Endpoint, Event, Frame, Level, Message, NamedContext, Object, Sdk, SdkPackage, StringMap,
    TraceContext,
};
use crate::time::Time;

/// The facts of the HTTP request that the normalization needs.
#[derive(Debug, Clone)]
pub struct Received {
    /// The id of the event: a lowercase UUID with hyphens. The HTTP handler
    /// sets it, so the response and the database have the same id.
    pub event_id: String,
    /// The time when the server accepted the request.
    pub received_at: Time,
    /// The IP address of the HTTP client.
    pub client_ip: Option<String>,
    /// The `User-Agent` header of the HTTP call, for an event of a browser key. The call of a server
    /// key has the user agent of the SDK, so the handler sets `None`.
    pub user_agent: Option<String>,
    /// The route that received the event.
    pub endpoint: Endpoint,
}

/// Why the normalization refused an input. The worker drops the event.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum NormalizeError {
    /// The `data` of a v1 event item is not a JSON object.
    #[error("the event is not a JSON object")]
    NotAnObject,
}

/// The end of a string that was too long.
const CUT_MARK: &str = "...";
/// A free-form value that is deeper than `MAX_DEPTH`.
pub const TRUNCATED: &str = "[Truncated]";
/// The message of an event with no message and no exception.
pub const UNLABELED: &str = "<unlabeled event>";

/// Cuts a string to `max` characters. A cut string ends with `...`, and its
/// full length is `max`.
pub fn cut(text: &str, max: usize) -> String {
    match cut_end(text, max) {
        None => text.to_owned(),
        Some(end) => {
            let mut cut = String::with_capacity(end + CUT_MARK.len());
            cut.push_str(text.get(..end).unwrap_or_default());
            cut.push_str(CUT_MARK);
            cut
        }
    }
}

/// The same as `cut`, but it changes the string in place and copies
/// nothing.
pub fn cut_owned(mut text: String, max: usize) -> String {
    if let Some(end) = cut_end(&text, max) {
        text.truncate(end);
        text.push_str(CUT_MARK);
    }
    text
}

/// The byte index where `cut` ends the kept text, or `None` when the text
/// has at most `max` characters.
fn cut_end(text: &str, max: usize) -> Option<usize> {
    // A text of at most `max` bytes has at most `max` characters.
    if text.len() <= max {
        return None;
    }
    text.char_indices().nth(max)?;
    let keep = max.saturating_sub(CUT_MARK.len());
    Some(text.char_indices().nth(keep).map_or(text.len(), |(index, _)| index))
}

/// Returns the input with no NUL character in a string value or an object
/// key. A Postgres text column refuses NUL, and one refused event stopped
/// the worker. The body carries NUL as the JSON escape `\u0000`, so the
/// strip runs on the parsed value. An input with no NUL is not copied.
///
/// The walk is recursive. Its depth is the depth of the input. The input
/// must come from `serde_json` parsing, which refuses more than 128 levels,
/// so the depth has that limit. A `Value` built in code with no such limit
/// can make the stack overflow.
pub fn without_nul(raw: &Value) -> Cow<'_, Value> {
    if has_nul(raw) {
        let mut clean = raw.clone();
        strip_nul(&mut clean);
        Cow::Owned(clean)
    } else {
        Cow::Borrowed(raw)
    }
}

fn has_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(has_nul),
        Value::Object(map) => map.iter().any(|(key, value)| key.contains('\0') || has_nul(value)),
        _ => false,
    }
}

fn strip_nul(value: &mut Value) {
    match value {
        Value::String(text) => text.retain(|c| c != '\0'),
        Value::Array(items) => items.iter_mut().for_each(strip_nul),
        Value::Object(map) => {
            if map.keys().any(|key| key.contains('\0')) {
                let old = std::mem::take(map);
                for (key, mut item) in old {
                    strip_nul(&mut item);
                    map.insert(key.replace('\0', ""), item);
                }
            } else {
                map.values_mut().for_each(strip_nul);
            }
        }
        _ => {}
    }
}

/// Reads a scalar value as a string: a string, a number or a boolean.
pub fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// Reads an optional text field and cuts it. An empty string is no value.
pub fn text(value: Option<&Value>, max: usize) -> Option<String> {
    match value? {
        Value::String(text) if text.is_empty() => None,
        Value::String(text) => Some(cut(text, max)),
        other => scalar_string(other).map(|text| cut_owned(text, max)),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a count can come as a float: `as` drops the fraction and saturates a value out of range"
)]
/// Reads a count or a line number: a number that is not negative, or a
/// string of digits. A float loses its fraction.
pub fn unsigned(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number
            .as_u64()
            .or_else(|| number.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Reads a boolean. Any other value is `None`.
pub fn boolean(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(flag) => Some(*flag),
        _ => None,
    }
}

/// Maps a level with the table of "Levels".
pub fn level(value: Option<&Value>) -> Option<Level> {
    let text = match value? {
        Value::String(text) => text.to_ascii_lowercase(),
        _ => return None,
    };
    match text.as_str() {
        "fatal" => Some(Level::Fatal),
        "critical" => Some(Level::Critical),
        "error" => Some(Level::Error),
        "warning" | "warn" => Some(Level::Warning),
        "info" | "log" => Some(Level::Info),
        "debug" => Some(Level::Debug),
        _ => None,
    }
}

/// A platform name: lowercase, `[a-z0-9_.-]`, at most 32 characters.
/// Any other value is `other`.
pub fn platform(value: Option<&Value>) -> String {
    let Some(Value::String(text)) = value else {
        return "other".into();
    };
    let lower = text.to_ascii_lowercase();
    let valid = !lower.is_empty()
        && lower
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'));
    if valid {
        cut_owned(lower, MAX_PLATFORM_CHARS)
    } else {
        "other".into()
    }
}

/// Trims a free-form value: a value deeper than `MAX_DEPTH` becomes
/// `[Truncated]`, and a long string is cut. `depth` is the level of
/// `value`. The values of a free-form object are at level 1.
pub fn free_value(value: &Value, depth: usize) -> Value {
    if depth > MAX_DEPTH {
        return Value::String(TRUNCATED.into());
    }
    match value {
        Value::String(text) => Value::String(cut(text, MAX_FREE_STRING_CHARS)),
        Value::Array(items) => Value::Array(items.iter().map(|v| free_value(v, depth + 1)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, v)| (key.clone(), free_value(v, depth + 1)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Trims a free-form object. An empty object is no value.
pub fn free_object(value: Option<&Value>) -> Option<Object> {
    match value? {
        Value::Object(map) if !map.is_empty() => Some(free_map(map)),
        _ => None,
    }
}

/// Trims each value of a free-form object, as `free_value` does at level 1.
pub fn free_map(map: &Map<String, Value>) -> Object {
    map.iter()
        .map(|(key, value)| (key.clone(), free_value(value, 1)))
        .collect()
}

/// A free-form value at the top of a field, for example `request.data`.
pub fn free_root(value: &Value) -> Option<Value> {
    match value {
        Value::Null => None,
        Value::Object(map) => Some(Value::Object(free_map(map))),
        Value::Array(items) => Some(Value::Array(items.iter().map(|v| free_value(v, 1)).collect())),
        Value::String(text) => Some(Value::String(cut(text, MAX_FREE_STRING_CHARS))),
        other => scalar_string(other).map(Value::String),
    }
}

/// The body of a request (`request.data`). It is the same as `free_root`,
/// but a string body keeps its full length here. The scrubber must read the
/// full string, for example a JSON body of more than 1024 characters. Then
/// `Scrubber::scrub` cuts it to `MAX_FREE_STRING_CHARS`.
pub fn request_body(value: &Value) -> Option<Value> {
    match value {
        Value::String(text) => Some(Value::String(text.clone())),
        other => free_root(other),
    }
}

/// A map of strings. A value that is a scalar becomes a string. A key with
/// `null` is dropped.
pub fn string_map(value: Option<&Value>) -> Option<StringMap> {
    let Value::Object(map) = value? else {
        return None;
    };
    let result: StringMap = map
        .iter()
        .filter_map(|(key, value)| Some((key.clone(), scalar_string(value)?)))
        .collect();
    (!result.is_empty()).then_some(result)
}

/// The default `in_app` rule of "In-app frames".
pub fn default_in_app(abs_path: Option<&str>, filename: Option<&str>) -> bool {
    let Some(path) = abs_path.or(filename) else {
        return true;
    };
    let vendor = ["/vendor/", "/node_modules/", "/site-packages/", "/dist-packages/"]
        .iter()
        .any(|part| path.contains(part));
    let system = path.starts_with("/usr/lib/") || path.starts_with("/usr/local/lib/");
    let internal = path.starts_with('<') || path.starts_with("node:");
    !(vendor || system || internal)
}

/// The default `in_app` rule of "In-app frames" for a frame of an event of
/// `platform`. A frame of a `python` event also gets the rule of the Python
/// library paths.
pub fn default_in_app_for(platform: &str, abs_path: Option<&str>, filename: Option<&str>) -> bool {
    if !default_in_app(abs_path, filename) {
        return false;
    }
    match abs_path.or(filename) {
        Some(path) if platform == "python" => !python_library_path(path),
        _ => true,
    }
}

/// The entry scripts of Laravel, by the end of their path.
const PHP_ENTRY_SCRIPTS: [&str; 3] = ["artisan", "public/index.php", "frankenphp-worker.php"];

/// The entry scripts of Django and of the Python servers.
const PYTHON_ENTRY_SCRIPTS: [&str; 3] = ["manage.py", "wsgi.py", "asgi.py"];

/// True for the code of an entry script that only starts the framework. Such a frame is in each
/// stack, so it tells nothing about the fault. A function of the app in the same file, for example
/// a route in `wsgi.py`, stays a frame of the app.
pub(crate) fn is_entry_script(platform: &str, path: &str, function: Option<&str>) -> bool {
    let function = function.unwrap_or("");
    let is_file = |file: &&str| {
        let folder = path
            .len()
            .checked_sub(file.len() + 1)
            .and_then(|end| path.as_bytes().get(end));
        path == *file || (path.ends_with(*file) && matches!(folder, Some(b'/' | b'\\')))
    };
    match platform {
        // PHP names the frame of a file with the statement that loads it.
        "php" => {
            matches!(function, "" | "require" | "require_once" | "include" | "include_once")
                && PHP_ENTRY_SCRIPTS.iter().any(is_file)
        }
        "python" => PYTHON_ENTRY_SCRIPTS
            .iter()
            .find(|file| is_file(file))
            .is_some_and(|file| matches!(function, "" | "<module>") || (*file == "manage.py" && function == "main")),
        _ => false,
    }
}

/// True for a path of the Python standard library or of an installed
/// package: a `site-packages` or `dist-packages` folder, a `lib/pythonX.Y`
/// folder (pyenv, uv, Homebrew, conda, a virtual environment), a `Lib`
/// folder of a Windows path, or a `<frozen ...>` module.
fn python_library_path(path: &str) -> bool {
    let drive = matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic());
    let windows = drive || path.contains('\\');
    let normal = path.replace('\\', "/");
    let segments: Vec<&str> = normal.split('/').collect();

    let package = segments
        .iter()
        .any(|segment| matches!(*segment, "site-packages" | "dist-packages") || segment.starts_with("<frozen"));
    let library = segments
        .windows(2)
        .any(|pair| matches!(pair, [folder, version] if matches!(*folder, "lib" | "lib64") && python_version_folder(version)));
    let windows_library = windows && segments.contains(&"Lib");
    package || library || windows_library
}

/// True for the name of a version folder, for example `python3.12`, or
/// `python3.13t` of a free-threaded build.
fn python_version_folder(name: &str) -> bool {
    let Some(version) = name.strip_prefix("python") else {
        return false;
    };
    let version = version.strip_suffix('t').unwrap_or(version);
    let Some((major, minor)) = version.split_once('.') else {
        return false;
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    digits(major) && digits(minor)
}

/// Maps the frame objects of a list and keeps at most `MAX_FRAMES`: the
/// oldest 50 and the newest 200. An item that is not an object is skipped.
/// It maps only the frames that it keeps, so a list of many frames costs
/// little.
pub fn map_frames(items: &[Value], frame: impl FnMut(&Map<String, Value>) -> Frame) -> Vec<Frame> {
    let objects = items.iter().filter_map(Value::as_object);
    let count = objects.clone().count();
    if count <= MAX_FRAMES {
        return objects.map(frame).collect();
    }
    let newest = MAX_FRAMES - KEEP_OLDEST_FRAMES;
    objects
        .clone()
        .take(KEEP_OLDEST_FRAMES)
        .chain(objects.skip(count - newest))
        .map(frame)
        .collect()
}

/// Maps the items of a list and keeps the newest `max` values (the last
/// values). It maps from the end and stops at `max` values, so a long list
/// costs little. The values keep their order.
pub fn map_newest<T>(items: &[Value], max: usize, map: impl FnMut(&Value) -> Option<T>) -> Vec<T> {
    let mut kept: Vec<T> = items.iter().rev().filter_map(map).take(max).collect();
    kept.reverse();
    kept
}

/// Reads `pre_context`. It keeps the last 5 lines, the lines nearest to
/// `context_line`, and cuts each line.
pub fn pre_context(value: Option<&Value>) -> Option<Vec<String>> {
    let Value::Array(items) = value? else {
        return None;
    };
    source_lines(items.get(items.len().saturating_sub(MAX_CONTEXT_LINES)..))
}

/// Reads `post_context`. It keeps the first 5 lines, the lines nearest to
/// `context_line`, and cuts each line.
pub fn post_context(value: Option<&Value>) -> Option<Vec<String>> {
    let Value::Array(items) = value? else {
        return None;
    };
    source_lines(items.get(..items.len().min(MAX_CONTEXT_LINES)))
}

/// The lines as strings, each one cut. No line is no value.
fn source_lines(items: Option<&[Value]>) -> Option<Vec<String>> {
    let lines: Vec<String> = items
        .unwrap_or_default()
        .iter()
        .map(|line| cut_owned(scalar_string(line).unwrap_or_default(), MAX_CONTEXT_LINE_CHARS))
        .collect();
    (!lines.is_empty()).then_some(lines)
}

/// Reads `context_line` and cuts it.
pub fn context_line(value: Option<&Value>) -> Option<String> {
    scalar_string(value?).map(|line| cut_owned(line, MAX_CONTEXT_LINE_CHARS))
}

/// Splits a URL into the URL with no query string and no fragment, and the
/// query string.
pub fn split_url(url: &str) -> (String, Option<String>) {
    let without_fragment = url.split('#').next().unwrap_or(url);
    match without_fragment.split_once('?') {
        Some((base, query)) => (base.to_owned(), (!query.is_empty()).then(|| query.to_owned())),
        None => (without_fragment.to_owned(), None),
    }
}

/// Encodes pairs as a form: `key=value` joined with `&`.
pub fn form_encode<'a>(pairs: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    for (key, value) in pairs {
        serializer.append_pair(key, &value);
    }
    serializer.finish()
}

/// Reads a query string value: a string, an object, or a list of pairs.
pub fn query_string(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.trim_start_matches('?').to_owned(),
        Value::Object(map) => form_encode(
            map.iter()
                .filter_map(|(key, value)| Some((key.as_str(), query_value(value)?))),
        ),
        Value::Array(items) => form_encode(items.iter().filter_map(|pair| {
            let pair = pair.as_array()?;
            Some((pair.first()?.as_str()?, query_value(pair.get(1)?)?))
        })),
        _ => return None,
    };
    (!text.is_empty()).then(|| cut_owned(text, MAX_URL_CHARS))
}

fn query_value(value: &Value) -> Option<String> {
    match value {
        Value::Array(items) => Some(items.iter().filter_map(scalar_string).collect::<Vec<_>>().join(",")),
        other => scalar_string(other),
    }
}

/// A lowercase UUID with hyphens from 32 hex characters or a UUID.
pub fn uuid(text: &str) -> Option<String> {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    let hyphens = text.len() - hex.len();
    if hex.len() != 32 || !(hyphens == 0 || hyphens == 4) {
        return None;
    }
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_lowercase();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// The rule for an event with no message and no exception.
pub fn finish(event: &mut Event) {
    if event.message.is_none() && event.exception.is_none() {
        event.message = Some(Message {
            formatted: UNLABELED.into(),
            message: None,
            params: None,
            for_hash: None,
        });
    }
}

/// An HTTP method in uppercase, with letters only.
pub(crate) fn method(value: Option<&Value>) -> Option<String> {
    let method = value?.as_str()?.to_ascii_uppercase();
    let valid = (1..=16).contains(&method.len()) && method.chars().all(|c| c.is_ascii_uppercase());
    valid.then_some(method)
}

/// A map of strings from an object or a list of `[name, value]` pairs. An
/// array value becomes one string joined with `, `, and two values of the
/// same name are joined with `, `.
pub(crate) fn pairs_map(value: &Value) -> Option<StringMap> {
    let mut result = StringMap::new();
    let mut add = |name: &str, value: &Value| {
        let text = match value {
            Value::Array(items) => items.iter().filter_map(scalar_string).collect::<Vec<_>>().join(", "),
            other => match scalar_string(other) {
                Some(text) => text,
                None => return,
            },
        };
        result
            .entry(name.to_owned())
            .and_modify(|existing| {
                existing.push_str(", ");
                existing.push_str(&text);
            })
            .or_insert(text);
    };
    match value {
        Value::Object(map) => {
            for (name, value) in map {
                add(name, value);
            }
        }
        Value::Array(items) => {
            for pair in items {
                if let Some([name, value]) = pair.as_array().map(Vec::as_slice)
                    && let Some(name) = name.as_str()
                {
                    add(name, value);
                }
            }
        }
        _ => return None,
    }
    (!result.is_empty()).then_some(result)
}

pub(crate) fn cookies(value: &Value) -> Option<StringMap> {
    match value {
        Value::String(text) => {
            let map: StringMap = text
                .split(';')
                .filter_map(|part| {
                    let (name, value) = part.split_once('=')?;
                    let name = name.trim();
                    (!name.is_empty()).then(|| (name.to_owned(), value.trim().to_owned()))
                })
                .collect();
            (!map.is_empty()).then_some(map)
        }
        other => pairs_map(other),
    }
}

/// Maps an object of contexts. `os`, `runtime`, `browser`, `device` and
/// `trace` get their typed fields. Each other object is a free context. The
/// names in `skip` and a context that is not an object are dropped.
pub(crate) fn context_map(map: &Map<String, Value>, skip: &[&str]) -> Contexts {
    let mut contexts = Contexts {
        os: None,
        runtime: None,
        browser: None,
        device: None,
        trace: None,
        other: BTreeMap::new(),
    };
    for (name, value) in map {
        let Value::Object(context) = value else {
            continue;
        };
        if skip.contains(&name.as_str()) {
            continue;
        }
        match name.as_str() {
            "os" => contexts.os = Some(named_context(context)),
            "runtime" => contexts.runtime = Some(named_context(context)),
            "browser" => contexts.browser = Some(named_context(context)),
            "device" => contexts.device = Some(device_context(context)),
            "trace" => contexts.trace = Some(trace_context(context)),
            _ => {
                contexts.other.insert(name.clone(), free_map(context));
            }
        }
    }
    contexts
}

/// True when the contexts have no context.
pub(crate) fn is_empty(contexts: &Contexts) -> bool {
    contexts.os.is_none()
        && contexts.runtime.is_none()
        && contexts.browser.is_none()
        && contexts.device.is_none()
        && contexts.trace.is_none()
        && contexts.other.is_empty()
}

/// The keys of a context that are not typed fields, as a free-form object.
fn rest(context: &Map<String, Value>, typed: &[&str]) -> Map<String, Value> {
    let rest: Map<String, Value> = context
        .iter()
        .filter(|(key, _)| !typed.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    free_map(&rest)
}

pub(crate) fn named_context(context: &Map<String, Value>) -> NamedContext {
    NamedContext {
        name: text(context.get("name"), MAX_CONTEXT_VALUE_CHARS),
        version: text(context.get("version"), MAX_CONTEXT_VALUE_CHARS),
        other: rest(context, &["name", "version"]),
    }
}

pub(crate) fn device_context(context: &Map<String, Value>) -> DeviceContext {
    let typed = ["name", "family", "model", "brand", "arch", "simulator"];
    DeviceContext {
        name: text(context.get("name"), MAX_CONTEXT_VALUE_CHARS),
        family: text(context.get("family"), MAX_CONTEXT_VALUE_CHARS),
        model: text(context.get("model"), MAX_CONTEXT_VALUE_CHARS),
        brand: text(context.get("brand"), MAX_CONTEXT_VALUE_CHARS),
        arch: text(context.get("arch"), MAX_CONTEXT_VALUE_CHARS),
        simulator: boolean(context.get("simulator")),
        other: rest(context, &typed),
    }
}

fn trace_context(context: &Map<String, Value>) -> TraceContext {
    let typed = ["trace_id", "span_id", "parent_span_id", "op", "status", "data"];
    TraceContext {
        trace_id: hex_id(context.get("trace_id"), 32),
        span_id: hex_id(context.get("span_id"), 16),
        parent_span_id: hex_id(context.get("parent_span_id"), 16),
        op: text(context.get("op"), MAX_CONTEXT_VALUE_CHARS),
        status: text(context.get("status"), MAX_CONTEXT_VALUE_CHARS),
        data: free_object(context.get("data")),
        other: rest(context, &typed),
    }
}

/// A trace or span id: lowercase hex of the correct length. Any other value
/// is dropped.
pub(crate) fn hex_id(value: Option<&Value>, length: usize) -> Option<String> {
    let id = value?.as_str()?.to_ascii_lowercase();
    (id.len() == length && id.chars().all(|c| c.is_ascii_hexdigit())).then_some(id)
}

/// The tags that the server reads itself. They win over an event column or
/// over the user agent, so an event with too many tags keeps them.
const SERVER_TAGS: [&str; 5] = ["environment", "release", "browser", "os", "device"];

/// The first `MAX_TAGS` tags in the order of the SDK, and the number of the
/// other tags.
pub(crate) fn tags(value: &Value) -> Option<(StringMap, usize)> {
    let mut tags = StringMap::new();
    // The tags that can go again, the last one at the end.
    let mut usual: Vec<String> = Vec::new();
    let mut omitted: HashSet<String> = HashSet::new();
    let mut add = |key: &str, value: &Value| {
        if key.is_empty() || key.chars().count() > MAX_TAG_KEY_CHARS {
            return;
        }
        let Some(value) = scalar_string(value) else {
            return;
        };
        let is_usual = !SERVER_TAGS.contains(&key);
        if !tags.contains_key(key) {
            if tags.len() >= MAX_TAGS {
                let last = if is_usual { None } else { usual.pop() };
                let Some(last) = last else {
                    omitted.insert(key.to_owned());
                    return;
                };
                tags.remove(&last);
                omitted.insert(last);
            }
            if is_usual {
                usual.push(key.to_owned());
            }
        }
        tags.insert(key.to_owned(), cut_owned(value, MAX_TAG_VALUE_CHARS));
    };
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                add(key, value);
            }
        }
        Value::Array(items) => {
            for pair in items {
                if let Some([key, value]) = pair.as_array().map(Vec::as_slice)
                    && let Some(key) = key.as_str()
                {
                    add(key, value);
                }
            }
        }
        _ => return None,
    }
    (!tags.is_empty()).then_some((tags, omitted.len()))
}

pub(crate) fn fingerprint(value: &Value) -> Option<Vec<String>> {
    let parts: Vec<String> = match value {
        Value::Array(items) => items
            .iter()
            .filter_map(scalar_string)
            .map(|part| cut_owned(part, MAX_FINGERPRINT_PART_CHARS))
            .collect(),
        Value::String(text) if !text.is_empty() => vec![cut(text, MAX_FINGERPRINT_PART_CHARS)],
        _ => return None,
    };
    (!parts.is_empty()).then_some(parts)
}

pub(crate) fn sdk(value: &Value) -> Option<Sdk> {
    let map = value.as_object()?;
    let integrations = match map.get("integrations") {
        Some(Value::Array(items)) if !items.is_empty() => Some(
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect(),
        ),
        _ => None,
    };
    let packages = match map.get("packages") {
        Some(Value::Array(items)) if !items.is_empty() => Some(
            items
                .iter()
                .filter_map(|item| {
                    Some(SdkPackage {
                        name: text(item.get("name"), MAX_SDK_PACKAGE_NAME_CHARS)?,
                        version: text(item.get("version"), MAX_SDK_VERSION_CHARS),
                    })
                })
                .collect(),
        ),
        _ => None,
    };
    Some(Sdk {
        name: text(map.get("name"), MAX_SDK_NAME_CHARS)?,
        version: text(map.get("version"), MAX_SDK_VERSION_CHARS),
        integrations,
        packages,
    })
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;
    use crate::model::FrameNotes;
    use serde_json::json;

    #[test]
    fn cut_keeps_the_limit_and_adds_the_mark() {
        assert_eq!(cut("abcdef", 6), "abcdef");
        assert_eq!(cut("abcdefg", 6), "abc...");
        assert_eq!(cut("ééééééé", 6).chars().count(), 6);
    }

    #[test]
    fn deep_free_values_are_truncated() {
        let value = json!({"a": {"b": {"c": {"d": {"e": {"f": 1}}}}}});
        let trimmed = free_map(value.as_object().unwrap());
        assert_eq!(
            Value::Object(trimmed),
            json!({"a": {"b": {"c": {"d": {"e": {"f": "[Truncated]"}}}}}})
        );
    }

    #[test]
    fn the_in_app_rule() {
        assert!(default_in_app(Some("/srv/app/views.py"), None));
        assert!(!default_in_app(Some("/app/vendor/x.php"), None));
        assert!(!default_in_app(None, Some("node:internal/process")));
        assert!(!default_in_app(Some("<frozen importlib>"), None));
        assert!(!default_in_app(Some("/usr/local/lib/python3.13/x.py"), None));
        assert!(default_in_app(None, None));
    }

    #[test]
    fn the_python_rule_marks_the_library_paths_of_each_install_type() {
        let library = [
            // pyenv, uv, Homebrew, conda, deadsnakes, Fedora and a virtual environment.
            "/home/ana/.pyenv/versions/3.12.4/lib/python3.12/json/decoder.py",
            "/home/ana/.local/share/uv/python/cpython-3.12.4-linux-x86_64-gnu/lib/python3.12/asyncio/runners.py",
            "/opt/homebrew/Cellar/python@3.12/3.12.4/Frameworks/Python.framework/Versions/3.12/lib/python3.12/ssl.py",
            "/opt/conda/lib/python3.11/concurrent/futures/thread.py",
            "/usr/lib64/python3.12/threading.py",
            "/opt/python/lib/python3.13t/threading.py",
            "/srv/app/.venv/lib/python3.12/site-packages/django/core/handlers/base.py",
            // Windows: the python.org installer, pyenv-win, conda and a virtual environment.
            r"C:\Users\ana\AppData\Local\Programs\Python\Python312\Lib\json\decoder.py",
            r"C:\Users\ana\.pyenv\pyenv-win\versions\3.12.4\Lib\asyncio\runners.py",
            r"C:\ProgramData\miniconda3\Lib\threading.py",
            r"C:\srv\app\.venv\Lib\site-packages\flask\app.py",
            "C:/Python312/Lib/socket.py",
            // Frozen modules.
            "<frozen importlib._bootstrap>",
            "<frozen runpy>",
        ];
        for path in library {
            assert!(!default_in_app_for("python", Some(path), None), "{path}");
            assert!(!default_in_app_for("python", None, Some(path)), "{path}");
        }

        let app = [
            "/srv/app/shop/views.py",
            "/srv/app/lib/helpers.py",
            "/srv/app/lib/python/tools.py",
            "/srv/app/lib/python3/tools.py",
            "/srv/app/Lib/tools.py",
            r"C:\srv\app\shop\views.py",
            r"C:\srv\app\lib\helpers.py",
        ];
        for path in app {
            assert!(default_in_app_for("python", Some(path), None), "{path}");
        }
        assert!(default_in_app_for("python", None, None));
    }

    #[test]
    fn the_python_rule_applies_only_to_python_events() {
        for path in [
            "/home/ana/.pyenv/versions/3.12.4/lib/python3.12/json/decoder.py",
            r"C:\Projects\shop\Lib\Cart.php",
        ] {
            assert!(!default_in_app_for("python", Some(path), None), "{path}");
            for platform in ["php", "node", "javascript", "other"] {
                assert!(default_in_app_for(platform, Some(path), None), "{platform} {path}");
            }
        }
        // The general rule applies to each platform.
        assert!(!default_in_app_for("php", Some("/srv/app/vendor/x.php"), None));
        assert!(!default_in_app_for(
            "python",
            Some("/usr/local/lib/python3.13/x.py"),
            None
        ));
    }

    #[test]
    fn frames_keep_the_oldest_50_and_the_newest_200() {
        let items: Vec<Value> = (0..300)
            .flat_map(|n| [json!({"lineno": n}), json!("not a frame")])
            .collect();
        let mut mapped = 0;
        let kept = map_frames(&items, |map| {
            mapped += 1;
            Frame {
                filename: None,
                abs_path: None,
                module: None,
                function: None,
                lineno: unsigned(map.get("lineno")),
                colno: None,
                in_app: true,
                pre_context: None,
                context_line: None,
                post_context: None,
                vars: None,
                notes: FrameNotes::default(),
            }
        });
        assert_eq!(kept.len(), 250);
        assert_eq!(mapped, 250);
        assert_eq!(kept[49].lineno, Some(49));
        assert_eq!(kept[50].lineno, Some(100));
        assert_eq!(kept[249].lineno, Some(299));
    }

    #[test]
    fn map_newest_keeps_the_last_values_in_order() {
        let items: Vec<Value> = (0..20)
            .map(|n| if n % 3 == 0 { json!(null) } else { json!(n) })
            .collect();
        let kept = map_newest(&items, 4, Value::as_u64);
        assert_eq!(kept, vec![14, 16, 17, 19]);
    }

    #[test]
    fn the_context_keeps_the_nearest_lines() {
        let lines = json!(["1", "2", "3", "4", "5", "6", 7]);
        assert_eq!(pre_context(Some(&lines)).unwrap(), vec!["3", "4", "5", "6", "7"]);
        assert_eq!(post_context(Some(&lines)).unwrap(), vec!["1", "2", "3", "4", "5"]);
        assert!(pre_context(Some(&json!([]))).is_none());
        assert!(post_context(Some(&json!("not a list"))).is_none());
    }

    #[test]
    fn uuids() {
        assert_eq!(
            uuid("7c9e6679742544de944be07fc1f90ae7").as_deref(),
            Some("7c9e6679-7425-44de-944b-e07fc1f90ae7")
        );
        assert_eq!(
            uuid("B7E3A1D2-5C4F-4E8A-9B6D-0F1E2D3C4B5A").as_deref(),
            Some("b7e3a1d2-5c4f-4e8a-9b6d-0f1e2d3c4b5a")
        );
        assert!(uuid("not-a-uuid").is_none());
    }

    #[test]
    fn query_strings() {
        assert_eq!(query_string(&json!("?a=1")).as_deref(), Some("a=1"));
        assert_eq!(
            query_string(&json!({"q": "a b", "page": 2})).as_deref(),
            Some("q=a+b&page=2")
        );
        assert_eq!(
            query_string(&json!([["x", "1"], ["y", "2"]])).as_deref(),
            Some("x=1&y=2")
        );
    }

    #[test]
    fn levels() {
        assert_eq!(level(Some(&json!("CRITICAL"))), Some(Level::Critical));
        assert_eq!(level(Some(&json!("warn"))), Some(Level::Warning));
        assert_eq!(level(Some(&json!("log"))), Some(Level::Info));
        assert_eq!(level(Some(&json!("loud"))), None);
    }

    #[test]
    fn without_nul_removes_nul_from_keys_and_values() {
        let raw: Value =
            serde_json::from_str(r#"{"a\u0000b": ["x\u0000", {"k\u0000": "v\u0000v"}], "n": 1, "c": "clean"}"#)
                .unwrap();
        let clean = without_nul(&raw);
        assert_eq!(*clean, json!({"ab": ["x", {"k": "vv"}], "n": 1, "c": "clean"}));
        // A value with no NUL is not copied.
        let plain = json!({"a": "b"});
        assert_matches!(without_nul(&plain), Cow::Borrowed(_));
    }
}
