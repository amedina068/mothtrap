//! One part of an event in full, from an offset.

use serde_json::{Map, Value, json};

use super::fit::{View, fit, is_empty, shrink};
use super::{EVENT_OBJECTS, KEY_CHARS, MAX_ANSWER_CHARS, Section, Source, event_fields, frame_view, frames_of, header};
use crate::mcp::text::{Cleaner, json_chars, json_fits, truncated};
use crate::queries::issue_history::{Entry, History};

/// The characters for the fields around the data of a section.
const SECTION_RESERVE: usize = 900;

/// The characters around one item: its key, its index and its brackets.
const ITEM_RESERVE: usize = 80;

/// An object or a list with more characters goes into a section as its children.
const SPLIT_CHARS: usize = 4000;

/// The longest text of a section. The ingest keeps a message of 8,192 characters.
const SECTION_TEXT_CHARS: usize = 10_000;

/// The keys of this depth and the deeper keys are shorter, so the path of an item always fits.
const DEEP: usize = 20;
const DEEP_KEY_CHARS: usize = 40;

/// The section of the event from `offset`. The error is the count of the items, for an offset after
/// the last item.
pub fn section(source: &Source<'_>, section: Section, offset: usize) -> Result<Value, usize> {
    let mut page = Page::new(source, section, offset);
    page.walk_section();
    let total = page.seen;

    page.finish(total)
}

/// The comments and the activity from `offset`. `history` starts at this offset. The error is the
/// count of the rows.
pub fn activity(source: &Source<'_>, offset: usize, history: &History) -> Result<Value, usize> {
    let mut page = Page::new(source, Section::Activity, offset);
    page.seen = offset;

    for entry in &history.entries {
        page.item(|| match entry {
            Entry::Comment(value) => (Place::Row("comments"), View::Ref(value)),
            Entry::Activity(value) => (Place::Row("activity"), View::Ref(value)),
        });
    }

    page.finish(history.total)
}

