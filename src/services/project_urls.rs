//! The addresses that a page or an SDK needs: the URL of the Mothtrap SDKs and the URL of an issue
//! page. Both start at `APP_URL`.

use crate::models::{IssueId, ProjectId};
use crate::services::app_url;

/// The URL that a Mothtrap SDK takes (`MOTHTRAP_URL`): `APP_URL` with no slash at the end. The SDK
/// adds the path of the ingest protocol v1.
pub fn mothtrap() -> String {
    app_url::root()
}

/// The URL of an issue page, for the first-run page.
pub fn issue(project_id: ProjectId, issue_id: IssueId) -> String {
    format!("{}/projects/{project_id}/issues/{issue_id}", app_url::root())
}
