use laravel::db::{Driver, Transaction};

// The mutes that the ingest ends: "until it gets worse" and "until 100 more events". The ingest reads
// these columns with each event of a muted issue.
//
// - `mute_condition`: `worse` or `events`. Null for a mute with a time or with no end.
// - `mute_target`: the count that ends the mute: the events in 60 minutes for `worse`, and the events
//   after the mute for `events`.
// - `mute_usual`: the events of the busiest hour before the mute, for `worse`.
// - `mute_baseline`: `times_seen` at the mute. A mute with a time has it too.
// - `muted_at`: the time of the mute. An older event does not count.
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
            table.big_integer("mute_usual").nullable();
            table.big_integer("mute_baseline").nullable();
            table.timestamp("muted_at").nullable();
        })
        .await
}
