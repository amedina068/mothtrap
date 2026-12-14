use laravel::model::model;
use laravel::time::Timestamp;

/// One line of the activity of an issue. The table has no `updated_at`.
#[model(table = "issue_activity")]
pub struct IssueActivity {
    pub id: i64,
    pub issue_id: i64,
    pub user_id: Option<i64>,
    #[column("type")]
    pub activity_type: String,
    pub data: Option<serde_json::Value>,
    #[default]
    pub created_at: Timestamp,
}
