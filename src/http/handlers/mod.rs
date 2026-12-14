//! One module for each resource. A handler validates the input, calls an action or a query, and
//! answers. Shared logic goes in `crate::actions`, `crate::services` or `crate::queries`.

pub mod alert_rules;
pub mod channels;
pub mod dashboard;
pub mod home;
pub mod projects;
pub mod session;
pub mod setup;
