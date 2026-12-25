//! The read side of the spool and the cursor file.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::sync::watch;

use super::frame::{frame_size, parse_frames, record_project};
use super::{Position, Spool, segment_ids, segment_path, subtract, sync_dir};

/// The maximum bytes of the records of one batch, and of one read of a file. A record is much
/// smaller (one event is at most 1 MiB). The worker keeps a batch in memory, so a backlog must
/// not give a batch of many large records.
const MAX_READ_BYTES: u64 = 8 * 1024 * 1024;

/// The name of the file that keeps the read position.
pub(super) const CURSOR_FILE: &str = "cursor";

/// The new cursor goes to this file first. A rename then replaces the cursor, so a cut write
/// never leaves a cursor that points into a record.
pub(super) const CURSOR_TMP_FILE: &str = "cursor.tmp";

/// Writes the cursor to a new file, then renames it over the old cursor.
pub(super) fn write_cursor(dir: &Path, position: Position) -> io::Result<()> {
    let tmp = dir.join(CURSOR_TMP_FILE);
    fs::write(&tmp, format!("{} {}", position.segment, position.offset))?;
    fs::rename(&tmp, dir.join(CURSOR_FILE))
}

/// The segments to read and the first position. The worker acknowledged each record before
/// the cursor, so the segments below the segment of the cursor have no record to read. A stop
/// can leave such a segment on the disk. This function deletes it, so it does not fill the
/// spool. A cursor after the last segment does not match the files, so the reader then starts
/// at the first segment and no file is deleted.
pub(super) fn start_position(
    dir: &Path,
    existing: Vec<u64>,
    cursor: Option<Position>,
) -> io::Result<(Vec<u64>, Position)> {
    let first = Position {
        segment: existing.first().copied().unwrap_or(1),
        offset: 0,
    };
    let Some(cursor) = cursor.filter(|cursor| existing.last().is_some_and(|last| cursor.segment <= *last)) else {
        return Ok((existing, first));
    };
    let (read, done): (Vec<u64>, Vec<u64>) = existing.into_iter().partition(|id| *id >= cursor.segment);
    for id in &done {
        match fs::remove_file(segment_path(dir, *id)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if !done.is_empty() {
        tracing::info!(
            segments = done.len(),
            "The spool deleted the segment files that the worker acknowledged before the last stop."
        );
        sync_dir(dir)?;
    }
    let start = match read.first() {
        Some(first) if *first == cursor.segment => cursor,
        Some(first) => Position {
            segment: *first,
            offset: 0,
        },
        None => first,
    };
    Ok((read, start))
}

pub(super) fn read_cursor(dir: &Path) -> Option<Position> {
    let text = fs::read_to_string(dir.join(CURSOR_FILE)).ok()?;
    let (segment, offset) = text.trim().split_once(' ')?;
    Some(Position {
        segment: segment.parse().ok()?,
        offset: offset.parse().ok()?,
    })
}

/// The records after `start`, their bytes for each project, and the start position to read.
/// A start that is not at the end of a record (a cursor of an older version, cut by a stop
/// during its write) moves to the start of its segment. The worker reads some records again,
/// and the database drops them as duplicates.
pub(super) fn count_records(
    dir: &Path,
    ids: &[u64],
    mut start: Position,
) -> io::Result<(u64, HashMap<i64, u64>, Position)> {
    let mut count = 0;
    let mut projects = HashMap::new();
    for id in ids.iter().filter(|id| **id >= start.segment) {
        let bytes = fs::read(segment_path(dir, *id))?;
        let frames = parse_frames(&bytes, 0, usize::MAX);
        if *id == start.segment && start.offset > 0 && !frames.iter().any(|(end, _)| *end == start.offset) {
            tracing::warn!(
                segment = start.segment,
                offset = start.offset,
                "The spool cursor is not at the end of a record. The worker reads the segment from its start."
            );
            start.offset = 0;
        }
        let from = if *id == start.segment { start.offset } else { 0 };
        for (_, record) in frames.iter().filter(|(end, _)| *end > from) {
            count += 1;
            if let Some(project) = record_project(record) {
                *projects.entry(project).or_insert(0) += frame_size(record);
            }
        }
    }
    Ok((count, projects, start))
}

/// One record that the reader returns.
#[derive(Debug, Clone)]
pub struct Record {
    /// The position after this record. The worker acknowledges it.
    pub end: Position,
    pub bytes: Vec<u8>,
}

/// The read side of the spool. Only the worker uses it.
pub struct Reader {
    pub(super) spool: Spool,
    pub(super) committed: watch::Receiver<Position>,
    /// The position of the next record.
    pub(super) position: Position,
    /// True when the rest of the current segment is damaged.
    pub(super) skip_rest: bool,
    pub(super) acked: Position,
    /// The sealed segments that the reader passed, with the end of their
    /// last record. A segment is deleted when the worker acknowledged it.
    pub(super) finished: Vec<Position>,
    /// The position and the skip flag at the start of the last read.
    pub(super) last_read: (Position, bool),
    /// The records that the reader returned and the worker did not
    /// acknowledge: the end of each record, its project, and its bytes.
    pub(super) in_flight: Vec<(Position, i64, u64)>,
}

impl Reader {
    /// Reads at most `max` records, with at most `MAX_READ_BYTES` bytes together. It gives at
    /// least one record when the spool has one. It does not wait. An empty result means that the
    /// worker read all the committed records.
    pub fn read(&mut self, max: usize) -> io::Result<Vec<Record>> {
        self.last_read = (self.position, self.skip_rest);
        let mut records = Vec::new();
        let mut taken = 0;
        'batch: while records.len() < max {
            let committed = *self.committed.borrow();
            let active = self.position.segment == committed.segment;
            let path = segment_path(&self.spool.inner.dir, self.position.segment);
            let end = if active {
                committed.offset
            } else {
                match fs::metadata(&path) {
                    Ok(meta) => meta.len(),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
                    Err(error) => return Err(error),
                }
            };

            if !self.skip_rest && self.position.offset < end {
                let want = (end - self.position.offset).min(MAX_READ_BYTES);
                let mut buffer = vec![0; want as usize];
                let mut file = File::open(&path)?;
                file.seek(SeekFrom::Start(self.position.offset))?;
                file.read_exact(&mut buffer)?;
                let frames = parse_frames(&buffer, self.position.offset, max - records.len());
                if frames.is_empty() {
                    // The next bytes are not a valid record.
                    if active {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "the active spool file has a damaged record",
                        ));
                    }
                    tracing::warn!(
                        segment = self.position.segment,
                        "A spool file ends with a partial or damaged record. The ingest did not answer for that record, so the worker skips it."
                    );
                    self.skip_rest = true;
                    continue;
                }
                for (frame_end, bytes) in frames {
                    let size = bytes.len() as u64;
                    if !records.is_empty() && taken + size > MAX_READ_BYTES {
                        break 'batch;
                    }
                    taken += size;
                    self.position.offset = frame_end;
                    if let Some(project) = record_project(bytes) {
                        self.in_flight.push((self.position, project, frame_size(bytes)));
                    }
                    records.push(Record {
                        end: self.position,
                        bytes: bytes.to_vec(),
                    });
                }
                continue;
            }

            if active {
                break;
            }
            // The reader passed a sealed segment.
            let done = self.position;
            match segment_ids(&self.spool.inner.dir)?
                .into_iter()
                .find(|id| *id > done.segment)
            {
                Some(next) => {
                    self.finished.push(done);
                    self.position = Position {
                        segment: next,
                        offset: 0,
                    };
                    self.skip_rest = false;
                    self.delete_finished()?;
                }
                None => break,
            }
        }
        Ok(records)
    }

    /// Goes back to the start of the last read. The worker calls it when it
    /// could not write the records, so the next read returns them again.
    pub fn rewind(&mut self) {
        let (position, skip_rest) = self.last_read;
        self.position = position;
        self.skip_rest = skip_rest;
        self.finished.retain(|done| done.segment < position.segment);
        self.in_flight.retain(|(end, _, _)| *end <= position);
    }

    /// Goes back to `end`, the end of a record of the last read. The worker
    /// calls it after it acknowledged the records up to `end` and could not
    /// write the next record. The next read starts with that record.
    pub fn rewind_to(&mut self, end: Position) {
        self.position = end;
        self.skip_rest = false;
        self.finished.retain(|done| done.segment < end.segment);
        self.in_flight.retain(|(record_end, _, _)| *record_end <= end);
    }

    /// Marks the records up to `end` as written to the database. `count` is
    /// the number of these records. A sealed segment with no other record is
    /// deleted.
    pub fn ack(&mut self, end: Position, count: u64) -> io::Result<()> {
        self.acked = self.acked.max(end);
        let acked = self.acked;
        {
            let mut projects = self.spool.projects();
            self.in_flight.retain(|(record_end, project, bytes)| {
                if *record_end <= acked {
                    subtract(&mut projects, *project, *bytes);
                    false
                } else {
                    true
                }
            });
        }
        let inner = Arc::clone(&self.spool.inner);
        let _ = inner
            .pending
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |pending| {
                Some(pending.saturating_sub(count))
            });
        self.delete_finished()?;
        write_cursor(&inner.dir, self.acked)
    }

    /// Deletes the sealed segments that the worker acknowledged. A segment that cannot be
    /// deleted stays in the list, with the segments after it, so the next ack tries again.
    fn delete_finished(&mut self) -> io::Result<()> {
        let acked = self.acked;
        let mut keep = Vec::new();
        let mut finished = std::mem::take(&mut self.finished).into_iter();
        while let Some(done) = finished.next() {
            // `done.offset` is the end of the last record of the segment, or
            // 0 for a segment with no record.
            if done.offset != 0 && acked < done {
                keep.push(done);
                continue;
            }
            if let Err(error) = self.delete_segment(done.segment) {
                keep.push(done);
                keep.extend(finished);
                self.finished = keep;
                return Err(error);
            }
        }
        self.finished = keep;
        Ok(())
    }

    fn delete_segment(&self, segment: u64) -> io::Result<()> {
        let inner = &self.spool.inner;
        let path = segment_path(&inner.dir, segment);
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        match fs::remove_file(&path) {
            Ok(()) => {
                let _ = inner
                    .size
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |s| Some(s.saturating_sub(size)));
                inner.size_changed();
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}
