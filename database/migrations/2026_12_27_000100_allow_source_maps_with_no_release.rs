use laravel::db::{Driver, Transaction};

// A build can upload its source maps with no release. An event finds such a map by its debug id.
//
// - `source_maps.release_id` can be null. SQLite rebuilds the table for this change. The table has one
//   small row for each map, not for each event, and no other table has a key to it.
// - A map with no release is unique by its project and its debug id, so a second upload of the id
//   replaces the row. No old row has a null release, so the new index is empty.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // The change locks `source_maps` for a short time. On Postgres, the migration fails after 5 seconds
    // and does not stop the ingest behind a long transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("source_maps", |table| {
            table.big_integer("release_id").nullable().change();
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX source_maps_project_id_debug_id_no_release_unique \
         ON source_maps (project_id, debug_id) WHERE release_id IS NULL",
    )
    .statement()
    .await
    .map(drop)
}
