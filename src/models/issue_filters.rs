use laravel::model::model;

/// The (issue, environment) pairs. The real primary key is `(issue_id, environment)`. The model
/// key is `issue_id` only, so read these rows with queries, and never update or delete one model.
#[model]
pub struct IssueEnvironment {
    #[key]
    pub issue_id: i64,
    pub project_id: i64,
    pub environment: String,
}

/// The (issue, release) pairs. The real primary key is `(issue_id, release)`. The model key is
/// `issue_id` only, so read these rows with queries, and never update or delete one model.
#[model]
pub struct IssueRelease {
    #[key]
    pub issue_id: i64,
    pub project_id: i64,
    pub release: String,
}
