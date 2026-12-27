//! The query plans of the issue list at scale, on SQLite and on Postgres. A small table gives a
//! sequential scan on Postgres, so the test seeds 10,000 issues with 4 tags each, runs ANALYZE, and
//! turns off the sequential scan inside its transaction. On SQLite, each plan is checked two times:
//! with no statistics, as after a new install, and after ANALYZE, as after the daily job. Ported from
//! `TagSearchExplainTest`. The issue lookups of the ingest worker are here too.

mod support;

use app::ingest::store::{self, sql};
use app::models::{IssueId, ProjectId, Role};
use app::queries::issue_detail;
use app::queries::issue_list::PER_PAGE;
use app::queries::issue_search::{self, IssueFilters, MAX_BRANCHES, QueryParams, StatusFilter};
use app::services::instance_status;
use app::support::utc;
use laravel::db::{self, Driver, Values, col};
use laravel::testing::prelude::*;
use support::*;

const ISSUES: i64 = 10_000;

async fn seed() -> laravel::Result<ProjectId> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let first = create_issue(project.id, NewIssue::default()).await?;
    let (event, _) = create_event(first, fixture("message-only")).await?;
    let now = utc::now();

    for chunk in (1..=ISSUES).collect::<Vec<_>>().chunks(500) {
        let rows: Vec<Values> = chunk
            .iter()
            .map(|n| {
                Values::new()
                    .set("project_id", project.id)
                    .set("fingerprint", format!("issue {n}"))
                    .set("grouping_version", 1)
                    .set("title", format!("Issue {n}"))
                    .set("level", "error")
                    .set("status", if n % 4 == 0 { "resolved" } else { "unresolved" })
                    .set("is_regression", false)
                    .set("first_seen", now)
                    .set("last_seen", now)
                    .set("times_seen", 1)
                    .set("users_seen", 0)
            })
            .collect();
        db::table("issues").insert(rows).await?;
    }

    let ids: Vec<IssueId> = db::table("issues")
        .filter(col("project_id").eq(project.id))
        .pluck("id")
        .await?;

    for chunk in ids.iter().map(|id| id.get()).collect::<Vec<_>>().chunks(200) {
        let tags: Vec<Values> = chunk
            .iter()
            .flat_map(|id| {
                [
                    ("browser", format!("Chrome {}", id % 10)),
                    ("os", if id % 2 == 0 { "Linux".into() } else { "Windows".into() }),
                    ("server_name", format!("web-{}", id % 3)),
                    ("customer", format!("c-{}", id % 1000)),
                ]
                .map(|(key, value)| {
                    Values::new()
                        .set("event_id", event)
                        .set("project_id", project.id)
                        .set("issue_id", *id)
                        .set("key", key)
                        .set("value", value)
                })
            })
            .collect();
        db::table("event_tags").insert(tags).await?;

        let pairs: Vec<Values> = chunk
            .iter()
            .filter(|id| **id != first.get())
            .map(|id| {
                Values::new()
                    .set("project_id", project.id)
                    .set("issue_id", *id)
                    .set("environment", "production")
            })
            .collect();
        db::table("issue_environments").insert(pairs).await?;

        let clients: Vec<Values> = chunk
            .iter()
            .map(|id| {
                Values::new()
                    .set("project_id", project.id)
                    .set("issue_id", *id)
                    .set("key", "browser")
                    .set("value", if id % 2 == 0 { "Chrome" } else { "Safari" })
                    .set("last_seen_day", utc::now())
            })
            .collect();
        db::table("issue_clients").insert(clients).await?;
    }

    if is_postgres()? {
        analyze().await?;
        db::default_connection()?
            .query("SET LOCAL enable_seqscan = off")
            .statement()
            .await?;
    }

    Ok(project.id)
}

/// The two states of the statistics: none, then `ANALYZE`. Postgres has the statistics of the seed
/// in the two states.
const STATISTICS: [bool; 2] = [false, true];

async fn set_statistics(analyzed: bool) -> laravel::Result<()> {
    if analyzed {
        analyze().await?;
    }

    Ok(())
}

async fn analyze() -> laravel::Result<()> {
    db::default_connection()?.query("ANALYZE").statement().await?;

    Ok(())
}

fn is_postgres() -> laravel::Result<bool> {
    Ok(db::default_connection()?.driver() == Driver::Postgres)
}

