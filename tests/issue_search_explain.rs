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
    create_event(first, fixture("message-only")).await?;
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
        let terms: Vec<Values> = chunk
            .iter()
            .flat_map(|id| {
                [
                    ("t:browser", format!("Chrome {}", id % 10)),
                    ("t:os", if id % 2 == 0 { "Linux".into() } else { "Windows".into() }),
                    ("t:server_name", format!("web-{}", id % 3)),
                    ("t:customer", format!("c-{}", id % 1000)),
                    ("user", format!("u-{}", id % 5000)),
                    ("path", format!("/page/p{}", id % 100)),
                ]
                .map(|(kind, value)| {
                    Values::new()
                        .set("project_id", project.id)
                        .set("issue_id", *id)
                        .set("kind", kind)
                        .set("value", value)
                        .set("last_seen_day", utc::now())
                })
            })
            .collect();
        db::table("issue_terms").insert(terms).await?;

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
async fn first_page(project_id: ProjectId, query: &str) -> laravel::Result<db::Builder> {
    let filters = filters(query);
    let search = issue_search::search(project_id, &filters).await?;

    Ok(issue_search::ordered(search, filters.sort)
        .select(["issues.id"])
        .limit(PER_PAGE + 1))
}

/// The plan reads no event, and reads `issue_terms` through an index, never in full.
fn assert_reads_terms_by_index(plan: &str, postgres: bool) {
    assert!(
        !plan
            .lines()
            .any(|line| line.contains(" events ") || line.ends_with(" events")),
        "{plan}"
    );

    // The tag filter of Postgres reads the tags of the events.
    if postgres {
        assert!(!plan.contains("Seq Scan on issue_terms"), "{plan}");
        assert!(!plan.contains("Seq Scan on event_tags"), "{plan}");
    } else {
        assert!(!plan.contains("event_tags"), "{plan}");
        assert!(!plan.contains("SCAN issue_terms"), "{plan}");
    }
}

/// The index of the lookups of a value in one project.
const TERMS_INDEX: &str = "issue_terms_project_id_kind_value_issue_id_index";

#[laravel::test]
async fn the_default_page_reads_the_status_index_and_needs_no_sort_on_sqlite(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(first_page(project_id, "").await?).await?;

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
        let queries = issue_search::search_projects(&projects, &filters).await?;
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

    // On Postgres, these must read each issue that matches, and one query is then faster.
    for query in [
        "sort=events&status=all",
        "query=invoice&status=all",
        "user=u-7&status=all",
        "assignee=1&status=all",
    ] {
        let queries = issue_search::search_projects(&projects, &filters(query)).await?;
        assert_eq!(queries.len(), if postgres { 1 } else { 3 }, "{query}");
    }

    // Above the limit, one query is faster when the projects have few issues. SQLite has no such
    // limit, because its count of queries does not grow with the projects.
    let many: Vec<ProjectId> = (1..).map(ProjectId::new).take(MAX_BRANCHES + 1).collect();

    for (projects, on_postgres) in [(&many[..MAX_BRANCHES], MAX_BRANCHES), (&many[..], 1)] {
        let queries = issue_search::search_projects(projects, &filters("")).await?;
        assert_eq!(queries.len(), if postgres { on_postgres } else { 1 });
    }

    Ok(())
}

/// The MCP tool `list-issues` with no project uses each filter over all the projects of the user. A
/// person and a rare value read only their issues, and a time reads one range of the index.
#[laravel::test]
async fn the_filters_of_many_projects_read_an_index(_app: Application) -> laravel::Result<()> {
    let projects = [seed().await?, workspace(Role::Owner).await?.2.id];
    let postgres = is_postgres()?;
    let by_time = "(project_id=? AND status=? AND last_seen>?)";
    let by_id = "SEARCH issues USING INTEGER PRIMARY KEY";

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;

        for (query, index) in [
            ("assignee=1", "issues_assigned_user_id_index"),
            ("assignee=1&status=all", "issues_assigned_user_id_index"),
            ("assignee=none", "(project_id=? AND status=?)"),
            ("user=u-7", by_id),
            ("user=u-7&status=all", by_id),
            ("url=/page/p99", by_id),
            ("url=/page", "(project_id=? AND status=?)"),
            ("seen=24h", by_time),
            ("from=2026-12-01&to=2026-12-02", by_time),
        ] {
            let filters = filters(query);

            for one in issue_search::search_projects(&projects, &filters).await? {
                let page = issue_search::ordered(one, filters.sort)
                    .select(["issues.id"])
                    .limit(PER_PAGE + 1);
                let plan = plan(page).await?;

                assert_reads_terms_by_index(&plan, postgres);

                if postgres {
                    assert!(!plan.contains("Seq Scan on issues"), "{query}: {plan}");
                } else {
                    assert!(plan.contains(index), "{analyzed} {query}: {plan}");
                }
            }
        }
    }

    Ok(())
}

