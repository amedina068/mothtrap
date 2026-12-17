//! Gives each project one rustybar server key (`rbs_`) and one rustybar browser key (`rbp_`) for
//! the ingest protocol v1. A new project gets the same two keys from `create_project`.
//!
//! The migration adds rows only. It changes no column of `project_keys`, so `EXPECTED_MIGRATION`
//! in src/ingest/store/schema.rs does not change, and the ingest does not wait for it. The ingest
//! reads the new rows at its next key reload.
//!
//! A project that has a rustybar key of a scope gets no second key of that scope, so a second run
//! adds nothing. A project with a delete in progress gets no keys.
//!
//! The key format is a copy of `actions::project_keys` at the time of this migration. A migration
//! must not change when the app code changes.

use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, civil, tz};

/// The scope, the prefix and the name of each new key.
const KEYS: [(&str, &str, &str); 2] = [("server", "rbs_", "Server key"), ("browser", "rbp_", "Browser key")];

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let now = now();
    let kind = "rustybar";
    let active = true;

    for (scope, prefix, name) in KEYS {
        let projects = db::query!(
            tx,
            "SELECT id FROM projects WHERE deleted_at IS NULL AND NOT EXISTS ( \
                 SELECT 1 FROM project_keys WHERE project_keys.project_id = projects.id \
                 AND project_keys.kind = {kind} AND project_keys.scope = {scope} \
             ) ORDER BY id"
        )
        .select_as::<i64>()
        .await?;

        for project_id in projects {
            let key = format!("{prefix}{}", random_hex()?);

            db::query!(
                tx,
                "INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) \
                 VALUES ({project_id}, {name}, {kind}, {key}, {scope}, {active}, {now}, {now})"
            )
            .insert()
            .await?;
        }
    }

    Ok(())
}

/// 16 random bytes from the operating system, as 32 lowercase hex characters.
fn random_hex() -> laravel::Result<String> {
    let mut buffer = [0_u8; 16];

    getrandom::fill(&mut buffer).map_err(|error| laravel::Error::msg(format!("the system random source failed: {error}")))?;

    Ok(hex::encode(buffer))
}

/// The current time in UTC with no fraction of a second, in the format of the other key rows.
fn now() -> civil::DateTime {
    let now = laravel::now().timestamp();

    tz::Offset::UTC.to_datetime(Timestamp::from_second(now.as_second()).unwrap_or(now))
}