/// The plan of a query, one line for each step.
async fn plan<M>(query: db::Builder<M>) -> laravel::Result<String> {
    let sql = query.to_sql()?;
    let connection = db::default_connection()?;
    let postgres = connection.driver() == Driver::Postgres;
    let explain = if postgres {
        format!("EXPLAIN {}", sql.text())
    } else {
        format!("EXPLAIN QUERY PLAN {}", sql.text())
    };
    let mut statement = connection.query(db::AssertSqlSafe(explain));

    for binding in sql.bindings() {
        statement = statement.bind(binding.clone());
    }

    let rows = statement.select().await?;
    let column = if postgres { 0 } else { 3 };

    Ok(rows
        .iter()
        .map(|row| row.try_get::<String>(column))
        .collect::<laravel::Result<Vec<_>>>()?
        .join("\n"))
}

fn filters(query: &str) -> IssueFilters {
    IssueFilters::from_params(&QueryParams::parse(Some(query))).expect("valid filters")
}

/// The first page of the list.
fn first_page(project_id: ProjectId, query: &str) -> db::Builder {
    let filters = filters(query);

    issue_search::ordered(issue_search::search(project_id, &filters), filters.sort)
        .select(["issues.id"])
        .limit(PER_PAGE + 1)
}

/// Each tag filter reads `event_tags` one time, through an index with a bound first column, and
/// the plan never reads the events.
fn assert_reads_tags_by_index(plan: &str, tags: usize, postgres: bool) {
    let lines: Vec<&str> = plan.lines().collect();

    assert!(
        !lines
            .iter()
            .any(|line| line.contains(" events ") || line.ends_with(" events")),
        "{plan}"
    );

    if postgres {
        assert!(!plan.contains("Seq Scan on event_tags"), "{plan}");
        // A heap read of event_tags: an index scan, an index-only scan or a bitmap heap scan. The
        // bitmap index scan under a bitmap heap scan is part of the same read.
        let scans = lines
            .iter()
            .filter(|line| !line.contains("Bitmap Index Scan"))
            .filter(|line| {
                line.contains("Scan")
                    && (line.contains(" on event_tags ") || line.trim_end().ends_with(" on event_tags"))
            })
            .count();
        assert_eq!(scans, tags, "{plan}");

        for (number, line) in lines.iter().enumerate() {
            if line.contains("Scan") && line.contains("event_tags_") {
                let condition = lines[number + 1..]
                    .iter()
                    .find(|next| next.contains("Index Cond:"))
                    .copied()
                    .unwrap_or_default();
                assert!(
                    condition.contains("((issue_id = issues.id)") || condition.contains("((project_id = "),
                    "{plan}"
                );
            }
        }

        return;
    }

    let searches = lines
        .iter()
        .filter(|line| {
            line.contains("SEARCH event_tags") && (line.contains("(issue_id=?") || line.contains("(project_id=?"))
        })
        .count();
    assert_eq!(searches, tags, "{plan}");
    assert!(!plan.contains("SCAN event_tags"), "{plan}");
}

#[laravel::test]
async fn the_default_page_reads_the_status_index_and_needs_no_sort_on_sqlite(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(first_page(project_id, "")).await?;

        assert!(plan.contains("issues_project_id_status_last_seen_index"), "{plan}");
        assert!(
            !plan.contains("Seq Scan on issues") && !plan.contains("SCAN issues"),
            "{plan}"
        );

        if !is_postgres()? {
            assert!(!plan.contains("TEMP B-TREE"), "{plan}");
        }
    }

    Ok(())
}

