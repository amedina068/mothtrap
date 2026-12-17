//! `openapi`: the `OpenAPI` document of the REST API.
//!
//! The PHP app made the document with Scramble from the controllers. The Rust app has no
//! generator, so `docs/api/openapi.yaml` is the source, and `docs/api/openapi.json` holds the
//! same document as JSON. A change of the REST API changes both files by hand.

use std::path::PathBuf;

use laravel::console::{Console, command};
use serde_json::Value;

use crate::console::envelope::{EXIT_OK, Output};
use crate::services::token_mask::{mask_in, mask_tokens_in};

/// The committed YAML document.
pub const YAML: &str = include_str!("../../docs/api/openapi.yaml");

/// The same document as JSON.
pub const JSON: &str = include_str!("../../docs/api/openapi.json");

/// Write the `OpenAPI` document of the REST API as YAML.
#[command("openapi")]
pub async fn openapi(
    /// The file to write, relative to the project folder.
    #[arg(long, default_value = "docs/api/openapi.yaml")]
    yaml: String,
    /// Print the YAML to stdout and write no file.
    #[arg(long)]
    stdout: bool,
    /// Write one JSON object to stdout with the document, and write no file.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "openapi", json);

    if json {
        let mut document: Value = serde_json::from_str(JSON)?;
        mask_tokens_in(&mut document);

        return output.ok(&document);
    }

    let text = mask_in(YAML);

    if stdout {
        output.console.line(text.trim_end());

        return Ok(EXIT_OK);
    }

    let path = PathBuf::from(&yaml);
    let path = if path.is_absolute() {
        path
    } else {
        laravel::config().app.base_path.join(path)
    };

    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }

    std::fs::write(&path, text)?;
    output.note(format!("Wrote {}.", path.display()));

    Ok(EXIT_OK)
}
