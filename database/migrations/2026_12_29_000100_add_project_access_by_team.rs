use laravel::db::{Driver, Transaction};

// `projects.is_restricted`: when true, only the teams of `project_team`, the admins and the owners
// can open the project. The flag does not mean "the project has a team", because then the delete of
// the last team opens the project to each member. The default is a constant, so no database writes the rows
// again. The column `projects.team_id` is older, holds one team only, and no code reads it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // On Postgres, the migration fails after 5 seconds and does not stop the ingest behind a long
    // transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("projects", |table| {
            table.boolean("is_restricted").default(false);
        })
        .await?;

    tx.schema()
        .create("project_team", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("team_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["project_id", "team_id"]);
            table.index("team_id");
        })
        .await
}
