use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{IssueId, UserId};

#[model]
pub struct IssueComment {
    pub id: i64,
    pub issue_id: IssueId,
    pub user_id: Option<UserId>,
    pub body: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
