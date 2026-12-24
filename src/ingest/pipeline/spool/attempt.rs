//! The mark of the records that the worker works on.
//!
//! An event can stop the process, for example when the memory is full. The
//! worker did not acknowledge that event, so it reads the event again after
//! the restart, and the process stops again. The mark tells the worker
//! which records were in work at the stop.

use std::fs;
use std::io;
use std::path::Path;

use super::Position;

/// The name of the file in the spool folder.
const FILE: &str = "attempt";

/// The records in work. A record has the position of its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    pub first: Position,
    pub last: Position,
    /// How many times the worker started the work on these records.
    pub tries: u32,
}

impl Attempt {
    /// The mark that a stop left on the disk. A mark that is cut is no mark.
    pub fn read(dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(dir.join(FILE)).ok()?;
        let numbers: Vec<u64> = text.split(' ').map_while(|number| number.trim().parse().ok()).collect();
        let [segment, offset, last_segment, last_offset, tries] = *numbers.as_slice() else {
            return None;
        };
        Some(Self {
            first: Position { segment, offset },
            last: Position {
                segment: last_segment,
                offset: last_offset,
            },
            tries: u32::try_from(tries).ok()?,
        })
    }

    /// Runs a step that uses only the processor and the files of the server, with the mark on the
    /// disk. If the process stops in `step`, or if `step` panics, the mark stays.
    ///
    /// A step must not wait for the database. A wait can be long, and then a restart of the server
    /// stops the process there. Such a stop tells nothing about the events.
    pub fn during<T>(&self, dir: &Path, step: impl FnOnce() -> T) -> T {
        if let Err(error) = self.write(dir) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "The worker cannot write its mark to the spool folder."
            );
        }
        let result = step();
        if let Err(error) = Self::clear(dir) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "The worker cannot delete its mark in the spool folder."
            );
        }
        result
    }

    /// Writes the mark before the work. It needs no `fsync`: the system
    /// keeps the file when only the process stops.
    fn write(&self, dir: &Path) -> io::Result<()> {
        let Self { first, last, tries } = self;
        let text = format!(
            "{} {} {} {} {tries}\n",
            first.segment, first.offset, last.segment, last.offset
        );
        fs::write(dir.join(FILE), text)
    }

    /// Deletes the mark after the work.
    pub fn clear(dir: &Path) -> io::Result<()> {
        match fs::remove_file(dir.join(FILE)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// The number of tries of this one record. A mark of more records does not tell which
    /// record stopped the process.
    pub fn tries_of(&self, end: Position) -> u32 {
        if self.first == end && self.last == end {
            self.tries
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    #[test]
    fn the_mark_is_on_the_disk_only_during_the_step() {
        let dir = tempfile::tempdir().unwrap();
        let end = Position { segment: 1, offset: 9 };
        let attempt = Attempt {
            first: end,
            last: end,
            tries: 1,
        };

        let tries = attempt.during(dir.path(), || Attempt::read(dir.path()).map(|mark| mark.tries_of(end)));
        assert_eq!(tries, Some(1));
        assert!(Attempt::read(dir.path()).is_none());

        let step = AssertUnwindSafe(|| attempt.during(dir.path(), || panic!("a bad event")));
        assert!(catch_unwind(step).is_err());
        assert!(Attempt::read(dir.path()).is_some());
    }
}