/// The place of an item in `untrusted_event_data`.
enum Place {
    /// The keys down to the value.
    At(Vec<Name>),
    /// A row of the list with this key.
    Row(&'static str),
    /// The type and the message of the exception with this position.
    Exception(usize),
    /// A frame of the exception with this position, in `frames` or in `raw_frames`.
    Frame(usize, &'static str),
}

/// A key in the answer.
struct Name {
    key: String,
    is_cut: bool,
}

/// A step on the way from the section to an item. It has no copy of the key.
#[derive(Clone, Copy)]
enum Step<'v> {
    /// A key of Mothtrap.
    Part(&'v str),
    /// A key of the event, with its position in the object.
    Key(&'v str, usize),
    Index(usize),
}

impl Step<'_> {
    /// The key in the answer. A key that is long or has an invisible character changes, so it gets
    /// its position. A key that already ends like a position gets one too. As a result, two keys of
    /// one object are never the same.
    fn name(self, depth: usize) -> Name {
        let (key, position) = match self {
            Self::Part(name) => (name, None),
            Self::Index(index) => return Name::whole(index.to_string()),
            Self::Key(key, position) => (key, Some(position)),
        };
        let mut cleaner = Cleaner::new(if depth < DEEP { KEY_CHARS } else { DEEP_KEY_CHARS });
        let clean = cleaner.line(key);

        match position {
            Some(position) if clean != key || ends_with_position(key) => Name {
                key: format!("{clean} (#{position})"),
                is_cut: cleaner.cut > 0,
            },
            _ => Name::whole(clean),
        }
    }
}

impl Name {
    fn whole(key: String) -> Self {
        Self { key, is_cut: false }
    }
}

fn ends_with_position(key: &str) -> bool {
    key.strip_suffix(')')
        .and_then(|key| key.rsplit_once(" (#"))
        .is_some_and(|(_, digits)| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// One part of a section. The walk visits each item of the section to count them. It makes only the
/// items from `offset` that fit in the answer.
struct Page<'a> {
    source: &'a Source<'a>,
    section: Section,
    offset: usize,
    /// The items that the walk visited.
    seen: usize,
    /// The items in the answer.
    count: usize,
    left: usize,
    is_full: bool,
    cut: usize,
    data: Map<String, Value>,
}

impl<'a> Page<'a> {
    fn new(source: &'a Source<'a>, section: Section, offset: usize) -> Self {
        Self {
            source,
            section,
            offset,
            seen: 0,
            count: 0,
            left: MAX_ANSWER_CHARS.saturating_sub(source.reserved + SECTION_RESERVE),
            is_full: false,
            cut: 0,
            data: Map::new(),
        }
    }

    fn walk_section(&mut self) {
        let detail = self.source.detail;

        match self.section {
            Section::Exceptions => self.exceptions(),
            Section::Breadcrumbs => self.rows("breadcrumbs"),
            Section::Request => self.part(&["request"], &detail["request"]),
            Section::Contexts => {
                for key in ["contexts", "user", "laravel"] {
                    self.part(&[key], &detail[key]);
                }

                for (key, _, _) in EVENT_OBJECTS.iter().filter(|object| object.1 == Section::Contexts) {
                    self.part(&["event", key], &detail["event"][key]);
                }
            }
            Section::Tags => {
                self.part(&["event", "tags"], &detail["event"]["tags"]);
                self.rows("tags");
                self.part(&["omitted_tags"], &detail["omitted_tags"]);
            }
            // The caller reads these rows from the database and calls `activity`.
            Section::Activity => {}
        }
    }

    /// Visits the next item. `make` runs only for an item that can be in the answer. The first item
    /// always fits, with shorter texts when it is too long, so each call makes progress.
    fn item<'v>(&mut self, make: impl FnOnce() -> (Place, View<'v>)) {
        self.seen += 1;

        if self.is_full || self.seen <= self.offset {
            return;
        }

        let (place, value) = make();
        let around = ITEM_RESERVE
            + match &place {
                Place::At(path) => path.iter().map(|name| json_chars(&name.key) + 4).sum::<usize>(),
                _ => 0,
            };
        let budget = self.left.saturating_sub(around);
        let (value, cut) = match fit(&value, &[SECTION_TEXT_CHARS], budget) {
            Some(fitted) => fitted,
            None if self.count == 0 => shrink(&value, &[SECTION_TEXT_CHARS, 4000, 1000, 300, 100, 30], budget),
            None => {
                self.is_full = true;
                return;
            }
        };
        self.left = self.left.saturating_sub(json_chars(&value) + around);
        self.count += 1;
        self.cut += cut + insert(&mut self.data, place, value);
    }

    fn rows(&mut self, key: &'static str) {
        for row in self.source.detail[key].as_array().into_iter().flatten() {
            self.item(|| (Place::Row(key), View::Ref(row)));
        }
    }

    /// The message of the event, then each exception with its frames.
    fn exceptions(&mut self) {
        let detail = self.source.detail;

        if let Some(event) = detail["event"].as_object() {
            self.item(|| (Place::At(vec![Name::whole("event".to_owned())]), event_fields(event)));
        }

        for (position, exception) in detail["exceptions"].as_array().into_iter().flatten().enumerate() {
            self.item(|| (Place::Exception(position), header(exception, position)));

            for key in ["frames", "raw_frames"] {
                for (index, frame) in frames_of(exception, key).iter().enumerate() {
                    self.item(|| (Place::Frame(position, key), frame_view(frame, index, |_| true)));
                }
            }
        }
    }

    /// The value at `path`, or nothing for an empty value.
    fn part(&mut self, path: &[&'a str], value: &'a Value) {
        if !is_empty(value) {
            self.walk(&mut path.iter().map(|key| Step::Part(key)).collect(), value);
        }
    }

    /// Visits the value as one item, or each child of a long object or list. A child of a list has
    /// its position as its key.
    fn walk(&mut self, path: &mut Vec<Step<'a>>, value: &'a Value) {
        match value {
            Value::Object(map) if !json_fits(value, SPLIT_CHARS) => {
                for (position, (key, child)) in map.iter().enumerate() {
                    self.child(path, Step::Key(key, position), child);
                }
            }
            Value::Array(list) if !json_fits(value, SPLIT_CHARS) => {
                for (index, child) in list.iter().enumerate() {
                    self.child(path, Step::Index(index), child);
                }
            }
            value => self.item(|| {
                let names = path.iter().enumerate().map(|(depth, step)| step.name(depth));

                (Place::At(names.collect()), View::Ref(value))
            }),
        }
    }

    fn child(&mut self, path: &mut Vec<Step<'a>>, step: Step<'a>, child: &'a Value) {
        path.push(step);
        self.walk(path, child);
        path.pop();
    }

    fn finish(self, total: usize) -> Result<Value, usize> {
        let (source, section, offset) = (self.source, self.section, self.offset);

        if offset > 0 && offset >= total {
            return Err(total);
        }

        let next = offset + self.count;
        let next = (self.count > 0 && next < total).then_some(next);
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

        answer["untrusted_event_data"] = Value::Object(self.data);

        if self.cut > 0 {
            let route = match section {
                Section::Tags => source.rest_issue(),
                Section::Activity => format!("{}/comments", source.rest_issue()),
                _ => source.rest_event(),
            };
            answer["truncated"] = truncated(self.cut, &format!("Read the full text with the REST API: {route}."));
        }

        Ok(answer)
    }
}

/// Puts the value in its place. The result is the count of the new keys that are cut.
fn insert(data: &mut Map<String, Value>, place: Place, value: Value) -> usize {
    let mut cut = 0;

    match place {
        Place::At(path) => {
            let mut names = path.into_iter().peekable();
            let mut object = data;

            while let Some(Name { key, is_cut }) = names.next() {
                cut += usize::from(is_cut && !object.contains_key(&key));

                if names.peek().is_none() {
                    object.insert(key, value);
                    break;
                }

                let child = object.entry(key).or_insert_with(|| json!({}));
                let Value::Object(child) = child else {
                    break;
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

    cut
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::github::paths::PathRules;
    use crate::models::{IssueId, ProjectId};

    fn first_part(request: &Value) -> Value {
        let detail = json!({ "request": request });
        let rules = PathRules::new(None, &[], None);
        let source = Source {
            issue_id: IssueId::new(1),
            project_id: ProjectId::new(1),
            event_id: Some("e"),
            detail: &detail,
            rules: &rules,
            reserved: 800,
        };

        section(&source, Section::Request, 0).expect("a part")
    }

    #[test]
    fn the_walk_makes_only_the_items_of_the_page() {
        let detail = json!({ "request": vec![0; 400_000] });
        let rules = PathRules::new(None, &[], None);
        let source = Source {
            issue_id: IssueId::new(1),
            project_id: ProjectId::new(1),
            event_id: Some("e"),
            detail: &detail,
            rules: &rules,
            reserved: 0,
        };
        let mut page = Page::new(&source, Section::Request, 399_000);
        page.walk_section();

        assert_eq!(page.seen, 400_000);
        assert!(page.count > 100 && page.count < 1000, "{}", page.count);
    }

    #[test]
    fn two_keys_of_one_object_are_never_the_same() {
        let long = "k".repeat(300);
        let value = "v".repeat(1500);
        let part = first_part(&json!({
            format!("{long}1"): value, format!("{long}2"): value, "a\u{1b}": value, "a<U+001B>": value,
            "a<U+001B> (#2)": value,
        }));
        let request = part["untrusted_event_data"]["request"].as_object().expect("an object");

        assert_eq!(request.len(), 5, "{:?}", request.keys());
        assert_eq!(part["truncated"]["texts"], 2);
    }

    #[test]
    fn a_deep_value_fits_in_an_answer() {
        for key in ["k".repeat(300), "\"".repeat(300)] {
            let mut value = json!("v".repeat(9000));

            for _ in 0..125 {
                value = json!({ key.clone(): value });
            }

            assert!(json_chars(&first_part(&value)) + 800 <= MAX_ANSWER_CHARS);
        }
    }
}
