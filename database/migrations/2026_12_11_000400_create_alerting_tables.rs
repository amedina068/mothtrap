use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // The config holds the email address, the Slack or Discord webhook URL, or the webhook URL and
    // secret. The model encrypts it with APP_KEY.
    tx.schema()
        .create("notification_channels", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("type").length(20);
            table.string("name");
            table.text("config");
            table.boolean("is_active").default(true);
            table.text("last_error").nullable();
            table.timestamp("last_error_at").nullable();
            table.timestamps();

            table.index("organization_id");
        })
        .await?;

    // The trigger is new_issue, regression or threshold. A threshold rule matches when an issue
    // gets threshold_count events in threshold_window_minutes.
    tx.schema()
        .create("alert_rules", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("trigger").length(32);
            table.integer("threshold_count").nullable();
            table.integer("threshold_window_minutes").nullable();
            table.string("environment").length(64).nullable();
            table.integer("cooldown_minutes").default(60);
            table.boolean("is_active").default(true);
            table.timestamp("last_fired_at").nullable();
            table.timestamps();

            table.index(["project_id", "is_active"]);
        })
        .await?;

    tx.schema()
        .create("alert_rule_channel", |table| {
            table.foreign_id("alert_rule_id").constrained().cascade_on_delete();
            table.foreign_id("notification_channel_id").constrained().cascade_on_delete();

            table.primary(["alert_rule_id", "notification_channel_id"]);
        })
        .await?;

    tx.schema()
        .create("issue_signals", |table| {
            table.id();
            table.big_integer("project_id");
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.string("kind").length(32);
            table.uuid("event_id").nullable();
            table.foreign_id("alert_rule_id").nullable().constrained().null_on_delete();
            table.json("data").nullable();
            table.timestamp("created_at");
            table.timestamp("processed_at").nullable();
            table.small_integer("attempts").default(0);

            table.index(["processed_at", "id"]);
            table.index("issue_id");
        })
        .await
}
