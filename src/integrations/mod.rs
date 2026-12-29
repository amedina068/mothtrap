//! The code of the outside services that a project can link to: the GitHub code links, the GitHub
//! App (the JWT, the installation tokens, the REST calls and the webhook), and the calls to Linear,
//! Shortcut and Jira for the tickets.
//!
//! - `tracker_http`: the only network path of the Linear, the Shortcut and the Jira calls.
//! - `ticket_url`: the checks of the URL of a ticket that a member links.

pub mod github;
pub mod jira;
pub mod linear;
pub mod shortcut;
pub mod ticket_url;
pub mod tracker_http;
