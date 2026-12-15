use laravel::db::Transaction;

// The migration 2026_12_11_000800 drops this table. The file stays, so the migration names match
// the databases that the PHP app migrated.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("passkeys", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("credential_id").unique();
            table.json("credential");
            table.timestamp("last_used_at").nullable();
            table.timestamps();

            table.index("user_id");
        })
        .await
}
