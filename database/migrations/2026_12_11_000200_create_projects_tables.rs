use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // The id of a project is the project id in the Sentry DSN.
    tx.schema()
        .create("projects", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("team_id").nullable().constrained().null_on_delete();
            table.string("name");
            table.string("slug");
            table.string("platform").length(32).nullable();
            table.small_integer("grouping_version").default(1);
            table.boolean("scrub_defaults").default(true);
            table.json("scrub_rules").nullable();
            table.integer("rate_limit_per_minute").nullable();
            table.small_integer("event_retention_days").default(90);
            table.timestamps();

            table.unique(["organization_id", "slug"]);
        })
        .await?;

    // A Sentry public key (kind sentry) or a Rollbar access token (kind rollbar, scope
    // post_server_item or post_client_item). The ingest reloads its key cache when updated_at
    // changes.
    tx.schema()
        .create("project_keys", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("name").length(100);
            table.string("kind").length(20);
            table.string("public_key").length(64).unique();
            table.string("scope").length(32).nullable();
            table.boolean("is_active").default(true);
            table.integer("rate_limit_per_minute").nullable();
            table.timestamp("last_used_at").nullable();
            table.timestamps();

            table.index("project_id");
            table.index("updated_at");
        })
        .await?;

    tx.schema()
        .create("releases", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("version").length(200);
            table.timestamp("released_at").nullable();
            table.timestamps();

            table.unique(["project_id", "version"]);
        })
        .await?;

    tx.schema()
        .create("environments", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("name").length(64);
            table.boolean("is_hidden").default(false);
            table.timestamps();

            table.unique(["project_id", "name"]);
        })
        .await
}
