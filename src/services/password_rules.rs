//! The password rules in the `passwordrules` attribute format, for password managers. It matches
//! `Password::defaults()->toPasswordRulesString()` of the PHP app and the rule in `src/app.rs`.

use laravel::validation::{Field, RuleError, ValidationRule};

/// A form shows one message for each field. This rule puts everything that a new password misses in
/// one message, so a person corrects it one time. The rule `password` after it still decides.
pub struct NamesAllMissing;

impl ValidationRule for NamesAllMissing {
    #[expect(
        clippy::unused_async_trait_impl,
        reason = "the trait declares the method as an async fn"
    )]
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        if !laravel::config().app.env.is_production() {
            return Ok(());
        }

        match field.value.and_then(|value| value.as_str()).and_then(missing) {
            Some(message) => Err(field.reject(message)),
            None => Ok(()),
        }
    }
}

/// What the password misses, for example `The password also needs a number and a symbol.`
fn missing(password: &str) -> Option<String> {
    let has = |test: fn(char) -> bool| password.chars().any(test);
    let mut parts: Vec<&str> = [
        (password.chars().count() >= 12, "12 characters or more"),
        (has(char::is_uppercase), "a capital letter"),
        (has(char::is_lowercase), "a small letter"),
        (has(char::is_numeric), "a number"),
        (has(|char| !char.is_alphanumeric() && !char.is_control()), "a symbol"),
    ]
    .into_iter()
    .filter_map(|(is_there, name)| (!is_there).then_some(name))
    .collect();

    let last = parts.pop()?;
    let list = if parts.is_empty() {
        last.to_owned()
    } else {
        format!("{} and {last}", parts.join(", "))
    };

    Some(format!("The password also needs {list}."))
}

/// The rules in words, for the hint of a new password. `None` when each password is good.
pub fn for_people() -> Option<&'static str> {
    laravel::config()
        .app
        .env
        .is_production()
        .then_some("12 characters or more, with a capital letter, a small letter, a number and a symbol.")
}

/// The rules of this environment: strict in production, and a 1-character minimum elsewhere.
pub fn for_password_managers() -> &'static str {
    if laravel::config().app.env.is_production() {
        "minlength: 12; required: lower; required: upper; required: digit; required: special;"
    } else {
        "minlength: 1;"
    }
}

#[cfg(test)]
mod tests {
    use super::missing;

    #[test]
    fn one_message_names_all_that_a_password_misses() {
        for (password, expected) in [
            (
                "short",
                Some("The password also needs 12 characters or more, a capital letter, a number and a symbol."),
            ),
            (
                "correct horse battery",
                Some("The password also needs a capital letter and a number."),
            ),
            ("Correct horse battery", Some("The password also needs a number.")),
            ("Correct horse battery 9", None),
        ] {
            assert_eq!(missing(password).as_deref(), expected, "{password}");
        }
    }
}
