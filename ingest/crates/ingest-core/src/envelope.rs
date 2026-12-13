//! The Sentry envelope format:
//! <https://develop.sentry.dev/sdk/data-model/envelopes/>.
//!
//! An envelope is a JSON header line, then items. Each item is a JSON header
//! line and a payload. When the item header has `length`, the payload is
//! that number of bytes. Otherwise the payload ends at the next newline.
//!
//! An envelope has at least one item and at most `MAX_ENVELOPE_ITEMS` items.
//! The parser stops at the next item, so a body of many small items costs
//! little. The official SDKs send no envelope with no items. A body with no
//! items is most often a raw event JSON that the client sent to the wrong
//! endpoint.

use serde_json::{Map, Value};

use crate::limits::http::MAX_ENVELOPE_ITEMS;

#[derive(Debug, Clone, PartialEq)]
pub struct Envelope<'a> {
    pub header: Map<String, Value>,
    pub items: Vec<Item<'a>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item<'a> {
    pub header: Map<String, Value>,
    pub payload: &'a [u8],
}

impl Item<'_> {
    /// The item type, for example `event`, `attachment` or `client_report`.
    pub fn ty(&self) -> &str {
        self.header
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    #[error("the envelope is empty")]
    Empty,
    #[error("the envelope header is not a JSON object")]
    Header,
    #[error("an item header is not a JSON object")]
    ItemHeader,
    #[error("an item is shorter than its length")]
    ItemLength,
    #[error("the envelope has more than {MAX_ENVELOPE_ITEMS} items")]
    TooManyItems,
    #[error("the envelope has no items")]
    NoItems,
}

pub fn parse(bytes: &[u8]) -> Result<Envelope<'_>, EnvelopeError> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(EnvelopeError::Empty);
    }
    let (line, mut rest) = next_line(bytes);
    let header = json_object(line).ok_or(EnvelopeError::Header)?;
    let mut items = Vec::new();

    while !rest.is_empty() {
        let (line, after) = next_line(rest);
        rest = after;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if items.len() == MAX_ENVELOPE_ITEMS {
            return Err(EnvelopeError::TooManyItems);
        }
        let item_header = json_object(line).ok_or(EnvelopeError::ItemHeader)?;
        let payload = match item_header.get("length").and_then(Value::as_u64) {
            Some(length) => {
                let length = usize::try_from(length).map_err(|_| EnvelopeError::ItemLength)?;
                if rest.len() < length {
                    return Err(EnvelopeError::ItemLength);
                }
                let (payload, after) = rest.split_at(length);
                rest = after.strip_prefix(b"\n").unwrap_or(after);
                payload
            }
            None => {
                let (payload, after) = next_line(rest);
                rest = after;
                payload
            }
        };
        items.push(Item {
            header: item_header,
            payload,
        });
    }
    if items.is_empty() {
        return Err(EnvelopeError::NoItems);
    }

    Ok(Envelope { header, items })
}

/// Splits at the first newline. The line has no newline and no `\r`.
fn next_line(bytes: &[u8]) -> (&[u8], &[u8]) {
    match bytes.iter().position(|&b| b == b'\n') {
        Some(index) => (trim_cr(&bytes[..index]), &bytes[index + 1..]),
        None => (trim_cr(bytes), &[]),
    }
}

fn trim_cr(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\r").unwrap_or(line)
}

fn json_object(line: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice(line).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_with_and_without_length() {
        let body = b"{\"event_id\":\"9ec79c33ec9942ab8353589fcb2e04dc\"}\n{\"type\":\"attachment\",\"length\":10}\n\xef\xbb\xbfHello\r\n\n{\"type\":\"event\"}\n{\"message\":\"hi\"}\n";
        let envelope = parse(body).unwrap();
        assert_eq!(
            envelope.header["event_id"],
            "9ec79c33ec9942ab8353589fcb2e04dc"
        );
        assert_eq!(envelope.items.len(), 2);
        assert_eq!(envelope.items[0].ty(), "attachment");
        assert_eq!(envelope.items[0].payload, b"\xef\xbb\xbfHello\r\n");
        assert_eq!(envelope.items[1].ty(), "event");
        assert_eq!(envelope.items[1].payload, b"{\"message\":\"hi\"}");
    }

    #[test]
    fn the_last_item_needs_no_newline() {
        let envelope = parse(b"{}\n{\"type\":\"event\",\"length\":2}\n{}").unwrap();
        assert_eq!(envelope.items[0].payload, b"{}");
        let envelope = parse(b"{}\n{\"type\":\"event\"}\n{}").unwrap();
        assert_eq!(envelope.items[0].payload, b"{}");
    }

    #[test]
    fn an_item_of_length_zero() {
        let envelope = parse(b"{}\n{\"type\":\"attachment\",\"length\":0}\n\n").unwrap();
        assert_eq!(envelope.items.len(), 1);
        assert!(envelope.items[0].payload.is_empty());
    }

    #[test]
    fn errors() {
        assert_eq!(parse(b"nope\n"), Err(EnvelopeError::Header));
        assert_eq!(parse(b"\n{}\n{}"), Err(EnvelopeError::Header));
        assert_eq!(parse(b""), Err(EnvelopeError::Empty));
        assert_eq!(parse(b" \r\n"), Err(EnvelopeError::Empty));
        assert_eq!(parse(b"{}"), Err(EnvelopeError::NoItems));
        assert_eq!(
            parse(b"{\"message\":\"hi\"}\n\n"),
            Err(EnvelopeError::NoItems)
        );
        assert_eq!(parse(b"{}\n[1]\n{}"), Err(EnvelopeError::ItemHeader));
        assert_eq!(
            parse(b"{}\n{\"type\":\"event\",\"length\":50}\n{}"),
            Err(EnvelopeError::ItemLength)
        );
    }

    #[test]
    fn an_envelope_with_too_many_items_is_an_error() {
        let max = crate::limits::http::MAX_ENVELOPE_ITEMS;
        let items = |count: usize| {
            let mut body = b"{}\n".to_vec();
            for _ in 0..count {
                body.extend_from_slice(b"{\"type\":\"session\"}\n{}\n");
            }
            body
        };
        assert_eq!(parse(&items(max)).unwrap().items.len(), max);
        assert_eq!(parse(&items(max + 1)), Err(EnvelopeError::TooManyItems));
        // A bomb of empty items stops at the limit. It does not make
        // millions of items.
        let bomb = b"{}\n".repeat(1_000_000);
        assert_eq!(parse(&bomb), Err(EnvelopeError::TooManyItems));
    }

    #[test]
    fn the_fixture_envelopes_parse() {
        for name in [
            "sentry-browser-error.envelope",
            "sentry-php-laravel-queue-job.envelope",
        ] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../tests/fixtures/raw")
                .join(name);
            let bytes = std::fs::read(path).unwrap();
            let envelope = parse(&bytes).unwrap();
            assert_eq!(envelope.items.len(), 1, "{name}");
            assert_eq!(envelope.items[0].ty(), "event", "{name}");
        }
    }
}
