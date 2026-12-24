//! The last steps of an event before its row: the PII rules, the size limit and the grouping.
//!
//! The worker runs these steps to write the event. The door of the ingest runs the same steps to
//! know the repeats of a loop (`signature`). Thus the two always give one event the same issue, and
//! a new version of the grouping changes only one place.

use crate::grouping::{self, Grouping, Version};
use crate::model::Event;
use crate::scrub::{ScrubError, Scrubber};
use crate::trim;

/// Why an event has no row.
#[derive(Debug, thiserror::Error)]
pub enum FinishError {
    /// The scrubber fails closed: the caller must drop the event and must not store the input.
    #[error(transparent)]
    Scrub(#[from] ScrubError),
    /// The event stays larger than 1 MiB after the trim steps.
    #[error("the event is too large")]
    TooLarge,
}

/// Scrubs, trims and groups a normalized event. The source maps come before this step, so the
/// source lines of a map pass the scrubber, and the grouping reads the original frames.
///
/// The grouping runs before the trim steps, because version 2 reads the source lines that they can
/// remove. Version 1 reads no field that they change.
///
/// # Errors
///
/// Returns `FinishError` when the worker must drop the event.
pub fn finish(event: Event, scrubber: &Scrubber, version: Version) -> Result<(Event, Grouping), FinishError> {
    let mut event = scrubber.scrub(event)?;
    let grouping = grouping::group(&event, version);
    if !trim::fit(&mut event) {
        return Err(FinishError::TooLarge);
    }
    Ok((event, grouping))
}
