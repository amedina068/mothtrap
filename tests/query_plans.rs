//! The query plans of the pages and of the jobs that read much data, on SQLite and on Postgres.
//! Each test records the SQL that the app sends, then asks the database for its plan. SQLite is
//! checked with no statistics, as after a new install, and then after `ANALYZE`, as after the daily
//! job. Postgres always has statistics, as autovacuum gives them in production. On Postgres, the
//! test turns off the sequential scan, because the tables are small.

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::issues::worse;
use app::actions::{optimize_database, prune_events, purge_issues};
use app::ingest::store::{self, sql};
use app::models::{Issue, IssueId, ProjectId, Role};
use app::queries::{issue_detail, keyset_pages, release_summary};
use app::support::utc;
use laravel::db::{self, Driver, Values, col};
use laravel::testing::prelude::*;
use support::*;

/// One binding of a recorded query, in the order of the placeholders. Postgres picks a plan by the
/// values, so an id and a release are values of the seed.
#[derive(Clone, Copy)]
enum Arg {
    Int(i64),
    Text(&'static str),
    Time,
    TenMinutesAgo,
    Uuid,
}
use Arg::{Int, TenMinutesAgo, Text, Time, Uuid};

struct Seeded {
    project_id: ProjectId,
    issue: Issue,
}

fn is_postgres() -> laravel::Result<bool> {
    Ok(db::default_connection()?.driver() == Driver::Postgres)
}

/// An issue with 2,000 events, 200 small issues with 1,000 events, two tags for each event and 3
/// releases. One user has each tenth event of the project.
async fn seed() -> laravel::Result<Seeded> {
    seed_events(3_000).await
}

/// The seed with `total` events. The first issue has 2,000 of them. The events after the first 3,000
/// have an older release, which is not on the release page.
async fn seed_events(total: usize) -> laravel::Result<Seeded> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let issue_id = create_issue(project.id, NewIssue::default()).await?;
    let mut issues = vec![issue_id];

    for _ in 0..200 {
        issues.push(create_issue(project.id, NewIssue::default()).await?);
    }

    for version in ["1.0.0", "1.1.0", "1.2.0"] {
        add_release(project.id, version).await?;
    }

    let now = laravel::now().timestamp();

    for chunk in (0..total).collect::<Vec<_>>().chunks(500) {
        let rows: Vec<Values> = chunk
            .iter()
            .map(|&n| {
                let issue = if n < 2_000 { issue_id } else { issues[1 + n % 200] };
                Values::new()
                    .set("project_id", project.id)
                    .set("issue_id", issue)
                    .set("event_id", laravel::str::uuid())
                    .set("received_at", utc::civil(now - (n as i64 * 60).seconds()))
                    .set("environment", "production")
                    .set(
                        "release",
                        if n < 3_000 {
                            format!("1.{}.0", n % 3)
                        } else {
                            "0.9.0".to_owned()
                        },
                    )
                    .set("level", "error")
                    .set(
                        "user_id",
                        if n % 10 == 0 {
                            "service".to_owned()
                        } else {
                            format!("user-{n}")
                        },
                    )
                    .set("payload", Vec::<u8>::new())
                    .set("payload_size", 0)
            })
            .collect();
        db::table("events").insert(rows).await?;
    }

    let events: Vec<(i64, IssueId)> = db::table("events").select(["id", "issue_id"]).get().await?;

    for chunk in events.chunks(300) {
        let rows: Vec<Values> = chunk
            .iter()
            .flat_map(|&(event, issue)| {
                [
                    ("browser", format!("Chrome {}", event % 10)),
                    ("url", format!("/p/{event}")),
                ]
                .map(|(key, value)| {
                    Values::new()
                        .set("event_id", event)
                        .set("project_id", project.id)
                        .set("issue_id", issue)
                        .set("key", key)
                        .set("value", value)
                })
            })
            .collect();
        db::table("event_tags").insert(rows).await?;
    }

    if is_postgres()? {
        analyze().await?;
        db::default_connection()?
            .query("SET LOCAL enable_seqscan = off")
            .statement()
            .await?;
    }

    Ok(Seeded {
        project_id: project.id,
        issue: Issue::find(issue_id).await?.expect("the issue"),
    })
}

