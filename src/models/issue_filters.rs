use laravel::model::model;

use crate::models::{IssueId, ProjectId};

/// The (issue, environment) pairs. The real primary key is `(issue_id, environment)`. The model
/// key is `issue_id` only, so read these rows with queries, and never update or delete one model.
#[model]
pub struct IssueEnvironment {
    #[key]
    pub issue_id: IssueId,
    pub project_id: ProjectId,
    pub environment: String,
}

/// The (issue, release) pairs. The real primary key is `(issue_id, release)`. The model key is
/// `issue_id` only, so read these rows with queries, and never update or delete one model.
#[model]
pub struct IssueRelease {
    #[key]
    pub issue_id: IssueId,
    pub project_id: ProjectId,
    pub release: String,
}
