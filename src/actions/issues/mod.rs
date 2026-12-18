//! The write operations of an issue: a state change (status, release, mute end and assignee), a
//! comment, the tickets and the resolve by commit. Each one writes the activity rows of the issue.
//! A user must be a member of the organization of the project. A commit must come from the
//! repository link of the project.

pub mod change_state;
pub mod comment;
pub mod commits;
pub mod state_change;
pub mod tickets;

pub use change_state::{Actor, change_many, change_one};
pub use comment::comment;
pub use state_change::{IssueStateChange, StateChangeInput};
