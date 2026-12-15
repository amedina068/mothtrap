//! Opens the muted issues whose mute ended. The scheduler runs it each minute.

use std::collections::BTreeSet;

use laravel::db::{self, Values, col};

use crate::queries::issue_list;
use crate::support::{transaction, utc};

/// The issues of one read.
const CHUNK: u64 = 500;

#[derive(db::FromRow)]
struct MutedIssue {
    id: i64,
    project_id: i64,
}

/// Unmutes each issue with `status = muted` and `muted_until <= now`, and returns the count. A
/// mute with no end never ends. Each issue is one transaction with its `unmuted` activity row,
/// which has no user. The cached issue totals of each changed project are reset after the
/// commit.
///
/// `muted_until` is `YYYY-MM-DD HH:MM:SS` text in UTC on SQLite, so the times bind through
/// `support::utc`.
pub async fn unmute_issues() -> laravel::Result<u64> {
    let mut count = 0;
    let mut after = 0_i64;
    let mut projects = BTreeSet::new();

    loop {
        let now = utc::now();
        let issues: Vec<MutedIssue> = db::table("issues")
            .select(["id", "project_id"])
            .filter(
                col("status").eq("muted")
                    & !col("muted_until").is_null()
                    & col("muted_until").le(now)
                    & col("id").gt(after),
            )
            .order_by(col("id").asc())
            .limit(CHUNK)
            .get()
            .await?;

        let Some(last) = issues.last() else {
            break;
        };
        after = last.id;
        let full = issues.len() as u64 == CHUNK;

        for issue in issues {
            let id = issue.id;

            transaction::write(async |_| {
                let now = utc::now();

                db::table("issues")
                    .filter(col("id").eq(id))
                    .update(
                        Values::new()
                            .set("status", "unresolved")
                            .set("muted_until", None::<String>)
                            .set("updated_at", now),
                    )
                    .await?;

                db::table("issue_activity")
                    .insert(
                        Values::new()
                            .set("issue_id", id)
                            .set("user_id", None::<i64>)
                            .set("type", "unmuted")
                            .set("data", None::<String>)
                            .set("created_at", now),
                    )
                    .await?;

                Ok(())
            })
            .await?;

            projects.insert(issue.project_id);
            count += 1;
        }

        if !full {
            break;
        }
    }

    for project_id in projects {
        issue_list::forget_totals(project_id).await?;
    }

    Ok(count)
}
