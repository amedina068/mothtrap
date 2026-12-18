//! The size limits of the normalized event (`docs/event-model.md`, "Size
//! limits"). The JSON Schema has the same numbers, and a test compares them.
//! A length in `_CHARS` counts characters, not bytes.

/// The maximum size of the event JSON before compression (1 MiB).
pub const MAX_EVENT_BYTES: usize = 1_048_576;
/// The maximum values of `exception.values`. The worker keeps the newest.
pub const MAX_EXCEPTIONS: usize = 10;
/// The maximum frames of one stack trace.
pub const MAX_FRAMES: usize = 250;
/// When a stack trace has too many frames, the worker keeps this number of
/// the oldest frames and fills the rest with the newest frames.
pub const KEEP_OLDEST_FRAMES: usize = 50;
/// The maximum breadcrumbs. The worker keeps the newest.
pub const MAX_BREADCRUMBS: usize = 100;
/// The maximum lines of `pre_context`, and of `post_context`.
pub const MAX_CONTEXT_LINES: usize = 5;
/// One source line: `context_line` and each line of the context.
pub const MAX_CONTEXT_LINE_CHARS: usize = 1024;
/// `message.formatted`, `message.message` and `exception.values[].value`.
pub const MAX_MESSAGE_CHARS: usize = 8192;
/// A tag key. The worker drops a tag with a longer key.
pub const MAX_TAG_KEY_CHARS: usize = 64;
/// A tag value.
pub const MAX_TAG_VALUE_CHARS: usize = 200;
/// `release`.
pub const MAX_RELEASE_CHARS: usize = 200;
/// `environment`.
pub const MAX_ENVIRONMENT_CHARS: usize = 64;
/// `logger`.
pub const MAX_LOGGER_CHARS: usize = 64;
/// `transaction`.
pub const MAX_TRANSACTION_CHARS: usize = 200;
/// `server_name`.
pub const MAX_SERVER_NAME_CHARS: usize = 256;
/// `dist`.
pub const MAX_DIST_CHARS: usize = 64;
/// `platform`.
pub const MAX_PLATFORM_CHARS: usize = 32;
/// Each part of `fingerprint`.
pub const MAX_FINGERPRINT_PART_CHARS: usize = 1024;
/// `exception.values[].type` and `exception.values[].module`.
pub const MAX_EXCEPTION_TYPE_CHARS: usize = 256;
/// `mechanism.type` and `mechanism.source`.
pub const MAX_MECHANISM_TYPE_CHARS: usize = 128;
/// `filename` and `abs_path` of a frame.
pub const MAX_PATH_CHARS: usize = 1024;
/// `module` and `function` of a frame.
pub const MAX_SYMBOL_CHARS: usize = 256;
/// `breadcrumbs[].type`.
pub const MAX_BREADCRUMB_TYPE_CHARS: usize = 32;
/// `breadcrumbs[].category`.
pub const MAX_BREADCRUMB_CATEGORY_CHARS: usize = 64;
/// `breadcrumbs[].message`.
pub const MAX_BREADCRUMB_MESSAGE_CHARS: usize = 1024;
/// `user.id` and `user.username`.
pub const MAX_USER_ID_CHARS: usize = 128;
/// `user.email` and `user.name`.
pub const MAX_USER_EMAIL_CHARS: usize = 256;
/// `user.ip_address`. An IPv6 address with an IPv4 part has at most 45
/// characters.
pub const MAX_IP_ADDRESS_CHARS: usize = 45;
/// `request.url` and `request.query_string`.
pub const MAX_URL_CHARS: usize = 2048;
/// `request.method`. The normalizers accept 1 to 16 uppercase letters.
pub const MAX_METHOD_CHARS: usize = 16;
/// The typed text fields of the contexts, for example `os.name` and
/// `trace.op`.
pub const MAX_CONTEXT_VALUE_CHARS: usize = 256;
/// `sdk.name`.
pub const MAX_SDK_NAME_CHARS: usize = 128;
/// `sdk.version` and `sdk.packages[].version`.
pub const MAX_SDK_VERSION_CHARS: usize = 64;
/// `sdk.packages[].name`.
pub const MAX_SDK_PACKAGE_NAME_CHARS: usize = 256;
/// The maximum depth of a free-form value (`vars`, `extra`, `data`). A
/// deeper value becomes the string `[Truncated]`.
pub const MAX_DEPTH: usize = 5;
/// The maximum length of a string in a free-form value.
pub const MAX_FREE_STRING_CHARS: usize = 1024;

