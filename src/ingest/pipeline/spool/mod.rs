//! The spool: the events that the HTTP handler accepted, before the worker
//! writes them to the database.
//!
//! The spool is a folder of segment files (`segment-<id>.log`). One writer
//! thread appends the records of many requests, calls `fsync` one time for
//! all of them, and then answers each request. The handler answers the SDK
//! only after this `fsync`, so an accepted event is on the disk.
//!
//! Each record is `[length: u32 LE][CRC-32: u32 LE][bytes]`. A process that
//! stops during a write can leave a part of a record at the end of a file.
//! The ingest did not answer for that record, and the reader skips it.
//!
//! The worker reads the records in order and acknowledges them after the
//! database commit. A segment file is deleted when the worker acknowledged
//! all its records. After a restart, the worker reads each segment that is
//! still on the disk. It can read again a record that it wrote before the
//! stop, and the database drops it as a duplicate (`events` is unique on
//! `project_id` and `event_id`). So no event is lost and no event is written
//! two times.
//!
//! Each project has a share of the spool (`project_max_bytes`). The spool
//! counts the bytes of the records of each project that the worker did not
//! acknowledge. A project at or over its share gets `ProjectFull`, and the
//! other projects can still write.
//!
//! The spool logs one warning line when its size reaches 80 percent of the
//! limit, and one line when the size goes below 70 percent again
//! (`SizeAlarm`).

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use tokio::sync::{oneshot, watch};

mod attempt;
mod frame;
mod reader;
mod writer;

pub use attempt::Attempt;
pub use reader::{Reader, Record};

use frame::frame_size;
use reader::{count_records, read_cursor, start_position};
use writer::{Request, Writer, panic_message};

/// The lock file of the spool folder. One process at a time can open the spool.
const LOCK_FILE: &str = "spool.lock";

/// The spool logs a warning when its size reaches this part of the limit.
const HIGH_PERCENT: u64 = 80;

/// After the warning, the spool logs a recovery line when its size goes
/// below this part of the limit. The gap stops a flood of log lines when
/// the size stays near 80 percent.
const NORMAL_PERCENT: u64 = 70;

/// Finds the crossings of the 80 percent and 70 percent marks.
#[derive(Debug, Default)]
pub struct SizeAlarm {
    high: bool,
}

impl SizeAlarm {
    /// Returns `Some(true)` when the size reaches 80 percent, `Some(false)`
    /// when it goes below 70 percent after that, and None for no crossing.
    /// `percent` is the size of the spool as a percent of the limit.
    pub fn update(&mut self, percent: u64) -> Option<bool> {
        let high = if self.high {
            percent >= NORMAL_PERCENT
        } else {
            percent >= HIGH_PERCENT
        };
        (high != self.high).then(|| {
            self.high = high;
            high
        })
    }
}

/// A place in the spool: a segment id and a byte offset in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Position {
    pub segment: u64,
    pub offset: u64,
}

struct Inner {
    dir: PathBuf,
    max_bytes: u64,
    project_max_bytes: u64,
    /// The bytes of the records of each project that the worker did not
    /// acknowledge, with the record headers.
    projects: Mutex<HashMap<i64, u64>>,
    /// The bytes of all the segment files.
    size: AtomicU64,
    /// The records on the disk that the worker did not acknowledge.
    pending: AtomicU64,
    alarm: Mutex<SizeAlarm>,
    sender: mpsc::Sender<Request>,
    /// The open lock file. The lock stays while the spool is open.
    _lock: File,
}

impl Inner {
    /// Logs one line when the size crosses the 80 percent or the 70 percent
    /// mark. Call it after each change of `size`.
    fn size_changed(&self) {
        let max = self.max_bytes;
        // The lock keeps the crossings in order. The log line comes after the lock.
        let (crossing, size, percent) = {
            let mut alarm = self.alarm.lock().unwrap_or_else(PoisonError::into_inner);
            let size = self.size.load(Ordering::Relaxed);
            let percent = size.saturating_mul(100) / max.max(1);
            (alarm.update(percent), size, percent)
        };
        match crossing {
            Some(true) => tracing::warn!(
                size,
                max,
                percent,
                "The spool reached 80 percent of its limit. At 100 percent the ingest answers 429. The worker writes the events slower than they arrive, or it waits for the database or the schema."
            ),
            Some(false) => tracing::info!(size, max, percent, "The spool is below 70 percent of its limit again."),
            None => {}
        }
    }
}

/// The write side of the spool. It is cheap to clone.
#[derive(Clone)]
pub struct Spool {
    inner: Arc<Inner>,
}

#[derive(Debug, thiserror::Error)]
pub enum SpoolError {
    #[error("the spool is full")]
    Full,
    #[error("the project has its full share of the spool")]
    ProjectFull,
    #[error("the spool write failed")]
    Io(#[from] io::Error),
    #[error("the spool writer stopped")]
    Stopped,
}

fn segment_path(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("segment-{id:020}.log"))
}

