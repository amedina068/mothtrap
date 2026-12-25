//! The answer with no `section`: what an agent needs for a fix, in the order of its importance.
//!
//! Each part takes the space that it needs from what is left, and the next part gets the rest. No
//! space is kept for a part, so nothing stays empty while `omitted` names a part that fits. The
//! order:
//!
//! 1. The issue, and the type and the message of the first and the last exception. The last one is
//!    the root cause. An event with no exception has its message here.
//! 2. The crash: the newest frame of the app, with its source lines, from the first exception that
//!    has such a frame. A failed queue job has a wrapper with no frame of the app. Then the code
//!    locations.
//! 3. The newest frame of the app nearest to the root cause, with its source lines.
//! 4. The event, the other exceptions, the other frames of the app with no source lines, the user,
//!    the request, the tags, and the contexts of the runtime, the system and the browser.
//! 5. The last breadcrumbs, the tickets and the comments. Then the source lines of the other frames
//!    of the app, from new to old, up to the first one that does not fit. Then the newest frames of
//!    the libraries, the data of the event and the other contexts.
//! 6. The space that is left. Each part that is not complete grows, first with a limit and then
//!    with no limit. The rows and the frames grow too. A new part must also grow here. If it does
//!    not, it stays cut in an answer that is almost empty.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value, json};

use super::super::locations::{self, AppFrame};
use super::fit::{View, entries, fit, is_empty, shrink};
use super::{
    EVENT_OBJECTS, HISTORY_ROWS, MAX_ANSWER_CHARS, Section, Source, event_fields, frame_view, frames_of, header,
};
use crate::mcp::text::{CUT_MARK, json_chars, truncated};
use crate::queries::issue_history::{Entry, History};

/// The first estimate of the characters around the data: the ids, the keys of the parts, `omitted`
/// and `truncated`.
const AROUND: usize = 900;

/// The least characters that the second round takes from the data. Each next round takes two times
/// more, so an answer needs at most 8 rounds.
const FIRST_STEP: usize = 250;

/// The most characters of one frame with its source lines, and with no source lines.
const FRAME_WITH_LINES: usize = 4500;
const FRAME: usize = 1200;
const FRAME_CAPS: [usize; 5] = [locations::LINE_CHARS, 200, 120, 60, 30];

/// The texts of a crash frame can be short. The source lines of another frame with cut texts have no
/// value.
const CRASH_CAPS: &[usize] = FRAME_CAPS.split_at(4).0;
const LINES_CAPS: &[usize] = FRAME_CAPS.split_at(2).0;

/// The most frames of a library before the contexts.
const LIBRARY_FRAMES: usize = 5;

const NO_LIMIT: usize = usize::MAX;

/// The contexts that tell where the error happens, and their most characters before the
/// breadcrumbs.
const MAIN_CONTEXTS: [&str; 4] = ["os", "runtime", "browser", "device"];
const MAIN_CONTEXTS_CHARS: usize = 500;

/// The longest texts of a part, from the first try to the last one. A part that grows starts with
/// longer texts and has the short ones too, so it never gets shorter.
const CAPS: [usize; 5] = [1000, 500, 200, 100, 30];
const LONG_CAPS: [usize; 8] = [10_000, 4000, 2000, 1000, 500, 200, 100, 30];

/// The order of the keys in `untrusted_event_data`.
const KEYS: [&str; 16] = [
    "code_locations",
    "issue",
    "event",
    "navigation",
    "exceptions",
    "breadcrumbs",
    "tags",
    "omitted_tags",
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

    fitted(most, |space| Summary::new(source, space).build(history))
}

/// The first answer of `build` that has at most `most` characters. `build` gets the space for the
/// data.
fn fitted(most: usize, mut build: impl FnMut(usize) -> Value) -> Value {
    let mut around = AROUND;
    let mut step = FIRST_STEP;

    loop {
        let answer = build(most.saturating_sub(around));
        let size = json_chars(&answer);

        // With no space for the data, the answer has only the short parts.
        if size <= most || around >= most {
            return answer;
        }

        // With less space, a part can become shorter and the next one longer, so an answer can be too
        // long by a few characters again and again. The step grows, so the count of the rounds is
        // small.
        around += (size - most).max(step);
        step *= 2;
    }
}

