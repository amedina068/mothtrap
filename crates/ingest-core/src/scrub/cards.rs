//! The card rule (rule 4 of `docs/event-model.md`).

use std::borrow::Cow;

use super::text::{Edits, uuid};
use crate::model::FILTERED;

/// The number of digits of a card.
const SHORTEST: usize = 13;
const LONGEST: usize = 19;

/// The first digits of the card brands, as the first and the last number of a
/// range of 4 digits, with the lengths of the brand.
const BRANDS: [(u16, u16, &[usize]); 26] = [
    // Visa.
    (4000, 4999, &[13, 16, 18, 19]),
    // Mastercard.
    (5100, 5599, &[16]),
    (2221, 2720, &[16]),
    // American Express.
    (3400, 3499, &[15]),
    (3700, 3799, &[15]),
    // Diners Club.
    (3000, 3059, &[14, 16, 17, 18, 19]),
    (3095, 3095, &[14, 16, 17, 18, 19]),
    (3600, 3699, &[14, 16, 17, 18, 19]),
    (3800, 3999, &[14, 16, 17, 18, 19]),
    // JCB.
    (3528, 3589, &[16, 17, 18, 19]),
    // Maestro, Elo, Verve, Carnet and RuPay.
    (5000, 5099, &[13, 14, 15, 16, 17, 18, 19]),
    (5600, 5899, &[13, 14, 15, 16, 17, 18, 19]),
    // Discover, UnionPay, Maestro, Hipercard, Carnet, RuPay and Troy.
    (6000, 6999, &[13, 14, 15, 16, 17, 18, 19]),
    // Mir, Carnet, RuPay and UnionPay.
    (2200, 2205, &[16, 17, 18, 19]),
    (2869, 2869, &[16]),
    (8100, 8199, &[16, 17, 18, 19]),
    (8200, 8299, &[16]),
    // T-Union.
    (3100, 3199, &[19]),
    // Uzcard, Belkart, mada, Napas, Troy, Humo and DinaCard.
    (8600, 8600, &[16]),
    (9112, 9112, &[16]),
    (9682, 9682, &[16]),
    (9704, 9704, &[16, 19]),
    (9792, 9792, &[16]),
    (9860, 9860, &[16]),
    (9891, 9891, &[16]),
    // BC and Elcart.
    PARCELS,
];

/// The number of a parcel in the United States has 20 or 22 digits, and starts with 94. So a card
/// number with these first digits is not a part of a longer run of digits.
const PARCELS: (u16, u16, &[usize]) = (9400, 9499, &[16]);

/// The number of digits of an IMEI, the number of a phone.
pub(super) const PHONE_DIGITS: usize = 15;

/// The shortest group of digits in a card number that is only a part of a run,
/// for example the last 3 digits of `4-4-4-4-3`. So `10 20 30` is not a part of a
/// card number.
const SHORTEST_GROUP: usize = 3;

/// Filters each card number: the first digits and the length of a card brand,
/// and a correct check digit. One space or one hyphen can be between two
/// digits. A card number starts at the start of a group of digits and ends at
/// the end of a group, so a long number stays complete. The digits of a UUID
/// also stay.
///
/// `is_phone` tells that the key of the text is `imei`. Then a number of 15
/// digits stays. `keeps_phones` tells that the text is in the data of the
/// user. Then a phone number with `+` stays (`phone_end`).
pub(super) fn filter_cards(text: &str, is_phone: bool, keeps_phones: bool) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    if bytes.iter().filter(|byte| byte.is_ascii_digit()).count() < SHORTEST {
        return Cow::Borrowed(text);
    }
    let mut edits = Edits::new(text);
    let mut index = 0;
    // True after a letter or a digit. No UUID starts there.
    let mut in_word = false;
    // True when no digit is before the group, or only one that is not a part of its run.
    let mut starts_run = true;
    while let Some(&byte) = bytes.get(index) {
        if !in_word && let Some(end) = uuid_end(text, index) {
            index = end;
            continue;
        }
        if !byte.is_ascii_digit() {
            in_word = byte.is_ascii_alphanumeric();
            index += 1;
            continue;
        }
        if keeps_phones
            && is_phone_plus(bytes, index)
            && let Some(end) = phone_end(bytes, index)
        {
            index = end;
            starts_run = true;
        } else if let Some(end) = card_end(bytes, index, starts_run, is_phone) {
            edits.replace(index, end, FILTERED);
            index = end;
            starts_run = true;
        } else {
            index += digits(bytes, index);
            starts_run = next_digit(bytes, index, false).is_none();
        }
        in_word = true;
    }
    edits.finish()
}

