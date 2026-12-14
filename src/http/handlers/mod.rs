//! One module for each resource. A handler validates the input, calls an action or a query, and
//! answers. Shared logic goes in `crate::actions`, `crate::services` or `crate::queries`.

pub mod dashboard;
pub mod first_event;
pub mod home;
pub mod invitations;
pub mod member_invitations;
pub mod members;
pub mod project_keys;
pub mod project_settings;
pub mod projects;
pub mod releases;
pub mod session;
pub mod setup;
