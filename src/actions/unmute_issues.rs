//! Opens the muted issues whose mute ended. The scheduler runs it each minute.

use std::collections::BTreeSet;

use laravel::db::{self, Condition, Values, col};
use laravel::time::civil;

use crate::models::{ActivityKind, IssueId, IssueStatus, ProjectId};
use crate::queries::issue_list;
use crate::support::{transaction, utc};

/// The issues of one read and one transaction.
const CHUNK: u64 = 500;

#[derive(db::FromRow)]
struct MutedIssue {
    id: IssueId,
    project_id: ProjectId,
}

/// Unmutes each issue with `status = muted` and `muted_until <= now`, and returns the count. A
/// mute with no end never ends. Each chunk of at most 500 issues is one transaction: see
/// [`unmute_due`].
///
/// `muted_until` is `YYYY-MM-DD HH:MM:SS` text in UTC on SQLite, so the times bind through
/// `support::utc`.
pub async fn unmute_issues() -> laravel::Result<u64> {
    let mut count = 0;
    let mut after = IssueId::new(0);

    loop {
        let issues: Vec<MutedIssue> = db::table("issues")
            .select(["id", "project_id"])
            .filter(due(utc::now()) & col("id").gt(after))
            .order_by(col("id").asc())
            .limit(CHUNK)
            .get()
            .await?;

        let Some(last) = issues.last() else {
            break;
        };
        after = last.id;
        let full = issues.len() as u64 == CHUNK;
        let pairs: Vec<(IssueId, ProjectId)> = issues.iter().map(|issue| (issue.id, issue.project_id)).collect();

        count += unmute_due(&pairs).await?;

        if !full {
            break;
        }
    }

    Ok(count)
}

/// Unmutes, in one transaction, each issue of `issues` (an issue id and its project id) that is
/// still muted with an ended mute, and returns how many it unmuted. Another request can resolve
/// or mute an issue again after the read of `unmute_issues`, so each UPDATE checks the state
/// again. Only an issue that the UPDATE changed gets an `unmuted` activity row, which has no
/// user. The cached issue totals of each changed project are reset after the commit.
pub async fn unmute_due(issues: &[(IssueId, ProjectId)]) -> laravel::Result<u64> {
    transaction::write(async |_| {
        let now = utc::now();
        let mut count = 0;
        let mut projects = BTreeSet::new();

        for &(id, project_id) in issues {
            let changed = db::table("issues")
                .filter(col("id").eq(id) & due(now))
                .update(
                    Values::new()
                        .set("status", IssueStatus::Unresolved.as_str())
                        .set("muted_until", None::<String>)
                        .set("updated_at", now),
                )
                .await?;

            if changed == 0 {
                continue;
            }

            db::table("issue_activity")
                .insert(
                    Values::new()
                        .set("issue_id", id)
                        .set("user_id", None::<i64>)
                        .set("type", ActivityKind::Unmuted.as_str())
                        .set("data", None::<String>)
                        .set("created_at", now),
                )
                .await?;

            projects.insert(project_id);
            count += 1;
        }

        if !projects.is_empty() {
            db::after_commit(async move || {
                for project_id in projects {
                    issue_list::forget_totals(project_id).await?;
                }

                Ok(())
            })
            .await?;
        }

        Ok(count)
    })
    .await
}

/// A muted issue whose mute ended at `now` or before.
fn due(now: civil::DateTime) -> Condition {
    col("status").eq(IssueStatus::Muted.as_str()) & !col("muted_until").is_null() & col("muted_until").le(now)
}
