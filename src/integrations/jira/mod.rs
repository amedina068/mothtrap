//! Jira Cloud as a ticket tracker. An organization connects one site with the email and the API token
//! of an Atlassian account. Jira shows that person as the reporter of each issue.
//!
//! - `client`: the REST calls to the site, `https://<site>.atlassian.net`, through
//!   `integrations::tracker_http`.
//! - `document`: the body of a ticket in the format of a Jira description.
//! - `tickets`: the address of a site, the URL parser of "Link a ticket" and the error texts.

pub mod client;
pub mod document;
pub mod tickets;