/// The list of many projects uses the order of the index in each project and status. No query has
/// two statuses, because SQLite then reads each issue of the projects.
#[laravel::test]
async fn the_page_of_many_projects_reads_the_status_index_of_each_project(_app: Application) -> laravel::Result<()> {
    let projects = [seed().await?, workspace(Role::Owner).await?.2.id];
    let postgres = is_postgres()?;

    for (query, statuses) in [("", 1), ("status=all", 3), ("level=error&environment=production", 1)] {
        let filters = filters(query);
        let queries = issue_search::search_projects(&projects, &filters)?;
        assert_eq!(queries.len(), if postgres { 2 * statuses } else { statuses }, "{query}");

        for analyzed in STATISTICS {
            set_statistics(analyzed).await?;

            for one in &queries {
                let page = issue_search::ordered(one.clone(), filters.sort)
                    .select(["issues.id"])
                    .limit(PER_PAGE + 1);
                let plan = plan(page).await?;

                if postgres {
                    assert!(!plan.contains("Seq Scan on issues"), "{query}: {plan}");
                    continue;
                }

                assert!(plan.contains("(project_id=? AND status=?)"), "{query}: {plan}");
                // A join does not stop early in a project.
                assert!(!plan.contains("issue_environments EXISTS"), "{query}: {plan}");
            }
        }
    }

    // On Postgres, these must read each issue, and one query is then faster.
    for query in ["sort=events&status=all", "query=invoice&status=all"] {
        let queries = issue_search::search_projects(&projects, &filters(query))?;
        assert_eq!(queries.len(), if postgres { 1 } else { 3 }, "{query}");
    }

    // Above the limit, one query is faster when the projects have few issues. SQLite has no such
    // limit, because its count of queries does not grow with the projects.
    let many: Vec<ProjectId> = (1..).map(ProjectId::new).take(MAX_BRANCHES + 1).collect();

    for (projects, on_postgres) in [(&many[..MAX_BRANCHES], MAX_BRANCHES), (&many[..], 1)] {
        let queries = issue_search::search_projects(projects, &filters(""))?;
        assert_eq!(queries.len(), if postgres { on_postgres } else { 1 });
    }

    Ok(())
}

#[laravel::test]
async fn a_common_tag_probes_the_issue_tag_index_for_each_issue(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;

        // SQLite probes (issue_id, key, value) for each issue of the page, for a common and for a
        // rare value. Postgres picks one of the two indexes by its statistics, and each one binds
        // its first column.
        for query in ["tag=os:Linux", "tag=customer:c-7"] {
            let plan = plan(first_page(project_id, query)).await?;

            assert_reads_tags_by_index(&plan, 1, postgres);

            if !postgres {
                assert!(plan.contains("event_tags_issue_id_key_value_index"), "{plan}");
            }
        }
    }

    Ok(())
}

#[laravel::test]
async fn a_rare_tag_reads_the_project_tag_index_on_postgres(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;

    if !is_postgres()? {
        // SQLite has no such index. The common tag test covers the rare value too.
        return Ok(());
    }

    let plan = plan(first_page(project_id, "tag=customer:c-7")).await?;

    assert_reads_tags_by_index(&plan, 1, true);
    assert!(plan.contains("event_tags_project_id_key_value_index"), "{plan}");

    Ok(())
}

#[laravel::test]
async fn three_tag_filters_and_an_environment_read_each_table_by_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;
    let query = "tag[]=os:Linux&tag[]=browser:Chrome%203&tag[]=server_name:web-1&environment=production";

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(first_page(project_id, query)).await?;

        assert_reads_tags_by_index(&plan, 3, postgres);
        assert!(
            !plan.contains("SCAN issue_environments") && !plan.contains("Seq Scan on issue_environments"),
            "{plan}"
        );
    }

    Ok(())
}

/// The names from the user agent are in their own table, so the filter reads the two tables.
#[laravel::test]
async fn a_browser_filter_reads_the_tags_and_the_clients_by_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;

        for query in ["tag=browser:Chrome", "tag=browser:Unknown"] {
            let plan = plan(first_page(project_id, query)).await?;

            if postgres {
                assert!(!plan.contains("Seq Scan on"), "{plan}");
                // The name of an index: a plain, an index-only or a bitmap read.
                assert!(plan.contains(" issue_clients_"), "{plan}");
            } else {
                assert_reads_tags_by_index(&plan, 1, false);
                // One probe for each issue, not a read of all the issues with the value.
                assert!(
                    plan.lines()
                        .any(|line| line.contains("SEARCH issue_clients") && line.contains("issue_id=?")),
                    "{plan}"
                );
            }
        }
    }

    Ok(())
}

#[laravel::test]
async fn the_fresh_count_reads_one_range_of_the_status_index_for_each_status(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let filters = filters("status=all");
    assert_eq!(filters.status, StatusFilter::All);
    let since = utc::now();

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let query = issue_search::search(project_id, &filters)
            .filter(col("issues.status").is_in(["unresolved", "resolved", "muted"]))
            .filter(col("issues.last_seen").gt(since))
            .select(["issues.id"])
            .limit(101);
        let plan = plan(query).await?;

        assert!(plan.contains("issues_project_id_status_last_seen_index"), "{plan}");
        assert!(
            !plan.contains("Seq Scan on issues") && !plan.contains("SCAN issues"),
            "{plan}"
        );
    }

    Ok(())
}

