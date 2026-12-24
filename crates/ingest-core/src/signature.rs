//! The signature of an event: the facts that select its issue and its counters. The door of the
//! ingest uses it to know the repeats of a loop before they take a token of the rate limit.
//!
//! The rule: two events of one project with the same signature always go into the same issue. If the
//! rule breaks, the door counts a new error on the issue of a loop, and nobody sees the new error.
//! So the door does not read the event in its own way. It runs the steps of the worker (`normalize`
//! and `finish`), and the signature has their result.
//!
//! The door cannot run one step: the source maps are files. When a map can change the event, the
//! signature also has each fact that the grouping can read after the change, as the SDK sent it.
//!
//! Two events of one issue can have different signatures. Then each signature counts alone, and the
//! worker applies the limit of the issue.

use serde::Serialize;
use serde_json::Value;

use crate::finish::finish;
use crate::grouping::Version;
use crate::model::{DebugMeta, Event, ExceptionList, FrameNotes, Level, Message, Stacktrace};
use crate::normalize::Received;
use crate::normalize::mothtrap::{self, Batch};
use crate::scrub::Scrubber;
use crate::symbolicate;

/// An event with more bytes has no signature, so the door does little work for a large event. A normal
/// event of a loop has 2 to 40 KiB. An event of 64 KiB needs 1 to 8 ms, and one of 256 KiB up to
/// 26 ms.
pub const MAX_SIGNED_BYTES: usize = 64 * 1024;

/// The facts of an event that the worker reads to select the issue, the level, the release and the
/// environment that the event counts on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Signature {
    fingerprint: String,
    /// The second hash can select an issue too.
    secondary_hash: Option<String>,
    level: Level,
    release: Option<String>,
    dist: Option<String>,
    environment: Option<String>,
    /// The JSON of `BeforeMaps`, when a source map can change the event.
    before_maps: Option<String>,
}

/// The facts that the grouping can read after a source map changed the frames. They come from the
/// event before the PII rules, because the maps come first in the worker.
#[derive(Serialize)]
struct BeforeMaps<'a> {
    platform: &'a str,
    /// The release and the debug ids select the maps.
    release: &'a Option<String>,
    debug_meta: &'a Option<DebugMeta>,
    fingerprint: &'a Option<Vec<String>>,
    message: &'a Option<Message>,
    /// The type, the message and all the fields of the frames of each exception.
    exception: &'a Option<ExceptionList>,
    stacktrace: &'a Option<Stacktrace>,
    /// The JSON of a frame does not have its notes.
    notes: Vec<FrameNotes>,
}

/// The signature of the `data` of an event item. `None` when there is a doubt: the event is large,
/// or it does not pass a step of the worker. Such an event goes the usual way.
#[must_use]
pub fn sign(
    data: &[u8],
    batch: &Batch,
    received: &Received,
    scrubber: &Scrubber,
    version: Version,
) -> Option<Signature> {
    if data.len() > MAX_SIGNED_BYTES {
        return None;
    }
    let raw: Value = serde_json::from_slice(data).ok()?;
    let event = mothtrap::normalize(&raw, batch, received).ok()?;
    let before_maps = if symbolicate::can_change(&event) {
        Some(before_maps(&event)?)
    } else {
        None
    };
    let (event, grouping) = finish(event, scrubber, version).ok()?;

    Some(Signature {
        fingerprint: grouping.fingerprint,
        secondary_hash: grouping.secondary_hash,
        level: grouping.level,
        release: event.release,
        dist: event.dist,
        environment: event.environment,
        before_maps,
    })
}

fn before_maps(event: &Event) -> Option<String> {
    serde_json::to_string(&BeforeMaps {
        platform: &event.platform,
        release: &event.release,
        debug_meta: &event.debug_meta,
        fingerprint: &event.fingerprint,
        message: &event.message,
        exception: &event.exception,
        stacktrace: &event.stacktrace,
        notes: event.frames().map(|frame| frame.notes).collect(),
    })
    .ok()
}