async fn analyze() -> laravel::Result<()> {
    db::default_connection()?.query("ANALYZE").statement().await?;

    Ok(())
}

/// The SQL of each query that the app sends from now on.
fn record() -> Arc<Mutex<Vec<String>>> {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&sent);
    db::listen(move |query| log.lock().expect("the log").push(query.sql.clone()));

    sent
}

/// The recorded query that has each of `parts`.
fn find(sent: &Mutex<Vec<String>>, parts: &[&str]) -> String {
    let sent = sent.lock().expect("the log");

    sent.iter()
        .find(|sql| parts.iter().all(|part| sql.contains(part)))
        .unwrap_or_else(|| panic!("no query with {parts:?} in {sent:#?}"))
        .clone()
}

/// The plan of a recorded query, one line for each step.
async fn plan(sql: &str, args: &[Arg]) -> laravel::Result<String> {
    let connection = db::default_connection()?;
    let postgres = connection.driver() == Driver::Postgres;
    // `first()` writes its limit in the SQL on one database and binds it on the other.
    let placeholders = sql.matches(if postgres { '$' } else { '?' }).count();
    assert!(args.len() >= placeholders, "{placeholders} placeholders in {sql}");
    let explain = if postgres {
        format!("EXPLAIN {sql}")
    } else {
        format!("EXPLAIN QUERY PLAN {sql}")
    };
    let mut statement = connection.query(db::AssertSqlSafe(explain));

    for arg in &args[..placeholders] {
        statement = match arg {
            Int(value) => statement.bind(*value),
            Text(value) => statement.bind(*value),
            Time => statement.bind(utc::now()),
            TenMinutesAgo => statement.bind(utc::now().checked_sub(10.minutes())?),
            Uuid => statement.bind(laravel::str::uuid()),
        };
    }

    let rows = statement.select().await?;
    let column = if postgres { 0 } else { 3 };

    Ok(rows
        .iter()
        .map(|row| row.try_get::<String>(column))
        .collect::<laravel::Result<Vec<_>>>()?
        .join("\n"))
}

/// The plan reads `index`, reads no event table from start to end, and on SQLite sorts no row for
/// the order.
fn assert_uses(plan: &str, index: &str, postgres: bool) {
    assert!(plan.contains(index), "{index} is not in:\n{plan}");

    if postgres {
        assert!(!plan.contains("Seq Scan on event"), "{plan}");
    } else {
        // Also not for the last term: a burst puts many events in one second.
        assert!(!plan.contains("ORDER BY"), "{plan}");
        assert!(!plan.lines().any(|line| line.starts_with("SCAN event")), "{plan}");
    }
}

/// The index of the events of an issue in their order. The one of SQLite also has the names from the
/// user agent.
fn by_time(postgres: bool) -> &'static str {
    if postgres {
        "events_issue_id_received_at_index"
    } else {
        "events_issue_id_received_at_client_index"
    }
}

