use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("issue_comments", |table| {
            table.id();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
            table.text("body");
            table.timestamps();

            table.index(["issue_id", "created_at"]);
        })
        .await?;

    tx.schema()
        .create("issue_activity", |table| {
            table.id();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
            table.string("type").length(32);
            table.json("data").nullable();
            table.timestamp("created_at").use_current();

            table.index(["issue_id", "created_at"]);
        })
        .await
}
