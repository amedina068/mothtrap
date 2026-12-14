//! The time format of each page prop, as `IssueDetail::time` in the PHP app: UTC with a `Z`, for
//! example `2026-12-11T10:00:00Z`.

use laravel::prelude::*;
use laravel::time::Timestamp;

pub const ISO_UTC: &str = "%Y-%m-%dT%H:%M:%SZ";

pub fn iso(time: Option<Timestamp>) -> Option<String> {
    time.map(|time| time.format(ISO_UTC))
}
