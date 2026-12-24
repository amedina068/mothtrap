//! The data values that a library writes into its messages, for example the row of a database error
//! and the input of a validation error. They change with each event, and the cause is in the words
//! around them: the column, the table and the name of the key.

/// A text that comes before a value.
struct Value {
    before: &'static str,
    /// The text after the value. A value can have each character, so the end of a list or of a quoted
    /// text is only the second choice.
    end: &'static [&'static str],
    /// The first characters that the value can have. Empty for each character.
    first: &'static [char],
}

const VALUES: [Value; 12] = [
    // Pydantic and FastAPI.
    value("'input': ", &[]),
    value("\"input\":", &[]),
    value("input_value=", &[", input_type="]),
    // Postgres: `Key (email)=(ana@example.com) already exists.`
    value(
        ")=(",
        &[
            ") already exists",
            ") is not present",
            ") is still referenced",
            ") conflicts with",
        ],
    ),
    value("Failing row contains (", &[").\n", ")."]),
    // psycopg2 shows the line of the query and a mark below it.
    value("\nLINE <num>: ", &["^"]),
    // MySQL.
    value("Duplicate entry ", &[" for key "]),
    // MySQL: `Incorrect integer value: 'a' for column 'age'`.
    Value {
        before: " value: ",
        end: &[],
        first: &['\'', '"'],
    },
    // MongoDB. The name of the index comes before it.
    Value {
        before: "dup key: ",
        end: &[],
        first: &['{'],
    },
    // SQLAlchemy, Doctrine and Django.
    value("[parameters: ", &[]),
    Value {
        before: " with params ",
        end: &[],
        first: &['[', '{'],
    },
    Value {
        before: "PARAMS = ",
        end: &[],
        first: &['(', '[', '{'],
    },
];

const fn value(before: &'static str, end: &'static [&'static str]) -> Value {
    Value {
        before,
        end,
        first: &[],
    }
}

/// The start of the Postgres errors `invalid input syntax for type uuid: "a"` and `invalid input value
/// for enum status: "a"`.
const INVALID_INPUT: &str = "invalid input ";

/// Drizzle writes the values of a query in the last line.
const LAST_LINE: &str = "\nparams: ";

/// The ends that the rest of the text does not have. So a text of many starts needs one search.
#[derive(Default)]
pub(super) struct NoEnd(Vec<&'static str>);

/// The length of the data value at the start of `rest`.
pub(super) fn length(before: &str, rest: &str, no_end: &mut NoEnd) -> Option<usize> {
    if !matches!(before.as_bytes().last(), Some(b' ' | b'=' | b'(' | b':')) || rest.is_empty() {
        return None;
    }
    if before.ends_with(LAST_LINE) {
        return Some(rest.len());
    }
    if before.ends_with(": ") && rest.starts_with('"') && window(before).contains(INVALID_INPUT) {
        return Some(literal(rest));
    }
    let value = VALUES.iter().find(|value| before.ends_with(value.before))?;
    if !value.first.is_empty() && !rest.starts_with(value.first) {
        return None;
    }
    if !value.end.is_empty() && !no_end.0.contains(&value.before) {
        let mut places = rest.char_indices().map(|(index, _)| index);
        let ends = |index: &usize| {
            let rest = rest.get(*index..).unwrap_or_default();
            value.end.iter().any(|end| rest.starts_with(end))
        };
        if let Some(length) = places.find(ends) {
            return Some(length).filter(|length| *length > 0);
        }
        no_end.0.push(value.before);
    }
    Some(literal(rest)).filter(|length| *length > 0)
}

/// The last bytes of the text.
fn window(text: &str) -> &str {
    const BYTES: usize = 80;
    let start = text.len().saturating_sub(BYTES);
    (start..text.len())
        .find_map(|start| text.get(start..))
        .unwrap_or_default()
}

/// The length of a value in the form of a program: a quoted text, a list, an object, or a word to the
/// next `,` or to the end of the list that it is in.
pub(super) fn literal(text: &str) -> usize {
    let mut depth = 0_usize;
    let mut quote = None;
    let mut chars = text.char_indices();
    while let Some((index, char)) = chars.next() {
        let after = index + char.len_utf8();
        match (quote, char) {
            (Some(_), '\\') => {
                chars.next();
            }
            (Some(open), _) if open == char => {
                quote = None;
                if depth == 0 {
                    return after;
                }
            }
            (None, '\'' | '"') if depth > 0 || index == 0 => quote = Some(char),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}' | ',' | '\n') if depth == 0 => return index,
            (None, ')' | ']' | '}') => {
                depth -= 1;
                if depth == 0 {
                    return after;
                }
            }
            _ => {}
        }
    }
    text.len()
}
