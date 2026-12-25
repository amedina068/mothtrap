//! The values in the SQL of a message. The statement, its tables and its columns tell the cause, and
//! the values are data.
//!
//! Laravel puts the values into the SQL with no quotes: `where "email" = ana and "id" = 5`. So a value
//! ends where the next condition starts.

/// What the scanner knows about the SQL that it is in.
#[derive(Clone, Copy, Default)]
pub(super) struct Sql {
    /// The scanner read `select`, `insert`, `update` or `delete`.
    statement: bool,
    /// The scanner read `where`, `set` or `having`, so `=` has a value.
    clause: bool,
    /// The SQL has the values with no quotes.
    bare_values: bool,
}

/// A part of the SQL at the start of the rest of the text.
pub(super) struct Part {
    /// The bytes that stay.
    pub(super) keep: usize,
    /// The bytes of the values after them.
    pub(super) values: usize,
}

/// The texts of Laravel before its SQL.
const BARE_VALUES: [&str; 2] = [", SQL: ", "(SQL: "];

/// The texts after a condition.
const AFTER_CONDITIONS: [&str; 7] = [
    " limit ",
    " order by ",
    " group by ",
    " offset ",
    " returning ",
    " union ",
    " for update",
];

/// The texts between two conditions.
const BETWEEN_CONDITIONS: [&str; 5] = [" and ", " or ", ", ", " where ", " having "];

/// The longest column name that the scanner knows as a column.
const MAX_COLUMN_BYTES: usize = 200;

impl Sql {
    /// Reads the word at the start of `rest`. Returns the part that has values.
    pub(super) fn word(&mut self, before: &str, rest: &str) -> Option<Part> {
        const LONGEST: usize = 8;
        let length = rest.bytes().take(LONGEST).take_while(u8::is_ascii_alphabetic).count();
        let word = rest.get(..length)?;
        let after = rest.get(length..)?;
        if !after.starts_with([' ', '\n', '(']) {
            return None;
        }
        let is = |known: &[&str]| known.iter().any(|known| word.eq_ignore_ascii_case(known));
        if is(&["select", "insert", "update", "delete"]) {
            let bare_values = BARE_VALUES.iter().any(|text| before.ends_with(text));
            if bare_values || !self.statement {
                *self = Self {
                    statement: true,
                    clause: false,
                    bare_values,
                };
            }
            return None;
        }
        if !self.statement {
            return None;
        }
        let space = usize::from(after.starts_with([' ', '\n']));
        let value = after.get(space..)?;
        if is(&["where", "set", "having"]) {
            self.clause = true;
            return None;
        }
        let list = value.starts_with('(');
        let values = if is(&["values"]) && list {
            if self.bare_values { value.len() } else { lists(value) }
        } else if is(&["in"]) && list && self.clause {
            let inner = value.get(1..)?.trim_start();
            let query = inner.get(..6).is_some_and(|word| word.eq_ignore_ascii_case("select"));
            if query { 0 } else { super::values::literal(value) }
        } else if is(&["like", "ilike", "between"]) && self.clause {
            self.value(value)
        } else {
            0
        };
        (values > 0).then_some(Part {
            keep: length + space,
            values,
        })
    }

    /// Reads the operator at the start of `rest`.
    pub(super) fn operator(self, previous: Option<char>, rest: &str) -> Option<Part> {
        // `->` reads a key of a JSON column.
        if !self.clause || matches!(previous, Some('-' | '=' | '<' | '>')) {
            return None;
        }
        let operator = rest.bytes().take(2).take_while(|byte| b"=<>!".contains(byte)).count();
        let keep = operator + usize::from(rest.get(operator..)?.starts_with(' '));
        let values = if operator == 0 {
            0
        } else {
            self.value(rest.get(keep..)?)
        };
        (values > 0).then_some(Part { keep, values })
    }

    /// The length of the value at the start of `text`. 0 for a column.
    fn value(self, text: &str) -> usize {
        if text.starts_with(['"', '`']) {
            return 0;
        }
        if text.starts_with('\'') {
            return quoted(text);
        }
        if self.bare_values {
            return bare_value(text);
        }
        text.find(|char: char| char.is_whitespace() || ",;()[]".contains(char))
            .unwrap_or(text.len())
    }
}

/// The length of the lists `(1, 'a'), (2, 'b')`.
fn lists(text: &str) -> usize {
    let mut length = super::values::literal(text);
    while let Some(rest) = text.get(length..) {
        let next = rest.strip_prefix(',').map(str::trim_start);
        let Some(next) = next.filter(|next| next.starts_with('(')) else {
            break;
        };
        length = text.len() - next.len() + super::values::literal(next);
    }
    length
}

/// The length of a text in single quotes. SQL writes a quote in the text two times.
fn quoted(text: &str) -> usize {
    let mut chars = text.char_indices().skip(1).peekable();
    while let Some((index, char)) = chars.next() {
        let double = char == '\'' && chars.peek().is_some_and(|(_, next)| *next == '\'');
        if char == '\\' || double {
            chars.next();
        } else if char == '\'' {
            return index + 1;
        }
    }
    text.len()
}

/// The length of a value with no quotes.
fn bare_value(text: &str) -> usize {
    let mut depth = 0_usize;
    for (index, char) in text.char_indices() {
        match char {
            '(' => depth += 1,
            ')' if depth == 0 => return index,
            ')' => depth -= 1,
            ' ' | ',' => {
                let rest = text.get(index..).unwrap_or_default();
                let next = BETWEEN_CONDITIONS.iter().find_map(|between| rest.strip_prefix(between));
                if next.is_some_and(is_condition) || AFTER_CONDITIONS.iter().any(|after| rest.starts_with(after)) {
                    return index;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// True for a column and an operator: `"users"."id" = `. The text `White is ` is no condition, so a
/// column with no quotes needs a sign.
fn is_condition(text: &str) -> bool {
    let text = text.trim_start_matches('(');
    if ["exists (", "not exists (", "not ("]
        .iter()
        .any(|start| text.starts_with(start))
    {
        return true;
    }
    let is_column = |byte: &u8| byte.is_ascii_alphanumeric() || b"_.\"`".contains(byte);
    let length = text.bytes().take(MAX_COLUMN_BYTES).take_while(is_column).count();
    let Some(after) = text.get(length..).and_then(|rest| rest.strip_prefix(' ')) else {
        return false;
    };
    let words = ["is ", "in (", "not ", "like ", "ilike ", "between "];
    length > 0
        && (after.starts_with(['=', '<', '>', '!'])
            || (text.starts_with(['"', '`']) && words.iter().any(|word| after.starts_with(word))))
}
