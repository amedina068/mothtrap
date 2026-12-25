//! Clean copies of values that fit in a number of characters. The copy stops at the limit, so the
//! memory depends on the answer and not on the event.

use std::borrow::Cow;

use serde_json::{Map, Value};

use super::KEY_CHARS;
use crate::mcp::text::{Cleaner, insert_new, json_chars, json_start};

/// A value of the event that an answer can show. It is not a copy.
pub enum View<'v> {
    Ref(&'v Value),
    /// An object with some of the fields of the event.
    Object(Vec<(&'v str, Cow<'v, Value>)>),
}

/// Makes a clean copy of a value while the copy fits in `left` characters of JSON.
struct Copier {
    cleaner: Cleaner,
    left: usize,
}

impl Copier {
    fn spend(&mut self, chars: usize) -> Option<()> {
        self.left = self.left.checked_sub(chars)?;

        Some(())
    }

    fn view(&mut self, view: &View<'_>) -> Option<Value> {
        match view {
            View::Ref(value) => self.value(value),
            View::Object(fields) => self.object(fields.len(), fields.iter().map(|(key, value)| (*key, &**value))),
        }
    }

    fn value(&mut self, value: &Value) -> Option<Value> {
        match value {
            Value::Object(map) => self.object(map.len(), map.iter().map(|(key, value)| (key.as_str(), value))),
            Value::Array(list) => {
                // The brackets and the commas.
                self.spend(2 + list.len().saturating_sub(1))?;

                list.iter().map(|item| self.value(item)).collect()
            }
            value => self.leaf("", value),
        }
    }

    fn object<'v>(&mut self, len: usize, fields: impl Iterator<Item = (&'v str, &'v Value)>) -> Option<Value> {
        // The brackets, the commas and the colons.
        self.spend(2 + len.saturating_sub(1) + len)?;
        let mut copy = Map::new();

        for (key, value) in fields {
            let value = match value {
                Value::Object(_) | Value::Array(_) => self.value(value)?,
                value => self.leaf(key, value)?,
            };
            insert_new(&mut copy, self.cleaner.line(key), value);
            // The key can have a number at its end now.
            self.spend(copy.keys().next_back().map_or(0, json_chars))?;
        }

        Some(Value::Object(copy))
    }

    /// A value that is not a list and not an object. The name of its field tells whether a text has
    /// one line.
    fn leaf(&mut self, name: &str, value: &Value) -> Option<Value> {
        let value = self.cleaner.field(name, value);
        self.spend(json_chars(&value))?;

        Some(value)
    }
}

/// The value with the longest texts of `caps` that fit in `budget` characters, and the count of the
/// cut texts. `None` when it does not fit with the shortest texts.
pub fn fit(view: &View<'_>, caps: &[usize], budget: usize) -> Option<(Value, usize)> {
    caps.iter().find_map(|cap| {
        let mut copier = Copier {
            cleaner: Cleaner::new(*cap),
            left: budget,
        };

        copier.view(view).map(|value| (value, copier.cleaner.cut))
    })
}

/// `fit`, and for a value that does not fit, the start of the JSON of its long fields as text.
pub fn shrink(view: &View<'_>, caps: &[usize], budget: usize) -> (Value, usize) {
    if let Some(fitted) = fit(view, caps, budget) {
        return fitted;
    }

    let fields: Vec<(&str, &Value)> = match view {
        View::Object(fields) => fields.iter().map(|(key, value)| (*key, &**value)).collect(),
        // An object with more keys than the budget has space for is one text.
        View::Ref(Value::Object(map)) if map.len() < budget / 20 => {
            map.iter().map(|(key, value)| (key.as_str(), value)).collect()
        }
        // A clean text grows at most two times in JSON.
        View::Ref(value) => return start_of_json(value, budget / 2),
    };
    let share = budget / (2 * fields.len().max(1));
    let fitted: Vec<Option<(Value, usize)>> = fields
        .iter()
        .map(|(key, value)| fit(&View::Ref(value), caps, share.saturating_sub(key.len() + 4)))
        .collect();
    let long = fitted.iter().filter(|field| field.is_none()).count().max(1);
    let mut shrunk = Map::new();
    let mut cut = 0;

    for ((key, value), fitted) in fields.into_iter().zip(fitted) {
        let (value, texts) =
            fitted.unwrap_or_else(|| start_of_json(value, (budget / (2 * long)).saturating_sub(key.len() + 8) / 2));
        cut += texts;
        shrunk.insert(key.to_owned(), value);
    }

    (Value::Object(shrunk), cut)
}

fn start_of_json(value: &Value, chars: usize) -> (Value, usize) {
    let mut cleaner = Cleaner::new(chars.max(1));
    let text = match value {
        Value::String(text) => cleaner.text(text),
        // With more characters than the limit, the cleaner puts the mark.
        value => cleaner.text(&json_start(value, chars + 2)),
    };

    // The type of the value changed, so the caller must know it, also when the text is complete.
    (Value::String(text), cleaner.cut.max(1))
}

/// The first entries of an object that fit in `budget` characters.
pub fn entries<'v>(
    object: impl Iterator<Item = (&'v String, &'v Value)>,
    caps: &[usize],
    budget: usize,
) -> (Map<String, Value>, usize) {
    let mut shown = Map::new();
    let mut left = budget;
    let mut cut = 0;

    for (key, value) in object {
        // The shortest entry is `"":0,`.
        if left < 5 {
            break;
        }

        let mut cleaner = Cleaner::new(KEY_CHARS);
        let key = cleaner.line(key);
        let size = json_chars(&key) + 2;
        let Some((value, texts)) = left
            .checked_sub(size)
            .and_then(|left| fit(&View::Ref(value), caps, left))
        else {
            continue;
        };

        left -= size + json_chars(&value);
        cut += texts + cleaner.cut;
        insert_new(&mut shown, key, value);
    }

    (shown, cut)
}

pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(list) => list.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::String(text) => text.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_copy_has_the_size_that_it_spends() {
        for value in [
            json!({ "a": [1, "x\"\n", null, {}], "b": { "": [], "c": [[[]]] }, "título": "ñ" }),
            json!([]),
            json!("a"),
            json!(-1.5),
        ] {
            let size = json_chars(&value);

            assert_eq!(fit(&View::Ref(&value), &[100], size), Some((value.clone(), 0)));
            assert_eq!(fit(&View::Ref(&value), &[100], size - 1), None);
        }
    }

    #[test]
    fn a_large_object_becomes_the_start_of_its_json() {
        let value: Map<String, Value> = (0..5000).map(|index| (format!("key {index}"), json!(""))).collect();
        let (shown, cut) = shrink(&View::Ref(&Value::Object(value)), &[100], 1000);

        assert!(json_chars(&shown) <= 1000);
        assert!(shown.as_str().is_some_and(|text| text.starts_with("{\"key 0\":\"\",")));
        assert_eq!(cut, 1);
    }
}
