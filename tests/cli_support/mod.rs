//! Shared setup of the CLI and instance-admin tests: the owner of an install, as `CreatesOwner` in
//! the PHP tests, and a run of a command with `--json` that checks the envelope, as
//! `RunsJsonCommands`.

#![allow(dead_code, reason = "each test binary uses only a part of these helpers")]

use app::actions::create_project::create_project;
use app::models::{Organization, OrganizationUser, Project, Role, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

/// The owner of an install: `owner@example.com` in Acme, with the project Shop.
pub async fn owner() -> laravel::Result<User> {
    let mut owner = create!(User::factory() {
        name: "Olive Owner",
        email: "owner@example.com",
    })
    .await?;
    update!(owner { is_owner: true }).await?;
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: owner.id,
        role: Role::Owner,
    })
    .await?;
    create_project(&organization, "Shop", None).await?;

    Ok(owner)
}

pub async fn first_project() -> laravel::Result<Project> {
    Ok(Project::query()
        .order_by(Project::id.asc())
        .first()
        .await?
        .expect("a project"))
}

/// Runs the command with `--json` and checks the envelope. Returns the exit code, the JSON and
/// stdout.
pub async fn run_json(app: &Application, arguments: &[&str]) -> (u8, Value, String) {
    let mut all: Vec<&str> = arguments.to_vec();
    all.push("--json");
    let result = app.command_args(all).await;
    let raw = result.output().to_owned();
    let json: Value = serde_json::from_str(&raw).unwrap_or_else(|_| {
        panic!(
            "stdout of {} is one JSON object:\n{raw}\n{}",
            arguments[0],
            result.error_output()
        )
    });
    let keys: Vec<&str> = json
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();

    assert_eq!(keys, ["ok", "command", "schema", "data", "errors"]);
    assert_eq!(json["command"], arguments[0]);
    assert_eq!(json["schema"], 1);
    assert_eq!(json["ok"], result.exit_code() == 0);
    assert!(raw.trim_start().starts_with('{'));
    // The data is always an object, also when it is empty.
    assert!(raw.contains("\"data\": {"));

    for error in json["errors"].as_array().expect("a list") {
        let keys: Vec<&str> = error
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["code", "message", "fix"]);
    }

    (result.exit_code(), json, raw)
}

/// A Mothtrap key: the prefix (`rbs_` or `rbp_`) and 32 lowercase hex characters.
pub fn is_mothtrap_key(key: &str, prefix: &str) -> bool {
    key.strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

/// The hint of a server key: `rbs_`, 28 dots and the last 4 hex characters of the key.
pub fn is_server_key_hint(hint: &Value) -> bool {
    hint.as_str()
        .and_then(|hint| hint.strip_prefix(&format!("mts_{}", "•".repeat(28))))
        .is_some_and(|last| last.len() == 4 && last.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}
