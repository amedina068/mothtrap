//! The password rules in the `passwordrules` attribute format, for password managers. It matches
//! `Password::defaults()->toPasswordRulesString()` of the PHP app and the rule in `src/app.rs`.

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
