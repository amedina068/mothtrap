use laravel::db::{Driver, Transaction};

// The values that the issue search finds, and the state of the job that reads the old events.
//
// - `issue_terms`: one row for each distinct value of an issue. `kind` is `user` (the id, the
//   username or the email of a user of the app), `path` (the path of the URL of the request), or
//   `t:<key>` (a tag). `last_seen_day` is the day of the newest event with the value, so the retention
//   can delete the row.
// - `search_backfill`: one row. The job `IndexOldEvents` reads the events from `before_event_id` down
//   to `first_event_id`, the newest first. Its first run sets the three ids, so it also reads the
//   events that an old server stored during the upgrade. A new instance has no old event, so its row
//   is finished. `last_event_id` is the newest event that the ingest wrote. An old version does not
//   set it, so the start of a server finds the events of an old version that ran after this one.
//
// The migration writes one row, so it takes a moment at each size of the database. The primary key
// of `issue_terms` is its storage on SQLite (`WITHOUT ROWID`), so the values of one issue are
// together. On Postgres, `value` has the collation "C", so a search for the start of a path reads one
// range of the index. On SQLite, the index has `last_seen_day` as its last column, so the daily prune
// finds the old rows in the index and does not read the table. Postgres reads the table in order,
// which is fast enough, and an index with the day would stop its in-page updates of the day.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let postgres = tx.driver() == Driver::Postgres;

    // The foreign key locks `issues` for a short time. On Postgres, the migration fails after 5 seconds
    // and does not stop the ingest behind a long transaction. Run it again to retry.
    if postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    let table = if postgres {
        "CREATE TABLE issue_terms (\
             project_id bigint NOT NULL, \
             issue_id bigint NOT NULL REFERENCES issues (id) ON DELETE CASCADE, \
             kind varchar(70) NOT NULL, \
             value varchar(200) COLLATE \"C\" NOT NULL, \
             last_seen_day timestamp(0) without time zone NOT NULL, \
             PRIMARY KEY (issue_id, kind, value))"
    } else {
        "CREATE TABLE issue_terms (\
             project_id integer NOT NULL, \
             issue_id integer NOT NULL REFERENCES issues (id) ON DELETE CASCADE, \
             kind varchar NOT NULL, \
             value varchar NOT NULL, \
             last_seen_day datetime NOT NULL, \
             PRIMARY KEY (issue_id, kind, value)) WITHOUT ROWID"
    };
    tx.query(table).statement().await?;
    let index = if postgres {
        "CREATE INDEX issue_terms_project_id_kind_value_issue_id_index \
         ON issue_terms (project_id, kind, value, issue_id)"
    } else {
        "CREATE INDEX issue_terms_project_id_kind_value_issue_id_index \
         ON issue_terms (project_id, kind, value, issue_id, last_seen_day)"
    };
    tx.query(index).statement().await?;

    tx.schema()
        .create("search_backfill", |table| {
            table.id();
            table.big_integer("first_event_id");
            table.big_integer("end_event_id");
            table.big_integer("before_event_id");
            table.timestamp("finished_at").nullable();
            table.big_integer("last_event_id");
        })
        .await?;
    tx.query(
        "INSERT INTO search_backfill (first_event_id, end_event_id, before_event_id, finished_at, last_event_id) \
         SELECT 0, 0, 0, CASE WHEN EXISTS (SELECT 1 FROM events) THEN NULL ELSE CURRENT_TIMESTAMP END, 0",
    )
    .statement()
    .await?;

    Ok(())
}
