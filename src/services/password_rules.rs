//! The rule of a new password: only its length. A long password is stronger than a short one with a
//! symbol, and a person remembers it. The rule applies in production. Other environments accept
//! each password that is not empty.

use laravel::validation::PasswordRule;

/// The shortest password in production, in characters.
const MIN_LENGTH: usize = 12;

/// The rule that each form uses through `#[validate(password)]`.
pub fn rule(production: bool) -> PasswordRule {
    PasswordRule::min(if production { MIN_LENGTH } else { 1 })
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
}
