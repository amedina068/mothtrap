pub mod actions;
pub mod alerts;
mod app;
pub mod config;
pub mod console;
pub mod http;
pub mod ingest;
pub mod integrations;
pub mod jobs;
pub mod mail;
pub mod mcp;
pub mod models;
pub mod queries;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod services;
pub mod support;
pub mod testing;
mod view;

pub use app::{configure, create, for_command};
