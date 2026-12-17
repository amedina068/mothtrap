//! The writer thread: it appends the records of many requests with one `fsync`.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{PoisonError, Weak, mpsc};

use tokio::sync::{oneshot, watch};

use super::frame::frame;
use super::{Inner, Position, segment_path, subtract, sync_dir};

/// A writer starts a new segment when the current one is larger.
const SEGMENT_BYTES: u64 = 8 * 1024 * 1024;

/// The maximum records of one `fsync`.
const MAX_GROUP: usize = 2048;

/// The records of one HTTP request. The writer puts them in one `fsync` group.
pub(super) struct Request {
    pub(super) records: Vec<Vec<u8>>,
    /// The project of the records, and their bytes in its share of the spool.
    pub(super) project: i64,
    pub(super) bytes: u64,
    pub(super) done: oneshot::Sender<io::Result<()>>,
}

/// The text of a panic payload.
pub(super) fn panic_message(panic: &(dyn std::any::Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("a panic with no message")
}

pub(super) struct Writer {
    pub(super) dir: PathBuf,
    pub(super) file: File,
    pub(super) segment: u64,
    pub(super) offset: u64,
    pub(super) committed: watch::Sender<Position>,
    pub(super) inner: Weak<Inner>,
    /// True when the current file can have bytes of a failed write after `offset`, and no new
    /// file could start. The writer then writes nothing, because the file is in append mode and
    /// a new record would follow the bad bytes. Each new group tries to start a new file.
    pub(super) broken: bool,
}

impl Writer {
    pub(super) fn run(mut self, receiver: &mpsc::Receiver<Request>) {
        let mut buffer = Vec::new();
        while let Ok(first) = receiver.recv() {
            let mut group = vec![first];
            while group.len() < MAX_GROUP {
                match receiver.try_recv() {
                    Ok(request) => group.push(request),
                    Err(_) => break,
                }
            }
            self.write_group(group, &mut buffer);
            if self.offset >= SEGMENT_BYTES {
                self.roll();
            }
        }
    }

    /// Writes the records of one group with one `fsync`, and answers each request.
    pub(super) fn write_group(&mut self, group: Vec<Request>, buffer: &mut Vec<u8>) {
        if self.broken && !self.roll() {
            let error = io::Error::other("the spool cannot start a new segment file after a failed write");
            self.refuse(group, &error);
            return;
        }
        buffer.clear();
        let mut records = 0;
        for request in &group {
            for record in &request.records {
                frame(buffer, record);
            }
            records += request.records.len() as u64;
        }

        match self.file.write_all(buffer).and_then(|()| self.file.sync_data()) {
            Ok(()) => {
                self.offset += buffer.len() as u64;
                if let Some(inner) = self.inner.upgrade() {
                    inner.size.fetch_add(buffer.len() as u64, Ordering::Relaxed);
                    inner.pending.fetch_add(records, Ordering::Relaxed);
                    inner.size_changed();
                }
                self.committed.send_replace(Position {
                    segment: self.segment,
                    offset: self.offset,
                });
                for request in group {
                    let _ = request.done.send(Ok(()));
                }
            }
            Err(error) => {
                tracing::error!(%error, "The spool write failed. The ingest answers 503 for these events.");
                // Remove the partial records, so the next write starts
                // at a record boundary.
                if let Err(error) = self.file.set_len(self.offset) {
                    // The bad bytes stay at the end of this file. The reader stops at them
                    // in a sealed file, so the next records go to a new file.
                    tracing::error!(
                        %error,
                        "The spool cannot remove the partial records. It starts a new segment file."
                    );
                    self.broken = !self.roll();
                }
                self.refuse(group, &error);
            }
        }
    }

    /// Answers each request of a group that is not on the disk with an error, and gives back
    /// the share of the spool of its project.
    fn refuse(&self, group: Vec<Request>, error: &io::Error) {
        if let Some(inner) = self.inner.upgrade() {
            let mut projects = inner.projects.lock().unwrap_or_else(PoisonError::into_inner);
            for request in &group {
                subtract(&mut projects, request.project, request.bytes);
            }
        }
        for request in group {
            let _ = request.done.send(Err(io::Error::new(error.kind(), error.to_string())));
        }
    }

    /// Starts the next segment file. Returns false when the new file cannot start.
    fn roll(&mut self) -> bool {
        let next = self.segment + 1;
        let opened = OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(segment_path(&self.dir, next))
            .and_then(|file| sync_dir(&self.dir).map(|()| file));
        match opened {
            Ok(file) => {
                self.file = file;
                self.segment = next;
                self.offset = 0;
                self.committed.send_replace(Position {
                    segment: next,
                    offset: 0,
                });
                self.broken = false;
                true
            }
            Err(error) => {
                if !self.broken {
                    tracing::error!(%error, "The spool cannot start a new segment file.");
                }
                false
            }
        }
    }
}
