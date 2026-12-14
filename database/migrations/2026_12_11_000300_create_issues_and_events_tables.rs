use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("issues", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("fingerprint").length(64);
            table.string("secondary_hash").length(64).nullable();
            table.small_integer("grouping_version").default(1);
            table.string("title").length(1024);
            table.string("culprit").length(1024).nullable();
            table.string("level").length(16);
            table.string("platform").length(32).nullable();
            table.string("status").length(20).default("unresolved");
            table.boolean("is_regression").default(false);
            table.timestamp("regressed_at").nullable();
            table.timestamp("resolved_at").nullable();
            table.string("resolved_in_release").length(200).nullable();
            table.timestamp("muted_until").nullable();
            table.foreign_id("assigned_user_id").nullable().references("users").null_on_delete();
            table.timestamp("first_seen");
            table.timestamp("last_seen");
            table.big_integer("times_seen").default(0);
            table.integer("users_seen").default(0);
            table.string("first_release").length(200).nullable();
            table.string("last_release").length(200).nullable();
            table.timestamps();

            table.unique(["project_id", "fingerprint"]);
            table.index(["project_id", "secondary_hash"]);
            table.index(["project_id", "status", "last_seen"]);
        })
        .await?;

    // The payload is the full event as gzip-compressed JSON. The other columns are copies of the
    // fields that the dashboard searches.
    tx.schema()
        .create("events", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.uuid("event_id");
            table.timestamp("received_at");
            table.timestamp("occurred_at").nullable();
            table.string("environment").length(64).nullable();
            table.string("release").length(200).nullable();
            table.string("level").length(16);
            table.string("platform").length(32).nullable();
            table.string("user_id").length(128).nullable();
            table.binary("payload");
            table.integer("payload_size");

            table.unique(["project_id", "event_id"]);
            table.index(["issue_id", "received_at"]);
            table.index(["project_id", "received_at"]);
            table.index(["project_id", "release"]);
            table.index(["project_id", "environment"]);
            table.index(["project_id", "user_id"]);
        })
        .await?;

    // project_id and issue_id are copies of the event columns, so a tag search needs no join. The
    // event foreign key deletes the tags.
    tx.schema()
        .create("event_tags", |table| {
            table.id();
            table.foreign_id("event_id").constrained().cascade_on_delete();
            table.big_integer("project_id");
            table.big_integer("issue_id");
            table.string("key").length(64);
            table.string("value").length(200);

            table.index(["project_id", "key", "value"]);
            table.index(["issue_id", "key", "value"]);
            table.index("event_id");
        })
        .await?;

    // One row for each issue and each hour (UTC). The rows stay when the retention job removes
    // old events.
    tx.schema()
        .create("issue_hourly_counts", |table| {
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.big_integer("project_id");
            table.timestamp("hour");
            table.integer("count").default(0);

            table.primary(["issue_id", "hour"]);
            table.index(["project_id", "hour"]);
        })
        .await
}
