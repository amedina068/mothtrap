//! The output of the `rustybar:*` commands. With `--json`, stdout holds one JSON object:
//! `{"ok": true, "command": "<name>", "schema": 1, "data": {...}, "errors": []}`, pretty with
//! 4 spaces, unescaped slashes and Unicode, as the PHP app writes it.

use laravel::console::Console;
use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};
use serde_json::{Value, json};

/// The schema version of the envelope.
pub const SCHEMA: u8 = 1;

/// Writes the success envelope of a command to stdout.
pub fn write_ok(console: &mut Console, command: &str, data: &impl Serialize) -> laravel::Result<()> {
    let data = match serde_json::to_value(data)? {
        Value::Null => json!({}),
        value => value,
    };
    let envelope = json!({ "ok": true, "command": command, "schema": SCHEMA, "data": data, "errors": [] });

    let mut bytes = Vec::new();
    envelope.serialize(&mut Serializer::with_formatter(
        &mut bytes,
        PrettyFormatter::with_indent(b"    "),
    ))?;
    console.line(String::from_utf8_lossy(&bytes));

    Ok(())
}