/// The dashboard reads all statuses with one query for each status, so no query reads all the issues
/// of the project.
#[laravel::test]
async fn the_page_of_all_statuses_reads_each_status_by_the_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let page = issue_search::page(
            project_id,
            &filters("status=all"),
            ["issues.id", "issues.last_seen"],
            PER_PAGE + 1,
            0,
        )
        .await?;
        let plan = plan(page).await?;

        if postgres {
            assert!(!plan.contains("Seq Scan on issues"), "{plan}");
        } else {
            assert!(plan.contains("(project_id=? AND status=?)"), "{plan}");
        }
    }

    Ok(())
}

/// The index of the assignee reads only the issues of the person, not the issues of the list.
#[laravel::test]
async fn the_issues_of_one_person_read_the_index_of_the_assignee(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;

    if is_postgres()? {
        return Ok(());
    }

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(first_page(project_id, "assignee=1").await?).await?;

        assert!(plan.contains("issues_assigned_user_id_index"), "{plan}");
    }

    Ok(())
}

/// A value with many issues: the list reads the issues in its order and tests each one, so it stops
/// at the end of the page.
#[laravel::test]
async fn a_common_value_keeps_the_order_of_the_status_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(first_page(project_id, "tag=os:Linux").await?).await?;

        assert_reads_terms_by_index(&plan, postgres);

        if !postgres {
            assert!(plan.contains(TERMS_INDEX), "{plan}");
            assert!(plan.contains("issues_project_id_status_last_seen_index"), "{plan}");
            assert!(!plan.contains("ORDER BY"), "{plan}");
        }
    }

    Ok(())
}

/// The daily prune looks for old terms (`prune_events`). When none is old, it reads the index and no
/// row of the table.
#[laravel::test]
async fn the_prune_of_old_terms_reads_only_the_index_on_sqlite(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;

    if is_postgres()? {
        return Ok(());
    }

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let old = db::table("issue_terms")
            .filter(col("project_id").eq(project_id))
            .filter(col("last_seen_day").lt(utc::now()))
            .select(["kind", "value", "issue_id"])
            .order_by("kind")
            .order_by("value")
            .order_by("issue_id")
            .limit(1000);
        let plan = plan(old).await?;

        assert!(plan.contains(&format!("USING COVERING INDEX {TERMS_INDEX}")), "{plan}");
    }

    Ok(())
}

/// A value with few issues: the list reads these issues by id.
#[laravel::test]
async fn a_rare_value_reads_its_issues_by_id(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;

        for query in ["tag=customer:c-7", "user=u-7", "url=/page/p99"] {
            let plan = plan(first_page(project_id, query).await?).await?;

            assert_reads_terms_by_index(&plan, postgres);

            // With the statistics of a small seed, SQLite can read all of a covering index.
            if !postgres && !analyzed {
                assert!(
                    plan.contains("SEARCH issues USING INTEGER PRIMARY KEY"),
                    "{query}: {plan}"
                );
            }
        }
    }

    Ok(())
}

#[laravel::test]
async fn three_tag_filters_and_an_environment_read_each_table_by_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;
    let query = "tag[]=os:Linux&tag[]=browser:Chrome%203&tag[]=server_name:web-1&environment=production";

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(first_page(project_id, query).await?).await?;

        assert_reads_terms_by_index(&plan, postgres);
        assert!(
            !plan.contains("SCAN issue_environments") && !plan.contains("Seq Scan on issue_environments"),
            "{plan}"
        );
    }

    Ok(())
}

/// The names from the user agent are in their own table, so the filter reads the two tables.
#[laravel::test]
async fn a_browser_filter_reads_the_terms_and_the_clients_by_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;
    let postgres = is_postgres()?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;

        for query in ["tag=browser:Chrome", "tag=browser:Unknown"] {
            let plan = plan(first_page(project_id, query).await?).await?;

            assert_reads_terms_by_index(&plan, postgres);

            if postgres {
                assert!(!plan.contains("Seq Scan on issue_clients"), "{plan}");
                // The name of an index: a plain, an index-only or a bitmap read.
                assert!(plan.contains(" issue_clients_"), "{plan}");
            } else {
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

/// Most issues have no assignee, so "nobody" must not read them by the index of the assignee.
#[laravel::test]
async fn the_issues_of_nobody_read_the_status_index(_app: Application) -> laravel::Result<()> {
    let project_id = seed().await?;

    for analyzed in STATISTICS {
        set_statistics(analyzed).await?;
        let plan = plan(first_page(project_id, "assignee=none").await?).await?;

        assert!(plan.contains("issues_project_id_status_last_seen_index"), "{plan}");
        assert!(!plan.contains("issues_assigned_user_id_index"), "{plan}");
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
            .await?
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
