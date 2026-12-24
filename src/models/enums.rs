use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// The role of a user in an organization. The order of the variants is the rank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Member,
    Admin,
    Owner,
}

impl Role {
    /// The name that the pages and the database use, for example `admin`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }
}

/// Reads the name of `as_str`, for example `admin`.
impl std::str::FromStr for Role {
    type Err = ();

    fn from_str(name: &str) -> Result<Self, ()> {
        [Self::Member, Self::Admin, Self::Owner]
            .into_iter()
            .find(|role| role.as_str() == name)
            .ok_or(())
    }
}

/// The level of an event or an issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Fatal,
    /// The level `critical`, between `error` and `fatal`.
    Critical,
    Error,
    Warning,
    Info,
    Debug,
}

impl Level {
    /// The levels from the most severe to the least, in the order of the filters and the forms.
    pub const ALL: [Self; 6] = [
        Self::Fatal,
        Self::Critical,
        Self::Error,
        Self::Warning,
        Self::Info,
        Self::Debug,
    ];

    /// The text in the `level` columns, for example `warning`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fatal => "fatal",
            Self::Critical => "critical",
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    /// Reads the text of `as_str`. Any other text is `None`.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == value)
    }

    /// The severity: debug 1 to fatal 6. The level `critical` is between `error` and `fatal`.
    pub fn severity(self) -> u8 {
        match self {
            Self::Debug => 1,
            Self::Info => 2,
            Self::Warning => 3,
            Self::Error => 4,
            Self::Critical => 5,
            Self::Fatal => 6,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum IssueStatus {
    Unresolved,
    Resolved,
    Muted,
}

impl IssueStatus {
    /// The text in `issues.status`, for example `muted`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unresolved => "unresolved",
            Self::Resolved => "resolved",
            Self::Muted => "muted",
        }
    }
}

/// The count that ends a mute, in `issues.mute_condition`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MuteCondition {
    /// This many events after the mute.
    Events,
    /// This many events in 60 minutes, all after the mute.
    EventsPerHour,
    /// This many users that the issue did not have at the mute.
    Users,
}

impl MuteCondition {
    pub const ALL: [Self; 3] = [Self::Events, Self::EventsPerHour, Self::Users];

    /// The text in `issues.mute_condition`, for example `events_per_hour`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Events => "events",
            Self::EventsPerHour => "events_per_hour",
            Self::Users => "users",
        }
    }

    /// Reads the text of `as_str`. Any other text is `None`.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|condition| condition.as_str() == value)
    }
}

/// The `type` of an `issue_activity` row that the app writes. The ingest writes `regressed` and
/// `level_raised`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    Resolved,
    ResolvedInRelease,
    Unresolved,
    Muted,
    Unmuted,
    Assigned,
    Unassigned,
    Commented,
    TicketCreated,
    TicketLinked,
    TicketUnlinked,
    ResolvedByCommit,
    CommitReferenced,
}

impl ActivityKind {
    /// The text in `issue_activity.type`, for example `resolved_in_release`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::ResolvedInRelease => "resolved_in_release",
            Self::Unresolved => "unresolved",
            Self::Muted => "muted",
            Self::Unmuted => "unmuted",
            Self::Assigned => "assigned",
            Self::Unassigned => "unassigned",
            Self::Commented => "commented",
            Self::TicketCreated => "ticket_created",
            Self::TicketLinked => "ticket_linked",
            Self::TicketUnlinked => "ticket_unlinked",
            Self::ResolvedByCommit => "resolved_by_commit",
            Self::CommitReferenced => "commit_referenced",
        }
    }
}

/// What an issue signal reports, and what an alert rule listens for. No rule has the trigger
/// `escalation`: the rules with a minimum level listen for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    NewIssue,
    Regression,
    Threshold,
    /// An event raised the level of an issue.
    Escalation,
}

impl SignalKind {
    /// The triggers in the order of the rule form.
    pub const ALL: [Self; 3] = [Self::NewIssue, Self::Regression, Self::Threshold];
}

#[cfg(test)]
mod tests {
    use super::{ActivityKind, IssueStatus, Level, MuteCondition, Role};

    /// The text of a level is its serde name, the value that the database stores.
    #[test]
    fn a_level_text_is_its_stored_name() {
        for level in Level::ALL {
            assert_eq!(serde_json::to_value(level).unwrap(), level.as_str());
            assert_eq!(Level::parse(level.as_str()), Some(level));
        }
        assert_eq!(Level::parse("Error"), None);
    }

    #[test]
    fn a_role_reads_its_name() {
        for role in [Role::Member, Role::Admin, Role::Owner] {
            assert_eq!(role.as_str().parse::<Role>(), Ok(role));
        }
        assert_eq!("Admin".parse::<Role>(), Err(()));
    }

    /// The text of a status is its serde name, the value that the database stores.
    #[test]
    fn a_status_text_is_its_stored_name() {
        for status in [IssueStatus::Unresolved, IssueStatus::Resolved, IssueStatus::Muted] {
            assert_eq!(serde_json::to_value(status).unwrap(), status.as_str());
        }
    }

    #[test]
    fn a_mute_condition_text_is_its_stored_name() {
        for condition in MuteCondition::ALL {
            assert_eq!(serde_json::to_value(condition).unwrap(), condition.as_str());
            assert_eq!(MuteCondition::parse(condition.as_str()), Some(condition));
        }
        assert_eq!(MuteCondition::parse("days"), None);
    }

    #[test]
    fn the_activity_kinds_keep_their_stored_text() {
        let kinds = [
            (ActivityKind::Resolved, "resolved"),
            (ActivityKind::ResolvedInRelease, "resolved_in_release"),
            (ActivityKind::Unresolved, "unresolved"),
            (ActivityKind::Muted, "muted"),
            (ActivityKind::Unmuted, "unmuted"),
            (ActivityKind::Assigned, "assigned"),
            (ActivityKind::Unassigned, "unassigned"),
            (ActivityKind::Commented, "commented"),
            (ActivityKind::ResolvedByCommit, "resolved_by_commit"),
            (ActivityKind::CommitReferenced, "commit_referenced"),
        ];

        for (kind, text) in kinds {
            assert_eq!(kind.as_str(), text);
        }
    }
}
