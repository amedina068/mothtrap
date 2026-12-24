use laravel::db::Transaction;

// The events that the ingest refused or dropped: one row for each project, hour and reason. The
// ingest adds to the row every 2 seconds, so a storm of refused requests makes no storm of rows.
// This migration is the new `EXPECTED_MIGRATION`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("project_event_losses", |table| {
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.timestamp("hour");
            table.string("reason").length(32);
            table.big_integer("count");
            // The time of the newest event of the row.
            table.timestamp("last_at");

            table.primary(["project_id", "hour", "reason"]);
            table.index("hour");
        })
        .await
}