#[laravel::test]
async fn the_issue_page_reads_the_neighbours_and_the_tags_by_index(_app: Application) -> laravel::Result<()> {
    // The other issues need many events here. With 3,000 events, the issue has two thirds of each
    // index, so all of another index costs almost the same. The rows that the other tests rolled back
    // stay in the index files, and they then changed the choice of Postgres.
    let seeded = seed_events(8_000).await?;
    let postgres = is_postgres()?;
    let middle: laravel::str::Uuid = db::table("events")
        .filter(col("issue_id").eq(seeded.issue.id))
        .order_by(col("id").asc())
        .offset(1000)
        .value("event_id")
        .await?
        .expect("an event");
    let event = issue_detail::selected_event(&seeded.issue, &middle.to_string()).await?;
    let sent = record();
    issue_detail::for_issue(&seeded.issue, Some(event)).await?;
    let issue = Int(seeded.issue.id.get());

    let older = find(&sent, &["received_at", "<="]);
    let newer = find(&sent, &["received_at", ">="]);
    let tags = find(&sent, &["WITH newest AS", "event_tags"]);
    let release = find(&sent, &["SELECT \"release\" FROM events"]);

    // Postgres compiles a query with a high cost first. For this one, that took 2 seconds.
    let sent = sent.lock().expect("the log").clone();
    let before = sent
        .iter()
        .position(|sql| *sql == tags)
        .and_then(|at| sent.get(at.checked_sub(1)?));
    assert_eq!(
        before.is_some_and(|sql| sql == "SET LOCAL jit = off"),
        postgres,
        "{sent:#?}"
    );

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        for sql in [&older, &newer] {
            let plan = plan(sql, &[issue, Time, Time, Int(1)]).await?;
            assert_uses(&plan, by_time(postgres), postgres);
            if !postgres {
                // The index starts at the time of the event.
                assert!(
                    plan.contains("received_at<?") || plan.contains("received_at>?"),
                    "{plan}"
                );
            }
        }

        // The places of the values need a sort, so `assert_uses` is not for this plan.
        let plan_of_tags = plan(&tags, &[issue]).await?;
        assert!(plan_of_tags.contains("event_tags_event_id_index"), "{plan_of_tags}");
        assert!(!plan_of_tags.contains("Seq Scan on event"), "{plan_of_tags}");
        assert!(!plan_of_tags.contains("SCAN event"), "{plan_of_tags}");
        // On SQLite, the names are after the payload in the row, so a read of the row reads the
        // payload too.
        let newest = if postgres {
            ""
        } else {
            "SEARCH events USING COVERING INDEX "
        };
        assert!(
            plan_of_tags.contains(&format!("{newest}{}", by_time(postgres))),
            "{plan_of_tags}"
        );

        assert_uses(
            &plan(&release, &[issue, Int(5_000)]).await?,
            by_time(postgres),
            postgres,
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_page_of_events_starts_at_the_cursor(_app: Application) -> laravel::Result<()> {
    let seeded = seed().await?;
    let postgres = is_postgres()?;
    let first = keyset_pages::issue_events(seeded.issue.id, None, None, 25, None)
        .await?
        .expect("the first page");
    let sent = record();
    keyset_pages::issue_events(seeded.issue.id, None, None, 25, first.next_cursor.as_deref())
        .await?
        .expect("the second page");
    let second = find(&sent, &["received_at", "events"]);

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        let issue = Int(seeded.issue.id.get());
        let plan = plan(&second, &[issue, Time, Time, Time, Int(26)]).await?;
        assert_uses(&plan, by_time(postgres), postgres);
        if !postgres {
            assert!(plan.contains("received_at<?"), "{plan}");
        }
    }

    Ok(())
}

/// The latest event, and the count of a threshold rule.
#[laravel::test]
async fn the_newest_events_of_an_issue_need_no_sort(_app: Application) -> laravel::Result<()> {
    let seeded = seed_events(8_000).await?;
    let postgres = is_postgres()?;
    let sent = record();
    issue_detail::latest_event_query(seeded.issue.id).limit(1).get().await?;
    let latest = find(&sent, &["received_at", "events"]);
    let count = sql::convert(
        "SELECT COUNT(*) FROM (SELECT 1 FROM events WHERE issue_id = ? AND received_at >= ? LIMIT ?) x",
        postgres,
    );
    let issue = Int(seeded.issue.id.get());

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        assert_uses(&plan(&latest, &[issue, Int(1)]).await?, by_time(postgres), postgres);
        assert_uses(
            &plan(&count, &[issue, Time, Int(10)]).await?,
            by_time(postgres),
            postgres,
        );
    }

    Ok(())
}

