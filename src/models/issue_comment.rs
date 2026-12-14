use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct IssueComment {
    pub id: i64,
    pub issue_id: i64,
    pub user_id: Option<i64>,
    pub body: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
