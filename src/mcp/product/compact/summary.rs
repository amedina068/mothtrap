//! The answer with no `section`: what an agent needs for a fix, in the order of its importance.
//!
//! Each part takes the space that it needs from what is left, and the next part gets the rest. No
//! space is kept for a part, so nothing stays empty while `omitted` names a part that fits. The
//! order:
//!
//! 1. The issue, and the type and the message of the first and the last exception. The last one is
//!    the root cause.
//! 2. The crash: the newest frame of the app, with its source lines, from the first exception that
//!    has such a frame. A failed queue job has a wrapper with no frame of the app. Then the code
//!    locations.
//! 3. The newest frame of the app in the root cause, with its source lines.
//! 4. The event, the other exceptions, the other frames of the app with no source lines, the user,
//!    the request and the tags.
//! 5. The last breadcrumbs, the tickets and the comments. Then the source lines of the other frames
//!    of the app, from new to old, up to the first one that does not fit. Then the newest frames of
//!    the libraries and the contexts.
//! 6. The space that is left goes to more exceptions, locations, frames and breadcrumbs, and to the
//!    source lines of the library frames.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::super::locations::{self, AppFrame};
use super::fit::{View, entries, fit, is_empty, shrink};
use super::{
    EVENT_OBJECTS, HISTORY_ROWS, MAX_ANSWER_CHARS, Section, Source, event_fields, frame_view, frames_of, header,
};
use crate::mcp::text::{json_chars, truncated};
use crate::queries::issue_history::{Entry, History};

/// The first estimate of the characters around the data: the ids, the keys of the parts, `omitted`
/// and `truncated`.
const AROUND: usize = 900;

/// The most characters of one frame with its source lines, and with no source lines.
const FRAME_WITH_LINES: usize = 4500;
const FRAME: usize = 1200;

/// The most frames of a library before the contexts.
const LIBRARY_FRAMES: usize = 5;

const NO_LIMIT: usize = usize::MAX;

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

/// The answer with no section. The size of `omitted` is known only at the end, so an answer that is
/// too long is made again with less space for the data.
pub fn summary(source: &Source<'_>, history: &History) -> Value {
    let most = MAX_ANSWER_CHARS.saturating_sub(source.reserved);
    let mut around = AROUND;

    loop {
        let answer = Summary::new(source, most.saturating_sub(around)).build(history);
        let size = json_chars(&answer);

        // With no space for the data, the answer has only the short parts.
        if size <= most || around >= most {
            return answer;
        }

        around += size - most;
    }
}

/// A frame in the answer.
struct Shown {
    value: Value,
    size: usize,
    cut: usize,
    has_lines: bool,
}

struct Summary<'a> {
    source: &'a Source<'a>,
    exceptions: &'a [Value],
    /// The exception with the crash frame.
    crash: usize,
    app_frames: Vec<AppFrame<'a>>,
    /// The characters that are left for the data.
    left: usize,
    /// The texts that are cut.
    cut: usize,
    data: Map<String, Value>,
    event: Map<String, Value>,
    /// The type and the message of the exceptions, by position.
    headers: BTreeMap<usize, Value>,
    /// The frames, by exception and index.
    frames: BTreeMap<(usize, usize), Shown>,
    locations: Vec<Value>,
    breadcrumbs: Breadcrumbs,
    omitted: Vec<Value>,
}

/// The breadcrumbs in the answer, newest first.
#[derive(Default)]
struct Breadcrumbs {
    rows: Vec<Value>,
    /// The rows that have data in the event, and the rows that have it in the answer.
    data_total: usize,
    data_shown: usize,
}

impl<'a> Summary<'a> {
    fn new(source: &'a Source<'a>, left: usize) -> Self {
        let exceptions = source.detail["exceptions"].as_array().map_or(&[][..], Vec::as_slice);
        let first_with = |is_match: fn(&Value) -> bool| {
            exceptions
                .iter()
                .position(|exception| frames_of(exception, "frames").iter().any(is_match))
        };
        let crash = first_with(is_app).or_else(|| first_with(|_| true)).unwrap_or(0);

        Self {
            source,
            exceptions,
            crash,
            app_frames: locations::app_frames(exceptions, crash),
            left,
            cut: 0,
            data: Map::new(),
            event: Map::new(),
            headers: BTreeMap::new(),
            frames: BTreeMap::new(),
            locations: Vec::new(),
            breadcrumbs: Breadcrumbs::default(),
            omitted: Vec::new(),
        }
    }

