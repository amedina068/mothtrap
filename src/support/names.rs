//! The name of an organization or a project. It goes into the subject of an email and into the menu,
//! so it is one line with no character that hides or turns text.

/// The name on one line. A line break, a tab or a row of spaces becomes one space. The other control
/// characters, the direction marks and the characters with no width go away.
pub fn clean(name: &str) -> String {
    let visible: String = name
        .chars()
        .filter(|char| char.is_whitespace() || !is_hidden(*char))
        .collect();

    visible.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The joiners stay, because Persian, Hindi and many emojis use them.
fn is_hidden(char: char) -> bool {
    char.is_control()
        || matches!(char,
            '\u{00AD}' | '\u{061C}' | '\u{200B}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn a_name_is_one_visible_line() {
        for (name, expected) in [
            ("  Acme Shop ", "Acme Shop"),
            ("Acme\r\nBcc: x@example.com", "Acme Bcc: x@example.com"),
            ("Acme\u{2028}Shop\tMX", "Acme Shop MX"),
            ("Ac\u{0}me\u{1b}", "Acme"),
            ("\u{202E}pohS\u{202C} \u{200F}A\u{2066}B\u{200B}", "pohS AB"),
            ("Año 日本 👩\u{200D}💻", "Año 日本 👩\u{200D}💻"),
            ("\u{202E}\n", ""),
        ] {
            assert_eq!(clean(name), expected, "{name:?}");
        }
    }
}