/// The end of the UUID that starts at the index.
fn uuid_end(text: &str, index: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let end = index + 36;
    let is_uuid = bytes.get(index).is_some_and(u8::is_ascii_hexdigit)
        && bytes.get(index + 8) == Some(&b'-')
        && text.get(index..end).is_some_and(uuid)
        && !bytes.get(end).is_some_and(u8::is_ascii_alphanumeric);
    is_uuid.then_some(end)
}

/// The number of digits from the index with no mark between them.
fn digits(bytes: &[u8], index: usize) -> usize {
    let rest = bytes.get(index..).unwrap_or_default();
    rest.iter().take_while(|byte| byte.is_ascii_digit()).count()
}

/// True when the digit at the index is after the `+` of a phone number. A `+` after a letter, a
/// digit or another `+` is a space of a query, for example `name=Ana+4111...`.
fn is_phone_plus(bytes: &[u8], index: usize) -> bool {
    let is_plus = index.checked_sub(1).and_then(|at| bytes.get(at)) == Some(&b'+');
    let before = index.checked_sub(2).and_then(|at| bytes.get(at));
    is_plus && !before.is_some_and(|&byte| byte.is_ascii_alphanumeric() || !byte.is_ascii() || byte == b'+')
}

/// The end of the phone number that starts at the index, after a `+`. A phone
/// number has at most 15 digits (E.164), with one space or one hyphen between
/// two digits. A card number is never written with `+`. None when the number is
/// longer, or when a later group starts a card number, as in
/// `+52 4222222222222`.
fn phone_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut end = start;
    for count in 0..=PHONE_DIGITS {
        let Some(at) = next_digit(bytes, end, count == 0) else {
            return Some(end);
        };
        if count > 0 && at > end && card_end(bytes, at, false, false).is_some() {
            return None;
        }
        end = at + 1;
    }
    None
}

/// The end of the longest card number that starts at the index. The search
/// reads at most 20 digits.
fn card_end(bytes: &[u8], start: usize, starts_run: bool, is_phone: bool) -> Option<usize> {
    let mut number = [0_u8; LONGEST];
    let mut count = 0;
    let mut end = start;
    let mut group = 0;
    let mut has_short_group = false;
    let mut card = None;
    while let Some(at) = next_digit(bytes, end, count == 0) {
        if at > end {
            has_short_group |= group < SHORTEST_GROUP;
            group = 0;
        }
        let Some(slot) = number.get_mut(count) else {
            break;
        };
        *slot = bytes.get(at).map_or(0, |byte| byte - b'0');
        count += 1;
        group += 1;
        end = at + 1;
        if count == 4 && !starts_brand(&number) {
            return None;
        }
        let ends_group = !bytes.get(end).is_some_and(u8::is_ascii_digit);
        if !ends_group || (is_phone && count == PHONE_DIGITS) {
            continue;
        }
        let is_run = starts_run && next_digit(bytes, end, false).is_none();
        let is_usual = !has_short_group && group >= SHORTEST_GROUP && !is_parcel(&number);
        if (is_run || is_usual) && has_brand(number.get(..count).unwrap_or_default()) {
            card = Some(end);
        }
    }
    card
}

/// The number of the first 4 digits.
fn first_digits(number: &[u8]) -> u16 {
    let first = number.iter().take(4);
    first.fold(0, |first, &digit| first * 10 + u16::from(digit))
}

fn is_parcel(number: &[u8]) -> bool {
    let (from, to, _) = PARCELS;
    (from..=to).contains(&first_digits(number))
}

fn starts_brand(number: &[u8]) -> bool {
    let first = first_digits(number);
    BRANDS.iter().any(|(from, to, _)| (*from..=*to).contains(&first))
}

/// True for a number with the first digits, the length and the check digit of
/// a card.
fn has_brand(number: &[u8]) -> bool {
    let first = first_digits(number);
    let is_brand = BRANDS
        .iter()
        .any(|(from, to, lengths)| (*from..=*to).contains(&first) && lengths.contains(&number.len()));
    is_brand && luhn(number)
}