/// "Mute until it gets worse" reads the last minutes of the issue, which can have millions of events.
#[laravel::test]
async fn a_mute_reads_the_last_minutes_of_an_issue_by_index(_app: Application) -> laravel::Result<()> {
    let seeded = seed_events(8_000).await?;
    let postgres = is_postgres()?;
    add_sampled_counts(seeded.project_id, seeded.issue.id).await?;
    if postgres {
        analyze().await?;
    }
    let sent = record();
    worse::usual_events(seeded.issue.id, seeded.issue.first_seen).await?;
    let stored = find(&sent, &["FROM events"]);
    let counted = find(&sent, &["issue_sampled_counts"]);
    let issue = Int(seeded.issue.id.get());
    // Postgres can also read the last minutes of all the issues with the index of the time. Each index
    // reads only the last minutes.
    let reads_the_last_minutes = |plan: &str| {
        if postgres {
            !plan.contains("Seq Scan")
                && plan
                    .lines()
                    .any(|line| line.contains("Index Cond") && line.contains("bucket >"))
        } else {
            plan.contains("sqlite_autoindex_issue_sampled_counts_1 (issue_id=? AND bucket>?)")
        }
    };

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        let plan_of_stored = plan(&stored, &[Time, Time, Time, issue, TenMinutesAgo, Int(10_000)]).await?;
        assert_uses(&plan_of_stored, by_time(postgres), postgres);
        assert_gives_the_order(&stored, &[Time, Time, Time, issue, TenMinutesAgo, Int(10_000)]).await?;
        let plan_of_counted = plan(&counted, &[Time, Time, Time, issue, TenMinutesAgo]).await?;
        assert!(reads_the_last_minutes(&plan_of_counted), "{plan_of_counted}");
    }

    if !postgres {
        return Ok(());
    }

    // A prepared statement can get a plan that does not know the values.
    let database = db::default_connection()?;
    for statement in [
        "SET LOCAL enable_seqscan = on".to_owned(),
        "SET LOCAL plan_cache_mode = force_generic_plan".to_owned(),
        format!("PREPARE stored AS {stored}"),
        format!("PREPARE counted AS {counted}"),
    ] {
        database.query(db::AssertSqlSafe(statement)).statement().await?;
    }
    let (now, id) = (utc::now(), seeded.issue.id);
    let explain = async |call: String| -> laravel::Result<String> {
        Ok(database
            .query(db::AssertSqlSafe(format!("EXPLAIN EXECUTE {call}")))
            .select_as::<String>()
            .await?
            .join("\n"))
    };
    let plan_of_stored = explain(format!("stored ('{now}', '{now}', '{now}', {id}, '{now}', 10000)")).await?;
    assert_uses(&plan_of_stored, by_time(postgres), postgres);
    let plan_of_counted = explain(format!("counted ('{now}', '{now}', '{now}', {id}, '{now}')")).await?;
    assert!(reads_the_last_minutes(&plan_of_counted), "{plan_of_counted}");
    database.query("DEALLOCATE ALL").statement().await?;

    Ok(())
}

/// The index gives the rows in their order. For a few rows, a bitmap scan with a sort has nearly the
/// same cost as this index scan, and Postgres can select each of the two. So the bitmap scan is off
/// here: a sort in this plan tells that the index does not have the order.
async fn assert_gives_the_order(sql: &str, args: &[Arg]) -> laravel::Result<()> {
    let bitmap_scan = async |value: &str| -> laravel::Result<()> {
        if is_postgres()? {
            let statement = format!("SET LOCAL enable_bitmapscan = {value}");
            db::default_connection()?
                .query(db::AssertSqlSafe(statement))
                .statement()
                .await?;
        }
        Ok(())
    };

    bitmap_scan("off").await?;
    let plan = plan(sql, args).await?;
    bitmap_scan("on").await?;
    assert!(plan.contains(by_time(is_postgres()?)), "{plan}");
    assert!(!plan.contains("Sort") && !plan.contains("ORDER BY"), "{plan}");

    Ok(())
}

/// One day of counts for the issue, and one hour of counts for each of 20 other issues.
async fn add_sampled_counts(project: ProjectId, issue: IssueId) -> laravel::Result<()> {
    let mut issues = vec![(issue, 8_640)];
    for _ in 0..20 {
        issues.push((create_issue(project, NewIssue::default()).await?, 360));
    }

    let now = utc::now();
    for (issue, buckets) in issues {
        for chunk in (0..buckets).collect::<Vec<i64>>().chunks(500) {
            let rows = chunk
                .iter()
                .map(|n| {
                    Ok(Values::new()
                        .set("issue_id", issue)
                        .set("bucket", now.checked_sub((n * 10).seconds())?)
                        .set("level", "error")
                        .set("environment", "production")
                        .set("count", 5))
                })
                .collect::<laravel::Result<Vec<Values>>>()?;
            db::table("issue_sampled_counts").insert(rows).await?;
        }
    }

    Ok(())
}