/// The ids of the segment files in the folder, in order.
fn segment_ids(dir: &Path) -> io::Result<Vec<u64>> {
    let mut ids: Vec<u64> = fs::read_dir(dir)?
        .filter_map(|entry| {
            let name = entry.ok()?.file_name();
            name.to_str()?
                .strip_prefix("segment-")?
                .strip_suffix(".log")?
                .parse()
                .ok()
        })
        .collect();
    ids.sort_unstable();
    Ok(ids)
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

fn subtract(projects: &mut HashMap<i64, u64>, project: i64, bytes: u64) {
    if let Some(used) = projects.get_mut(&project) {
        *used = used.saturating_sub(bytes);
        if *used == 0 {
            projects.remove(&project);
        }
    }
}

impl Spool {
    /// Opens the spool in `dir` and starts the writer thread. It returns the
    /// spool and the reader for the worker. `project_max_bytes` is the share
    /// of one project.
    pub fn open(dir: impl Into<PathBuf>, max_bytes: u64, project_max_bytes: u64) -> io::Result<(Spool, Reader)> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let lock = lock_dir(&dir)?;
        let (existing, start) = start_position(&dir, segment_ids(&dir)?, read_cursor(&dir))?;

        let mut size = 0;
        for id in &existing {
            size += fs::metadata(segment_path(&dir, *id))?.len();
        }
        let (pending, projects, start) = count_records(&dir, &existing, start)?;

        // The writer never appends to an old file, because its end can hold
        // a partial record.
        let first_segment = existing.last().map_or(1, |last| last + 1);
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(segment_path(&dir, first_segment))?;
        sync_dir(&dir)?;

        let (committed_tx, committed_rx) = watch::channel(Position {
            segment: first_segment,
            offset: 0,
        });
        let (sender, receiver) = mpsc::channel::<Request>();
        let inner = Arc::new(Inner {
            dir: dir.clone(),
            max_bytes,
            project_max_bytes,
            projects: Mutex::new(projects),
            size: AtomicU64::new(size),
            pending: AtomicU64::new(pending),
            alarm: Mutex::new(SizeAlarm::default()),
            sender,
            _lock: lock,
        });
        inner.size_changed();

        let writer_inner = Arc::downgrade(&inner);
        let writer_dir = dir;
        std::thread::Builder::new().name("spool-writer".into()).spawn(move || {
            let writer = Writer {
                dir: writer_dir,
                file,
                segment: first_segment,
                offset: 0,
                committed: committed_tx,
                inner: writer_inner,
                broken: false,
            };
            // Without the writer, each append gets `Stopped` and the ingest answers 503. Log the
            // panic, so the operator sees why.
            if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(|| writer.run(&receiver))) {
                tracing::error!(
                    panic = panic_message(panic.as_ref()),
                    "The spool writer stopped with a panic. The ingest answers 503 for each event until a restart."
                );
            }
        })?;

        let spool = Spool { inner };
        let reader = Reader {
            spool: spool.clone(),
            committed: committed_rx,
            position: start,
            skip_rest: false,
            acked: start,
            finished: Vec::new(),
            last_read: (start, false),
            in_flight: Vec::new(),
        };
        Ok((spool, reader))
    }

    pub fn dir(&self) -> &Path {
        &self.inner.dir
    }

    /// The bytes of all the segment files.
    pub fn size(&self) -> u64 {
        self.inner.size.load(Ordering::Relaxed)
    }

    pub fn max_bytes(&self) -> u64 {
        self.inner.max_bytes
    }

    /// True when the spool is at its limit. The handler answers 429.
    pub fn is_full(&self) -> bool {
        self.size() >= self.inner.max_bytes
    }

    /// True after the size reached 80 percent of the limit, until it goes
    /// below 70 percent.
    #[cfg(test)]
    fn is_high(&self) -> bool {
        self.inner.alarm.lock().unwrap_or_else(PoisonError::into_inner).high
    }

    /// The records that the worker did not acknowledge.
    pub fn pending(&self) -> u64 {
        self.inner.pending.load(Ordering::Relaxed)
    }

    /// The bytes of the records of a project that the worker did not
    /// acknowledge.
    pub fn project_bytes(&self, project: i64) -> u64 {
        self.projects().get(&project).copied().unwrap_or(0)
    }

    fn projects(&self) -> std::sync::MutexGuard<'_, HashMap<i64, u64>> {
        self.inner.projects.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Checks that the spool and the share of the project have room, with no write. The handlers
    /// call it before they read or decode a body, so a full spool costs no decode. `append` checks
    /// again.
    pub fn room(&self, project: i64) -> Result<(), SpoolError> {
        if self.is_full() {
            return Err(SpoolError::Full);
        }
        if self.project_bytes(project) >= self.inner.project_max_bytes {
            return Err(SpoolError::ProjectFull);
        }
        Ok(())
    }

    /// Writes the records of one project and waits for the `fsync`.
    pub async fn append(&self, project: i64, records: Vec<Vec<u8>>) -> Result<(), SpoolError> {
        if self.is_full() {
            return Err(SpoolError::Full);
        }
        let bytes: u64 = records.iter().map(|record| frame_size(record)).sum();
        {
            // As for the full spool, the check comes before the write. So
            // one request can go a little over the share.
            let mut projects = self.projects();
            let used = projects.entry(project).or_insert(0);
            if *used >= self.inner.project_max_bytes {
                return Err(SpoolError::ProjectFull);
            }
            *used += bytes;
        }
        let (done, wait) = oneshot::channel();
        let request = Request {
            records,
            project,
            bytes,
            done,
        };
        if self.inner.sender.send(request).is_err() {
            subtract(&mut self.projects(), project, bytes);
            return Err(SpoolError::Stopped);
        }
        // From here the writer owns the share: a failed write gives it back, and the ack of the
        // worker gives back the share of a written record. So a handler that stops waiting here
        // leaves no share behind.
        wait.await.map_err(|_| SpoolError::Stopped)??;
        Ok(())
    }
}

/// Takes the lock of the spool folder. Two processes that write and delete the same segment
/// files lose events, so the second process gets an error of the kind `WouldBlock`.
fn lock_dir(dir: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "another process uses the spool folder",
        )),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests;
