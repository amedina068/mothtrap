//! JSON text in the format of the PHP app, for the CLI envelope and the MCP answers.

use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};

/// JSON with an indent of 4 spaces, unescaped slashes and Unicode, as `JSON_PRETTY_PRINT` in PHP.
pub fn pretty(value: &impl Serialize) -> laravel::Result<String> {
    let mut bytes = Vec::new();
    value.serialize(&mut Serializer::with_formatter(
        &mut bytes,
        PrettyFormatter::with_indent(b"    "),
    ))?;

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