/// The ingest asks this for each event of an issue that has a user. The index binds the user and
/// the issue, so one user with many events costs one read.
#[laravel::test]
async fn the_ingest_reads_one_index_entry_for_the_user_of_an_issue(_app: Application) -> laravel::Result<()> {
    let seeded = seed().await?;
    let postgres = is_postgres()?;
    let sql = sql::convert(store::ISSUE_SAW_USER, postgres);
    let (project, issue) = (Int(seeded.project_id.get()), Int(seeded.issue.id.get()));

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        let plan = plan(&sql, &[project, Text("service"), issue]).await?;
        assert_uses(&plan, "events_project_id_user_id_issue_id_index", postgres);
        if !postgres {
            assert!(plan.contains("COVERING INDEX"), "{plan}");
            assert!(plan.contains("(project_id=? AND (user_id,issue_id)>(?,?))"), "{plan}");
        }
    }

    Ok(())
}

/// The ingest sends a prepared statement, and Postgres can select a plan that does not know the
/// values. With one user in nearly all the events, that plan read the full table for each event.
#[laravel::test]
async fn the_user_of_an_issue_uses_the_index_when_postgres_does_not_know_the_values(
    _app: Application,
) -> laravel::Result<()> {
    if !is_postgres()? {
        return Ok(());
    }

    let (_, _, project) = workspace(Role::Owner).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (project_id, now) = (project.id, utc::now());
    db::query!(
        "INSERT INTO events (project_id, issue_id, event_id, received_at, level, user_id, payload, payload_size) \
         SELECT {project_id}, {issue}, gen_random_uuid(), {now}, 'error', 'service', '', 0 \
         FROM generate_series(1, 5000)"
    )
    .statement()
    .await?;
    analyze().await?;

    let database = db::default_connection()?;
    let sql = sql::convert(store::ISSUE_SAW_USER, true);
    for statement in [
        "SET LOCAL plan_cache_mode = force_generic_plan".to_owned(),
        format!("PREPARE saw_user (bigint, text, bigint) AS {sql}"),
    ] {
        database.query(db::AssertSqlSafe(statement)).statement().await?;
    }
    let plan = database
        .query(db::AssertSqlSafe(format!(
            "EXPLAIN EXECUTE saw_user ({project_id}, 'service', {issue})"
        )))
        .select_as::<String>()
        .await?
        .join("\n");
    database.query("DEALLOCATE saw_user").statement().await?;

    assert!(plan.contains("events_project_id_user_id_issue_id_index"), "{plan}");
    assert!(!plan.contains("Seq Scan") && !plan.contains("Sort"), "{plan}");

    Ok(())
}

