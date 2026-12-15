use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("organization_invitations", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("email");
            table.string("role").length(20).default("member");
            // The SHA-256 of the token. The token itself is only in the invitation link.
            table.string("token_hash").length(64).unique();
            table.foreign_id("invited_by_user_id").nullable().references("users").null_on_delete();
            table.timestamp("expires_at");
            table.timestamp("accepted_at").nullable();
            table.timestamps();

            table.index(["organization_id", "email"]);
        })
        .await
}
