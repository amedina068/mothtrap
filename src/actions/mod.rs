//! The write operations of the domain. A handler validates the input, calls one action and
//! answers. Commands and jobs call the same actions.

pub mod create_instance_owner;
pub mod create_project;
pub mod two_factor;
