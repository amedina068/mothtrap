use laravel::prelude::*;
use laravel::validation::ValidatesRequest;

use crate::actions::issues::comment;
use crate::actions::issues::state_change::authorize_route;
use crate::models::User;
use crate::services::project_access;

/// A plain-text comment. The action trims it and checks the length again.
#[laravel::input]
pub struct NewComment {
    #[validate(required, max_length(10000))]
    pub body: String,
}

impl ValidatesRequest for NewComment {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        authorize_route(request).await
    }
}

/// `POST /projects/{project}/issues/{issue}/comments`. Back with no toast: the comment shows in
/// the activity.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params((project_id, issue_id)): Params<(i64, i64)>,
    Valid(input): Valid<NewComment>,
) -> laravel::Result<Redirect> {
    let member = project_access::project(&user, project_id).await?;
    comment::comment(&member.project, issue_id, &user, &input.body).await?;

    Ok(Redirect::back())
}
