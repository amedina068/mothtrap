//! The ingest tests in one test binary, so the build links one binary for them.

#[path = "../ingest_support/mod.rs"]
mod ingest_support;

mod abuse;
mod batch;
mod compat;
mod deploys;
mod deprecation;
mod grouping_bridge;
mod http;
mod php84_closures;
mod refused;
mod rollbar_php;
mod source_maps;
mod startup;
mod worker;
