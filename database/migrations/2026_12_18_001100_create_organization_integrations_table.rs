use laravel::db::Transaction;

// The trackers that an organization connects with a key: Linear in v0.6. A row holds the encrypted
// key (`config`), the name of the workspace and the settings, for example the default team. The
// ingest does not read this table, so `EXPECTED_MIGRATION` does not change.
//
// `provider` names the tracker, so another tracker needs no schema change. An organization has
// one row for each provider.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("organization_integrations", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("provider").length(16);
            table.text("config");
            table.string("display_name").length(255);
            table.json("settings");
            table.string("last_error").length(255).nullable();
            table.foreign_id("created_by_user_id").nullable().references("users").null_on_delete();
            table.timestamps();

            table.unique(["organization_id", "provider"]);
            table.index("created_by_user_id");
        })
        .await
}
