use laravel::db::Transaction;

// The device logins of the client CLI (RFC 8628). The table keeps the SHA-256 of each device code,
// never the code, and never a token value. The ingest does not read it, so `EXPECTED_MIGRATION`
// does not change. The scheduler deletes the expired rows.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("device_authorizations", |table| {
            table.id();
            table.string("device_code_selector").length(16).unique();
            table.string("device_code_hash").length(64);
            table.string("user_code").length(8).unique();
            table.string("client_name");
            table.text("abilities");
            table.string("status").length(16).default("pending");
            table.foreign_id("user_id").nullable().constrained().cascade_on_delete();
            table.big_integer("token_id").nullable();
            table.timestamp("token_expires_at").nullable();
            table.timestamp("expires_at");
            table.timestamp("last_polled_at").nullable();
            table.timestamps();

            table.index("expires_at");
        })
        .await
}
