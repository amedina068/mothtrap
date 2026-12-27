//! The core of the Mothtrap ingest: the internal event model, the
//! normalization of the protocol v1 input, the PII scrubber and the
//! grouping. `docs/event-model.md` is the contract of the
//! model with the dashboard. This crate does no I/O.

#![warn(
    missing_docs,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    clippy::unwrap_in_result,
    clippy::iter_over_hash_type
)]
#![cfg_attr(
    test,
    allow(
        clippy::indexing_slicing,
        reason = "a unit test that indexes out of range fails, and that is the purpose of the test"
    )
)]

pub mod client;
pub mod deploy;
pub mod finish;
pub mod grouping;
pub mod limits;
pub mod model;
pub mod normalize;
pub mod scope;
pub mod scrub;
pub mod search;
pub mod signature;
pub mod surrogates;
pub mod symbolicate;
pub mod time;
pub mod trim;
pub mod values;
