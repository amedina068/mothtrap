//! JSON with the bytes of PHP `json_encode($value, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE)`.
//!
//! `serde_json` writes the same bytes as PHP, with one exception: with `JSON_UNESCAPED_UNICODE`,
//! PHP still escapes U+2028 and U+2029 as `\u2028` and `\u2029`. The formatter here adds that.

use std::io;

use serde::Serialize;
use serde_json::Value;
use serde_json::ser::{CompactFormatter, Formatter, Serializer};

struct PhpFormatter;

impl Formatter for PhpFormatter {
    fn write_string_fragment<W: ?Sized + io::Write>(&mut self, writer: &mut W, fragment: &str) -> io::Result<()> {
        let mut rest = fragment;

        while let Some(position) = rest.find(['\u{2028}', '\u{2029}']) {
            writer.write_all(&rest.as_bytes()[..position])?;
            let separator = rest[position..].chars().next().unwrap_or_default();
            write!(writer, "\\u{:04x}", u32::from(separator))?;
            rest = &rest[position + separator.len_utf8()..];
        }

        CompactFormatter.write_string_fragment(writer, rest)
    }
}

/// The value as PHP JSON.
pub fn encode(value: &impl Serialize) -> serde_json::Result<String> {
    let mut bytes = Vec::new();
    value.serialize(&mut Serializer::with_formatter(&mut bytes, PhpFormatter))?;

    Ok(String::from_utf8(bytes).expect("serde_json writes UTF-8"))
}

/// The value after a PHP `json_decode($text, true)`: PHP reads an empty object as an empty array,
/// and an array encodes as `[]`.
pub fn php_decoded(value: Value) -> Value {
    match value {
        Value::Object(map) if map.is_empty() => Value::Array(Vec::new()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(key, value)| (key, php_decoded(value))).collect()),
        Value::Array(items) => Value::Array(items.into_iter().map(php_decoded).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn it_escapes_the_line_separators_like_php() {
        let text = encode(&json!({ "a": "x\u{2028}y\u{2029}z/é<>&\n\u{1}" })).unwrap();

        assert_eq!(text, "{\"a\":\"x\\u2028y\\u2029z/é<>&\\n\\u0001\"}");
    }

    #[test]
    fn an_empty_object_becomes_an_empty_array() {
        assert_eq!(
            php_decoded(json!({ "a": {}, "b": [{}] })),
            json!({ "a": [], "b": [[]] })
        );
    }
}
