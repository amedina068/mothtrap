//! Opens the muted issues whose mute ended. The scheduler runs it each minute.

use laravel::db;
use laravel::model::{create, update};

use crate::models::{Issue, IssueActivity, IssueStatus};

/// The issues of one read.
const CHUNK: u64 = 500;

/// Unmutes each issue with `status = muted` and `muted_until <= now`, and returns the count. A
/// mute with no end never ends. Each issue is one transaction with its `unmuted` activity row,
/// which has no user.
pub async fn unmute_issues() -> laravel::Result<u64> {
    let mut count = 0;
    let mut after = 0;

    loop {
        let now = laravel::now().timestamp();
        let issues = Issue::query()
            .filter(
                Issue::status.eq(IssueStatus::Muted)
                    & !Issue::muted_until.is_null()
                    & Issue::muted_until.le(now)
                    & Issue::id.gt(after),
            )
            .order_by(Issue::id.asc())
            .limit(CHUNK)
            .get()
            .await?;

        let Some(last) = issues.last() else {
            break;
        };
        after = last.id;
        let full = issues.len() as u64 == CHUNK;

        for mut issue in issues {
            db::transaction(async |_| {
                update!(issue {
                    status: IssueStatus::Unresolved,
                    muted_until: None::<laravel::time::Timestamp>,
                })
                .await?;

                create!(IssueActivity {
                    issue_id: issue.id,
                    user_id: None::<i64>,
                    activity_type: "unmuted",
                    data: None::<serde_json::Value>,
                    created_at: laravel::now().timestamp(),
                })
                .await?;

                Ok(())
            })
            .await?;

            count += 1;
        }

        if !full {
            break;
        }
    }

    Ok(count)
}
