use laravel::db::Transaction;

// The groups that a person deleted and discarded. The ingest counts the next events of the group on
// this row and does not store them. This migration is the new `EXPECTED_MIGRATION`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("discarded_groups", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            // The hashes of the deleted issue. An event that matches one of them is discarded.
            table.string("fingerprint").length(64);
            table.string("secondary_hash").length(64).nullable();
            table.small_integer("grouping_version").default(1);
            table.string("title").length(1024);
            table.string("culprit").length(1024).nullable();
            table.string("level").length(16);
            table.string("platform").length(32).nullable();
            table
                .foreign_id("discarded_by_user_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.big_integer("events").default(0);
            table.timestamp("last_event_at").nullable();
            table.timestamp("created_at");

            table.unique(["project_id", "fingerprint"]);
            table.index(["project_id", "secondary_hash"]);
            // The foreign key to `users` reads it when a user goes away.
            table.index("discarded_by_user_id");
        })
        .await
}
