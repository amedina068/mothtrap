//! The patterns of a case-insensitive `LIKE` search.

/// The `LIKE` pattern that finds the text anywhere, in lower case. `%`, `_` and `!` in the text
/// are plain characters: the query must use `escape '!'`, for example
/// `lower(title) like {pattern} escape '!'`.
pub fn contains(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');

    for character in text.chars().flat_map(char::to_lowercase) {
        if matches!(character, '!' | '%' | '_') {
            pattern.push('!');
        }
        pattern.push(character);
    }

    pattern.push('%');
    pattern
}

#[cfg(test)]
mod tests {
    use super::contains;

    #[test]
    fn the_pattern_escapes_the_wildcards_and_lowercases() {
        assert_eq!(contains("Timeout"), "%timeout%");
        assert_eq!(contains("100%_done!"), "%100!%!_done!!%");
        assert_eq!(contains(""), "%%");
    }
}
