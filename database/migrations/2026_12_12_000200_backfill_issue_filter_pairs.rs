//! Writes the (issue, environment) and (issue, release) pairs of the events that the ingest stored
//! before the pair tables existed. New events get their pairs from the ingest.
//!
//! The migration reads the issues in id ranges of 200. Each range is one short write, outside a
//! migration transaction. A failed run can start again from the beginning: ON CONFLICT DO NOTHING
//! skips the pairs that are already there. While this migration runs, the ingest waits, because
//! EXPECTED_MIGRATION in ingest/crates/ingest-db/src/schema.rs names this file.

use laravel::db::{self, Connection};

const CHUNK: i64 = 200;

pub async fn migrate(db: &Connection) -> laravel::Result<()> {
    let last_id = db::query!(db, "SELECT MAX(id) FROM issues").scalar::<Option<i64>>().await?;

    let Some(last_id) = last_id.flatten() else {
        return Ok(());
    };

    let mut first = 1;

    while first <= last_id {
        let last = first + CHUNK - 1;

        db::query!(
            db,
            "INSERT INTO issue_environments (project_id, issue_id, environment) \
             SELECT DISTINCT issues.project_id, issues.id, events.environment FROM issues \
             JOIN events ON events.issue_id = issues.id \
             WHERE events.environment IS NOT NULL AND issues.id BETWEEN {first} AND {last} \
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await?;

        db::query!(
            db,
            "INSERT INTO issue_releases (project_id, issue_id, \"release\") \
             SELECT project_id, issue_id, value FROM ( \
                 SELECT issues.project_id, issues.id AS issue_id, events.\"release\" AS value FROM issues \
                 JOIN events ON events.issue_id = issues.id \
                 WHERE events.\"release\" IS NOT NULL AND issues.id BETWEEN {first} AND {last} \
                 UNION SELECT project_id, id, first_release FROM issues \
                 WHERE first_release IS NOT NULL AND id BETWEEN {first} AND {last} \
                 UNION SELECT project_id, id, last_release FROM issues \
                 WHERE last_release IS NOT NULL AND id BETWEEN {first} AND {last} \
             ) AS pairs WHERE true \
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await?;

        first = last + 1;
    }

    Ok(())
}
