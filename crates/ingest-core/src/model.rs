//! The normalized event model. The event item of the protocol v1 becomes
//! this model before the scrubber and the grouping read it. The worker writes it into `events.payload`, and
//! the dashboard reads it.
//!
//! `docs/event-model.md` describes each field, and
//! `docs/event-model.schema.json` is the JSON Schema. A field with no value
//! is absent from the JSON: the model never writes `null`. The structs
//! refuse unknown keys, except in the free-form maps (`extra`, `vars`,
//! `data`, and the contexts).

use std::collections::BTreeMap;

use crate::scope::Scope;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A free-form JSON object.
pub type Object = Map<String, Value>;

/// A map of strings: tags, headers, cookies, modules.
pub type StringMap = BTreeMap<String, String>;

/// The value in place of a value that the PII scrubber removed.
pub const FILTERED: &str = "[Filtered]";

/// One normalized event: the content of `events.payload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// A lowercase UUID with hyphens, the same value as `events.event_id`.
    pub event_id: String,
    /// The time from the SDK. RFC 3339 in UTC with 6 fraction digits.
    pub timestamp: String,
    /// The time when the server accepted the event, in the same format.
    pub received_at: String,
    /// A platform name, for example `php` or `node`. With no platform, `other`.
    pub platform: String,
    /// The level of the event. See "Levels" in `docs/event-model.md`.
    pub level: Level,
    /// The name of the logger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logger: Option<String>,
    /// The route, the job or the task.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction: Option<String>,
    /// The host name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    /// The release version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    /// The distribution of the release.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dist: Option<String>,
    /// The environment, for example `production`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The log message. The event has a message, an exception, or both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
    /// The chain of exceptions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exception: Option<ExceptionList>,
    /// The stack trace of an event that has no exception, for example a
    /// message with `attach_stacktrace`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stacktrace: Option<Stacktrace>,
    /// The minified frames of `stacktrace`, when the worker applied a source map to at least one
    /// frame. Only the position fields stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_stacktrace: Option<Stacktrace>,
    /// The breadcrumbs, oldest first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breadcrumbs: Option<Vec<Breadcrumb>>,
    /// The user of the app that sent the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<User>,
    /// The HTTP request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<Request>,
    /// The contexts, for example `os`, `runtime` and `trace`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contexts: Option<Contexts>,
    /// The tags: a map of string to string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<StringMap>,
    /// Free-form data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<Object>,
    /// The grouping fingerprint from the SDK. `{{ default }}` keeps its meaning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<Vec<String>>,
    /// The SDK or the notifier that sent the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sdk: Option<Sdk>,
    /// A map of package name to version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modules: Option<StringMap>,
    /// The debug ids of the minified files of the event. The browser SDKs send them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debug_meta: Option<DebugMeta>,
    /// The protocol and the route that received the event.
    pub source: Source,
}

impl Event {
    /// Each frame of the exceptions, then each frame of the event.
    pub fn frames(&self) -> impl Iterator<Item = &Frame> {
        let exceptions = self.exception.iter().flat_map(|list| &list.values);
        exceptions
            .filter_map(|exception| exception.stacktrace.as_ref())
            .chain(&self.stacktrace)
            .flat_map(|stacktrace| &stacktrace.frames)
    }

    /// The frames of `frames`, in the same order.
    pub fn frames_mut(&mut self) -> impl Iterator<Item = &mut Frame> {
        let exceptions = self.exception.iter_mut().flat_map(|list| &mut list.values);
        exceptions
            .filter_map(|exception| exception.stacktrace.as_mut())
            .chain(&mut self.stacktrace)
            .flat_map(|stacktrace| &mut stacktrace.frames)
    }

    /// The type of each exception, with its `type_for_hash`.
    pub(crate) fn hash_types_mut(&mut self) -> impl Iterator<Item = (&Option<String>, &mut Option<String>)> {
        let exceptions = self.exception.iter_mut().flat_map(|list| &mut list.values);
        exceptions.map(|exception| (&exception.ty, &mut exception.type_for_hash))
    }

    /// Each text that the hash of the grouping can read, with its `for_hash`: the template or the
    /// text of the message, then the message of each exception.
    pub(crate) fn hash_texts_mut(&mut self) -> impl Iterator<Item = (&String, &mut Option<String>)> {
        let message = self.message.iter_mut().map(|message| {
            (
                message.message.as_ref().unwrap_or(&message.formatted),
                &mut message.for_hash,
            )
        });
        let exceptions = self.exception.iter_mut().flat_map(|list| &mut list.values);
        message.chain(exceptions.filter_map(|exception| Some((exception.value.as_ref()?, &mut exception.for_hash))))
    }
}

