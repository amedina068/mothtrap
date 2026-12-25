//! The answers of `get-issue` and `get-event`. An answer has at most `MAX_ANSWER_CHARS`
//! characters of JSON, because an agent client cuts or refuses a longer one.
//!
//! - `summary` is the answer with no `section`: the parts that an agent needs first. `omitted`
//!   names each part that is not complete, with the counts and the call that reads it.
//! - `section` is one part of the event in full, from an `offset`. `next_offset` gives the next
//!   call. All the parts together have the whole event.
//! - A cut text ends in `…`, and `truncated` counts these texts.
//!
//! The code counts the characters of the JSON with its escapes. `Cleaner` shows a control character
//! as a code, so JSON escapes only quotes, backslashes, tabs and line breaks. A clean text thus
//! grows at most two times.

use serde_json::{Map, Value, json};

use super::locations;
use crate::integrations::github::paths::PathRules;
use crate::mcp::text::{Cleaner, insert_new, json_chars, truncated};
use crate::models::{IssueId, ProjectId};
use crate::queries::issue_history::{Entry, History};

/// The most characters of the JSON of an answer.
pub const MAX_ANSWER_CHARS: usize = 24_000;

/// The characters for `omitted`, `truncated`, the ids and the names of the empty parts.
const SUMMARY_RESERVE: usize = 4200;

/// The characters that the less important parts leave for the frames.
const FRAMES_RESERVE: usize = 6500;

/// The characters for the fields around the data of a section.
const SECTION_RESERVE: usize = 900;

/// The characters around one item: its key, its index and its brackets.
const ITEM_RESERVE: usize = 80;

/// An object or a list with more characters goes into a section as its children.
const SPLIT_CHARS: usize = 4000;

/// The longest text of a section. The ingest keeps a message of 8,192 characters.
const SECTION_TEXT_CHARS: usize = 10_000;

/// The longest key of an object in a section.
const KEY_CHARS: usize = 200;

/// The frames of a library in a summary.
const LIBRARY_FRAMES: usize = 5;

/// The in-app frames that get a place before an earlier frame gets its source lines.
const IN_APP_FRAMES: usize = 15;

/// The characters of a frame with no source lines.
const FRAME_CHARS: usize = 450;

const BREADCRUMBS: usize = 20;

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

/// The order of the keys in `untrusted_event_data`.
const KEYS: [&str; 15] = [
    "code_locations",
    "issue",
    "event",
    "navigation",
    "exceptions",
    "breadcrumbs",
    "tags",
    "user",
    "request",
    "contexts",
    "laravel",
    "comments",
    "activity",
    "tickets",
    "suspect_commits",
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

/// The answer with no section.
pub fn summary(source: &Source<'_>, history: &History) -> Value {
    let mut summary = Summary {
        source,
        left: MAX_ANSWER_CHARS.saturating_sub(source.reserved + SUMMARY_RESERVE),
        cut: 0,
        data: Map::new(),
        event: Map::new(),
        omitted: Vec::new(),
    };

    summary.issue();
    summary.event();
    summary.headers();
    summary.locations();
    summary.request();
    summary.object("laravel", 800);
    summary.object("user", 800);
    summary.breadcrumbs();
    summary.history(history);
    summary.tags();
    summary.event_objects();
    summary.contexts();
    summary.links();
    summary.frames();
    summary.finish()
}

struct Summary<'a> {
    source: &'a Source<'a>,
    /// The characters that are left for the data.
    left: usize,
    /// The texts that are cut.
    cut: usize,
    data: Map<String, Value>,
    event: Map<String, Value>,
    omitted: Vec<Value>,
}

