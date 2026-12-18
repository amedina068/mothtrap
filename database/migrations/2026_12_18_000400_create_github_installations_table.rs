use laravel::db::Transaction;

// The installations of a GitHub App. One installation links to one Mothtrap organization. The
// ingest does not read this table, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("github_installations", |table| {
            table.id();
            table.foreign_id("github_app_id").constrained().cascade_on_delete();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.big_integer("installation_id");
            table.string("account_login");
            table.string("account_type").length(16);
            table.string("repository_selection").length(16).default("selected");
            table.timestamp("suspended_at").nullable();
            table.timestamp("removed_at").nullable();
            table.text("last_error").nullable();
            table.foreign_id("created_by_user_id").nullable().references("users").null_on_delete();
            table.timestamps();

            table.unique(["github_app_id", "installation_id"]);
            table.index("organization_id");
            table.index("created_by_user_id");
        })
        .await
}
