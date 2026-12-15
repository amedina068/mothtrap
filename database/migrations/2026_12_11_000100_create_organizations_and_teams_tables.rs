use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("organizations", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.timestamps();
        })
        .await?;

    // The role is owner, admin or member.
    tx.schema()
        .create("organization_user", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("role").length(20).default("member");
            table.timestamps();

            table.unique(["organization_id", "user_id"]);
            table.index("user_id");
        })
        .await?;

    tx.schema()
        .create("teams", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("slug");
            table.timestamps();

            table.unique(["organization_id", "slug"]);
        })
        .await?;

    tx.schema()
        .create("team_user", |table| {
            table.id();
            table.foreign_id("team_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["team_id", "user_id"]);
            table.index("user_id");
        })
        .await
}