/// The limits of the ingest protocol v1 (`docs/ingest-v1.schema.json`) that
/// are not the same as a limit of the model. The other limits of the schema
/// are the model limits above. A test compares the schema with this file.
///
/// The schema tells what an SDK must send. The server accepts more
/// (`docs/ingest-v1.md`, section 1). The normalizer cuts a value at the
/// model limit, not at the limit of this module.
pub mod v1 {
    /// `items[].type`. The schema pattern accepts 1 to 32 characters.
    pub const MAX_ITEM_TYPE_CHARS: usize = 32;
    /// `sdk.name`. Stricter than the model limit [`super::MAX_SDK_NAME_CHARS`].
    pub const MAX_SDK_NAME_CHARS: usize = 64;
    /// `sdk.version` and `sdk.packages[].version`. Stricter than the model
    /// limit [`super::MAX_SDK_VERSION_CHARS`].
    pub const MAX_SDK_VERSION_CHARS: usize = 32;
    /// Each name of `sdk.integrations`. The model has no limit for it.
    pub const MAX_SDK_INTEGRATION_CHARS: usize = 64;
    /// `sdk.packages[].name`. Stricter than the model limit
    /// [`super::MAX_SDK_PACKAGE_NAME_CHARS`].
    pub const MAX_SDK_PACKAGE_NAME_CHARS: usize = 128;
    /// `exceptions[].mechanism.type`. Stricter than the model limit
    /// [`super::MAX_MECHANISM_TYPE_CHARS`].
    pub const MAX_MECHANISM_TYPE_CHARS: usize = 64;
    /// Each part of `fingerprint`. Stricter than the model limit
    /// [`super::MAX_FINGERPRINT_PART_CHARS`].
    pub const MAX_FINGERPRINT_PART_CHARS: usize = 200;
    /// `frames[].function`. The model keeps [`super::MAX_SYMBOL_CHARS`], so
    /// the worker cuts a longer name.
    pub const MAX_FUNCTION_CHARS: usize = 1024;
    /// `breadcrumbs[].message`. The model keeps
    /// [`super::MAX_BREADCRUMB_MESSAGE_CHARS`], so the worker cuts a longer
    /// message.
    pub const MAX_BREADCRUMB_MESSAGE_CHARS: usize = 8192;
    /// `request.query` as a string. The model keeps [`super::MAX_URL_CHARS`]
    /// for `request.query_string`, so the worker cuts a longer query.
    pub const MAX_QUERY_STRING_CHARS: usize = 8192;
    /// `name` of a `deploy` item (protocol 1.2).
    pub const MAX_DEPLOY_NAME_CHARS: usize = 200;
    /// `commit.repository` of a `deploy` item: `owner/name` (protocol 1.2).
    pub const MAX_REPOSITORY_CHARS: usize = 200;
}

/// The HTTP limits of the ingest routes. A larger request gets `413`.
///
/// The ingest checks the key before it decodes the body. It decodes the
/// body only for a valid key, or to read the envelope header when the key
/// is only in the DSN of that header.
pub mod http {
    /// The outer limit of a request body. NGINX has the same limit
    /// (`client_max_body_size 50m`). Before an early answer, the ingest
    /// reads and discards the body up to this size, so that NGINX does not
    /// answer 502.
    pub const MAX_BODY_BYTES: usize = 50 * 1024 * 1024;
    /// The maximum Sentry envelope, before and after decompression.
    /// Attachments are dropped in v0.1, so a larger envelope has no use.
    pub const MAX_ENVELOPE_BYTES: usize = 20 * 1024 * 1024;
    /// The maximum items in one envelope.
    pub const MAX_ENVELOPE_ITEMS: usize = 100;
    /// The maximum envelope header (the first line). The ingest decodes
    /// only this line to find the key in the DSN.
    pub const MAX_ENVELOPE_HEADER_BYTES: usize = 64 * 1024;
    /// The maximum body of `/store/` and of the Rollbar route, before and
    /// after decompression. One event is at most `MAX_EVENT_BYTES`.
    pub const MAX_EVENT_BODY_BYTES: usize = super::MAX_EVENT_BYTES;
    /// The maximum content codings in `Content-Encoding`, not counting
    /// `identity`. The SDKs send one coding. Each coding adds one decoder
    /// with its own buffers, so a request with more codings gets `400`
    /// before the ingest reads the body.
    pub const MAX_CODINGS: usize = 2;
    /// The maximum JSON of the `sdk` object of a v1 batch. The handler copies
    /// the object into the spool record of each event item. A larger object
    /// is dropped, and the events get the SDK name `unknown`.
    pub const MAX_BATCH_SDK_BYTES: usize = 16 * 1024;
    /// The maximum `sent_at` text of a v1 batch. A longer text is dropped.
    pub const MAX_SENT_AT_CHARS: usize = 64;
}