/// 5,000 events of one issue over the last 50 days. On Postgres, ANALYZE then gives the planner the
/// real spread of `received_at` and `user_id`.
async fn seed_events(project_id: ProjectId) -> laravel::Result<IssueId> {
    let issue_id: IssueId = db::table("events").value("issue_id").await?.expect("an event");
    let now = laravel::now().timestamp();

    for chunk in (0..5_000_i64).collect::<Vec<_>>().chunks(500) {
        let rows: Vec<Values> = chunk
            .iter()
            .map(|n| {
                let received = utc::civil(now - (n * 15).minutes());
                Values::new()
                    .set("project_id", project_id)
                    .set("issue_id", issue_id)
                    .set("event_id", uuid::Uuid::new_v4())
                    .set("received_at", received)
                    .set("level", "error")
                    .set("user_id", format!("user-{}", n % 50))
                    .set("payload", Vec::<u8>::new())
                    .set("payload_size", 0)
            })
            .collect();
        db::table("events").insert(rows).await?;
    }

    if is_postgres()? {
        analyze().await?;
    }

    Ok(issue_id)
}

/// The latest event of the issue page, the REST API and the MCP `get-issue` tool reads the
/// (`issue_id`, `received_at`) index, and never reads the whole events table.
#[laravel::test]
async fn the_latest_event_reads_the_issue_received_at_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let issue_id = seed_events(project_id).await?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(issue_detail::latest_event_query(issue_id).limit(1)).await?;

        assert!(plan.contains(" events_issue_id_received_at_"), "{plan}");
        assert!(
            !plan.contains("Seq Scan on events") && !plan.contains("SCAN events\n") && !plan.ends_with("SCAN events"),
            "{plan}"
        );
    }

    Ok(())
}

/// The event count of the instance status reads the (`project_id`, `received_at`) index.
#[laravel::test]
async fn the_recent_event_count_reads_the_project_received_at_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    seed_events(project_id).await?;
    let since = utc::civil(laravel::now().timestamp() - 1.hour());

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(instance_status::events_since_query(&[project_id], since)).await?;

        assert!(plan.contains("events_project_id_received_at_index"), "{plan}");
        assert!(!plan.contains("Seq Scan on events"), "{plan}");
    }

    Ok(())
}

/// The plan of an ingest query, with the dialect of the connection and its bindings.
async fn ingest_plan(template: &'static str, project_id: ProjectId, value: &str) -> laravel::Result<String> {
    let connection = db::default_connection()?;
    let postgres = connection.driver() == Driver::Postgres;
    let sql = sql::convert(template, postgres);
    let explain = if postgres {
        format!("EXPLAIN {sql}")
    } else {
        format!("EXPLAIN QUERY PLAN {sql}")
    };
    let rows = connection
        .query(db::AssertSqlSafe(explain))
        .bind(project_id.get())
        .bind(value)
        .select()
        .await?;
    let column = if postgres { 0 } else { 3 };

    Ok(rows
        .iter()
        .map(|row| row.try_get::<String>(column))
        .collect::<laravel::Result<Vec<_>>>()?
        .join("\n"))
}

/// The worker finds the issue of an event by its fingerprint, by the fingerprint of v0.3.3 and by
/// the bridge fingerprint with one query. It reads the unique index of `(project_id,
/// fingerprint)` (`docs/event-model.md`, "Migration bridge").
#[laravel::test]
async fn the_ingest_finds_an_issue_by_the_fingerprint_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = ingest_plan(store::ISSUE_BY_FINGERPRINT, project_id, "issue 77").await?;

        assert!(plan.contains("issues_project_id_fingerprint"), "{plan}");
        assert!(
            !plan.contains("Seq Scan on issues") && !plan.contains("SCAN issues"),
            "{plan}"
        );
    }

    Ok(())
}

/// The worker finds the issue of an event by its secondary hash and by the bridge secondary hash
/// with one query. It reads the index of `(project_id, secondary_hash)`.
#[laravel::test]
async fn the_ingest_finds_an_issue_by_the_secondary_hash_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let connection = db::default_connection()?;
    connection
        .query("UPDATE issues SET secondary_hash = fingerprint")
        .statement()
        .await?;

    // The update changes each issue, so Postgres needs new statistics.
    if is_postgres()? {
        analyze().await?;
    }

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = ingest_plan(store::ISSUE_BY_SECONDARY_HASH, project_id, "issue 77").await?;

        assert!(plan.contains("issues_project_id_secondary_hash"), "{plan}");
        assert!(
            !plan.contains("Seq Scan on issues") && !plan.contains("SCAN issues"),
            "{plan}"
        );
    }

    Ok(())
}
