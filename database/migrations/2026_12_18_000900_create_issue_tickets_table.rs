use laravel::db::Transaction;

// The tickets of an issue in an outside tracker: GitHub Issues in v0.6, Linear later. A row is a
// ticket that Mothtrap created, or a ticket URL that a member linked. The ingest does not read
// this table, so `EXPECTED_MIGRATION` does not change.
//
// `provider` names the tracker, so another tracker needs no schema change. `external_id` is the
// canonical lowercase reference of the ticket, for example `github.com/acme/shop#57`. It finds a
// second link of the same ticket.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("issue_tickets", |table| {
            table.id();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("provider").length(16);
            table.string("external_id").length(255);
            table.string("external_key").length(255);
            table.string("url").length(2048);
            table.string("title").length(255);
            table.foreign_id("created_by_user_id").nullable().references("users").null_on_delete();
            table.boolean("linked").default(false);
            table.timestamps();

            table.unique(["issue_id", "provider", "external_id"]);
            table.index("project_id");
            table.index("created_by_user_id");
        })
        .await
}
