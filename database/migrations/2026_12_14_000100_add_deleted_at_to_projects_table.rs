use laravel::db::Transaction;

// A project delete sets deleted_at and removes the keys at once. The PurgeProject job then
// removes the events and the other rows in batches, and the project row last. The dashboard
// hides a project with a deleted_at value. The ingest does not read deleted_at: with no key,
// it accepts no event for the project.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("projects", |table| {
            table.timestamp("deleted_at").nullable();
        })
        .await
}
