//! The core of the rustybar ingest: the internal event model, the
//! normalization of the Sentry and Rollbar input, the PII scrubber and the
//! grouping. `docs/event-model.md` is the contract of the model with
//! Laravel. This crate does no I/O.

pub mod envelope;
pub mod grouping;
pub mod limits;
pub mod model;
pub mod normalize;
pub mod payload;
pub mod scrub;
pub mod time;
pub mod trim;
