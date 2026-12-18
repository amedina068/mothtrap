use laravel::db::Transaction;

// The GitHub Apps of the instance: one row for each GitHub host. The instance owner creates the
// app from a manifest. `credentials` holds the private key, the client secret and the webhook
// secret as encrypted JSON (APP_KEY). The ingest does not read this table, so
// `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("github_apps", |table| {
            table.id();
            table.string("web_url").default("https://github.com");
            table.string("api_url").default("https://api.github.com");
            table.big_integer("app_id");
            table.string("slug");
            table.string("client_id");
            table.string("owner_login");
            table.string("owner_type").length(16);
            table.text("credentials");
            table.boolean("webhook_active").default(false);
            table.timestamp("last_webhook_at").nullable();
            table.text("last_error").nullable();
            table.foreign_id("created_by_user_id").nullable().references("users").null_on_delete();
            table.timestamps();

            table.unique(["web_url"]);
            table.index("created_by_user_id");
        })
        .await
}
