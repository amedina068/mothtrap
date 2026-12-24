//! One change of the state of an issue: the status, the release of a resolve, the end of a mute
//! and the assignee. The status, assignee and bulk endpoints read the same fields.
//!
//! The assignee has three states. A request without `assignee_id` keeps the assignee,
//! `assignee_id: null` removes it, and an id sets it.

use laravel::time::{Timestamp, civil, tz};
use laravel::validation::{InvalidInput, Sometimes};

use crate::models::{IssueStatus, MuteCondition, UserId};

/// The highest count that ends a mute.
pub const MAX_MUTE_COUNT: i64 = 1_000_000;

pub const NO_FIELDS: &str = "Send status, assignee_id, or both.";

/// The fields of a state change. On a web route, the `http::access::ProjectIssue` argument of the
/// handler first checks that the user can see the project and the issue of the route, so a user of
/// another organization gets 404 before validation.
#[laravel::input]
#[validate(authenticated)]
pub struct StateChangeInput {
    #[validate(required)]
    pub status: Sometimes<IssueStatus>,
    #[validate(max_length(200))]
    pub in_release: Option<String>,
    pub in_next_release: Sometimes<bool>,
    pub muted_until: Option<String>,
    pub mute_condition: Option<MuteCondition>,
    pub mute_count: Option<i64>,
    pub assignee_id: Sometimes<Option<i64>>,
}

/// The event that ends a mute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MuteEnd {
    /// The issue gets clearly worse. The product selects the count (`super::worse`).
    Worse,
    /// This many events after the mute.
    Events(i64),
}

impl MuteEnd {
    pub fn condition(self) -> MuteCondition {
        match self {
            Self::Worse => MuteCondition::Worse,
            Self::Events(_) => MuteCondition::Events,
        }
    }
}

/// The checked change.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueStateChange {
    pub status: Option<IssueStatus>,
    pub in_release: Option<String>,
    pub in_next_release: bool,
    pub muted_until: Option<Timestamp>,
    /// The event that ends the mute. A mute has a time, an event that ends it, or no end.
    pub mute_end: Option<MuteEnd>,
    pub changes_assignee: bool,
    pub assignee_id: Option<UserId>,
}

impl IssueStateChange {
    /// Builds the change from validated input. The release fields count only for `resolved`, and the
    /// mute fields count only for `muted`.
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

        let mute_end = mute_end(input, muted_until.is_some(), &mut errors);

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
            mute_end: mute_end.filter(|_| status == Some(IssueStatus::Muted)),
            changes_assignee: !input.assignee_id.is_missing(),
            assignee_id: input.assignee_id.present().copied().flatten().map(UserId::new),
        })
    }
}

/// The event that ends a mute. Only `events` has a count.
fn mute_end(input: &StateChangeInput, has_time: bool, errors: &mut InvalidInput) -> Option<MuteEnd> {
    if has_time && input.mute_condition.is_some() {
        errors.add(
            "mute_condition",
            "The mute_condition field prohibits muted_until from being present.",
        );
    }

    match (input.mute_condition, input.mute_count) {
        (None, None) => None,
        (Some(MuteCondition::Worse), None) => Some(MuteEnd::Worse),
        (Some(MuteCondition::Events), Some(count)) if (1..=MAX_MUTE_COUNT).contains(&count) => {
            Some(MuteEnd::Events(count))
        }
        (Some(MuteCondition::Events), None) => {
            errors.add(
                "mute_count",
                "The mute_count field is required when mute_condition is events.",
            );
            None
        }
        (Some(MuteCondition::Events), Some(_)) => {
            errors.add(
                "mute_count",
                format!("The mute_count field must be between 1 and {MAX_MUTE_COUNT}."),
            );
            None
        }
        (None | Some(MuteCondition::Worse), Some(_)) => {
            errors.add(
                "mute_count",
                "The mute_count field is only for the mute_condition events.",
            );
            None
        }
    }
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
