//! The password rules in the `passwordrules` attribute format, for password managers. It matches
//! `Password::defaults()->toPasswordRulesString()` of the PHP app and the rule in `src/app.rs`.

/// The rules of this environment: strict in production, and a 1-character minimum elsewhere.
pub fn for_password_managers() -> &'static str {
    if laravel::config().app.env.is_production() {
        "minlength: 12; required: lower; required: upper; required: digit; required: special;"
    } else {
        "minlength: 1;"
    }
}