/// The card rule of v0.10.0, for the hash of the grouping. It never changes.
///
/// It filters a run of 13 to 19 digits that passes the Luhn check. One space or
/// one hyphen between two digits is part of the run.
///
/// No card starts with 0 or 1, and a number that starts with 20 is a date.
/// So a time in milliseconds stays. The digits of a UUID also stay.
pub(super) fn filter_cards_for_hash(text: &str) -> Cow<'_, str> {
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

    fn filter_cards(text: &str) -> Cow<'_, str> {
        super::filter_cards(text, false, false)
    }

    #[test]
    fn the_rule_for_the_hash_reads_no_brand() {
        assert_eq!(filter_cards("id 9999999999999995"), "id 9999999999999995");
        assert_eq!(filter_cards_for_hash("id 9999999999999995"), "id [Filtered]");
    }

    /// A phone number of a real form with each of 100 ends, so some of them pass the check of a
    /// card number.
    #[test]
    fn a_usual_phone_number_stays_in_the_data_of_the_user() {
        let forms = [
            // Mexico.
            "+5255123456",
            "+52 55 1234 56",
            "+52-55-1234-56",
            "+52 1 55 1234 56",
            "+52 (55) 1234 56",
            // The United States.
            "+15551234",
            "+1 555 123 4",
            "+1-555-123-4",
            "+1 (555) 123-4",
            // Germany.
            "+49151234567",
            "+49 151 234567",
            "+49 1512 34567",
            "+49-151-234567",
            "+49 30 12345",
            "+4915123456",
            "+49 170 1234 5",
            "+49 176 123456",
            // Austria.
            "+4366412345",
            "+43 664 12345",
            "+43-664-1234-5",
            "+43 664 123456",
            "+43664123456",
            "+43 1664 1234 ",
            "+43 1 58858",
            // The United Kingdom.
            "+4479111234",
            "+44 7911 1234",
            "+44-7911-1234",
            "+44 20 7946 09",
            "+44 (0) 20 7946 09",
            // Brazil.
            "+55119123456",
            "+55 11 91234-56",
            "+55-11-91234-56",
            "+55 (11) 91234-56",
            // India.
            "+9198765432",
            "+91 98765 432",
            "+91-98765-432",
        ];
        let around = [
            ("", ""),
            ("tel:", ""),
            ("whatsapp:", ""),
            ("phone=", ""),
            ("(", ")"),
            ("https://wa.me/", ""),
        ];
        for form in forms {
            for end in 0..100 {
                for (before, after) in around {
                    let text = format!("{before}{form}{end:02}{after}");
                    assert_eq!(super::filter_cards(&text, false, true), text.as_str());
                }
            }
        }
    }

    /// A `+` in a query is a space, and a short country code can be before a card number.
    #[test]
    fn a_card_number_after_a_plus_that_is_not_of_a_phone_is_filtered_in_the_data_of_the_user() {
        for (text, filtered) in [
            ("name=Ana+378282246310005", "name=Ana+[Filtered]"),
            ("q=amex+3782 822463 10005", "q=amex+[Filtered]"),
            ("q=Ana+378282246310005&p=1", "q=Ana+[Filtered]&p=1"),
            ("7+378282246310005", "7+[Filtered]"),
            ("++378282246310005", "++[Filtered]"),
            ("Año+378282246310005", "Año+[Filtered]"),
            ("ñ+378282246310005", "ñ+[Filtered]"),
            ("+1 30569309025904", "+1 [Filtered]"),
            ("+1 3056 930902 5904", "+1 [Filtered]"),
            ("+52 4222222222222", "+52 [Filtered]"),
            ("+52-4222222222222", "+52-[Filtered]"),
        ] {
            assert_eq!(super::filter_cards(text, false, true), filtered, "{text}");
        }
    }

    #[test]
    fn card_numbers_are_filtered() {
        assert_eq!(filter_cards("card 4111111111111111 ok"), "card [Filtered] ok");
        // In the data of the user, a number with `+` and at most 15 digits is a phone number.
        let of_user = |text: &'static str| super::filter_cards(text, false, true);
        assert_eq!(of_user("+49 1701 2345 675"), "+49 1701 2345 675");
        assert_eq!(
            of_user("tel +4915123456787, 4111111111111111"),
            "tel +4915123456787, [Filtered]"
        );
        assert_eq!(of_user("+4111 1111 1111 1111"), "+[Filtered]");
        assert_eq!(of_user("4915123456787"), "[Filtered]");
        assert_eq!(filter_cards("+4915123456787"), "+[Filtered]");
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