    fn build(mut self, history: &History) -> Value {
        self.issue();
        self.main_headers();

        self.crash_frame();
        self.locations(5000);
        self.root_cause_frame();

        self.event();
        self.other_headers(5000);
        self.app_frames(6000);
        self.object("user", 800);
        self.object("laravel", 800);
        self.request();
        self.tags();

        self.breadcrumbs(5000);
        self.links();
        self.history(history);
        self.source_lines();
        self.library_frames(LIBRARY_FRAMES);
        self.event_objects();
        self.contexts();

        self.other_headers(NO_LIMIT);
        self.locations(NO_LIMIT);
        self.app_frames(NO_LIMIT);
        self.breadcrumbs(NO_LIMIT);
        self.library_frames(NO_LIMIT);
        self.library_source_lines();

        self.finish()
    }

    fn part(&self, key: &str) -> &'a Value {
        &self.source.detail[key]
    }

    fn rows(&self, key: &str) -> &'a [Value] {
        self.part(key).as_array().map_or(&[], Vec::as_slice)
    }

    fn spend(&mut self, value: &Value) {
        self.left = self.left.saturating_sub(json_chars(value) + 1);
    }

    fn put(&mut self, key: &str, value: Value) {
        self.spend(&value);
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
        let (issue, cut) = shrink(&View::Ref(self.part("issue")), &[1100, 600, 300, 100], 3000);
        self.cut += cut;
        self.put("issue", issue);
        self.put("navigation", self.part("navigation").clone());
    }

    /// The first exception, the root cause and the exception with the crash frame.
    fn main_headers(&mut self) {
        let last = self.exceptions.len().saturating_sub(1);

        for position in [0, last, self.crash] {
            self.header(position, &[2000, 1000, 500, 200, 60], 3000, NO_LIMIT);
        }
    }

    /// The exceptions from the outside to the root cause, in at most `most` characters.
    fn other_headers(&mut self, most: usize) {
        let floor = self.left.saturating_sub(most);

        for position in 0..self.exceptions.len() {
            if !self.header(position, &[500, 200, 60], 900, self.left - floor) {
                break;
            }
        }
    }

    /// Whether the exception has its type and its message in the answer. `each` is the size of a
    /// header with short texts, and `left` is the space for it.
    fn header(&mut self, position: usize, caps: &[usize], each: usize, left: usize) -> bool {
        let Some(exception) = self.exceptions.get(position) else {
            return false;
        };

        if self.headers.contains_key(&position) {
            return true;
        }

        let (mut value, cut) = shrink(&header(exception, position), caps, each);
        value["frames_total"] = json!(frames_of(exception, "frames").len());
        value["frames"] = json!([]);

        if frames_of(exception, "raw_frames").is_empty() {
            value["raw_frames"] = Value::Null;
        }

        if json_chars(&value) >= left.min(self.left) {
            return false;
        }

        self.cut += cut;
        self.spend(&value);
        self.headers.insert(position, value);

        true
    }

    /// The newest frame of the app. An event with no such frame shows the newest frame.
    fn crash_frame(&mut self) {
        let index = self.app_frames.first().map_or(0, |at| at.index);
        self.frame_with_lines(self.crash, index);
    }

    /// The last exception with a frame of the app is the root cause of the app.
    fn root_cause_frame(&mut self) {
        let newest = |exception: &Value| frames_of(exception, "frames").iter().position(is_app);
        let root = (0..self.exceptions.len())
            .rev()
            .find_map(|position| Some((position, newest(&self.exceptions[position])?)));

        if let Some((position, index)) = root {
            self.frame_with_lines(position, index);
        }
    }

    /// Whether the frame has its source lines in the answer. When they do not fit, the frame has no
    /// source lines.
    fn frame_with_lines(&mut self, exception: usize, index: usize) -> bool {
        let Some(frame) = self.frame_at(exception, index) else {
            return false;
        };
        let known = self.frames.get(&(exception, index));

        if known.is_some_and(|shown| shown.has_lines) {
            return true;
        }

        // The frame with its source lines replaces the frame with none.
        let left = self.left + known.map_or(0, |shown| shown.size);
        let view = short_frame(frame, index, true);

        match fit(
            &view,
            &[300, 200, 120, 60],
            left.saturating_sub(1).min(FRAME_WITH_LINES),
        ) {
            Some((value, cut)) => {
                self.show_frame((exception, index), value, cut, true);
                true
            }
            None => {
                self.frame(exception, index);
                false
            }
        }
    }

    /// Whether the frame is in the answer.
    fn frame(&mut self, exception: usize, index: usize) -> bool {
        let Some(frame) = self.frame_at(exception, index) else {
            return false;
        };

        if self.frames.contains_key(&(exception, index)) {
            return true;
        }

        let (value, cut) = shrink(&short_frame(frame, index, false), &[200, 80, 30], FRAME);

        if json_chars(&value) >= self.left {
            return false;
        }

        self.show_frame((exception, index), value, cut, false);

        true
    }

    /// The frame, when its exception is in the answer.
    fn frame_at(&self, exception: usize, index: usize) -> Option<&'a Value> {
        self.headers.get(&exception)?;

        frames_of(self.exceptions.get(exception)?, "frames").get(index)
    }

    fn show_frame(&mut self, at: (usize, usize), value: Value, cut: usize, has_lines: bool) {
        let size = json_chars(&value) + 1;
        let shown = Shown {
            value,
            size,
            cut,
            has_lines,
        };
        let old = self.frames.insert(at, shown).map_or(0, |old| old.size);
        self.left = (self.left + old).saturating_sub(size);
    }

    /// The frames of the app with no source lines, newest first, in at most `most` characters.
    fn app_frames(&mut self, most: usize) {
        let floor = self.left.saturating_sub(most);

        for at in self.app_frames.clone() {
            if self.left <= floor || (self.headers.contains_key(&at.exception) && !self.frame(at.exception, at.index)) {
                break;
            }
        }
    }

    /// The source lines of the frames of the app, newest first, up to the first that does not fit.
    fn source_lines(&mut self) {
        for at in self.app_frames.clone() {
            if self.frames.contains_key(&(at.exception, at.index)) && !self.frame_with_lines(at.exception, at.index) {
                break;
            }
        }
    }

    /// The newest frames that are not in the answer: the exception of the crash, and then the
    /// others.
    fn library_frames(&mut self, most: usize) {
        let others = (0..self.exceptions.len()).filter(|exception| *exception != self.crash);
        let order: Vec<usize> = std::iter::once(self.crash).chain(others).collect();
        let mut count = 0;

        for exception in order {
            let Some(value) = self
                .exceptions
                .get(exception)
                .filter(|_| self.headers.contains_key(&exception))
            else {
                continue;
            };

            for index in 0..frames_of(value, "frames").len() {
                if self.frames.contains_key(&(exception, index)) {
                    continue;
                }

                if count == most || !self.frame(exception, index) {
                    return;
                }

                count += 1;
            }
        }
    }

    /// The source lines of the other frames, up to the first frame that does not fit.
    fn library_source_lines(&mut self) {
        let mut shown: Vec<(usize, usize)> = self.frames.keys().copied().collect();
        shown.sort_by_key(|(exception, index)| (*exception != self.crash, *exception, *index));

        for (exception, index) in shown {
            if !self.frame_with_lines(exception, index) {
                break;
            }
        }
    }

    /// The next code locations, in at most `most` characters.
    fn locations(&mut self, most: usize) {
        let floor = self.left.saturating_sub(most);

        while let Some(at) = self.app_frames.get(self.locations.len()) {
            let (location, cut) = locations::location(at, self.source.rules);

            if json_chars(&location) + 1 > self.left - floor {
                break;
            }

            self.cut += cut;
            self.spend(&location);
            self.locations.push(location);
        }
    }

    /// The fields of the event that are not objects.
    fn event(&mut self) {
        if let Some(event) = self.part("event").as_object() {
            let (fields, cut) = shrink(&event_fields(event), &[1000, 300, 150, 60], 2500);
            self.cut += cut;
            self.spend(&fields);

            if let Value::Object(fields) = fields {
                self.event = fields;
            }
        }
    }

    /// The method and the URL. The headers, the cookies, the body, the query and the environment can
    /// be long and can have personal data, so only a section has them.
    fn request(&mut self) {
        let Some(request) = self.part("request").as_object() else {
            self.put("request", Value::Null);
            return;
        };
        let is_shown = |key: &str, value: &Value| matches!(key, "method" | "url") || is_empty(value);
        let shown = request.iter().filter(|(key, value)| is_shown(key, value));
        let hidden: Vec<&str> = request
            .iter()
            .filter(|(key, value)| !is_shown(key, value))
            .map(|(key, _)| key.as_str())
            .collect();
        let shown = View::Object(shown.map(|(key, value)| (key.as_str(), Cow::Borrowed(value))).collect());
        let (shown, cut) = shrink(&shown, &[1000, 300, 60], self.left.clamp(500, 1200));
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
        let (shown, cut) = entries(object, &[300, 100, 30], self.left.min(most));
        self.cut += cut;
        self.omit(Section::Contexts, &[key], shown.len(), object.len());
        self.put(key, Value::Object(shown));
    }

    fn contexts(&mut self) {
        let contexts = self.part("contexts").as_object();
        let (shown, cut) = contexts.map_or_else(Default::default, |contexts| {
            entries(contexts, &[200, 60], self.left.min(1500))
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

    /// The next breadcrumbs, from the newest to the oldest, in at most `most` characters. A row that
    /// is too long has no data.
    fn breadcrumbs(&mut self, most: usize) {
        let floor = self.left.saturating_sub(most);
        let rows = self.rows("breadcrumbs").iter().rev().skip(self.breadcrumbs.rows.len());

        for row in rows {
            let has_data = !is_empty(&row["data"]);
            let full = fit(&View::Ref(row), &[300, 100], 600);
            let with_data = full.is_some();
            let (value, cut) = full.unwrap_or_else(|| {
                let fields = row.as_object().into_iter().flatten();
                let fields = fields.filter(|(key, _)| key.as_str() != "data");
                let row = View::Object(
                    fields
                        .map(|(key, value)| (key.as_str(), Cow::Borrowed(value)))
                        .collect(),
                );

                shrink(&row, &[300, 100, 30], 600)
            });

            if json_chars(&value) + 1 > self.left - floor {
                break;
            }

            self.cut += cut;
            self.spend(&value);
            self.breadcrumbs.data_total += usize::from(has_data);
            self.breadcrumbs.data_shown += usize::from(has_data && with_data);
            self.breadcrumbs.rows.push(value);
        }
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
        let mut left = self.left.min(most);
        let mut shown = Vec::new();

        for row in rows {
            let (value, cut) = shrink(&View::Ref(row), caps, each);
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

                // `null` and `{}` always fit.
                match fit(&View::Ref(value), &[300, 100], self.left.min(*most).max(4)) {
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

        match fit(&View::Ref(suspects), &[300, 100], self.left.clamp(4, 2500)) {
            Some((suspects, cut)) => {
                self.cut += cut;
                self.put("suspect_commits", suspects);
            }
            None => self.omit_with("suspect_commits", &[], 0, 1, &how),
        }
    }

    /// The counts of the exceptions, the locations, the frames and the breadcrumbs.
    fn omit_rows(&mut self) {
        let frames = |key: &'static str| self.exceptions.iter().flat_map(move |item| frames_of(item, key));
        let with = |keys: &[&str]| {
            let has_value = |frame: &&Value| keys.iter().any(|key| !is_empty(&frame[*key]));

            frames("frames").filter(has_value).count()
        };
        let lines = ["pre_context", "post_context"];
        let has_lines = |shown: &&Shown| {
            lines
                .iter()
                .any(|key| shown.value.get(*key).is_some_and(|lines| !is_empty(lines)))
        };
        let with_lines = self.frames.values().filter(has_lines).count();
        let (all, all_with_lines, all_with_vars) = (frames("frames").count(), with(&lines), with(&["vars"]));
        let raw = frames("raw_frames").count();

        self.omit(Section::Exceptions, &[], self.headers.len(), self.exceptions.len());
        self.omit(
            Section::Exceptions,
            &["code_locations"],
            self.locations.len(),
            self.app_frames.len(),
        );
        self.omit(Section::Exceptions, &["frames"], self.frames.len(), all);
        self.omit(Section::Exceptions, &lines, with_lines, all_with_lines);
        self.omit(Section::Exceptions, &["vars"], 0, all_with_vars);
        self.omit(Section::Exceptions, &["raw_frames"], 0, raw);

        let rows = self.rows("breadcrumbs").len();
        self.omit(Section::Breadcrumbs, &[], self.breadcrumbs.rows.len(), rows);
        let (shown, total) = (self.breadcrumbs.data_shown, self.breadcrumbs.data_total);
        self.omit(Section::Breadcrumbs, &["data"], shown, total);
    }

    fn finish(mut self) -> Value {
        self.omit_rows();

        for ((exception, _), shown) in self.frames {
            self.cut += shown.cut;

            if let Some(Value::Array(frames)) = self.headers.get_mut(&exception).map(|header| &mut header["frames"]) {
                frames.push(shown.value);
            }
        }

        let event = if self.source.detail["event"].is_object() {
            Value::Object(self.event)
        } else {
            Value::Null
        };
        self.breadcrumbs.rows.reverse();

        for (key, value) in [
            ("event", event),
            ("code_locations", Value::Array(self.locations)),
            ("exceptions", self.headers.into_values().collect()),
            ("breadcrumbs", Value::Array(self.breadcrumbs.rows)),
        ] {
            self.data.insert(key.to_owned(), value);
        }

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

fn is_app(frame: &Value) -> bool {
    frame["in_app"] == json!(true)
}

/// A frame with no variables.
fn short_frame(frame: &Value, index: usize, with_lines: bool) -> View<'_> {
    frame_view(frame, index, |key| {
        key != "vars" && (with_lines || !matches!(key, "pre_context" | "post_context"))
    })
}
