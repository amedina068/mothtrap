//! The alerts tests in one test binary, so the build links one binary for them.

#[path = "../alerts_support/mod.rs"]
mod alerts_support;

mod architecture;
mod channels;
mod company_chat;
mod critical_level;
mod defaults;
mod dispatcher;
mod golden;
mod http_client;
mod http_proxy;
mod incident_closes;
mod injection;
mod job_copies;
mod mailers;
mod pagerduty;
mod rules;
mod scheduled;
mod telegram;
mod webhook_url;
