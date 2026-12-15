//! The output of the `rustybar:*` commands. With `--json`, stdout holds one JSON object:
//! `{"ok": true, "command": "<name>", "schema": 1, "data": {...}, "errors": []}`, pretty with
//! 4 spaces, unescaped slashes and Unicode, as the PHP app writes it.

use laravel::console::Console;
use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};
use serde_json::{Value, json};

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

    console.line(pretty(&envelope)?);

    Ok(())
}

/// JSON with an indent of 4 spaces, unescaped slashes and Unicode, as `JSON_PRETTY_PRINT` in PHP.
pub fn pretty(value: &impl Serialize) -> laravel::Result<String> {
    let mut bytes = Vec::new();
    value.serialize(&mut Serializer::with_formatter(
        &mut bytes,
        PrettyFormatter::with_indent(b"    "),
    ))?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The output of one `rustybar:*` command, as the `WritesJsonOutput` trait of the PHP app. In JSON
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

/// The characters of a token that stay visible.
const VISIBLE_CHARACTERS: usize = 4;

/// Masks each token in the text, as `ServerTokens::maskIn`: a run of 32 or more ASCII letters and
/// digits with at least one digit keeps its first 4 characters, and each other character becomes
/// a dot.
pub fn mask_in(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut run = String::new();

    let flush = |run: &mut String, output: &mut String| {
        if run.len() >= 32 && run.bytes().any(|byte| byte.is_ascii_digit()) {
            output.push_str(&run[..VISIBLE_CHARACTERS]);
            output.extend(std::iter::repeat_n('•', run.len() - VISIBLE_CHARACTERS));
        } else {
            output.push_str(run);
        }
        run.clear();
    };

    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            run.push(character);
        } else {
            flush(&mut run, &mut output);
            output.push(character);
        }
    }
    flush(&mut run, &mut output);

    output
}

/// Masks each token in each string of the value, at each level.
pub fn mask_tokens_in(value: &mut Value) {
    match value {
        Value::String(text) => *text = mask_in(text),
        Value::Array(items) => items.iter_mut().for_each(mask_tokens_in),
        Value::Object(map) => map.values_mut().for_each(mask_tokens_in),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::mask_in;

    #[test]
    fn a_token_keeps_its_first_four_characters() {
        let token = "abcd1234abcd1234abcd1234abcd1234";

        assert_eq!(
            mask_in(&format!("key {token}.")),
            format!("key abcd{}.", "•".repeat(28))
        );
        assert_eq!(
            mask_in("abcdefghabcdefghabcdefghabcdefghij"),
            "abcdefghabcdefghabcdefghabcdefghij"
        );
        assert_eq!(mask_in("short1"), "short1");
    }
}
