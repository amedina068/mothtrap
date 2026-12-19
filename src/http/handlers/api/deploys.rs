//! `POST /api/v1/projects/{project}/releases/{version}/deploys`: record a deploy of a release with
//! an API token. The deploy gets the rules and the rows of the ingest `deploy` item.

use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::json_with_status;
use crate::actions::deploys;
use crate::http::access::ApiProject;
use crate::queries::deploys::rows;

/// The body of a deploy. `actions::deploys` checks each field with the rules of the ingest.
#[laravel::input]
#[validate(anyone)]
pub struct NewDeploy {
    pub id: Option<String>,
    pub environment: Option<String>,
    pub commit: Option<NewDeployCommit>,
    pub name: Option<String>,
    pub url: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[laravel::input]
pub struct NewDeployCommit {
    pub sha: Option<String>,
    pub repository: Option<String>,
}

/// The `{release}` segment of the route: the release version, URL-decoded. The GET route on the
/// same path reads the segment as the release id, so the segment keeps the name `release`.
#[derive(Deserialize)]
pub struct VersionParam {
    #[serde(rename = "release")]
    version: String,
}

/// Records the deploy, and creates the release when it does not exist. A new deploy answers 201.
/// A replay with the `id` of a stored deploy answers 200 with that deploy.
pub async fn store(
    ApiProject { member, .. }: ApiProject,
    Params(VersionParam { version }): Params<VersionParam>,
    Valid(input): Valid<NewDeploy>,
) -> laravel::Result<Response> {
    let project = member.project;
    let recorded = deploys::record(&project, input.id.as_deref(), &input.data(&version)).await?;
    let row = rows(project.id, &recorded.release, vec![recorded.deploy]).await?;
    let status = if recorded.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };

    Ok(json_with_status(status, json!({ "data": row.first() })))
}

impl NewDeploy {
    /// The `data` object of an ingest deploy item, with the version of the path as the release.
    fn data(&self, version: &str) -> Value {
        json!({
            "release": version,
            "environment": self.environment,
            "commit": self.commit.as_ref().map(|commit| json!({ "sha": commit.sha, "repository": commit.repository })),
            "name": self.name,
            "url": self.url,
            "started_at": self.started_at,
            "finished_at": self.finished_at,
        })
    }
}
