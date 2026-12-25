use laravel::db::{Driver, Transaction};

// The browser, the system and the device of the visitor, as names with no version.
//
// - `events.browser`, `events.os` and `events.device`: null for an event that the ingest stored
//   before this migration, for an unknown user agent, and when the app sent a tag with this name. A
//   nullable column with no default changes no row, so the time does not grow with the table.
// - `issue_clients`: the distinct values of each issue, for the tag filter of the issue list. `key`
//   is the name of the column. `last_seen_day` is the day of the newest event with the value, so the
//   retention can delete the row.
//
// The migration does not fill the old events. That needs a read of each payload, and the ingest
// waits for the migration.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // The new columns and the foreign key lock `events` and `issues` for a short time. On Postgres,
    // the migration fails after 5 seconds and does not stop the ingest behind a long transaction.
    // Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("events", |table| {
            table.string("browser").length(64).nullable();
            table.string("os").length(64).nullable();
            table.string("device").length(64).nullable();
        })
        .await?;

    tx.schema()
        .create("issue_clients", |table| {
            table.big_integer("project_id");
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.string("key").length(16);
            table.string("value").length(64);
            table.timestamp("last_seen_day");

            table.primary(["issue_id", "key", "value"]);
            table.index(["project_id", "key", "value", "issue_id"]);
        })
        .await
}