impl<'a> Summary<'a> {
    fn part(&self, key: &str) -> &'a Value {
        &self.source.detail[key]
    }

    fn rows(&self, key: &str) -> &'a [Value] {
        self.part(key).as_array().map_or(&[], Vec::as_slice)
    }

    /// The characters for a part that is less important than the frames.
    fn spare(&self, most: usize) -> usize {
        self.left.saturating_sub(FRAMES_RESERVE).min(most)
    }

    fn spend(&mut self, value: &Value) {
        self.left = self.left.saturating_sub(json_chars(value) + 1);
    }

    fn put(&mut self, key: &str, value: Value) {
        self.spend(&value);
        self.left = self.left.saturating_sub(key.len() + 3);
        self.data.insert(key.to_owned(), value);
    }

    fn omit(&mut self, section: Section, fields: &[&str], shown: usize, total: usize) {
        let how = self.source.call(section);
        self.omit_with(section.name(), fields, shown, total, &how);
    }

    fn omit_with(&mut self, section: &str, fields: &[&str], shown: usize, total: usize, how: &str) {
        if shown >= total {
            return;
        }

        let mut entry = Map::new();
        entry.insert("section".to_owned(), json!(section));

        if !fields.is_empty() {
            entry.insert("fields".to_owned(), json!(fields));
        }

        entry.insert("shown".to_owned(), json!(shown));
        entry.insert("total".to_owned(), json!(total));
        entry.insert("how".to_owned(), json!(how));
        self.omitted.push(Value::Object(entry));
    }

    fn issue(&mut self) {
        let (issue, cut) = shrink(self.part("issue"), &[1100, 600, 300, 100], 3000);
        self.cut += cut;
        self.put("issue", issue);
        self.put("navigation", self.part("navigation").clone());
    }

    /// The fields of the event that are not objects.
    fn event(&mut self) {
        let Some(event) = self.part("event").as_object() else {
            return;
        };
        let fields: Map<String, Value> = event
            .iter()
            .filter(|(key, _)| !EVENT_OBJECTS.iter().any(|object| object.0 == key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let (fields, cut) = shrink(&Value::Object(fields), &[1000, 300, 150, 60], 2500);
        self.cut += cut;
        self.spend(&fields);

        if let Value::Object(fields) = fields {
            self.event = fields;
        }
    }

    /// The type and the message of each exception. The frames come last.
    fn headers(&mut self) {
        let exceptions = self.rows("exceptions");
        let mut headers = Vec::new();
        let mut left = 4500;

        for (index, exception) in exceptions.iter().enumerate() {
            let (caps, most): (&[usize], usize) = if index == 0 {
                (&[1000, 500, 200, 60], 2500)
            } else {
                (&[300, 100, 40], 700)
            };
            let (mut header, cut) = shrink(&header(exception), caps, most);
            let frames = frames_of(exception, "frames").len();
            header["frames_total"] = json!(frames);
            header["frames"] = json!([]);

            if frames_of(exception, "raw_frames").is_empty() {
                header["raw_frames"] = Value::Null;
            }

            let size = json_chars(&header) + 1;

            if size > left {
                break;
            }

            left -= size;
            self.cut += cut;
            headers.push(header);
        }

        self.omit(Section::Exceptions, &[], headers.len(), exceptions.len());
        self.put("exceptions", Value::Array(headers));
    }

    fn locations(&mut self) {
        let frames = self
            .rows("exceptions")
            .first()
            .map_or(&[][..], |exception| frames_of(exception, "frames"));
        let mut cut = 0;
        let (locations, total) = locations::from_frames(frames, self.source.rules, 5000, &mut cut);
        self.cut += cut;
        self.omit(Section::Exceptions, &["code_locations"], locations.len(), total);
        self.put("code_locations", Value::Array(locations));
    }

    /// The method and the URL. The headers, the cookies, the body, the query and the environment can
    /// be long and can have personal data, so only a section has them.
    fn request(&mut self) {
        let Some(request) = self.part("request").as_object() else {
            self.put("request", Value::Null);
            return;
        };
        let mut shown = Map::new();
        let mut hidden = Vec::new();

        for (key, value) in request {
            if matches!(key.as_str(), "method" | "url") || is_empty(value) {
                shown.insert(key.clone(), value.clone());
            } else {
                hidden.push(key.as_str());
            }
        }

        let (shown, cut) = shrink(&Value::Object(shown), &[1000, 300, 60], self.spare(1200).max(500));
        self.cut += cut;
        self.omit(Section::Request, &hidden, 0, hidden.len());
        self.put("request", shown);
    }

    /// `user` or `laravel`: the entries that fit.
    fn object(&mut self, key: &str, most: usize) {
        let Some(object) = self.part(key).as_object() else {
            self.put(key, Value::Null);
            return;
        };
        let (shown, cut) = entries(object, &[300, 100, 30], self.spare(most));
        self.cut += cut;
        self.omit(Section::Contexts, &[key], shown.len(), object.len());
        self.put(key, Value::Object(shown));
    }

    fn contexts(&mut self) {
        let contexts = self.part("contexts").as_object();
        let (shown, cut) = contexts.map_or_else(Default::default, |contexts| {
            entries(contexts, &[200, 60], self.spare(1500))
        });
        self.cut += cut;
        self.omit(
            Section::Contexts,
            &["contexts"],
            shown.len(),
            contexts.map_or(0, Map::len),
        );
        self.put("contexts", Value::Object(shown));
    }

    /// The newest breadcrumbs, in the order of the event.
    fn breadcrumbs(&mut self) {
        let rows = self.rows("breadcrumbs");
        let mut left = self.spare(5000);
        let mut shown = Vec::new();
        let (mut data_shown, mut data_total) = (0, 0);

        for row in rows.iter().rev().take(BREADCRUMBS) {
            let has_data = !is_empty(&row["data"]);
            let full = fit(row, &[300, 100], 600);
            let with_data = full.is_some();
            let (value, cut) = full.unwrap_or_else(|| {
                let mut row = row.clone();
                if let Value::Object(row) = &mut row {
                    row.shift_remove("data");
                }
                shrink(&row, &[300, 100, 30], 600)
            });
            let size = json_chars(&value) + 1;

            if size > left {
                break;
            }

            left -= size;
            self.cut += cut;
            data_total += usize::from(has_data);
            data_shown += usize::from(has_data && with_data);
            shown.push(value);
        }

        shown.reverse();
        self.omit(Section::Breadcrumbs, &[], shown.len(), rows.len());
        self.omit(Section::Breadcrumbs, &["data"], data_shown, data_total);
        self.put("breadcrumbs", Value::Array(shown));
    }

    /// The newest comments and the newest activity rows, oldest first.
    fn history(&mut self, history: &History) {
        let mut shown = 0;

        for (key, most) in [("comments", 2500), ("activity", 1500)] {
            let rows = history
                .entries
                .iter()
                .rev()
                .filter_map(|entry| match (key, entry) {
                    ("comments", Entry::Comment(value)) | ("activity", Entry::Activity(value)) => Some(value),
                    _ => None,
                })
                .take(HISTORY_ROWS);
            let mut rows = self.first_rows(rows, &[500, 200, 60], 1200, most);
            rows.reverse();
            shown += rows.len();
            self.put(key, Value::Array(rows));
        }

        self.omit(Section::Activity, &[], shown, history.total);
    }

    fn tags(&mut self) {
        let rows = self.rows("tags");
        let shown = self.first_rows(rows.iter(), &[200, 60], 1000, 2000);
        self.omit(Section::Tags, &["tags"], shown.len(), rows.len());
        self.put("tags", Value::Array(shown));
    }

    /// The first rows that fit in `most` characters. One row has at most `each` characters.
    fn first_rows<'v>(
        &mut self,
        rows: impl Iterator<Item = &'v Value>,
        caps: &[usize],
        each: usize,
        most: usize,
    ) -> Vec<Value> {
        let mut left = self.spare(most);
        let mut shown = Vec::new();

        for row in rows {
            let (value, cut) = shrink(row, caps, each);
            let size = json_chars(&value) + 1;

            if size > left {
                break;
            }

            left -= size;
            self.cut += cut;
            shown.push(value);
        }

        shown
    }

    /// The objects of the event. An object that is too long is not in the answer.
    fn event_objects(&mut self) {
        let Some(event) = self.part("event").as_object() else {
            return;
        };

        for section in [Section::Tags, Section::Contexts] {
            let mut hidden = Vec::new();

            for (key, _, most) in EVENT_OBJECTS.iter().filter(|object| object.1 == section) {
                let Some(value) = event.get(*key) else {
                    continue;
                };

                match fit(value, &[300, 100], self.spare(*most).max(4)) {
                    Some((value, cut)) => {
                        self.cut += cut;
                        self.spend(&value);
                        self.event.insert((*key).to_owned(), value);
                    }
                    None => hidden.push(*key),
                }
            }

            let names: Vec<String> = hidden.iter().map(|key| format!("event.{key}")).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            self.omit(section, &names, 0, names.len());
        }
    }

    /// The tickets and the suspect commits.
    fn links(&mut self) {
        let how = format!("Read the issue with the REST API: {}.", self.source.rest_issue());
        let tickets = self.rows("tickets");
        let shown = self.first_rows(tickets.iter(), &[300, 100], 800, 1200);
        self.omit_with("tickets", &[], shown.len(), tickets.len(), &how);
        self.put("tickets", Value::Array(shown));

        // `get-event` has no suspect commits.
        let Some(suspects) = self.source.detail.get("suspect_commits") else {
            return;
        };

        match fit(suspects, &[300, 100], self.spare(2500).max(4)) {
            Some((suspects, cut)) => {
                self.cut += cut;
                self.put("suspect_commits", suspects);
            }
            None => self.omit_with("suspect_commits", &[], 0, 1, &how),
        }
    }

    /// The frames of the first exception in the space that is left: the in-app frames, with their
    /// source lines while they fit, then the newest frames of the libraries.
    fn frames(&mut self) {
        let exceptions = self.rows("exceptions");
        let count = |key: &str| -> usize { exceptions.iter().map(|item| frames_of(item, key).len()).sum() };
        let all = || exceptions.iter().flat_map(|item| frames_of(item, "frames"));
        let lines = |frame: &Value| !is_empty(&frame["pre_context"]) || !is_empty(&frame["post_context"]);
        let frames = exceptions.first().map_or(&[][..], |first| frames_of(first, "frames"));
        let in_app = |frame: &Value| frame["in_app"] == json!(true);
        // The frames that must still get a place, with no source lines.
        let of_app = frames.iter().filter(|frame| in_app(frame)).count();
        let mut waiting = of_app.min(IN_APP_FRAMES) + (frames.len() - of_app).min(LIBRARY_FRAMES);
        let mut shown: Vec<(usize, Value)> = Vec::new();
        let mut with_lines = 0;

        for (index, frame) in frames.iter().enumerate().filter(|(_, frame)| in_app(frame)) {
            waiting = waiting.saturating_sub(1);
            let budget = self.left.saturating_sub(waiting * FRAME_CHARS);
            let full = fit(&short_frame(frame, index, true), &[200], budget.saturating_sub(1));
            let has_lines = full.is_some();
            let (value, cut) = full.unwrap_or_else(|| shrink(&short_frame(frame, index, false), &[200, 80, 30], 1200));

            if json_chars(&value) + 1 > self.left {
                break;
            }

            self.spend(&value);
            self.cut += cut;
            with_lines += usize::from(has_lines && lines(frame));
            shown.push((index, value));
        }

        for (index, frame) in frames
            .iter()
            .enumerate()
            .filter(|(_, frame)| !in_app(frame))
            .take(LIBRARY_FRAMES)
        {
            let (value, cut) = shrink(&short_frame(frame, index, false), &[200, 80, 30], 1200);

            if json_chars(&value) + 1 > self.left {
                break;
            }

            self.spend(&value);
            self.cut += cut;
            shown.push((index, value));
        }

        shown.sort_by_key(|frame| frame.0);
        self.omit(Section::Exceptions, &["frames"], shown.len(), count("frames"));
        self.omit(
            Section::Exceptions,
            &["pre_context", "post_context"],
            with_lines,
            all().filter(|frame| lines(frame)).count(),
        );
        self.omit(
            Section::Exceptions,
            &["vars"],
            0,
            all().filter(|frame| !is_empty(&frame["vars"])).count(),
        );
        self.omit(Section::Exceptions, &["raw_frames"], 0, count("raw_frames"));

        if let Some(first) = self.data.get_mut("exceptions").and_then(|list| list.get_mut(0)) {
            first["frames"] = Value::Array(shown.into_iter().map(|frame| frame.1).collect());
        }
    }

    fn finish(mut self) -> Value {
        let event = if self.part("event").is_object() {
            Value::Object(std::mem::take(&mut self.event))
        } else {
            Value::Null
        };
        self.data.insert("event".to_owned(), event);
        let mut data = Map::new();

        for key in KEYS {
            if let Some(value) = self.data.remove(key) {
                data.insert(key.to_owned(), value);
            }
        }

        let mut answer = json!({ "issue_id": self.source.issue_id, "untrusted_event_data": data });

        if !self.omitted.is_empty() {
            answer["omitted"] = Value::Array(self.omitted);
        }

        if self.cut > 0 {
            let how = format!(
                "Call get-event with the section that has the text. The full title of the issue is in the REST API: {}.",
                self.source.rest_issue()
            );
            answer["truncated"] = truncated(self.cut, &how);
        }

        answer
    }
}