/// A value in the answer.
struct Shown {
    value: Value,
    size: usize,
    /// The texts that are cut.
    cut: usize,
}

impl Shown {
    fn new((value, cut): (Value, usize)) -> Self {
        Self {
            size: json_chars(&value) + 1,
            value,
            cut,
        }
    }

    /// The rows of a list, or the entries of an object.
    fn len(&self) -> usize {
        self.value
            .as_array()
            .map(Vec::len)
            .or_else(|| self.value.as_object().map(Map::len))
            .unwrap_or(0)
    }
}

struct Summary<'a> {
    source: &'a Source<'a>,
    exceptions: &'a [Value],
    /// The exception with the crash frame.
    crash: usize,
    app_frames: Vec<AppFrame<'a>>,
    /// The characters that are left for the data.
    left: usize,
    /// The parts that are not in the other fields, by name. The name of a part of the event starts
    /// with `event.`.
    parts: HashMap<String, Shown>,
    /// The type and the message of the exceptions, by position.
    headers: BTreeMap<usize, Shown>,
    /// The frames, by exception and index. The `bool` tells whether the frame has its source lines.
    frames: BTreeMap<(usize, usize), (Shown, bool)>,
    /// The location of each frame of `app_frames`, in the same order.
    locations: Vec<Shown>,
    /// The breadcrumbs, newest first. The `bool` tells whether the row has its data.
    breadcrumbs: Vec<(Shown, bool)>,
    omitted: Vec<Value>,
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
            parts: HashMap::new(),
            headers: BTreeMap::new(),
            frames: BTreeMap::new(),
            locations: Vec::new(),
            breadcrumbs: Vec::new(),
            omitted: Vec::new(),
        }
    }

    fn build(mut self, history: &'a History) -> Value {
        let has_exception = !self.exceptions.is_empty();

        self.issue(&CAPS, 3000);
        self.message(&LONG_CAPS, if has_exception { 1200 } else { 12_000 });
        self.main_headers(&LONG_CAPS[2..], 3000);

        self.crash_frame();
        self.locations(5000);
        self.root_cause_frame();

        self.event_fields(&CAPS, 2500);
        self.other_headers(&CAPS[1..], 900, 5000);
        self.app_frames(6000);
        self.object("user", &CAPS[1..], 800);
        self.object("laravel", &CAPS[1..], 800);
        self.request(&CAPS, 1200);
        self.tags(&CAPS[2..], 2000);
        self.main_contexts();

        self.breadcrumbs(5000);
        self.links(&CAPS[1..], 1200);
        self.history(history, &CAPS[1..], 1200, 2500);
        self.source_lines();
        self.library_frames(LIBRARY_FRAMES);
        for (key, _, most) in EVENT_OBJECTS {
            self.object(&format!("event.{key}"), &CAPS[1..], most);
        }
        self.object("contexts", &CAPS[2..], 1500);

        self.grow(history, 3000);
        self.other_headers(&CAPS[1..], 900, NO_LIMIT);
        self.locations(NO_LIMIT);
        self.app_frames(NO_LIMIT);
        self.breadcrumbs(NO_LIMIT);
        self.library_frames(NO_LIMIT);
        self.grow(history, NO_LIMIT);
        self.breadcrumb_texts();
        self.library_source_lines();

        self.finish(history)
    }

    /// Gives longer texts and more entries to each part that is not complete. `most` is the limit of
    /// one part.
    fn grow(&mut self, history: &'a History, most: usize) {
        self.message(&LONG_CAPS, most);
        self.main_headers(&LONG_CAPS, most);
        self.other_headers(&LONG_CAPS, most, most);
        self.issue(&LONG_CAPS, most);
        self.event_fields(&LONG_CAPS, most);

        for key in ["user", "laravel"] {
            self.object(key, &LONG_CAPS, most);
        }

        self.request(&LONG_CAPS, most);
        self.tags(&LONG_CAPS, most);

        for (key, _, _) in EVENT_OBJECTS {
            self.object(&format!("event.{key}"), &LONG_CAPS, most);
        }

        self.object("contexts", &LONG_CAPS, most);
        self.links(&LONG_CAPS, most);
        self.history(history, &LONG_CAPS, most, most);
    }

    /// The value of a part in the event. The name of a part of the event starts with `event.`.
    fn part(&self, key: &str) -> &'a Value {
        match key.strip_prefix("event.") {
            Some(key) => &self.source.detail["event"][key],
            None => &self.source.detail[key],
        }
    }

    fn rows(&self, key: &str) -> &'a [Value] {
        self.part(key).as_array().map_or(&[], Vec::as_slice)
    }

    /// The space for a part: what is left, and the space that the part has now.
    fn space(&self, key: &str) -> usize {
        self.left + self.parts.get(key).map_or(0, |part| part.size)
    }

    /// Counts the space when a value of `new` characters replaces one of `old` characters. The old
    /// value gives its space back first, because the new one can be longer than what is left.
    fn charge(&mut self, old: usize, new: usize) {
        self.left = (self.left + old).saturating_sub(new);
    }

    fn put(&mut self, key: &str, part: (Value, usize)) {
        let part = Shown::new(part);
        self.charge(self.parts.get(key).map_or(0, |old| old.size), part.size);
        self.parts.insert(key.to_owned(), part);
    }

    /// Shows the value with the longest texts that fit. The part keeps its place when it has no cut
    /// text.
    fn texts(&mut self, key: &str, view: &View<'_>, caps: &[usize], most: usize) {
        let budget = self.space(key).min(most);

        match self.parts.get(key) {
            Some(part) if part.cut == 0 => {}
            Some(part) => {
                if let Some(longer) = fit(view, caps, budget).filter(|longer| json_chars(&longer.0) >= part.size) {
                    self.put(key, longer);
                }
            }
            None => self.put(key, shrink(view, caps, budget)),
        }
    }

    /// Shows a list or an object when it has more rows or longer texts than the part has now.
    fn replace(&mut self, key: &str, new: (Value, usize)) {
        let new = Shown::new(new);
        let is_better = self
            .parts
            .get(key)
            .is_none_or(|old| new.len() > old.len() || (new.len() == old.len() && new.size > old.size));

        if is_better {
            self.put(key, (new.value, new.cut));
        }
    }

    fn is_complete(&self, key: &str, total: usize) -> bool {
        self.parts
            .get(key)
            .is_some_and(|part| part.cut == 0 && part.len() == total)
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

    fn issue(&mut self, caps: &[usize], most: usize) {
        self.texts("issue", &View::Ref(self.part("issue")), caps, most);

        if !self.parts.contains_key("navigation") {
            self.put("navigation", (self.part("navigation").clone(), 0));
        }

        // The number of the tag keys that no section has.
        if !self.part("omitted_tags").is_null() {
            self.put("omitted_tags", (self.part("omitted_tags").clone(), 0));
        }
    }

    /// The first exception, the root cause and the exception with the crash frame.
    fn main_headers(&mut self, caps: &[usize], each: usize) {
        let last = self.exceptions.len().saturating_sub(1);

        for position in [0, last, self.crash] {
            self.header(position, caps, each, NO_LIMIT);
        }
    }

    /// The exceptions from the outside to the root cause, in at most `most` characters.
    fn other_headers(&mut self, caps: &[usize], each: usize, most: usize) {
        let floor = self.left.saturating_sub(most);

        for position in 0..self.exceptions.len() {
            if !self.header(position, caps, each, self.left.saturating_sub(floor)) {
                break;
            }
        }
    }

    /// Whether the exception has its type and its message in the answer. `each` is the limit of the
    /// header, and `space` is what is left for it.
    fn header(&mut self, position: usize, caps: &[usize], each: usize, space: usize) -> bool {
        let Some(exception) = self.exceptions.get(position) else {
            return false;
        };
        let view = header(exception, position);
        let old = self.headers.get(&position).map(|old| (old.size, old.cut));
        let space = space.min(self.left);
        // The counts of the frames.
        let around = 60;

        let (mut value, cut) = match old {
            Some((_, 0)) => return true,
            // The header has a cut text, so it can only grow.
            Some((size, _)) => match fit(&view, caps, (space + size).saturating_sub(around).min(each)) {
                Some(longer) => longer,
                None => return true,
            },
            None => shrink(&view, caps, each.min(3000)),
        };
        value["frames_total"] = json!(frames_of(exception, "frames").len());
        value["frames"] = json!([]);

        if frames_of(exception, "raw_frames").is_empty() {
            value["raw_frames"] = Value::Null;
        }

        let new = Shown::new((value, cut));

        match old {
            Some((size, _)) if new.size <= size => return true,
            None if new.size > space => return false,
            _ => {}
        }

        self.charge(old.map_or(0, |old| old.0), new.size);
        self.headers.insert(position, new);

        true
    }

    /// The newest frame of the app. An event with no such frame shows the newest frame.
    fn crash_frame(&mut self) {
        let index = self.app_frames.first().map_or(0, |at| at.index);
        self.frame_with_lines(self.crash, index, CRASH_CAPS);
    }

    /// The frame of the app that is nearest to the root cause.
    fn root_cause_frame(&mut self) {
        let newest = |exception: &Value| frames_of(exception, "frames").iter().position(is_app);
        let root = (0..self.exceptions.len())
            .rev()
            .find_map(|position| Some((position, newest(&self.exceptions[position])?)));

        // The deepest exception can have only library frames. Then its wrapper has no header yet.
        if let Some((position, index)) = root {
            self.header(position, &LONG_CAPS[2..], 3000, NO_LIMIT);
            self.frame_with_lines(position, index, CRASH_CAPS);
        }
    }

    /// Whether the frame has its source lines in the answer. When they do not fit, the frame has no
    /// source lines.
    fn frame_with_lines(&mut self, exception: usize, index: usize, caps: &[usize]) -> bool {
        let Some(frame) = self.frame_at(exception, index) else {
            return false;
        };
        let known = self.frames.get(&(exception, index));

        if known.is_some_and(|(_, has_lines)| *has_lines) {
            return true;
        }

        // The frame with its source lines replaces the frame with none.
        let space = self.left + known.map_or(0, |(shown, _)| shown.size);
        let budget = space.saturating_sub(1).min(FRAME_WITH_LINES);

        match short_frame(frame, index, true, |view| fit(view, caps, budget)) {
            Some(value) => {
                self.show_frame((exception, index), Shown::new(value), true);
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

        let value = short_frame(frame, index, false, |view| Some(shrink(view, &FRAME_CAPS, FRAME)));
        let Some(shown) = value.map(Shown::new).filter(|shown| shown.size <= self.left) else {
            return false;
        };

        self.show_frame((exception, index), shown, false);

        true
    }

    /// The frame, when its exception is in the answer.
    fn frame_at(&self, exception: usize, index: usize) -> Option<&'a Value> {
        self.headers.get(&exception)?;

        frames_of(self.exceptions.get(exception)?, "frames").get(index)
    }

    fn show_frame(&mut self, at: (usize, usize), shown: Shown, has_lines: bool) {
        let old = self.frames.get(&at).map(|(old, _)| old.size);
        self.charge(old.unwrap_or(0), shown.size);
        self.frames.insert(at, (shown, has_lines));

        if old.is_some() {
            return;
        }

        // The frame has the source line now, so its location does not repeat it.
        let position = self
            .app_frames
            .iter()
            .take(self.locations.len())
            .position(|frame| (frame.exception, frame.index) == at);

        if let Some(position) = position {
            let location = Shown::new(locations::location(&self.app_frames[position], self.source.rules));
            self.charge(self.locations[position].size, location.size);
            self.locations[position] = location;
        }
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
            if self.frames.contains_key(&(at.exception, at.index))
                && !self.frame_with_lines(at.exception, at.index, LINES_CAPS)
            {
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
            if !self.frame_with_lines(exception, index, LINES_CAPS) {
                break;
            }
        }
    }

    /// The next code locations, in at most `most` characters.
    fn locations(&mut self, most: usize) {
        let floor = self.left.saturating_sub(most);

        while let Some(at) = self.app_frames.get(self.locations.len()) {
            let (mut location, mut cut) = locations::location(at, self.source.rules);

            if !self.frames.contains_key(&(at.exception, at.index))
                && let (Some(line), texts) = locations::source_line(at)
            {
                location["context_line"] = line;
                cut += texts;
            }

            let location = Shown::new((location, cut));

            if location.size > self.left - floor {
                break;
            }

            self.charge(0, location.size);
            self.locations.push(location);
        }
    }

    /// The message of the event. It is the only text of an event with no exception.
    fn message(&mut self, caps: &[usize], most: usize) {
        if self.part("event").is_object() {
            self.texts("event.message", &View::Ref(self.part("event.message")), caps, most);
        }
    }

    /// The other fields of the event that are not objects.
    fn event_fields(&mut self, caps: &[usize], most: usize) {
        if let Some(event) = self.part("event").as_object() {
            let View::Object(mut fields) = event_fields(event) else {
                return;
            };
            fields.retain(|(key, _)| *key != "message");
            self.texts("event", &View::Object(fields), caps, most);
        }
    }

    /// The method and the URL. The headers, the cookies, the body, the query and the environment can
    /// be long and can have personal data, so only a section has them.
    fn request(&mut self, caps: &[usize], most: usize) {
        let Some(request) = self.part("request").as_object() else {
            self.put("request", (Value::Null, 0));
            return;
        };
        let shown = request.iter().filter(|(key, value)| is_in_summary(key, value));
        let shown = shown.map(|(key, value)| (key.as_str(), Cow::Borrowed(value)));

        self.texts("request", &View::Object(shown.collect()), caps, most);
    }

    /// An object of the event: all of it, or the entries that fit. The main contexts come first.
    fn object(&mut self, key: &str, caps: &[usize], most: usize) {
        let value = self.part(key);
        let Some(object) = value.as_object() else {
            if self.part("event").is_object() || !key.starts_with("event.") {
                self.put(key, (Value::Null, 0));
            }
            return;
        };

        if self.is_complete(key, object.len()) {
            return;
        }

        let budget = self.space(key).min(most);
        let shown = fit(&View::Ref(value), caps, budget).unwrap_or_else(|| {
            let is_main = |entry: &(&String, &Value)| key == "contexts" && MAIN_CONTEXTS.contains(&entry.0.as_str());
            let main = object.iter().filter(is_main);
            let others = object.iter().filter(|entry| !is_main(entry));
            let (shown, cut) = entries(main.chain(others), caps, budget);

            (Value::Object(shown), cut)
        });

        self.replace(key, shown);
    }

    fn main_contexts(&mut self) {
        let contexts = self.part("contexts").as_object().into_iter().flatten();
        let main = contexts.filter(|(key, _)| MAIN_CONTEXTS.contains(&key.as_str()));
        let (shown, cut) = entries(main, &[200, 60], self.left.min(MAIN_CONTEXTS_CHARS));

        self.replace("contexts", (Value::Object(shown), cut));
    }

    /// The next breadcrumbs, from the newest to the oldest, in at most `most` characters. A row that
    /// is too long has no data.
    fn breadcrumbs(&mut self, most: usize) {
        let floor = self.left.saturating_sub(most);
        let rows = self.rows("breadcrumbs").iter().rev().skip(self.breadcrumbs.len());

        for row in rows {
            let full = fit(&View::Ref(row), &[300, 100], 600);
            let has_data = full.is_some();
            let shown = Shown::new(full.unwrap_or_else(|| {
                let fields = row.as_object().into_iter().flatten();
                let fields = fields.filter(|(key, _)| key.as_str() != "data");
                let row = View::Object(
                    fields
                        .map(|(key, value)| (key.as_str(), Cow::Borrowed(value)))
                        .collect(),
                );

                shrink(&row, &[300, 100, 30], 600)
            }));

            if shown.size > self.left - floor {
                break;
            }

            self.charge(0, shown.size);
            self.breadcrumbs.push((shown, has_data));
        }
    }

    /// The data and the longer texts of the breadcrumbs, from the newest to the oldest, up to the
    /// first row that does not fit.
    fn breadcrumb_texts(&mut self) {
        let rows = self.rows("breadcrumbs").iter().rev();

        for (index, row) in rows.take(self.breadcrumbs.len()).enumerate() {
            let (shown, has_data) = &self.breadcrumbs[index];

            if *has_data && shown.cut == 0 {
                continue;
            }

            let old = shown.size;
            let space = self.left + old;
            let Some(longer) = fit(&View::Ref(row), &LONG_CAPS, space.saturating_sub(1)) else {
                break;
            };
            let longer = Shown::new(longer);

            if longer.size > old {
                self.charge(old, longer.size);
                self.breadcrumbs[index] = (longer, true);
            }
        }
    }

    /// The newest comments and the newest activity rows, oldest first.
    fn history(&mut self, history: &'a History, caps: &[usize], each: usize, most: usize) {
        for key in ["comments", "activity"] {
            let rows = history
                .entries
                .iter()
                .rev()
                .filter_map(|entry| match (key, entry) {
                    ("comments", Entry::Comment(value)) | ("activity", Entry::Activity(value)) => Some(value),
                    _ => None,
                })
                .take(HISTORY_ROWS)
                .collect::<Vec<_>>();
            self.list(key, &rows, caps, each, most, true);
        }
    }

    fn tags(&mut self, caps: &[usize], most: usize) {
        let rows: Vec<&Value> = self.rows("tags").iter().collect();
        self.list("tags", &rows, caps, 1000, most, false);
    }

    /// The first rows that fit in `most` characters. One row has at most `each` characters.
    fn list(&mut self, key: &str, rows: &[&Value], caps: &[usize], each: usize, most: usize, is_reversed: bool) {
        if self.is_complete(key, rows.len()) {
            return;
        }

        let mut left = self.space(key).min(most).saturating_sub(2);
        let each = each.min(left);
        let mut shown = Vec::new();
        let mut cut = 0;

        for row in rows {
            let row = Shown::new(shrink(&View::Ref(row), caps, each));

            if row.size > left {
                break;
            }

            left -= row.size;
            cut += row.cut;
            shown.push(row.value);
        }

        if is_reversed {
            shown.reverse();
        }

        self.replace(key, (Value::Array(shown), cut));
    }

    /// The tickets and the suspect commits.
    fn links(&mut self, caps: &[usize], most: usize) {
        let tickets: Vec<&Value> = self.rows("tickets").iter().collect();
        self.list("tickets", &tickets, caps, 800, most, false);

        // `get-event` has no suspect commits.
        if let Some(suspects) = self.source.detail.get("suspect_commits")
            && self.parts.get("suspect_commits").is_none_or(|part| part.cut > 0)
        {
            let budget = self.space("suspect_commits").min(most.max(2500)).max(4);

            if let Some(suspects) = fit(&View::Ref(suspects), caps, budget) {
                self.replace("suspect_commits", suspects);
            }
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
        let has_lines = |(shown, _): &&(Shown, bool)| {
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

        let rows = self.rows("breadcrumbs");
        let with_data = rows.iter().rev().zip(&self.breadcrumbs);
        let with_data = with_data.filter(|(row, _)| !is_empty(&row["data"]));
        let (total, shown) = with_data.fold((0, 0), |(total, shown), (_, (_, has_data))| {
            (total + 1, shown + usize::from(*has_data))
        });
        self.omit(Section::Breadcrumbs, &[], self.breadcrumbs.len(), rows.len());
        self.omit(Section::Breadcrumbs, &["data"], shown, total);
    }

    /// The counts of the parts that `parts` has.
    fn omit_parts(&mut self, history: &History) {
        let shown = |summary: &Self, key: &str| summary.parts.get(key).map_or(0, Shown::len);
        let request = self.part("request").as_object().into_iter().flatten();
        let hidden = request.filter(|(key, value)| !is_in_summary(key, value));
        let hidden: Vec<&str> = hidden.map(|(key, _)| key.as_str()).collect();
        self.omit(Section::Request, &hidden, 0, hidden.len());

        for key in ["user", "laravel", "contexts"] {
            let total = self.part(key).as_object().map_or(0, Map::len);
            self.omit(Section::Contexts, &[key], shown(self, key), total);
        }

        for (key, section, _) in EVENT_OBJECTS {
            let key = format!("event.{key}");
            let total = self.part(&key).as_object().map_or(0, Map::len);
            self.omit(section, &[&key], shown(self, &key), total);
        }

        self.omit(Section::Tags, &["tags"], shown(self, "tags"), self.rows("tags").len());
        let rows = shown(self, "comments") + shown(self, "activity");
        self.omit(Section::Activity, &[], rows, history.total);

        let how = format!("Read the issue with the REST API: {}.", self.source.rest_issue());
        let tickets = self.rows("tickets").len();
        self.omit_with("tickets", &[], shown(self, "tickets"), tickets, &how);

        if self.source.detail.get("suspect_commits").is_some() && !self.parts.contains_key("suspect_commits") {
            self.omit_with("suspect_commits", &[], 0, 1, &how);
        }
    }

    /// The fields of the event, in the order of the event.
    fn event(&mut self) -> Value {
        let Some(event) = self.part("event").as_object() else {
            return Value::Null;
        };
        let mut fields = self.parts.remove("event").map_or(Value::Null, |part| part.value);
        let mut shown = Map::new();

        for key in event.keys() {
            let part = self.parts.remove(&format!("event.{key}")).map(|part| part.value);

            if let Some(value) = part.or_else(|| fields.as_object_mut()?.remove(key)) {
                shown.insert(key.clone(), value);
            }
        }

        Value::Object(shown)
    }

    fn finish(mut self, history: &History) -> Value {
        self.omit_rows();
        self.omit_parts(history);
        let shown = self.parts.values().chain(self.headers.values()).chain(&self.locations);
        let shown = shown.chain(self.frames.values().map(|frame| &frame.0));
        let shown = shown.chain(self.breadcrumbs.iter().map(|row| &row.0));
        let cut: usize = shown.map(|shown| shown.cut).sum();

        for ((exception, _), (frame, _)) in std::mem::take(&mut self.frames) {
            let header = self
                .headers
                .get_mut(&exception)
                .map(|header| &mut header.value["frames"]);

            if let Some(Value::Array(frames)) = header {
                frames.push(frame.value);
            }
        }

        let event = self.event();
        let values = |shown: Vec<Shown>| -> Value { shown.into_iter().map(|shown| shown.value).collect() };
        let breadcrumbs = self.breadcrumbs.into_iter().rev().map(|row| row.0).collect();
        let mut data = Map::new();
        let mut rows = HashMap::from([
            ("event", event),
            ("code_locations", values(self.locations)),
            ("exceptions", values(self.headers.into_values().collect())),
            ("breadcrumbs", values(breadcrumbs)),
        ]);

        for key in KEYS {
            let part = self.parts.remove(key).map(|part| part.value);

            if let Some(value) = rows.remove(key).or(part) {
                data.insert(key.to_owned(), value);
            }
        }

        let mut answer = json!({ "issue_id": self.source.issue_id, "untrusted_event_data": data });

        if !self.omitted.is_empty() {
            answer["omitted"] = Value::Array(self.omitted);
        }

        if cut > 0 {
            let how = format!(
                "Call get-event with the section that has the text. The full title of the issue is in the REST API: {}.",
                self.source.rest_issue()
            );
            answer["truncated"] = truncated(cut, &how);
        }

        answer
    }
}

/// Whether the summary has this field of the request.
fn is_in_summary(key: &str, value: &Value) -> bool {
    matches!(key, "method" | "url") || is_empty(value)
}

fn is_app(frame: &Value) -> bool {
    frame["in_app"] == json!(true)
}

/// The value that `fit` makes from a frame with no variables. A long source line starts near its
/// column.
fn short_frame(
    frame: &Value,
    index: usize,
    with_lines: bool,
    fit: impl FnOnce(&View<'_>) -> Option<(Value, usize)>,
) -> Option<(Value, usize)> {
    let mut view = frame_view(frame, index, |key| {
        key != "vars" && (with_lines || !matches!(key, "pre_context" | "post_context"))
    });
    let around = locations::line_around_column(frame);
    let is_around = around.is_some();

    if let (View::Object(fields), Some(line)) = (&mut view, around)
        && let Some(field) = fields.iter_mut().find(|field| field.0 == "context_line")
    {
        field.1 = Cow::Owned(json!(line));
    }

    let (value, cut) = fit(&view)?;
    // The cleaner did not count the start of the line when it did not cut the end.
    let is_counted = value["context_line"]
        .as_str()
        .is_some_and(|line| line.ends_with(CUT_MARK));

    Some((value, cut + usize::from(is_around && !is_counted)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::github::paths::PathRules;
    use crate::models::{IssueId, ProjectId};

    #[test]
    fn an_answer_that_stays_too_long_needs_few_rounds() {
        let most = MAX_ANSWER_CHARS;
        let mut rounds = 0;

        // Each answer has one character more than the limit, up to the last round.
        let answer = fitted(most, |space| {
            rounds += 1;
            json!("x".repeat(if space == 0 { 10 } else { most - 1 }))
        });

        assert_eq!(json_chars(&answer), 12);
        assert!(rounds <= 8, "{rounds}");
    }

    /// An event with a part of each kind that is not complete, so `omitted` is longer than its
    /// estimate.
    fn detail(size: usize) -> Value {
        let text = "t".repeat(size);
        let object: Map<String, Value> = (0..200).map(|index| (format!("k{index}"), json!(text))).collect();
        let frame = |index: usize| {
            json!({
                "filename": format!("src/{index}.py"), "lineno": index, "in_app": index < 20, "function": text,
                "pre_context": [text, text], "context_line": text, "post_context": [text], "vars": { "a": 1 },
            })
        };
        let frames: Vec<Value> = (0..40).map(frame).collect();
        let exception = json!({ "type": "Error", "value": text, "frames": frames, "raw_frames": frames });
        let breadcrumb = json!({ "category": "query", "message": text, "data": { "text": text } });

        json!({
            "issue": { "title": text },
            "event": { "extra": object, "modules": object, "sdk": object, "source": object },
            "exceptions": vec![exception; 20],
            "tags": object,
            "user": object,
            "laravel": object,
            "contexts": object,
            "request": { "method": "GET", "url": text, "headers": object, "cookies": object, "data": object },
            "breadcrumbs": vec![breadcrumb; 100],
            "tickets": vec![json!({ "title": text }); 100],
        })
    }

    /// When a frame with its source lines gave back too much space, texts of 40 characters needed 42
    /// rounds, and the answer had 3,000 free characters.
    #[test]
    fn an_event_with_many_parts_needs_few_rounds_and_has_little_free_space() {
        let rules = PathRules::new(None, &[], None);
        let history = History::default();
        for size in [0, 6, 30, 39, 40, 43, 459, 516] {
            let detail = detail(size);
            let source = Source {
                issue_id: IssueId::new(1),
                project_id: ProjectId::new(1),
                event_id: Some("0b7a4ab2-5d0c-4a3e-9d53-3c2f1f0f1c11"),
                detail: &detail,
                rules: &rules,
                reserved: 800,
            };
            let most = MAX_ANSWER_CHARS - source.reserved;
            let mut rounds = 0;
            let answer = fitted(most, |space| {
                rounds += 1;
                Summary::new(&source, space).build(&history)
            });
            let chars = json_chars(&answer);

            assert!(chars <= most && chars > most - 1000, "{size}: {chars}");
            assert!(rounds <= 3, "{size}: {rounds}");
        }
    }
}
