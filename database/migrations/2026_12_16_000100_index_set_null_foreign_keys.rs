//! Indexes the foreign key columns with `ON DELETE SET NULL` that had no index. A delete of a
//! user or of an alert rule sets these columns to null. With no index, the database reads each
//! row of the table to find them.
//!
//! On Postgres, each index builds with `CREATE INDEX CONCURRENTLY`, so the ingest and the app can
//! write while it builds. That statement cannot run in a transaction, so this migration runs on
//! the connection and can start again from the beginning: it first drops an index that a failed
//! run left behind. The ingest does not use these indexes, so `EXPECTED_MIGRATION` does not
//! change and the ingest does not wait for this migration.

use laravel::db::{AssertSqlSafe, Connection, Driver};

/// The table, the column and the index name of each new index.
const INDEXES: [(&str, &str, &str); 5] = [
    ("issues", "assigned_user_id", "issues_assigned_user_id_index"),
    ("issue_activity", "user_id", "issue_activity_user_id_index"),
    ("issue_comments", "user_id", "issue_comments_user_id_index"),
    ("issue_signals", "alert_rule_id", "issue_signals_alert_rule_id_index"),
    (
        "organization_invitations",
        "invited_by_user_id",
        "organization_invitations_invited_by_user_id_index",
    ),
];

pub async fn migrate(db: &Connection) -> laravel::Result<()> {
    let concurrently = if db.driver() == Driver::Postgres {
        "CONCURRENTLY "
    } else {
        ""
    };

    for (table, column, name) in INDEXES {
        // The names come from the list above, not from input.
        db.query(AssertSqlSafe(format!("DROP INDEX {concurrently}IF EXISTS {name}")))
            .statement()
            .await?;

        db.schema()
            .alter(table, |blueprint| {
                blueprint.index(column).name(name).online();
            })
            .await?;
    }

    Ok(())
}
