//! The PHP text functions that the alert payloads use. The Slack, Discord and webhook bodies must
//! stay byte-identical to the PHP app, so these functions copy the PHP results exactly.

/// `Str::limit($value, $limit)` of Laravel: when the display width of the text is more than
/// `limit`, cut it to `limit` columns, trim the white space at the end, and add `...`.
///
/// The width is the width of `mb_strwidth`: 2 columns for an East Asian wide or full-width
/// character, else 1.
pub fn limit(value: &str, limit: usize) -> String {
    if width(value) <= limit {
        return value.to_owned();
    }

    let mut used = 0;
    let mut cut = String::new();

    for character in value.chars() {
        let next = used + char_width(character);

        if next > limit {
            break;
        }

        used = next;
        cut.push(character);
    }

    format!("{}...", rtrim(&cut))
}

/// `number_format($value)` of PHP: the integer with a comma between each group of three digits.
pub fn number_format(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::new();

    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }

        grouped.push(digit);
    }

    if value < 0 { format!("-{grouped}") } else { grouped }
}

/// `trim(preg_replace('/\s+/u', ' ', $text))` of PHP: each run of white space becomes one space,
/// so a text cannot add a line.
pub fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    let mut in_space = false;

    for character in text.chars() {
        if character.is_whitespace() {
            if !in_space {
                line.push(' ');
            }

            in_space = true;
        } else {
            line.push(character);
            in_space = false;
        }
    }

    trim(&line).to_owned()
}

/// The text with at most `max` UTF-16 units. A longer text loses its end, the white space at the
/// new end, and gets `...`. The cut is between two characters.
pub fn cut(value: &str, max: usize) -> String {
    if value.encode_utf16().count() <= max {
        return value.to_owned();
    }

    let room = max.saturating_sub(3);
    let mut used = 0;
    let mut kept = String::new();

    for character in value.chars() {
        let next = used + character.len_utf16();

        if next > room {
            break;
        }

        used = next;
        kept.push(character);
    }

    format!("{}...", rtrim(&kept))
}

/// An event text for a card: one line with no control character, and at most `max` UTF-16 units.
/// Then each unit has at most 3 bytes in JSON, so a sender can keep the size limit of its service.
pub fn card_line(value: &str, max: usize) -> String {
    let line: String = one_line(value)
        .chars()
        .filter(|character| !character.is_control())
        .collect();

    cut(&line, max)
}

/// The characters that PHP `trim` and `rtrim` remove by default.
fn is_php_trim(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\0' | '\x0B')
}

/// `trim` of PHP.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_php_trim)
}

/// `rtrim` of PHP.
pub fn rtrim(text: &str) -> &str {
    text.trim_end_matches(is_php_trim)
}

/// `mb_strwidth` of PHP.
pub fn width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// The width of one character for `mb_strwidth`. The ranges are the East Asian wide (W) and
/// full-width (F) ranges of Unicode that PHP's mbstring counts as 2 columns.
fn char_width(character: char) -> usize {
    const WIDE: &[(u32, u32)] = &[
        (0x1100, 0x115F),
        (0x231A, 0x231B),
        (0x2329, 0x232A),
        (0x23E9, 0x23EC),
        (0x23F0, 0x23F0),
        (0x23F3, 0x23F3),
        (0x25FD, 0x25FE),
        (0x2614, 0x2615),
        (0x2648, 0x2653),
        (0x267F, 0x267F),
        (0x2693, 0x2693),
        (0x26A1, 0x26A1),
        (0x26AA, 0x26AB),
        (0x26BD, 0x26BE),
        (0x26C4, 0x26C5),
        (0x26CE, 0x26CE),
        (0x26D4, 0x26D4),
        (0x26EA, 0x26EA),
        (0x26F2, 0x26F3),
        (0x26F5, 0x26F5),
        (0x26FA, 0x26FA),
        (0x26FD, 0x26FD),
        (0x2705, 0x2705),
        (0x270A, 0x270B),
        (0x2728, 0x2728),
        (0x274C, 0x274C),
        (0x274E, 0x274E),
        (0x2753, 0x2755),
        (0x2757, 0x2757),
        (0x2795, 0x2797),
        (0x27B0, 0x27B0),
        (0x27BF, 0x27BF),
        (0x2B1B, 0x2B1C),
        (0x2B50, 0x2B50),
        (0x2B55, 0x2B55),
        (0x2E80, 0x303E),
        (0x3041, 0x33FF),
        (0x3400, 0x4DBF),
        (0x4E00, 0x9FFF),
        (0xA000, 0xA4CF),
        (0xA960, 0xA97F),
        (0xAC00, 0xD7A3),
        (0xF900, 0xFAFF),
        (0xFE10, 0xFE19),
        (0xFE30, 0xFE6F),
        (0xFF00, 0xFF60),
        (0xFFE0, 0xFFE6),
        (0x16FE0, 0x16FE4),
        (0x17000, 0x18CFF),
        (0x1B000, 0x1B2FF),
        (0x1F004, 0x1F004),
        (0x1F0CF, 0x1F0CF),
        (0x1F18E, 0x1F18E),
        (0x1F191, 0x1F19A),
        (0x1F200, 0x1F251),
        (0x1F260, 0x1F265),
        (0x1F300, 0x1F64F),
        (0x1F680, 0x1F6FF),
        (0x1F7E0, 0x1F7EB),
        (0x1F90C, 0x1F9FF),
        (0x1FA70, 0x1FAFF),
        (0x20000, 0x2FFFD),
        (0x30000, 0x3FFFD),
    ];

    let code = u32::from(character);
    let wide = WIDE
        .binary_search_by(|&(start, end)| {
            if code < start {
                std::cmp::Ordering::Greater
            } else if code > end {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok();

    if wide { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_counts_wide_characters_as_two_columns() {
        assert_eq!(limit("abc", 3), "abc");
        assert_eq!(limit("abcd", 3), "abc...");
        assert_eq!(limit("ab  cd", 4), "ab...");
        assert_eq!(limit("日本語", 4), "日本...");
        assert_eq!(limit("日本語", 5), "日本...");
        assert_eq!(limit("日本語", 6), "日本語");
    }

    #[test]
    fn number_format_groups_the_digits() {
        assert_eq!(number_format(0), "0");
        assert_eq!(number_format(999), "999");
        assert_eq!(number_format(1234), "1,234");
        assert_eq!(number_format(1_234_567), "1,234,567");
        assert_eq!(number_format(-1234), "-1,234");
    }

    #[test]
    fn a_card_line_has_no_control_character_and_keeps_its_limit() {
        assert_eq!(card_line(" a\nb\u{1}\u{7f}c ", 10), "a bc");
        assert_eq!(card_line("\u{0}\u{1}", 10), "");
        assert_eq!(card_line("abcdefgh", 6), "abc...");
        // An emoji has two UTF-16 units, and the cut never divides it.
        assert_eq!(card_line("😀😀😀", 6), "😀😀😀");
        assert_eq!(card_line("😀😀😀😀", 6), "😀...");
    }

    #[test]
    fn one_line_joins_the_lines() {
        assert_eq!(one_line("  a\n\tb\u{2028}c  "), "a b c");
        assert_eq!(one_line("Boom\nOpen the issue: x"), "Boom Open the issue: x");
    }
}