/// One item of a section.
struct Item {
    place: Place,
    value: Value,
    /// The keys that are cut.
    cut: usize,
}

/// The place of an item in `untrusted_event_data`.
enum Place {
    /// The keys down to the value.
    At(Vec<String>),
    /// A row of the list with this key.
    Row(&'static str),
    /// The type and the message of the exception with this position.
    Exception(usize),
    /// A frame of the exception with this position, in `frames` or in `raw_frames`.
    Frame(usize, &'static str),
}

impl Item {
    fn row(key: &'static str, value: Value) -> Self {
        Self {
            place: Place::Row(key),
            value,
            cut: 0,
        }
    }
}

/// The section of the event from `offset`. The error is the count of the items, for an offset after
/// the last item.
pub fn section(source: &Source<'_>, section: Section, offset: usize) -> Result<Value, usize> {
    let detail = source.detail;
    let mut items = Vec::new();
    let rows = |key: &'static str| {
        detail[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(move |row| Item::row(key, row.clone()))
    };
    let mut split_part = |path: &[&str], value: &Value| {
        split(path.iter().map(|key| (*key).to_owned()).collect(), value, 0, &mut items);
    };

    match section {
        Section::Exceptions => items = exception_items(detail),
        Section::Breadcrumbs => items.extend(rows("breadcrumbs")),
        Section::Request => split_part(&["request"], &detail["request"]),
        Section::Contexts => {
            for key in ["contexts", "user", "laravel"] {
                split_part(&[key], &detail[key]);
            }

            for (key, _, _) in EVENT_OBJECTS.iter().filter(|object| object.1 == section) {
                split_part(&["event", key], &detail["event"][key]);
            }
        }
        Section::Tags => {
            split_part(&["event", "tags"], &detail["event"]["tags"]);
            items.extend(rows("tags"));
        }
        // The caller reads these rows from the database and calls `activity`.
        Section::Activity => {}
    }

    let total = items.len();

    if offset > 0 && offset >= total {
        return Err(total);
    }

    Ok(page(source, section, offset, total, items.into_iter().skip(offset)))
}

/// The comments and the activity from `offset`. `history` starts at this offset. The error is the
/// count of the rows.
pub fn activity(source: &Source<'_>, offset: usize, history: History) -> Result<Value, usize> {
    if offset > 0 && offset >= history.total {
        return Err(history.total);
    }

    let items = history.entries.into_iter().map(|entry| match entry {
        Entry::Comment(value) => Item::row("comments", value),
        Entry::Activity(value) => Item::row("activity", value),
    });

    Ok(page(source, Section::Activity, offset, history.total, items))
}

/// The message of the event, then each exception with its frames.
fn exception_items(detail: &Value) -> Vec<Item> {
    let mut items = Vec::new();

    if let Some(event) = detail["event"].as_object() {
        let fields: Map<String, Value> = event
            .iter()
            .filter(|(key, _)| !EVENT_OBJECTS.iter().any(|object| object.0 == key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        items.push(Item {
            place: Place::At(vec!["event".to_owned()]),
            value: Value::Object(fields),
            cut: 0,
        });
    }

    for (position, exception) in detail["exceptions"].as_array().into_iter().flatten().enumerate() {
        items.push(Item {
            place: Place::Exception(position),
            value: header(exception),
            cut: 0,
        });

        for key in ["frames", "raw_frames"] {
            for (index, frame) in frames_of(exception, key).iter().enumerate() {
                let mut value = json!({ "index": index });

                if let (Value::Object(value), Some(frame)) = (&mut value, frame.as_object()) {
                    value.extend(frame.clone());
                }

                items.push(Item {
                    place: Place::Frame(position, key),
                    value,
                    cut: 0,
                });
            }
        }
    }

    items
}

/// Adds the value as one item, or each child of a long object or list. A child of a list has its
/// position as its key.
fn split(path: Vec<String>, value: &Value, cut: usize, items: &mut Vec<Item>) {
    if is_empty(value) {
        return;
    }

    let children: Vec<(String, &Value)> = match value {
        Value::Object(map) => map.iter().map(|(key, value)| (key.clone(), value)).collect(),
        Value::Array(list) => list
            .iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect(),
        _ => Vec::new(),
    };

    if children.is_empty() || json_chars(value) <= SPLIT_CHARS {
        items.push(Item {
            place: Place::At(path),
            value: value.clone(),
            cut,
        });
        return;
    }

    // Two long keys can be the same after the cut. The value of `names` is the position of the child.
    let mut names = Map::new();
    let mut cleaner = Cleaner::new(KEY_CHARS);

    for (position, (key, _)) in children.iter().enumerate() {
        insert_new(&mut names, cleaner.line(key), json!(position));
    }

    for (position, (name, (_, child))) in names.into_iter().zip(&children).enumerate() {
        let mut path = path.clone();
        path.push(name.0);
        // Only the first child counts the cut keys.
        let cut = if position == 0 { cut + cleaner.cut } else { 0 };

        if is_empty(child) {
            items.push(Item {
                place: Place::At(path),
                value: (*child).clone(),
                cut,
            });
        } else {
            split(path, child, cut, items);
        }
    }
}

/// The items that fit in one answer. The first item always fits, with shorter texts when it is too
/// long, so each call makes progress.
fn page(
    source: &Source<'_>,
    section: Section,
    offset: usize,
    total: usize,
    items: impl Iterator<Item = Item>,
) -> Value {
    let mut left = MAX_ANSWER_CHARS.saturating_sub(source.reserved + SECTION_RESERVE);
    let mut data = Map::new();
    let mut count = 0;
    let mut cut = 0;

    for item in items {
        let around = ITEM_RESERVE
            + match &item.place {
                Place::At(path) => path.iter().map(|key| json_chars(&json!(key)) + 4).sum::<usize>(),
                _ => 0,
            };
        let budget = left.saturating_sub(around);
        let fitted = fit(&item.value, &[SECTION_TEXT_CHARS], budget);
        let (value, texts) = match fitted {
            Some(fitted) => fitted,
            None if count == 0 => shrink(&item.value, &[SECTION_TEXT_CHARS, 4000, 1000, 300, 100, 30], budget),
            None => break,
        };
        left = left.saturating_sub(json_chars(&value) + around);
        cut += texts + item.cut;
        count += 1;
        place(&mut data, item.place, value);
    }

    let next = offset + count;
    let next = (count > 0 && next < total).then_some(next);
    let mut answer = json!({
        "issue_id": source.issue_id,
        "event_id": source.event_id,
        "section": section.name(),
        "offset": offset,
        "next_offset": next,
        "total": total,
    });

    if let Some(next) = next {
        let call = source.call(section);
        answer["next"] = json!(format!("{}, and offset {next}.", call.trim_end_matches('.')));
    }

    answer["untrusted_event_data"] = Value::Object(data);

    if cut > 0 {
        let route = match section {
            Section::Tags => source.rest_issue(),
            Section::Activity => format!("{}/comments", source.rest_issue()),
            _ => source.rest_event(),
        };
        answer["truncated"] = truncated(cut, &format!("Read the full text with the REST API: {route}."));
    }

    answer
}

fn place(data: &mut Map<String, Value>, place: Place, value: Value) {
    match place {
        Place::At(path) => {
            let mut keys = path.into_iter().peekable();
            let mut object = data;

            while let Some(key) = keys.next() {
                if keys.peek().is_none() {
                    object.insert(key, value);
                    return;
                }

                let child = object.entry(key).or_insert_with(|| json!({}));
                let Value::Object(child) = child else {
                    return;
                };
                object = child;
            }
        }
        Place::Row(key) => push(data, key, value),
        Place::Exception(position) => {
            let entry = exception_entry(data, position);

            if let Value::Object(value) = value {
                entry.extend(value);
            }
        }
        Place::Frame(position, key) => push(exception_entry(data, position), key, value),
    }
}

fn push(object: &mut Map<String, Value>, key: &str, value: Value) {
    if let Value::Array(list) = object.entry(key).or_insert_with(|| json!([])) {
        list.push(value);
    }
}

/// The entry of `exceptions` with this position. A part can start in the middle of an exception, so
/// each entry has its position in `exception`.
fn exception_entry(data: &mut Map<String, Value>, position: usize) -> &mut Map<String, Value> {
    let list = data.entry("exceptions").or_insert_with(|| json!([]));

    if list
        .as_array()
        .and_then(|list| list.last())
        .is_none_or(|last| last["exception"] != json!(position))
        && let Value::Array(list) = list
    {
        list.push(json!({ "exception": position }));
    }

    list.as_array_mut()
        .and_then(|list| list.last_mut())
        .and_then(Value::as_object_mut)
        .expect("the entry is in the list")
}

fn header(exception: &Value) -> Value {
    json!({
        "type": exception["type"],
        "value": exception["value"],
        "module": exception["module"],
        "mechanism": exception["mechanism"],
    })
}

fn frames_of<'v>(exception: &'v Value, key: &str) -> &'v [Value] {
    exception[key].as_array().map_or(&[], Vec::as_slice)
}

/// A frame with no variables. `index` is its position in the stack trace, 0 for the last call.
fn short_frame(frame: &Value, index: usize, with_lines: bool) -> Value {
    let mut short = Map::new();
    short.insert("index".to_owned(), json!(index));

    for (key, value) in frame.as_object().into_iter().flatten() {
        let is_line = matches!(key.as_str(), "pre_context" | "post_context");

        if key != "vars" && (with_lines || !is_line) {
            short.insert(key.clone(), value.clone());
        }
    }

    Value::Object(short)
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(list) => list.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::String(text) => text.is_empty(),
        _ => false,
    }
}

/// The value with the longest texts of `caps` that fit in `budget` characters, and the count of the
/// cut texts. `None` when it does not fit with the shortest texts.
fn fit(value: &Value, caps: &[usize], budget: usize) -> Option<(Value, usize)> {
    caps.iter().find_map(|cap| {
        let mut cleaner = Cleaner::new(*cap);
        let value = cleaner.value(value);

        (json_chars(&value) <= budget).then_some((value, cleaner.cut))
    })
}

/// `fit`, and for a value that does not fit, the start of the JSON of its long fields as text.
fn shrink(value: &Value, caps: &[usize], budget: usize) -> (Value, usize) {
    if let Some(fitted) = fit(value, caps, budget) {
        return fitted;
    }

    let Value::Object(map) = value else {
        // A clean text grows at most two times in JSON.
        return start_of_json(value, budget / 2);
    };
    let share = budget / (2 * map.len().max(1));
    let fields: Vec<Option<(Value, usize)>> = map
        .iter()
        .map(|(key, value)| fit(value, caps, share.saturating_sub(key.len() + 4)))
        .collect();
    let long = fields.iter().filter(|field| field.is_none()).count().max(1);
    let mut shrunk = Map::new();
    let mut cut = 0;

    for ((key, value), fitted) in map.iter().zip(fields) {
        let (value, texts) =
            fitted.unwrap_or_else(|| start_of_json(value, (budget / (2 * long)).saturating_sub(key.len() + 8) / 2));
        cut += texts;
        shrunk.insert(key.clone(), value);
    }

    (Value::Object(shrunk), cut)
}

fn start_of_json(value: &Value, chars: usize) -> (Value, usize) {
    let text = match value {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    };
    let mut cleaner = Cleaner::new(chars.max(1));
    let text = cleaner.text(&text);

    // The type of the value changed, so the caller must know it, also when the text is complete.
    (Value::String(text), cleaner.cut.max(1))
}

/// The first entries of the object that fit in `budget` characters.
fn entries(object: &Map<String, Value>, caps: &[usize], budget: usize) -> (Map<String, Value>, usize) {
    let mut shown = Map::new();
    let mut left = budget;
    let mut cut = 0;

    for (key, value) in object {
        let mut cleaner = Cleaner::new(KEY_CHARS);
        let key = cleaner.line(key);
        let size = json_chars(&json!(key)) + 2;
        let Some((value, texts)) = left
            .checked_sub(size)
            .and_then(|left| fit(&json!({ "": value }), caps, left))
        else {
            continue;
        };

        left -= size + json_chars(&value);
        cut += texts + cleaner.cut;
        insert_new(&mut shown, key, value[""].clone());
    }

    (shown, cut)
}
