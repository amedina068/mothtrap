//! One module for each resource. A handler validates the input, calls an action or a query, and
//! answers. Shared logic goes in `crate::actions`, `crate::services` or `crate::queries`.

pub mod dashboard;
pub mod home;
pub mod invitations;
pub mod member_invitations;
pub mod members;
pub mod projects;
pub mod session;
pub mod setup;
