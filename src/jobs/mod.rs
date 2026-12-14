//! The queued jobs. The queue worker of `laravel dev` runs them.

mod purge_project;

pub use purge_project::PurgeProject;
