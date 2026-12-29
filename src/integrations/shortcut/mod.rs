//! Shortcut as a ticket tracker. An organization connects Shortcut with one API token. Shortcut
//! shows the person who made the token as the requester of each story.
//!
//! - `client`: the REST calls to the fixed host `https://api.app.shortcut.com`, through
//!   `integrations::tracker_http`.
//! - `tickets`: the URL parser of "Link a ticket" and the error texts.

pub mod client;
pub mod tickets;
