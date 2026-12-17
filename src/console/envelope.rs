//! The output of the rustybar commands. With `--json`, stdout holds one JSON object:
//! `{"ok": true, "command": "<name>", "schema": 1, "data": {...}, "errors": []}`, pretty with
//! 4 spaces, unescaped slashes and Unicode, as the PHP app writes it.

use laravel::console::Console;
use serde::Serialize;
use serde_json::{Value, json};

use crate::support::json_text::pretty;

/// The schema version of the envelope.
pub const SCHEMA: u8 = 1;

/// Success, or no change.
pub const EXIT_OK: u8 = 0;
/// A check or an action failed.
pub const EXIT_FAILED: u8 = 1;
/// Bad input.
pub const EXIT_BAD_INPUT: u8 = 2;
/// A conflict with the state of the instance.
pub const EXIT_CONFLICT: u8 = 3;

/// One item of `errors`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorItem {
    pub code: String,
    pub message: String,
    pub fix: String,
}

impl ErrorItem {
    pub fn new(code: impl Into<String>, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            fix: fix.into(),
        }
    }
}

/// Writes the success envelope of a command to stdout.
pub fn write_ok(console: &mut Console, command: &str, data: &impl Serialize) -> laravel::Result<()> {
    write_envelope(console, command, EXIT_OK, data, &[])
}

/// Writes the envelope of a command to stdout. `ok` is true only for exit code 0. `data` is
/// always an object.
pub fn write_envelope(
    console: &mut Console,
    command: &str,
    exit_code: u8,
    data: &impl Serialize,
    errors: &[ErrorItem],
) -> laravel::Result<()> {
    console.line(envelope_text(command, exit_code, data, errors)?);

    Ok(())
}

/// The text of the envelope. The keys keep the order of the code, because the workspace turns
/// on the `preserve_order` feature of `serde_json`.
fn envelope_text(command: &str, exit_code: u8, data: &impl Serialize, errors: &[ErrorItem]) -> laravel::Result<String> {
    let data = match serde_json::to_value(data)? {
        Value::Null => json!({}),
        Value::Array(items) if items.is_empty() => json!({}),
        value => value,
    };
    let envelope = json!({
        "ok": exit_code == EXIT_OK,
        "command": command,
        "schema": SCHEMA,
        "data": data,
        "errors": errors,
    });

    pretty(&envelope)
}

/// The output of one rustybar command. In JSON
/// mode, stdout holds one envelope and each message for a human goes to stderr.
pub struct Output<'a> {
    pub console: &'a mut Console,
    command: &'static str,
    json: bool,
}

impl<'a> Output<'a> {
    pub fn new(console: &'a mut Console, command: &'static str, json: bool) -> Self {
        Self { console, command, json }
    }

    pub fn wants_json(&self) -> bool {
        self.json
    }

    /// Writes the envelope in JSON mode and returns the exit code.
    pub fn respond(&mut self, exit_code: u8, data: &impl Serialize, errors: &[ErrorItem]) -> laravel::Result<u8> {
        if self.json {
            write_envelope(self.console, self.command, exit_code, data, errors)?;
        }

        Ok(exit_code)
    }

    /// The success envelope.
    pub fn ok(&mut self, data: &impl Serialize) -> laravel::Result<u8> {
        self.respond(EXIT_OK, data, &[])
    }

    /// Shows one error and returns the envelope with it. In JSON mode the line
    /// `ERROR <code>: <message>` goes to stderr. In text mode the message and the fix show.
    pub fn fail(&mut self, exit_code: u8, code: &str, message: &str, fix: &str) -> laravel::Result<u8> {
        self.fail_with(exit_code, code, message, fix, &json!({}))
    }

    pub fn fail_with(
        &mut self,
        exit_code: u8,
        code: &str,
        message: &str,
        fix: &str,
        data: &impl Serialize,
    ) -> laravel::Result<u8> {
        if self.json {
            self.console.error(format!("ERROR {code}: {message}"));
        } else {
            self.console.error(message);

            if !fix.is_empty() {
                self.console.line(format!("  {fix}"));
            }
        }

        self.respond(exit_code, data, &[ErrorItem::new(code, message, fix)])
    }

    /// A message for the human: stderr in JSON mode.
    pub fn note(&mut self, message: impl AsRef<str>) {
        self.console.info(message.as_ref());
    }

    pub fn warn(&mut self, message: impl AsRef<str>) {
        if self.json {
            self.console.warn(format!("WARN: {}", message.as_ref()));
        } else {
            self.console.warn(message.as_ref());
        }
    }

    /// A line of the text output. JSON mode writes nothing, so stdout stays one object.
    pub fn line(&mut self, text: impl AsRef<str>) {
        if !self.json {
            self.console.line(text.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{EXIT_OK, envelope_text};

    #[test]
    fn the_envelope_keeps_the_key_order_of_the_php_app() {
        let text = envelope_text("status", EXIT_OK, &json!({ "zeta": 1, "alpha": 2 }), &[]).unwrap();

        let position = |key: &str| text.find(&format!("\"{key}\"")).unwrap();
        let keys = ["ok", "command", "schema", "data", "zeta", "alpha", "errors"];
        let positions: Vec<usize> = keys.iter().map(|key| position(key)).collect();

        assert!(positions.is_sorted(), "{text}");
    }
}
