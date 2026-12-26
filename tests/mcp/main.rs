//! The mcp tests in one test binary, so the build links one binary for them.

#[path = "../cli_support/mod.rs"]
mod cli_support;
#[path = "../support/mod.rs"]
mod support;

mod admin;
mod memory;
mod paths;
mod product;
mod projects;
mod protocol;
mod sizes;
mod summary;
