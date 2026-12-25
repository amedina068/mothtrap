//! The comments and the activity of an issue for the MCP server, oldest first. The issue page uses
//! `issue_detail::activity`, which stops at 100 rows. Here, a page can reach each row.

use laravel::db::{self, FromRow, col};
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::{IssueActivity, IssueComment, IssueId, UserId};
use crate::queries::issue_detail::{hide_deleted_events, users_by_id};
use crate::support::utc;

/// The activity type of a comment. The comment is in the list itself.
const COMMENTED: &str = "commented";

/// One row of the history.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Comment(Value),
    Activity(Value),
}

/// Some rows of the history, oldest first, and the count of all the rows.
#[derive(Debug, Clone, Default)]
pub struct History {
    pub entries: Vec<Entry>,
    pub total: usize,
}

#[derive(FromRow)]
struct Key {
    id: i64,
    created_at: Option<Timestamp>,
}

/// The rows from `offset`, at most `limit`. A new row goes to the end, so an offset stays correct
/// between two calls.
pub async fn page(issue_id: IssueId, offset: usize, limit: usize) -> laravel::Result<History> {
    let comments: Vec<Key> = db::table("issue_comments")
        .select(["id", "created_at"])
        .filter(col("issue_id").eq(issue_id))
        .get()
        .await?;
    let activity: Vec<Key> = db::table("issue_activity")
        .select(["id", "created_at"])
        .filter(col("issue_id").eq(issue_id))
        .filter(col("type").ne(COMMENTED))
        .get()
        .await?;
    let mut keys: Vec<(Option<Timestamp>, bool, i64)> = comments
        .into_iter()
        .map(|key| (key.created_at, false, key.id))
        .chain(activity.into_iter().map(|key| (key.created_at, true, key.id)))
        .collect();
    keys.sort_unstable();
    let total = keys.len();
    let keys: Vec<_> = keys.into_iter().skip(offset).take(limit).collect();

    Ok(History {
        entries: load(issue_id, &keys).await?,
        total,
    })
}

/// The newest `each` comments and the newest `each` activity rows.
pub async fn newest(issue_id: IssueId, each: u64) -> laravel::Result<History> {
    let comments = || db::table("issue_comments").filter(col("issue_id").eq(issue_id));
    let activity = || {
        db::table("issue_activity")
            .filter(col("issue_id").eq(issue_id))
            .filter(col("type").ne(COMMENTED))
    };
    let total = comments().count().await? + activity().count().await?;

    if total == 0 {
        return Ok(History::default());
    }

    let newest_comments: Vec<Key> = comments()
        .select(["id", "created_at"])
        .order_by(col("id").desc())
        .limit(each)
        .get()
        .await?;
    let newest_activity: Vec<Key> = activity()
        .select(["id", "created_at"])
        .order_by(col("id").desc())
        .limit(each)
        .get()
        .await?;
    let mut keys: Vec<(Option<Timestamp>, bool, i64)> = newest_comments
        .into_iter()
        .map(|key| (key.created_at, false, key.id))
        .chain(newest_activity.into_iter().map(|key| (key.created_at, true, key.id)))
        .collect();
    keys.sort_unstable();

    Ok(History {
        entries: load(issue_id, &keys).await?,
        total: total as usize,
    })
}

/// The rows of the keys, in the order of the keys.
async fn load(issue_id: IssueId, keys: &[(Option<Timestamp>, bool, i64)]) -> laravel::Result<Vec<Entry>> {
    let ids = |activity: bool| -> Vec<i64> { keys.iter().filter(|key| key.1 == activity).map(|key| key.2).collect() };
    let (comment_ids, activity_ids) = (ids(false), ids(true));
    let comments = if comment_ids.is_empty() {
        Vec::new()
    } else {
        IssueComment::query()
            .filter(IssueComment::id.is_in(comment_ids))
            .get()
            .await?
    };
    let mut activity = if activity_ids.is_empty() {
        Vec::new()
    } else {
        IssueActivity::query()
            .filter(IssueActivity::id.is_in(activity_ids))
            .get()
            .await?
    };
    hide_deleted_events(issue_id, &mut activity).await?;

    let user_ids: Vec<UserId> = comments
        .iter()
        .filter_map(|comment| comment.user_id)
        .chain(activity.iter().filter_map(|row| row.user_id))
        .collect();
    let users = users_by_id(user_ids).await?;
    let user = |id: Option<UserId>| {
        id.and_then(|id| users.get(&id))
            .map(|user| json!({ "id": user.id, "name": user.name }))
    };
    let mut rows: std::collections::HashMap<(bool, i64), Entry> = comments
        .into_iter()
        .map(|comment| {
            let value = json!({
                "id": comment.id,
                "user": user(comment.user_id),
                "body": comment.body,
                "created_at": utc::iso_opt(comment.created_at),
            });

            ((false, comment.id), Entry::Comment(value))
        })
        .chain(activity.into_iter().map(|row| {
            let value = json!({
                "id": row.id,
                "type": row.activity_type,
                "user": user(row.user_id),
                "data": row.data,
                "created_at": utc::iso(row.created_at),
            });

            ((true, row.id), Entry::Activity(value))
        }))
        .collect();

    Ok(keys.iter().filter_map(|key| rows.remove(&(key.1, key.2))).collect())
}
