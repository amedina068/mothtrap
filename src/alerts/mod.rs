//! Alerts: the rules match the issue signals of the ingest, and the channels send the
//! notifications. `dispatcher` reads the signals and queues one `SendAlertNotification` job for
//! each channel. The job sends through `deliver`.

pub mod deliver;
pub mod dispatcher;
pub mod json;
pub mod message;
pub mod rules;
pub mod senders;
pub mod signature;
pub mod text;
pub mod webhook_http;
pub mod webhook_url;
