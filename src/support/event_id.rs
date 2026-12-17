//! The event id of the REST API and the MCP tools: a UUID with or without hyphens.

use laravel::str::Uuid;

/// A 32-character id with no hyphens gets the hyphens of a UUID.
pub fn with_hyphens(id: &str) -> String {
    if id.contains('-') || id.len() != 32 || !id.is_ascii() {
        return id.to_owned();
    }

    format!(
        "{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..]
    )
}

/// Reads an event id in any case, with or without hyphens. Any other text is `None`.
pub fn parse(text: &str) -> Option<Uuid> {
    with_hyphens(&text.trim().to_lowercase()).parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{parse, with_hyphens};

    #[test]
    fn an_event_id_gets_its_hyphens() {
        assert_eq!(
            with_hyphens("0123456789abcdef0123456789abcdef"),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(with_hyphens("abc"), "abc");
    }

    #[test]
    fn an_event_id_parses_in_any_case_and_form() {
        let expected = parse("01234567-89ab-cdef-0123-456789abcdef");

        assert!(expected.is_some());
        assert_eq!(parse(" 0123456789ABCDEF0123456789ABCDEF "), expected);
        assert_eq!(parse("not an id"), None);
    }
}
