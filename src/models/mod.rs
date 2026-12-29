//! One file for each table. The ingest also writes the issue and event tables: see
//! `docs/schema.md` before you change them.

mod alert_rule;
mod deploy;
mod device_authorization;
mod discarded_group;
mod enums;
mod environment;
mod event;
mod github_app;
mod github_installation;
mod ids;
mod issue;
mod issue_activity;
mod issue_comment;
mod issue_commit_reference;
mod issue_filters;
mod issue_signal;
mod issue_suspect_commit;
mod issue_ticket;
mod notification_channel;
mod organization;
mod organization_integration;
mod organization_invitation;
mod passkey;
mod password_reset_token;
mod personal_access_token;
mod project;
mod project_key;
mod project_repository;
mod release;
mod source_map;
mod team;
mod user;
mod user_identity;

pub use alert_rule::{AlertRule, AlertRuleChannel};
pub use deploy::Deploy;
pub use device_authorization::{DeviceAuthorization, DeviceAuthorizationStatus};
pub use discarded_group::DiscardedGroup;
pub use enums::{ActivityKind, IssueStatus, Level, MuteCondition, Role, SignalKind};
pub use environment::Environment;
pub use event::{Event, EventTag};
pub use github_app::{Credentials, CredentialsUnreadable, GithubApp, host_of};
pub use github_installation::GithubInstallation;
pub use ids::{IssueId, OrganizationId, ProjectId, UserId};
pub use issue::{Issue, IssueHourlyCount};
pub use issue_activity::IssueActivity;
pub use issue_comment::IssueComment;
pub use issue_commit_reference::{CommitRef, IssueCommitReference, ReferenceSource, short_sha};
pub use issue_filters::{IssueEnvironment, IssueRelease};
pub use issue_signal::IssueSignal;
pub use issue_suspect_commit::{IssueSuspectCommit, SuspectReason};
pub use issue_ticket::{IssueTicket, TicketProvider};
pub use notification_channel::NotificationChannel;
pub use organization::{Organization, OrganizationUser};
pub use organization_integration::{
    ConfigUnreadable, JiraConfig, JiraIssueType, JiraProject, JiraSettings, LinearConfig, LinearSettings, LinearTeam,
    OrganizationIntegration, ShortcutConfig, ShortcutSettings, ShortcutTeam,
};
pub use organization_invitation::OrganizationInvitation;
pub use passkey::Passkey;
pub use password_reset_token::PasswordResetToken;
pub use personal_access_token::PersonalAccessToken;
pub use project::{Project, ProjectFactory};
pub use project_key::{KeyKind, KeyScope, KeyValue, ProjectKey};
pub use project_repository::ProjectRepository;
pub use release::Release;
pub use source_map::SourceMap;
pub use team::{ProjectTeam, Team, TeamUser};
pub use user::{User, UserFactory};
pub use user_identity::UserIdentity;
