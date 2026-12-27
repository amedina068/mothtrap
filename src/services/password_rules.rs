//! The rule of a new password: its length, and it is not a common password. A long password is
//! stronger than a short one with a symbol, and a person remembers it. The rule applies in
//! production. Other environments accept each password that is not empty.

use laravel::hash::Password;
use laravel::validation::{PasswordRule, invalid};

/// The shortest password in production, in characters.
const MIN_LENGTH: usize = 12;

const TOO_COMMON: &str = "This password is too common. Choose another one.";

/// Common passwords of `MIN_LENGTH` or more characters, in small letters, one on each line. The
/// comment at the top of the file has the source and the license.
const COMMON: &str = include_str!("../../resources/data/common-passwords.txt");

/// The rule that each form uses through `#[validate(password)]`.
pub fn rule(production: bool) -> PasswordRule {
    PasswordRule::min(if production { MIN_LENGTH } else { 1 })
}

/// Refuses a common password and the email of the account, with an error on `password`. Each form
/// that sets a password calls it after its validation, because only the form knows the email.
pub async fn refuse_common(password: &Password, email: &str) -> laravel::Result<()> {
    // The registered rule also tells if this is production, so the two checks always agree.
    let applies = *laravel::resolve::<PasswordRule>().await? == rule(true);

    if applies && is_common(password.as_str(), email) {
        invalid!(password => TOO_COMMON);
    }

    Ok(())
}

fn is_common(password: &str, email: &str) -> bool {
    let password = password.to_lowercase();

    password == email.to_lowercase()
        || is_sequence(&password)
        || COMMON.lines().any(|line| !line.starts_with('#') && line == password)
}

/// One repeated character, or the digits or the letters in their order, forward or back. After the
/// last one comes the first one, as in `789012`.
fn is_sequence(password: &str) -> bool {
    let mut steps = password.chars().zip(password.chars().skip(1)).map(step);
    let Some(Some(first)) = steps.next() else {
        return false;
    };

    steps.all(|step| step == Some(first))
}

/// The step between two neighbors: 0 for the same character, 1 for the next one, and `size - 1` for
/// the one before. `None` for characters that are not neighbors.
fn step((from, to): (char, char)) -> Option<u32> {
    let size = match (from, to) {
        ('0'..='9', '0'..='9') => 10,
        ('a'..='z', 'a'..='z') => 26,
        _ => return (from == to).then_some(0),
    };
    let step = (u32::from(to) + size - u32::from(from)) % size;

    (step <= 1 || step == size - 1).then_some(step)
}

/// The rule in words, for the hint of a new password. `None` when each password is good.
pub fn for_people() -> Option<String> {
    hint(laravel::config().app.env.is_production())
}

/// The rule in the format of the `passwordrules` attribute, for password managers.
pub fn for_password_managers() -> String {
    attribute(laravel::config().app.env.is_production())
}

fn hint(production: bool) -> Option<String> {
    production.then(|| format!("{MIN_LENGTH} characters or more."))
}

fn attribute(production: bool) -> String {
    format!("minlength: {};", if production { MIN_LENGTH } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_give_only_the_length() {
        assert_eq!(hint(true).as_deref(), Some("12 characters or more."));
        assert_eq!(attribute(true), "minlength: 12;");

        assert_eq!(hint(false), None);
        assert_eq!(attribute(false), "minlength: 1;");
    }

    #[test]
    fn a_common_password_is_refused_with_no_difference_in_case() {
        for password in [
            "passwordpassword",
            "PASSWORD1234",
            "Administrator",
            "aaaaaaaaaaaa",
            "............",
            "123456789012",
            "098765432109",
            "ABCDEFGHIJKL",
            "wxyzabcdefgh",
            "Ada@Example.com",
        ] {
            assert!(is_common(password, "ada@example.com"), "{password}");
        }

        for password in [
            "ada likes green tea",
            "135791357913",
            "abcdefghijkl1",
            "grace@example.com",
            // A comment of the file is not a password.
            "# mit license",
        ] {
            assert!(!is_common(password, "ada@example.com"), "{password}");
        }
    }

    /// A line with a capital letter or a short line can never match.
    #[test]
    fn each_line_of_the_list_can_match() {
        let passwords: Vec<&str> = COMMON.lines().filter(|line| !line.starts_with('#')).collect();

        assert_eq!(passwords.len(), 4000);
        for password in passwords {
            assert!(password.len() >= MIN_LENGTH, "{password}");
            assert_eq!(password, password.to_lowercase());
        }
    }
}
