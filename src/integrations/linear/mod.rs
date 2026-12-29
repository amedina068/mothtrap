//! Linear as a ticket tracker (`.council/github-integration/PLAN.md`, section 8). An organization
//! connects Linear with one API key. Linear shows the person who made the key as the author of each
//! ticket.
//!
//! - `client`: the GraphQL calls to the fixed endpoint `https://api.linear.app/graphql`, through
//!   `integrations::tracker_http`.
//! - `tickets`: the URL parser of "Link a ticket" and the error texts.

pub mod client;
pub mod tickets;