/// The debug files of an event. The model keeps only the source map images.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugMeta {
    /// At most 100 images.
    pub images: Vec<DebugImage>,
}

/// One minified file and the debug id of its source map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugImage {
    /// Always `sourcemap`.
    #[serde(rename = "type")]
    pub ty: String,
    /// The URL of the minified file, as the frames name it.
    pub code_file: String,
    /// A lowercase UUID with hyphens.
    pub debug_id: String,
}

/// The values of `issues.level` and `events.level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// A fatal error.
    Fatal,
    /// A critical error, between `error` and `fatal`.
    Critical,
    /// An error. The default level of an event.
    Error,
    /// A warning. `warn` maps to this level.
    Warning,
    /// Information. `log` maps to this level.
    Info,
    /// Debug information.
    Debug,
}

/// The log message of an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    /// The text that the dashboard shows.
    pub formatted: String,
    /// The template before the SDK applied the parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The parameters of the template.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Vec<Value>>,
    /// The text for the hash of the grouping, when the PII rules for the hash give another text. It
    /// is `message`, else `formatted`. The JSON does not have it.
    #[serde(skip)]
    pub for_hash: Option<String>,
}

/// The exceptions of an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExceptionList {
    /// The chain of exceptions, oldest first. The last value is the
    /// exception that the app raised last.
    pub values: Vec<Exception>,
}

/// One exception of the chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exception {
    /// The class of the exception.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub ty: Option<String>,
    /// The type for the hash of the grouping. It is set when the scrubber filtered an email address
    /// in the type.
    #[serde(skip)]
    pub type_for_hash: Option<String>,
    /// The message of the exception.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The message for the hash of the grouping, when the PII rules for the hash give another text.
    /// The JSON does not have it.
    #[serde(skip)]
    pub for_hash: Option<String>,
    /// The module or the namespace of the class.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// How the SDK captured the exception.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mechanism: Option<Mechanism>,
    /// The stack trace of this exception.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stacktrace: Option<Stacktrace>,
    /// The minified frames of `stacktrace`, when the worker applied a source map to at least one
    /// frame. Only the position fields stay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_stacktrace: Option<Stacktrace>,
}

/// How the SDK captured an exception.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mechanism {
    /// The mechanism type, for example `generic` or `onunhandledrejection`.
    #[serde(rename = "type")]
    pub ty: String,
    /// False when the app did not catch the exception.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handled: Option<bool>,
    /// True when the SDK made the exception, for example from a message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synthetic: Option<bool>,
    /// A description of the mechanism.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The attribute of the parent exception that holds this exception, for example `__cause__`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The id of this exception in the chain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exception_id: Option<u64>,
    /// The id of the parent exception in the chain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u64>,
    /// True when the exception is a group of exceptions, for example an `ExceptionGroup` in Python.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_exception_group: Option<bool>,
    /// Free-form data of the mechanism.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Object>,
}

/// A stack trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stacktrace {
    /// The frames, oldest call first. The last frame is the frame that
    /// raised the exception.
    pub frames: Vec<Frame>,
}

/// One frame of a stack trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    /// The path relative to the app, or the URL of the script.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The absolute path or the full URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abs_path: Option<String>,
    /// The module, for example `shop.refunds`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// The function or the method.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
    /// The line number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lineno: Option<u64>,
    /// The column number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colno: Option<u64>,
    /// True when the frame is code of the app.
    pub in_app: bool,
    /// The source lines before `context_line`, at most 5.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pre_context: Option<Vec<String>>,
    /// The source line of the frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_line: Option<String>,
    /// The source lines after `context_line`, at most 5.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_context: Option<Vec<String>>,
    /// The local variables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vars: Option<Object>,
    /// True when the frame has a source map that the worker did not read, because the maps of the event
    /// are over the limit of one event.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_map_skipped: bool,
    /// The facts for the grouping. The JSON of the event does not have them.
    #[serde(skip)]
    pub notes: FrameNotes,
}

/// What the ingest knows about a frame until the event has its issue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each fact comes from its own step of the ingest"
)]
pub struct FrameNotes {
    /// The server, and not the SDK, says that the frame is not code of the app: it is the entry
    /// script of a framework, native code with no file, or code of the bundler. Version 1 of the
    /// grouping still reads such a frame as code of the app.
    pub outside_app: bool,
    /// The bundler wrote the code of the frame, for example the code of Vite around `import()`. The
    /// next build can put it into another file, so its file does not decide the issue.
    pub bundler: bool,
    /// The code is in the HTML of a page (`is_inline_script`), so the URL of the frame is the URL of
    /// that page.
    pub inline_script: bool,
    /// A source map gave the place of the frame but no name, and `function` is a name of the build.
    pub build_name: bool,
    /// The functions and the classes around the line in the original source of the map.
    pub scope: Option<Scope>,
}

