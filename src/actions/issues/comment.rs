//! Adds a comment to an issue. The body is plain text of 1 to 10,000 characters. The comment and
//! its `commented` activity row are one transaction.

use laravel::db::{self, col, values};
use laravel::validation::invalid;
use serde_json::json;

use crate::models::{ActivityKind, IssueId, Project, User};
use crate::support::{transaction, utc};

use super::change_state::{self, ActivityRow};

pub const MAX_LENGTH: usize = 10_000;
pub const LENGTH_ERROR: &str = "The comment must have 1 to 10,000 characters.";

/// Stores the trimmed comment and returns its id. An issue of another project answers 404.
pub async fn comment(project: &Project, issue_id: IssueId, actor: &User, body: &str) -> laravel::Result<i64> {
    change_state::authorize(project, actor).await?;

    let body = body.trim();

    if body.is_empty() || body.chars().count() > MAX_LENGTH {
        invalid!(body => LENGTH_ERROR);
    }

    let id = transaction::write(async |_| {
        let found = db::table("issues")
            .filter(col("id").eq(issue_id) & col("project_id").eq(project.id) & col("deleted_at").is_null())
            .exists()
            .await?;
        if !found {
            laravel::abort!(404);
        }

        let now = utc::now();
        let id = db::table("issue_comments")
            .insert_get_id(
                values! { issue_id: issue_id, user_id: actor.id, body: body, created_at: now, updated_at: now },
                "id",
            )
            .await?;
        let activity = ActivityRow {
            issue_id,
            kind: ActivityKind::Commented,
            data: Some(json!({ "comment_id": id })),
        };
        change_state::record(actor.into(), vec![activity]).await?;

        Ok(id)
    })
    .await?;

    Ok(id)
}
