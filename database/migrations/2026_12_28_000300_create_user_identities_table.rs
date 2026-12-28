use laravel::db::Transaction;

// The identities of the users at an identity provider (OpenID Connect). The pair of the issuer and
// the subject names a person. The email does not, because it can change. The ingest does not read
// the table, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("user_identities", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("issuer");
            table.string("subject");
            table.timestamp("created_at").nullable();
            table.timestamp("last_login_at").nullable();

            table.unique(["issuer", "subject"]);
            table.unique(["user_id", "issuer"]);
        })
        .await
}