/// The purge asks for the next deleted issue before each step. The partial index has only the deleted
/// issues.
#[laravel::test]
async fn the_purge_finds_the_deleted_issues_with_the_partial_index(_app: Application) -> laravel::Result<()> {
    seed().await?;
    let sent = record();
    purge_issues::purge("chain", 1, Duration::ZERO).await?;
    let with_counts = find(&sent, &["issue_hourly_counts", "deleted_at"]);
    let oldest = find(&sent, &["SELECT id FROM issues WHERE deleted_at IS NOT NULL ORDER BY"]);

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        for sql in [&with_counts, &oldest] {
            let plan = plan(sql, &[]).await?;
            assert!(plan.contains("issues_deleted_index"), "{plan}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn an_event_of_an_issue_reads_the_unique_event_id_index(_app: Application) -> laravel::Result<()> {
    let seeded = seed().await?;
    let postgres = is_postgres()?;
    let sent = record();
    issue_detail::event_of_issue(&seeded.issue, laravel::str::uuid()).await?;
    let lookup = find(&sent, &["event_id", "events"]);

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        let (project, issue) = (Int(seeded.project_id.get()), Int(seeded.issue.id.get()));
        let plan = plan(&lookup, &[project, issue, Uuid, Int(1)]).await?;
        assert_uses(&plan, "events_project_id_event_id_unique", postgres);
    }

    Ok(())
}

#[laravel::test]
async fn the_release_page_and_the_prune_read_the_index_only(_app: Application) -> laravel::Result<()> {
    // The project needs events of other releases. If the page reads all the events of the project,
    // each index that starts with the project costs almost the same on Postgres.
    let seeded = seed_events(8_000).await?;
    let postgres = is_postgres()?;
    let releases = release_summary::releases_page(seeded.project_id).await?.into_items();
    assert_eq!(releases.len(), 3);
    let sent = record();
    release_summary::for_releases(seeded.project_id, releases).await?;
    prune_events::prune_events().await?;

    let totals = find(&sent, &["MIN(received_at)", "FROM events"]);
    let prune = find(&sent, &["SELECT id FROM events", "received_at <"]);

    for analyzed in [false, true] {
        if analyzed {
            analyze().await?;
        }

        let project = Int(seeded.project_id.get());
        let plan_of_totals = plan(&totals, &[project, Text("1.0.0"), Text("1.1.0"), Text("1.2.0")]).await?;
        assert_uses(&plan_of_totals, "events_project_id_release_received_at_index", postgres);
        if !postgres {
            assert!(plan_of_totals.contains("COVERING INDEX"), "{plan_of_totals}");
        }

        assert_uses(
            &plan(&prune, &[project, Time, Int(1_000)]).await?,
            "events_project_id_received_at_index",
            postgres,
        );
    }

    Ok(())
}

/// The new issues of a release come from the pairs of the release. With no such index, the query
/// reads each issue of the project.
///
/// This test adds no event and does not analyze Postgres. The rows of a test stay in the index files
/// after the rollback, and so do the row counts of `ANALYZE`. Both can change the plans of the other
/// tests.
///
/// On Postgres, each issue has 34 more releases, so a read of the whole primary key costs more than a
/// read of the pairs. Without them, the primary key had one page. Then Postgres took it when another
/// test left the row count of an empty table.
#[laravel::test]
async fn the_new_issues_of_a_release_read_the_pairs_of_the_release(_app: Application) -> laravel::Result<()> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let postgres = is_postgres()?;
    let older_releases = if postgres { 34 } else { 0 };

    for n in 0..60 {
        let issue = create_issue(project.id, NewIssue::default()).await?;
        let newest = if n < 3 { "1.0.0" } else { "0.9.0" };
        let releases = (0..older_releases)
            .map(|minor| format!("0.8.{minor}"))
            .chain([newest.to_owned()]);
        let rows: Vec<Values> = releases
            .map(|release| {
                Values::new()
                    .set("project_id", project.id)
                    .set("issue_id", issue)
                    .set("release", release)
            })
            .collect();
        db::table("issue_releases").insert(rows).await?;
    }

    if postgres {
        db::default_connection()?
            .query("SET LOCAL enable_seqscan = off")
            .statement()
            .await?;
    }

    let sent = record();
    release_summary::for_release(project.id, 1, "1.0.0".to_owned()).await?;
    let count = find(&sent, &["COUNT(*) FROM issue_releases JOIN issues"]);
    let first = find(&sent, &["times_seen", "FROM issue_releases JOIN issues"]);

    for analyzed in [false, true] {
        if analyzed && !postgres {
            analyze().await?;
        }

        for sql in [&count, &first] {
            let plan = plan(sql, &[Int(project.id.get()), Text("1.0.0"), Int(5)]).await?;
            assert!(
                plan.contains("issue_releases_project_id_release_issue_id_index"),
                "{plan}"
            );
            assert!(!plan.contains("SCAN issues"), "{plan}");
            assert!(!plan.contains("Seq Scan"), "{plan}");
        }
    }

    Ok(())
}

/// The daily job gives SQLite its statistics. With no statistics, SQLite takes each index value as
/// equally frequent.
#[laravel::test]
async fn the_daily_job_updates_the_statistics_of_sqlite(app: Application) -> laravel::Result<()> {
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("mothtrap:database-optimize");

    seed().await?;
    optimize_database::optimize_database().await?;

    if !is_postgres()? {
        let analyzed: Option<i64> = db::query!("SELECT COUNT(*) FROM sqlite_stat1 WHERE tbl = 'events'")
            .scalar()
            .await?;
        assert!(analyzed.unwrap_or(0) > 0, "no statistics of events");
    }

    Ok(())
}
