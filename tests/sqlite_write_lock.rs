//! The writes of the app while the ingest writes, on one SQLite file in WAL mode, as in the
//! container. A transaction of the app that reads and then writes must not fail when the ingest
//! commits between the read and the write (`SQLITE_BUSY_SNAPSHOT`), or holds the write lock at
//! the time of the write (`SQLITE_BUSY`).
//!
//! The test app has no `refresh_database`, so each write commits, as in production. The test
//! makes its own SQLite file and runs the migrations.

mod ingest_support;

use std::path::{Path, PathBuf};
use std::time::Duration;

use app::actions::invitations::{self, Joiner};
use app::actions::issues::{self, IssueStateChange};
use app::actions::optimize_database;
use app::models::{IssueId, IssueStatus, OrganizationId, OrganizationUser, Project, ProjectId, Role, User};
use ingest_support::{TestApp, error_event, new_id, send_event};
use laravel::db;
use laravel::hash::Password;
use laravel::model::create;
use laravel::testing::prelude::*;

/// The rounds of the test. Each round sends events to the ingest, changes the status of an
/// issue and accepts an invitation.
const ROUNDS: usize = 40;

/// The folder of one SQLite file, one for each test and each test process.
fn folder(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/testing")
        .join(format!("{name}-{}", std::process::id()))
}

fn database_dir() -> PathBuf {
    folder("sqlite-write-lock")
}

fn file_sqlite_app() -> Application {
    app_in(&database_dir())
}

fn statistics_app() -> Application {
    app_in(&folder("sqlite-statistics-lock"))
}

fn app_in(dir: &Path) -> Application {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", dir.join("database.sqlite").display());

    app::testing::configure_without_refresh()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

fn status_change(status: IssueStatus) -> IssueStateChange {
    IssueStateChange {
        status: Some(status),
        in_release: None,
        in_next_release: false,
        muted_until: None,
        mute_end: None,
        changes_assignee: false,
        assignee_id: None,
    }
}

#[laravel::test(app = file_sqlite_app)]
async fn app_writes_do_not_fail_while_the_ingest_writes(app: Application) -> laravel::Result<()> {
    app.command("migrate --force").await.assert_successful();

    let mut ingest = TestApp::new(&app).await;
    send_event(&ingest, &error_event(&new_id(), "KeyError", "checkout", 10)).await;
    ingest.process().await;

    let issue_id = IssueId::new(ingest.count("SELECT MIN(id) FROM issues").await);
    let project = Project::find(ProjectId::new(1)).await?.expect("the seed project");
    let owner = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: OrganizationId::new(1),
        user_id: owner.id,
        role: Role::Owner,
    })
    .await?;

    let mut invitation_ids = Vec::new();
    for round in 0..ROUNDS {
        let email = format!("dev{round}@example.com");
        let invitation = invitations::invite(OrganizationId::new(1), &email, Role::Member, Some(owner.id)).await?;
        invitation_ids.push(invitation.invitation.id);
    }

    // The ingest writer: each event updates the issue of the status changes, and each fourth
    // event makes a new issue.
    let writer = async {
        for round in 0..ROUNDS * 2 {
            let function = if round % 4 == 0 {
                format!("worker_{round}")
            } else {
                "checkout".to_owned()
            };
            send_event(&ingest, &error_event(&new_id(), "KeyError", &function, 10)).await;
            ingest.process().await;
        }
    };

    let app_writes = async {
        let mut failures = Vec::new();

        for (round, invitation_id) in invitation_ids.iter().enumerate() {
            let status = if round % 2 == 0 {
                IssueStatus::Resolved
            } else {
                IssueStatus::Unresolved
            };

            if let Err(error) = issues::change_one(&project, issue_id, &owner, &status_change(status)).await {
                failures.push(format!("status change {round}: {error:#}"));
            }

            let joiner = Joiner::New {
                name: format!("Dev {round}"),
                password: Password::from("a-long-password-1234".to_owned()),
            };

            if let Err(error) = invitations::accept(*invitation_id, joiner).await {
                failures.push(format!("invitation accept {round}: {error:#}"));
            }
        }

        failures
    };

    let ((), failures) = tokio::join!(writer, app_writes);

    assert!(
        failures.is_empty(),
        "{} app writes failed: {failures:#?}",
        failures.len()
    );
    assert_eq!(
        ingest
            .count("SELECT COUNT(*) FROM organization_user WHERE role = 'member'")
            .await,
        ROUNDS as i64
    );

    drop(ingest);
    let _ = std::fs::remove_dir_all(database_dir());

    Ok(())
}

/// The daily statistics job waits for a writer. `PRAGMA optimize` reads before it writes, so with
/// no write lock first, SQLite refuses it at once while another connection writes.
#[laravel::test(app = statistics_app)]
async fn the_statistics_job_waits_for_another_writer(app: Application) -> laravel::Result<()> {
    app.command("migrate --force").await.assert_successful();
    // `ANALYZE` is due: a table with an index has rows and no statistics.
    db::query!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000) \
         INSERT INTO cache (key, value, expiration) SELECT 'statistics-' || i, 'x', 0 FROM n"
    )
    .statement()
    .await?;

    let (locked, lock_taken) = tokio::sync::oneshot::channel();
    // The other writer. It holds the write lock for one second.
    let writer = db::transaction(async move |_| {
        db::query!("UPDATE cache SET expiration = 1 WHERE key = 'statistics-1'")
            .statement()
            .await?;
        locked.send(()).expect("the job waits for the lock");
        tokio::time::sleep(Duration::from_secs(1)).await;

        Ok(())
    });
    let job = async {
        lock_taken.await.expect("the writer has the lock");
        optimize_database::optimize_database().await
    };

    let (written, analyzed) = tokio::join!(writer, job);

    written?;
    analyzed?;
    let statistics: Option<i64> = db::query!("SELECT COUNT(*) FROM sqlite_stat1 WHERE tbl = 'cache'")
        .scalar()
        .await?;
    assert!(statistics.unwrap_or(0) > 0, "no statistics of cache");
    let _ = std::fs::remove_dir_all(folder("sqlite-statistics-lock"));

    Ok(())
}

/// The write transactions of the app go through `support::transaction::write`, so each one
/// takes the SQLite write lock first. Only that module and the ingest store begin a transaction.
#[laravel::test]
fn the_app_starts_write_transactions_only_with_the_helper() {
    let mut folders = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut offenders = Vec::new();

    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("read a source folder") {
            let path = entry.expect("a folder entry").path();

            if path.is_dir() {
                folders.push(path);
                continue;
            }

            let name = path.to_string_lossy().replace('\\', "/");
            let allowed = name.ends_with("src/support/transaction.rs") || name.contains("src/ingest/store/");

            if allowed || path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }

            let text = std::fs::read_to_string(&path).expect("read a source file");

            for pattern in ["db::transaction(", "db::transaction_with_attempts(", "db::begin("] {
                if text.contains(pattern) {
                    offenders.push(format!("{name}: {pattern}"));
                }
            }
        }
    }

    assert!(offenders.is_empty(), "use support::transaction::write: {offenders:#?}");
}
