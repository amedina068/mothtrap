//! The card rule (rule 4 of `docs/event-model.md`).

use std::borrow::Cow;

use super::text::{Edits, uuid};
use crate::model::FILTERED;

/// The number of digits of a card.
const SHORTEST: usize = 13;
const LONGEST: usize = 19;

/// Filters a run of 13 to 19 digits that passes the Luhn check. One space or
/// one hyphen between two digits is part of the run.
///
/// No card starts with 0 or 1, and a number that starts with 20 is a date.
/// So a time in milliseconds stays. The digits of a UUID also stay.
pub(super) fn filter_cards(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    if bytes.iter().filter(|byte| byte.is_ascii_digit()).count() < SHORTEST {
        return Cow::Borrowed(text);
    }
    let mut edits = Edits::new(text);
    let mut index = 0;
    // True after a letter or a digit. No UUID starts there.
    let mut in_word = false;
    while let Some(&byte) = bytes.get(index) {
        if !in_word
            && byte.is_ascii_hexdigit()
            && bytes.get(index + 8) == Some(&b'-')
            && let Some(id) = text.get(index..index + 36)
            && uuid(id)
            && !bytes.get(index + 36).is_some_and(u8::is_ascii_alphanumeric)
        {
            index += 36;
            continue;
        }
        if !byte.is_ascii_digit() {
            in_word = byte.is_ascii_alphanumeric();
            index += 1;
            continue;
        }
        let run = Run::read(bytes, index);
        if run.is_card() {
            edits.replace(index, run.end, FILTERED);
        }
        index = run.next(bytes, index);
        in_word = bytes.get(index - 1).is_some_and(u8::is_ascii_alphanumeric);
    }
    edits.finish()
}

/// The digits at one position. It reads at most 20 digits, so a long run
/// does not cost more.
struct Run {
    digits: [u8; LONGEST + 1],
    count: usize,
    end: usize,
}

impl Run {
    fn read(bytes: &[u8], start: usize) -> Self {
        let mut run = Self {
            digits: [0; LONGEST + 1],
            count: 0,
            end: start,
        };
        while let Some(slot) = run.digits.get_mut(run.count) {
            let Some(end) = next_digit(bytes, run.end, run.count == 0) else {
                break;
            };
            *slot = bytes.get(end).map_or(0, |byte| byte - b'0');
            run.count += 1;
            run.end = end + 1;
        }
        run
    }

    /// True when the first digits are not the start of a card number.
    fn is_other(&self) -> bool {
        matches!(self.digits, [0 | 1, ..] | [2, 0, ..])
    }

    fn is_card(&self) -> bool {
        (SHORTEST..=LONGEST).contains(&self.count)
            && !self.is_other()
            && luhn(self.digits.get(..self.count).unwrap_or_default())
    }

    /// Where the search goes on. A date or another number can come before a
    /// card number, for example `2026-12-24 4111 1111 1111 1111`. So after a
    /// number that is not the start of a card, the search reads the next one.
    fn next(&self, bytes: &[u8], start: usize) -> usize {
        if !self.is_other() || self.count < SHORTEST {
            // The digits after the longest number are a part of the same run.
            let mut end = self.end;
            while let Some(digit) = next_digit(bytes, end, false) {
                end = digit + 1;
            }
            return end;
        }
        let number = |from: usize| {
            let rest = bytes.get(from..).unwrap_or_default();
            from + rest.iter().take_while(|byte| byte.is_ascii_digit()).count()
        };
        let year = number(start);
        let month = number(year + 1);
        let day = number(month + 1);
        let date = year - start == 4
            && month == year + 3
            && day == month + 3
            && bytes.get(year) == Some(&b'-')
            && bytes.get(month) == Some(&b'-');
        if date { day } else { year }
    }
}

/// The index of the next digit of a run. The first digit of a run has no
/// separator before it.
fn next_digit(bytes: &[u8], index: usize, first: bool) -> Option<usize> {
    match bytes.get(index)? {
        b'0'..=b'9' => Some(index),
        b' ' | b'-' if !first && bytes.get(index + 1).is_some_and(u8::is_ascii_digit) => Some(index + 1),
        _ => None,
    }
}

fn luhn(digits: &[u8]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, &digit)| {
            let digit = u32::from(digit);
            if index % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 { doubled - 9 } else { doubled }
            } else {
                digit
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_numbers_are_filtered() {
        assert_eq!(filter_cards("card 4111111111111111 ok"), "card [Filtered] ok");
        assert_eq!(filter_cards("4242-4242-4242-4242"), "[Filtered]");
        assert_eq!(filter_cards("4242 4242 4242 4242."), "[Filtered].");
        // The Luhn check fails.
        assert_eq!(filter_cards("4111111111111112"), "4111111111111112");
        // Too short.
        assert_eq!(filter_cards("order 1042"), "order 1042");
        // Two separators break the run.
        assert_eq!(filter_cards("4111  1111111111111"), "4111  1111111111111");
        // A longer run is not a card.
        assert_eq!(filter_cards("41111111111111111111111"), "41111111111111111111111");
    }

    #[test]
    fn a_number_before_a_card_does_not_hide_it() {
        assert_eq!(filter_cards("0 0 1 4111111111111111"), "0 0 1 [Filtered]");
        assert_eq!(filter_cards("2026-12-24 4111111111111111"), "2026-12-24 [Filtered]");
        assert_eq!(
            filter_cards("2026-12-24 10 4111-1111-1111-1111"),
            "2026-12-24 10 [Filtered]"
        );
    }
}
