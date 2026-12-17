use laravel::prelude::*;

use crate::actions::issues::comment;
use crate::http::access::ProjectIssue;
use crate::models::User;

/// A plain-text comment. The action trims it and checks the length again.
#[laravel::input]
#[validate(authenticated)]
pub struct NewComment {
    #[validate(required, max_length(10000))]
    pub body: String,
}

/// `POST /projects/{project}/issues/{issue}/comments`. Back with no toast: the comment shows in
/// the activity.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    ProjectIssue { member, issue }: ProjectIssue,
    Valid(input): Valid<NewComment>,
) -> laravel::Result<Redirect> {
    comment(&member.project, issue.id, &user, &input.body).await?;

    Ok(Redirect::back())
}
