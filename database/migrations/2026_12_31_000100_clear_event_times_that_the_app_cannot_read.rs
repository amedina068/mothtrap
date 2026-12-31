//! Clears each time from an SDK that is after 9999-12-30T22:00:00Z, the last time that the app can read.
//! Until v0.16.0, the ingest stored such a time, and each page that read it answered 500. The pages use
//! `received_at` for an event with no `occurred_at`. `deploys.deployed_at` is required, so it gets the
//! time when the server made the row.
//!
//! `EXPECTED_MIGRATION` does not change, because the migration changes no table.

use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE events SET occurred_at = NULL WHERE occurred_at > '9999-12-30 22:00:00'"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE releases SET released_at = NULL WHERE released_at > '9999-12-30 22:00:00'"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE deploys SET started_at = NULL WHERE started_at > '9999-12-30 22:00:00'"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE deploys SET finished_at = NULL WHERE finished_at > '9999-12-30 22:00:00'"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "UPDATE deploys SET deployed_at = COALESCE(created_at, '9999-12-30 22:00:00') \
         WHERE deployed_at > '9999-12-30 22:00:00'"
    )
    .update()
    .await?;

    Ok(())
}
