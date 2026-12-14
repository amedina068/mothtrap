//! One change of the state of an issue: the status, the release of a resolve, the end of a mute
//! and the assignee. The status, assignee and bulk endpoints read the same fields.
//!
//! The assignee has three states. A request without `assignee_id` keeps the assignee,
//! `assignee_id: null` removes it, and an id sets it.

use laravel::prelude::*;
use laravel::time::{Timestamp, civil, tz};
use laravel::validation::{InvalidInput, Sometimes, ValidatesRequest};

use crate::models::{IssueStatus, User};
use crate::services::project_access;

pub const NO_FIELDS: &str = "Send status, assignee_id, or both.";

/// The fields of a state change. `Valid<StateChangeInput>` first checks that the user can see the
/// project and the issue of the route, so a user of another organization gets 404 before
/// validation.
#[laravel::input]
pub struct StateChangeInput {
    #[validate(required)]
    pub status: Sometimes<IssueStatus>,
    #[validate(max_length(200))]
    pub in_release: Option<String>,
    pub in_next_release: Sometimes<bool>,
    pub muted_until: Option<String>,
    pub assignee_id: Sometimes<Option<i64>>,
}

impl ValidatesRequest for StateChangeInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        authorize_route(request).await
    }
}

/// The checked change.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueStateChange {
    pub status: Option<IssueStatus>,
    pub in_release: Option<String>,
    pub in_next_release: bool,
    pub muted_until: Option<Timestamp>,
    pub changes_assignee: bool,
    pub assignee_id: Option<i64>,
}

impl IssueStateChange {
    /// Builds the change from validated input. The release fields count only for `resolved`, and
    /// `muted_until` counts only for `muted`.
    pub fn from_input(input: &StateChangeInput) -> laravel::Result<Self> {
        let mut errors = InvalidInput::new();
        let in_release = input
            .in_release
            .as_deref()
            .map(str::trim)
            .filter(|release| !release.is_empty());
        let in_next_release = input.in_next_release.present().copied();

        if in_release.is_some() && in_next_release.is_some() {
            errors.add(
                "in_release",
                "The in_release field prohibits in_next_release from being present.",
            );
            errors.add(
                "in_next_release",
                "The in_next_release field prohibits in_release from being present.",
            );
        }

        let muted_until = match input
            .muted_until
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            None => None,
            Some(text) => match parse_time(text) {
                None => {
                    errors.add("muted_until", "The muted_until field must be a valid date.");
                    None
                }
                Some(time) if time <= laravel::now().timestamp() => {
                    errors.add("muted_until", "The muted_until field must be a date after now.");
                    None
                }
                Some(time) => Some(Timestamp::from_second(time.as_second())?),
            },
        };

        if input.status.is_missing() && input.assignee_id.is_missing() {
            errors.add("status", NO_FIELDS);
        }

        if !errors.is_empty() {
            return Err(errors.into());
        }

        let status = input.status.present().copied();
        let resolves = status == Some(IssueStatus::Resolved);

        Ok(Self {
            status,
            in_release: in_release.filter(|_| resolves).map(str::to_owned),
            in_next_release: resolves && in_next_release == Some(true),
            muted_until: muted_until.filter(|_| status == Some(IssueStatus::Muted)),
            changes_assignee: !input.assignee_id.is_missing(),
            assignee_id: input.assignee_id.present().copied().flatten(),
        })
    }
}

/// The view-or-404 check of the issue routes, before the input is decoded.
pub async fn authorize_route(request: &Request) -> laravel::Result<bool> {
    let Some(user) = request.user::<User>().await? else {
        return Ok(false);
    };
    let id = |name: &str| {
        request
            .route(name)
            .map(|value| value.parse::<i64>().map_err(|_| laravel::abort(404)))
            .transpose()
    };
    let project_id = id("project")?.ok_or_else(|| laravel::abort(404))?;
    let member = project_access::project(&user, project_id).await?;

    if let Some(issue_id) = id("issue")? {
        project_access::issue(&member.project, issue_id).await?;
    }

    Ok(true)
}

/// A time as the PHP `date` rule reads it: an RFC 3339 time, a date and time in UTC, or a date.
pub fn parse_time(text: &str) -> Option<Timestamp> {
    if let Ok(time) = text.parse::<Timestamp>() {
        return Some(time);
    }

    let utc = |time: civil::DateTime| tz::Offset::UTC.to_timestamp(time).ok();

    for format in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(time) = civil::DateTime::strptime(format, text) {
            return utc(time);
        }
    }

    civil::Date::strptime("%Y-%m-%d", text)
        .ok()
        .and_then(|date| utc(date.to_datetime(civil::Time::midnight())))
}
