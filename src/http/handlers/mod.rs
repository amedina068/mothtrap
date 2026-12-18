//! One module for each resource. A handler validates the input, calls an action or a query, and
//! answers. Shared logic goes in `crate::actions`, `crate::services` or `crate::queries`.

pub mod agent_docs;
pub mod alert_rules;
pub mod api;
pub mod channels;
pub mod confirm_password;
pub mod dashboard;
pub mod email_verification;
pub mod first_event;
pub mod github_apps;
pub mod github_installations;
pub mod github_webhook;
pub mod home;
pub mod ingest;
pub mod integrations;
pub mod invitations;
pub mod issue_comments;
pub mod issue_states;
pub mod issue_tickets;
pub mod issues;
pub mod legacy_notice;
pub mod login_link;
pub mod mcp;
pub mod member_invitations;
pub mod members;
pub mod password_reset;
pub mod project_keys;
pub mod project_repositories;
pub mod project_settings;
pub mod projects;
pub mod releases;
pub mod session;
pub mod settings;
pub mod setup;
pub mod two_factor;
pub mod two_factor_challenge;
