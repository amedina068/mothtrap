//! `rustybar:status`: the version, database, ingest, queue, scheduler, mail and MCP state of the
//! instance in one fast read.

use laravel::console::{Console, command};
use serde_json::{Value, json};

use crate::console::envelope::{EXIT_FAILED, EXIT_OK, ErrorItem, Output};
use crate::console::projects::text;
use crate::services::{instance_status, mcp_connect};

/// Show the version, database, ingest, queue, scheduler, mail and MCP state of this instance.
#[command("rustybar:status")]
pub async fn status(
    /// Write one JSON object to stdout.
    #[arg(long)]
    json: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut output = Output::new(console, "rustybar:status", json);
    let data = instance_status::snapshot().await;
    let connected = data["database"]["connected"] == Value::Bool(true);
    let errors = if connected {
        Vec::new()
    } else {
        vec![ErrorItem::new(
            "db_unreachable",
            format!(
                "The {} database does not answer: {}",
                text(&data["database"]["driver"]),
                text(&data["database"]["error"])
            ),
            "Make sure that the DB_* variables are correct and that the database server runs. Then run rustybar rustybar:doctor.",
        )]
    };

    if !output.wants_json() {
        render(&mut output, &data);
    }

    output.respond(if connected { EXIT_OK } else { EXIT_FAILED }, &data, &errors)
}

fn render(output: &mut Output<'_>, data: &Value) {
    let yes = |value: &Value| if value == &json!(true) { "yes" } else { "no" };
    let ingest = &data["ingest"];
    let ingest_state = if ingest["enabled"] != json!(true) {
        "off in this container".to_owned()
    } else if ingest["status"] == json!("ok") {
        match ingest["version"].as_str() {
            Some(version) => format!("ok (version {version})"),
            None => "ok".to_owned(),
        }
    } else {
        format!("{} at {}", text(&ingest["status"]), text(&ingest["url"]))
    };
    let or = |value: &Value, fallback: &str| match value {
        Value::Null => fallback.to_owned(),
        other => text(other),
    };
    let rows = [
        ("Version", text(&data["version"])),
        ("App URL", text(&data["app_url"])),
        (
            "Database",
            format!(
                "{} {}",
                text(&data["database"]["driver"]),
                if data["database"]["connected"] == json!(true) {
                    "connected"
                } else {
                    "not connected"
                }
            ),
        ),
        (
            "Pending migrations",
            or(&data["database"]["pending_migrations"], "unknown"),
        ),
        ("Ingest", ingest_state),
        (
            "Queue",
            format!(
                "{} ({}), last beat {}",
                text(&data["queue"]["connection"]),
                text(&data["queue"]["worker"]),
                or(&data["queue"]["heartbeat_at"], "never")
            ),
        ),
        (
            "Scheduler",
            format!("last run {}", or(&data["scheduler"]["last_run_at"], "never")),
        ),
        ("Storage link", yes(&data["storage"]["link"]).to_owned()),
        ("Mail driver", text(&data["mail_driver"])),
        ("MCP", text(&data["mcp"]["url"])),
        ("Owner exists", yes(&data["owner_exists"]).to_owned()),
        ("Projects", or(&data["projects_count"], "unknown")),
        ("Events in the last hour", or(&data["events_last_hour"], "unknown")),
    ];

    for (label, value) in rows {
        output.line(format!("  {label:<24} {value}"));
    }

    if let Some(url) = data["setup_url"].as_str() {
        output.line(format!("  {:<24} {url}", "Setup URL"));
    }

    output.line("");
    output.line(format!("  {}", mcp_connect::V020_CONFIG_NOTE));
}
