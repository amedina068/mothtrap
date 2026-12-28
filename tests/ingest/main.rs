//! The ingest tests in one test binary, so the build links one binary for them.

#[path = "../ingest_support/mod.rs"]
mod ingest_support;

mod abuse;
mod batch;
mod deploys;
mod discards;
mod http;
mod inline_scripts;
mod large_batch;
mod memory;
mod mutes;
mod old_issues;
mod php84_closures;
mod refused;
mod slow_write;
mod source_maps;
mod startup;
mod storm;
mod worker;
