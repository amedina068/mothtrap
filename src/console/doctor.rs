//! `doctor`: the health checks of the instance and the ingest, with a fix for each
//! problem. A failed check exits with 1. A warning does not change the exit code.

use laravel::console::{Console, command};
use serde_json::json;

use crate::console::envelope::{EXIT_FAILED, EXIT_OK, ErrorItem, Output};
use crate::console::projects::text;
use crate::services::instance_doctor::{self, FAIL};
use crate::services::mcp_connect;
use crate::services::token_mask::mask_tokens_in;

/// Check this instance and the ingest, and show how to correct each problem.
#[command("doctor")]
pub async fn doctor(
    /// Run the safe fixes (the spool folder).
    #[arg(long)]
    fix: bool,
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "doctor", json);
    let checks = instance_doctor::run(fix).await;
    let summary = instance_doctor::summary(&checks);
    let mut checks = serde_json::to_value(&checks)?;
    mask_tokens_in(&mut checks);

    let failed: Vec<ErrorItem> = checks
        .as_array()
        .into_iter()
        .flatten()
        .filter(|check| check["status"] == json!(FAIL))
        .map(|check| ErrorItem::new(text(&check["id"]), text(&check["message"]), text(&check["fix"])))
        .collect();

    if !output.wants_json() {
        for check in checks.as_array().into_iter().flatten() {
            let label = match check["status"].as_str() {
                Some("ok") => "OK",
                Some("warn") => "WARN",
                _ => "FAIL",
            };

            output.line(format!(
                "  {}  {}  {label}",
                text(&check["id"]),
                text(&check["message"])
            ));

            if check["fix"] != "" {
                output.line(format!("    Fix: {}", text(&check["fix"])));
            }
        }

        output.line("");
        output.line(format!(
            "  {} ok, {} warn, {} fail.",
            summary.ok, summary.warn, summary.fail
        ));
        output.line("");
        output.line(format!("  {}", mcp_connect::V020_CONFIG_NOTE));
    }

    output.respond(
        if failed.is_empty() { EXIT_OK } else { EXIT_FAILED },
        &json!({ "checks": checks, "summary": summary }),
        &failed,
    )
}
