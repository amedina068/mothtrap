use laravel::db::{Driver, Transaction};

// The mutes that end with a count: "until 100 more events", "until 100 events in one hour" and
// "until 10 more users". The ingest reads these columns with each event of a muted issue.
//
// - `mute_condition`: `events`, `events_per_hour` or `users`. Null for the other mutes.
// - `mute_target`: the count that ends the mute.
// - `mute_baseline`: `times_seen` at the mute, or `users_seen` for the condition `users`.
// - `muted_at`: the time of the mute. An older event does not count for "in one hour".
//
// Each new column is nullable with no default, so no database writes the rows again.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // On Postgres, the migration fails after 5 seconds and does not stop the ingest behind a long
    // transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("issues", |table| {
            table.string("mute_condition").length(20).nullable();
            table.big_integer("mute_target").nullable();
            table.big_integer("mute_baseline").nullable();
            table.timestamp("muted_at").nullable();
        })
        .await
}
