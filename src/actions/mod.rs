//! The write operations of the domain. A handler validates the input, calls one action and
//! answers. Commands and jobs call the same actions.

pub mod alert_incidents;
pub mod alert_rules;
pub mod close_incidents;
pub mod create_instance_owner;
pub mod create_project;
pub mod delete_project;
pub mod deploys;
pub mod device_authorizations;
pub mod discarded_groups;
pub mod email_verification;
pub mod github_apps;
pub mod github_installations;
pub mod invitations;
pub mod issues;
pub mod jira_integration;
pub mod last_owner;
pub mod linear_integration;
pub mod members;
pub mod notification_channels;
pub mod optimize_database;
pub mod profile;
pub mod project_keys;
pub mod project_repositories;
pub mod prune_events;
pub mod purge_issues;
pub mod shortcut_integration;
pub mod source_maps;
pub mod sso_login;
pub mod teams;
pub mod tracker_connection;
pub mod two_factor;
pub mod unmute_issues;
pub mod update_project;
