//! The answers of `get-issue` and `get-event`. An answer has at most `MAX_ANSWER_CHARS`
//! characters of JSON, because an agent client cuts or refuses a longer one.
//!
//! - `summary` is the answer with no `section`: the parts that an agent needs first. `omitted`
//!   names each part that is not complete, with the counts and the call that reads it.
//! - `section` is one part of the event in full, from an `offset`. `next_offset` gives the next
//!   call. All the parts together have the whole event.
//! - A cut text ends in `…`, and `truncated` counts these texts.
//!
//! The memory of an answer depends on its size and not on the size of the event. An event of 1 MB can
//! have a list of 500,000 numbers. `fit` copies a value only while it fits, and a section makes only
//! the items of its part.
//!
//! The code counts the characters of the JSON with its escapes. `Cleaner` shows a control character
//! as a code, so JSON escapes only quotes, backslashes, tabs and line breaks. A clean text thus
//! grows at most two times.

use std::borrow::Cow;

use serde_json::{Map, Value, json};

use self::fit::View;
use super::locations;
use crate::integrations::github::paths::PathRules;
use crate::models::{IssueId, ProjectId};

mod fit;
mod section;
mod summary;

pub use self::section::{activity, section};
pub use self::summary::summary;

/// The most characters of the JSON of an answer.
pub const MAX_ANSWER_CHARS: usize = 24_000;

/// The longest key of an object.
const KEY_CHARS: usize = 200;

/// The comments and the activity rows in a summary, for each of the two.
pub const HISTORY_ROWS: usize = 10;

/// The fields of the event that are objects, with the section that has them in full and the most
/// characters in a summary.
const EVENT_OBJECTS: [(&str, Section, usize); 5] = [
    ("tags", Section::Tags, 800),
    ("extra", Section::Contexts, 1000),
    ("sdk", Section::Contexts, 300),
    ("source", Section::Contexts, 300),
    ("modules", Section::Contexts, 600),
];

/// A part of an event that an agent can read in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Exceptions,
    Breadcrumbs,
    Request,
    Contexts,
    Tags,
    Activity,
}

impl Section {
    pub const NAMES: [&str; 6] = ["exceptions", "breadcrumbs", "request", "contexts", "tags", "activity"];

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "exceptions" => Self::Exceptions,
            "breadcrumbs" => Self::Breadcrumbs,
            "request" => Self::Request,
            "contexts" => Self::Contexts,
            "tags" => Self::Tags,
            "activity" => Self::Activity,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Exceptions => "exceptions",
            Self::Breadcrumbs => "breadcrumbs",
            Self::Request => "request",
            Self::Contexts => "contexts",
            Self::Tags => "tags",
            Self::Activity => "activity",
        }
    }
}

/// The issue and the event of an answer.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub issue_id: IssueId,
    pub project_id: ProjectId,
    /// The id of the event, or `None` when the issue has no stored event.
    pub event_id: Option<&'a str>,
    /// The value of `issue_detail::for_issue`, with `tickets` and `suspect_commits`.
    pub detail: &'a Value,
    pub rules: &'a PathRules,
    /// The characters that the caller adds to the answer.
    pub reserved: usize,
}

impl Source<'_> {
    /// The call that reads a section. It names the event, so the parts stay parts of one event when
    /// a new event arrives.
    fn call(&self, section: Section) -> String {
        match self.event_id {
            Some(id) => format!("Call get-event with event_id {id} and section {}.", section.name()),
            None => format!(
                "Call get-issue with issue_id {} and section {}.",
                self.issue_id,
                section.name()
            ),
        }
    }

    fn rest_issue(&self) -> String {
        format!("GET /api/v1/issues/{}", self.issue_id)
    }

    fn rest_event(&self) -> String {
        match self.event_id {
            Some(id) => format!("GET /api/v1/projects/{}/events/{id}", self.project_id),
            None => self.rest_issue(),
        }
    }
}

/// The type and the message of an exception, with its position in the chain.
fn header(exception: &Value, position: usize) -> View<'_> {
    let mut fields = vec![("exception", Cow::Owned(json!(position)))];
    fields.extend(["type", "value", "module", "mechanism"].map(|key| (key, Cow::Borrowed(&exception[key]))));

    View::Object(fields)
}

/// The fields of the event that are not objects.
fn event_fields(event: &Map<String, Value>) -> View<'_> {
    let fields = event
        .iter()
        .filter(|(key, _)| !EVENT_OBJECTS.iter().any(|object| object.0 == key.as_str()));

    View::Object(
        fields
            .map(|(key, value)| (key.as_str(), Cow::Borrowed(value)))
            .collect(),
    )
}

fn frames_of<'v>(exception: &'v Value, key: &str) -> &'v [Value] {
    exception[key].as_array().map_or(&[], Vec::as_slice)
}

/// The fields of a frame that `keep` selects. `index` is its position in the stack trace, 0 for the
/// last call. A path that an agent must not open has `path_warning`.
fn frame_view(frame: &Value, index: usize, keep: impl Fn(&str) -> bool) -> View<'_> {
    let mut fields = vec![("index", Cow::Owned(json!(index)))];

    if locations::has_unsafe_path(frame) {
        fields.push(("path_warning", Cow::Owned(json!(locations::PATH_WARNING))));
    }

    for (key, value) in frame.as_object().into_iter().flatten() {
        if keep(key) {
            fields.push((key, Cow::Borrowed(value)));
        }
    }

    View::Object(fields)
}