/// One breadcrumb: a thing that occurred before the event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Breadcrumb {
    /// The time of the breadcrumb. With no time from the SDK, the time of the event.
    pub timestamp: String,
    /// The type. With no type from the SDK, `default`.
    #[serde(rename = "type")]
    pub ty: String,
    /// The category, for example `navigation`, `console` or `http`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The message of the breadcrumb.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The level. With no level from the SDK, `info`.
    pub level: Level,
    /// Free-form data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Object>,
}

/// The user of the app that sent the event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct User {
    /// Always a string. The worker turns a number id into a string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The email address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// The user name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// The full name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The IP address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip_address: Option<String>,
    /// The other keys that the SDK sent for the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Object>,
}

/// The HTTP request of the event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The method in uppercase, for example `POST`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// The URL with no query string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The query string with no leading `?`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_string: Option<String>,
    /// The headers, with the names as the SDK sent them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<StringMap>,
    /// The cookies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cookies: Option<StringMap>,
    /// The environment of the server, for example `REMOTE_ADDR`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<StringMap>,
    /// The body: an object, an array or a string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// The known contexts have typed fields. The other keys of a context, and
/// the other contexts (for example `client`, `server` or a context of the
/// app), stay as JSON objects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contexts {
    /// The operating system.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<NamedContext>,
    /// The runtime, for example PHP or Node.js.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime: Option<NamedContext>,
    /// The browser.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<NamedContext>,
    /// The device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceContext>,
    /// The trace of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
    /// The other contexts, by name.
    #[serde(flatten)]
    pub other: BTreeMap<String, Object>,
}

/// The `os`, `runtime` and `browser` contexts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedContext {
    /// The name, for example `php`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The other keys that the SDK sent.
    #[serde(flatten)]
    pub other: Object,
}

/// The `device` context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceContext {
    /// The name of the device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The family, for example `iOS`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// The model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The brand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
    /// The CPU architecture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
    /// True when the device is a simulator.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulator: Option<bool>,
    /// The other keys that the SDK sent.
    #[serde(flatten)]
    pub other: Object,
}

/// The `trace` context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceContext {
    /// The trace id: 32 lowercase hex characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The span id: 16 lowercase hex characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    /// The id of the parent span: 16 lowercase hex characters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
    /// The operation, for example `queue.process`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// The status of the span.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Free-form data, for example the job of a queue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Object>,
    /// The other keys that the SDK sent.
    #[serde(flatten)]
    pub other: Object,
}

/// The SDK or the notifier that sent the event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sdk {
    /// The name, for example `mothtrap.php.laravel`.
    pub name: String,
    /// The version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The integrations that the SDK uses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrations: Option<Vec<String>>,
    /// The packages of the SDK.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packages: Option<Vec<SdkPackage>>,
}

/// One package of the SDK.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SdkPackage {
    /// The package name.
    pub name: String,
    /// The package version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The protocol and the route that received the event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// The protocol of the SDK.
    pub protocol: Protocol,
    /// The route that received the event.
    pub endpoint: Endpoint,
}

/// The protocol of the SDK that sent the event. The ingest writes only `rustybar`. The values
/// `sentry` and `rollbar` are in the stored events of v0.8.0 and older, so the model keeps them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    /// A Sentry SDK. Only in the stored events of v0.8.0 and older.
    Sentry,
    /// A Rollbar SDK. Only in the stored events of v0.8.0 and older.
    Rollbar,
    /// A Mothtrap SDK: the ingest protocol v1 (`docs/ingest-v1.md`). The stored value is
    /// `rustybar`, the name of protocol 1.0, because the stored events have it.
    Rustybar,
}

/// The route that received the event. The ingest writes only `batch`. The other values are in
/// the stored events of v0.8.0 and older, so the model keeps them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Endpoint {
    /// `POST /api/{project_id}/envelope/` of v0.8.0 and older.
    Envelope,
    /// `POST /api/{project_id}/store/` of v0.8.0 and older.
    Store,
    /// `POST /api/1/item/` of v0.8.0 and older.
    Item,
    /// `POST /api/ingest/v1/batch`
    Batch,
}
