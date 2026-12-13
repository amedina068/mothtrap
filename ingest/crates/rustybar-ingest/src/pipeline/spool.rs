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
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak, mpsc};

use tokio::sync::{oneshot, watch};

/// A writer starts a new segment when the current one is larger.
const SEGMENT_BYTES: u64 = 8 * 1024 * 1024;
/// The maximum records of one `fsync`.
const MAX_GROUP: usize = 2048;
/// The maximum bytes that the reader reads in one call. A record is much
/// smaller (one event is at most 1 MiB).
const MAX_READ_BYTES: u64 = 8 * 1024 * 1024;
const HEADER_BYTES: usize = 8;
/// The name of the file that keeps the read position.
const CURSOR_FILE: &str = "cursor";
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

struct Request {
    bytes: Vec<u8>,
    done: oneshot::Sender<io::Result<()>>,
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
}

impl Inner {
    /// Logs one line when the size crosses the 80 percent or the 70 percent
    /// mark. Call it after each change of `size`.
    fn size_changed(&self) {
        let mut alarm = self.alarm.lock().unwrap_or_else(PoisonError::into_inner);
        let size = self.size.load(Ordering::Relaxed);
        let max = self.max_bytes;
        let percent = size.saturating_mul(100) / max.max(1);
        match alarm.update(percent) {
            Some(true) => tracing::warn!(
                size,
                max,
                "The spool is at {percent} percent of its limit. At 100 percent the ingest answers 429. The worker writes the events slower than they arrive, or it waits for the database or the schema."
            ),
            Some(false) => tracing::info!(
                size,
                max,
                "The spool is below {NORMAL_PERCENT} percent of its limit again ({percent} percent)."
            ),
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
    #[error("the spool write failed: {0}")]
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

/// The bytes of one record in a segment file.
fn frame_size(bytes: &[u8]) -> u64 {
    (HEADER_BYTES + bytes.len()) as u64
}

/// The project id in the meta line of a record (`worker::Meta`).
fn record_project(bytes: &[u8]) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct ProjectId {
        project_id: i64,
    }
    let line = bytes.split(|b| *b == b'\n').next()?;
    serde_json::from_slice::<ProjectId>(line)
        .ok()
        .map(|meta| meta.project_id)
}

fn subtract(projects: &mut HashMap<i64, u64>, project: i64, bytes: u64) {
    if let Some(used) = projects.get_mut(&project) {
        *used = used.saturating_sub(bytes);
        if *used == 0 {
            projects.remove(&project);
        }
    }
}

/// Encodes one record.
fn frame(buffer: &mut Vec<u8>, bytes: &[u8]) {
    let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    buffer.extend_from_slice(&length.to_le_bytes());
    buffer.extend_from_slice(&crc32fast::hash(bytes).to_le_bytes());
    buffer.extend_from_slice(bytes);
}

/// The complete and valid records at the start of a buffer, with the offset
/// after each one. `start` is the file offset of the buffer.
fn parse_frames(buffer: &[u8], start: u64) -> Vec<(u64, Vec<u8>)> {
    let mut records = Vec::new();
    let mut at = 0;
    while let Some((header, _)) = buffer[at..].split_first_chunk::<HEADER_BYTES>() {
        let [l0, l1, l2, l3, c0, c1, c2, c3] = *header;
        let length = u32::from_le_bytes([l0, l1, l2, l3]) as usize;
        let crc = u32::from_le_bytes([c0, c1, c2, c3]);
        let end = at + HEADER_BYTES + length;
        if end > buffer.len() {
            break;
        }
        let bytes = &buffer[at + HEADER_BYTES..end];
        if crc32fast::hash(bytes) != crc {
            break;
        }
        records.push((start + end as u64, bytes.to_vec()));
        at = end;
    }
    records
}

impl Spool {
    /// Opens the spool in `dir` and starts the writer thread. It returns the
    /// spool and the reader for the worker. `project_max_bytes` is the share
    /// of one project.
    pub fn open(
        dir: impl Into<PathBuf>,
        max_bytes: u64,
        project_max_bytes: u64,
    ) -> io::Result<(Spool, Reader)> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let existing = segment_ids(&dir)?;

        let mut size = 0;
        for id in &existing {
            size += fs::metadata(segment_path(&dir, *id))?.len();
        }
        let start = read_cursor(&dir)
            .filter(|cursor| existing.contains(&cursor.segment))
            .unwrap_or(Position {
                segment: existing.first().copied().unwrap_or(1),
                offset: 0,
            });
        let (pending, projects) = count_records(&dir, &existing, start)?;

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
        });
        inner.size_changed();

        let writer_inner = Arc::downgrade(&inner);
        let writer_dir = dir.clone();
        std::thread::Builder::new()
            .name("spool-writer".into())
            .spawn(move || {
                Writer {
                    dir: writer_dir,
                    file,
                    segment: first_segment,
                    offset: 0,
                    committed: committed_tx,
                    inner: writer_inner,
                }
                .run(&receiver);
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
        self.inner
            .alarm
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .high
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
        self.inner
            .projects
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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
        let result = self.send(records).await;
        if result.is_err() {
            subtract(&mut self.projects(), project, bytes);
        }
        result
    }

    async fn send(&self, records: Vec<Vec<u8>>) -> Result<(), SpoolError> {
        let mut waits = Vec::with_capacity(records.len());
        for bytes in records {
            let (done, wait) = oneshot::channel();
            self.inner
                .sender
                .send(Request { bytes, done })
                .map_err(|_| SpoolError::Stopped)?;
            waits.push(wait);
        }
        for wait in waits {
            wait.await.map_err(|_| SpoolError::Stopped)??;
        }
        Ok(())
    }
}

struct Writer {
    dir: PathBuf,
    file: File,
    segment: u64,
    offset: u64,
    committed: watch::Sender<Position>,
    inner: Weak<Inner>,
}

impl Writer {
    fn run(mut self, receiver: &mpsc::Receiver<Request>) {
        let mut buffer = Vec::new();
        while let Ok(first) = receiver.recv() {
            let mut group = vec![first];
            while group.len() < MAX_GROUP {
                match receiver.try_recv() {
                    Ok(request) => group.push(request),
                    Err(_) => break,
                }
            }
            buffer.clear();
            for request in &group {
                frame(&mut buffer, &request.bytes);
            }

            match self
                .file
                .write_all(&buffer)
                .and_then(|()| self.file.sync_data())
            {
                Ok(()) => {
                    self.offset += buffer.len() as u64;
                    if let Some(inner) = self.inner.upgrade() {
                        inner.size.fetch_add(buffer.len() as u64, Ordering::Relaxed);
                        inner
                            .pending
                            .fetch_add(group.len() as u64, Ordering::Relaxed);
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
                    let _ = self.file.set_len(self.offset);
                    for request in group {
                        let _ = request
                            .done
                            .send(Err(io::Error::new(error.kind(), error.to_string())));
                    }
                }
            }

            if self.offset >= SEGMENT_BYTES {
                self.roll();
            }
        }
    }

    fn roll(&mut self) {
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
            }
            Err(error) => {
                tracing::error!(%error, "The spool cannot start a new segment file. It writes to the current file.");
            }
        }
    }
}

fn read_cursor(dir: &Path) -> Option<Position> {
    let text = fs::read_to_string(dir.join(CURSOR_FILE)).ok()?;
    let (segment, offset) = text.trim().split_once(' ')?;
    Some(Position {
        segment: segment.parse().ok()?,
        offset: offset.parse().ok()?,
    })
}

/// The records after `start`, and their bytes for each project.
fn count_records(dir: &Path, ids: &[u64], start: Position) -> io::Result<(u64, HashMap<i64, u64>)> {
    let mut count = 0;
    let mut projects = HashMap::new();
    for id in ids.iter().filter(|id| **id >= start.segment) {
        let bytes = fs::read(segment_path(dir, *id))?;
        let from = if *id == start.segment {
            usize::try_from(start.offset).map_or(bytes.len(), |offset| offset.min(bytes.len()))
        } else {
            0
        };
        for (_, record) in parse_frames(&bytes[from..], 0) {
            count += 1;
            if let Some(project) = record_project(&record) {
                *projects.entry(project).or_insert(0) += frame_size(&record);
            }
        }
    }
    Ok((count, projects))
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
    spool: Spool,
    committed: watch::Receiver<Position>,
    /// The position of the next record.
    position: Position,
    /// True when the rest of the current segment is damaged.
    skip_rest: bool,
    acked: Position,
    /// The sealed segments that the reader passed, with the end of their
    /// last record. A segment is deleted when the worker acknowledged it.
    finished: Vec<Position>,
    /// The position and the skip flag at the start of the last read.
    last_read: (Position, bool),
    /// The records that the reader returned and the worker did not
    /// acknowledge: the end of each record, its project, and its bytes.
    in_flight: Vec<(Position, i64, u64)>,
}

impl Reader {
    /// Reads at most `max` records. It does not wait. An empty result means
    /// that the worker read all the committed records.
    pub fn read(&mut self, max: usize) -> io::Result<Vec<Record>> {
        self.last_read = (self.position, self.skip_rest);
        let mut records = Vec::new();
        while records.len() < max {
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
                let frames = parse_frames(&buffer, self.position.offset);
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
                    if records.len() >= max {
                        break;
                    }
                    self.position.offset = frame_end;
                    if let Some(project) = record_project(&bytes) {
                        self.in_flight
                            .push((self.position, project, frame_size(&bytes)));
                    }
                    records.push(Record {
                        end: self.position,
                        bytes,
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
        self.in_flight
            .retain(|(record_end, _, _)| *record_end <= end);
    }

    /// Waits until the writer commits new records, or until the timeout.
    pub async fn wait(&mut self, timeout: std::time::Duration) {
        let _ = tokio::time::timeout(timeout, self.committed.changed()).await;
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
        fs::write(
            inner.dir.join(CURSOR_FILE),
            format!("{} {}", self.acked.segment, self.acked.offset),
        )
    }

    fn delete_finished(&mut self) -> io::Result<()> {
        let acked = self.acked;
        let inner = &self.spool.inner;
        let mut keep = Vec::new();
        for done in self.finished.drain(..) {
            // `done.offset` is the end of the last record of the segment, or
            // 0 for a segment with no record.
            if done.offset == 0 || acked >= done {
                let path = segment_path(&inner.dir, done.segment);
                let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                match fs::remove_file(&path) {
                    Ok(()) => {
                        let _ = inner
                            .size
                            .try_update(Ordering::Relaxed, Ordering::Relaxed, |s| {
                                Some(s.saturating_sub(size))
                            });
                        inner.size_changed();
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            } else {
                keep.push(done);
            }
        }
        self.finished = keep;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(reader: &mut Reader) -> Vec<Vec<u8>> {
        let read = reader.read(1000).unwrap();
        if let Some(last) = read.last() {
            reader.ack(last.end, read.len() as u64).unwrap();
        }
        read.into_iter().map(|r| r.bytes).collect()
    }

    #[tokio::test]
    async fn records_come_back_in_order_and_files_go_away() {
        let dir = tempfile::tempdir().unwrap();
        let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();

        spool
            .append(1, vec![b"one".to_vec(), b"two".to_vec()])
            .await
            .unwrap();
        assert_eq!(spool.pending(), 2);
        assert_eq!(records(&mut reader), vec![b"one".to_vec(), b"two".to_vec()]);
        assert_eq!(spool.pending(), 0);
        assert!(records(&mut reader).is_empty());
    }

    #[tokio::test]
    async fn a_restart_reads_the_records_that_were_not_acknowledged() {
        let dir = tempfile::tempdir().unwrap();
        {
            let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
            spool
                .append(1, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()])
                .await
                .unwrap();
            // The worker reads and acknowledges one record, then the
            // process stops.
            let first = reader.read(1).unwrap();
            reader.ack(first[0].end, 1).unwrap();
        }

        let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        assert_eq!(spool.pending(), 2);
        assert_eq!(records(&mut reader), vec![b"b".to_vec(), b"c".to_vec()]);

        // New records go to a new segment. The old segment is deleted.
        spool.append(1, vec![b"d".to_vec()]).await.unwrap();
        assert_eq!(records(&mut reader), vec![b"d".to_vec()]);
        assert_eq!(segment_ids(dir.path()).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_partial_record_at_the_end_of_a_file_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        {
            let (spool, _reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
            spool.append(1, vec![b"whole".to_vec()]).await.unwrap();
        }
        // A crash during a write leaves half of a record.
        let path = segment_path(dir.path(), 1);
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&[200, 0, 0, 0, 1, 2]).unwrap();
        drop(file);

        let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        assert_eq!(records(&mut reader), vec![b"whole".to_vec()]);
        spool.append(1, vec![b"next".to_vec()]).await.unwrap();
        assert_eq!(records(&mut reader), vec![b"next".to_vec()]);
        assert!(!path.exists(), "the old segment is deleted");
    }

    #[tokio::test]
    async fn rewind_returns_the_same_records() {
        let dir = tempfile::tempdir().unwrap();
        let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        spool
            .append(1, vec![b"x".to_vec(), b"y".to_vec()])
            .await
            .unwrap();
        assert_eq!(reader.read(10).unwrap().len(), 2);
        reader.rewind();
        assert_eq!(records(&mut reader), vec![b"x".to_vec(), b"y".to_vec()]);
    }

    #[tokio::test]
    async fn rewind_to_starts_after_the_acknowledged_records() {
        let dir = tempfile::tempdir().unwrap();
        let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        spool
            .append(1, vec![b"x".to_vec(), b"y".to_vec(), b"z".to_vec()])
            .await
            .unwrap();
        let read = reader.read(10).unwrap();
        assert_eq!(read.len(), 3);
        // The worker wrote "x" and could not write "y".
        reader.ack(read[0].end, 1).unwrap();
        reader.rewind_to(read[0].end);
        assert_eq!(spool.pending(), 2);
        assert_eq!(records(&mut reader), vec![b"y".to_vec(), b"z".to_vec()]);
        assert_eq!(spool.pending(), 0);
    }

    fn project_record(project: i64) -> Vec<u8> {
        format!("{{\"project_id\":{project}}}\n{}", "x".repeat(100)).into_bytes()
    }

    #[tokio::test]
    async fn each_project_has_a_share_of_the_spool() {
        let dir = tempfile::tempdir().unwrap();
        let frame = (project_record(7).len() + HEADER_BYTES) as u64;
        {
            let (spool, mut reader) = Spool::open(dir.path(), 1000, 3 * frame).unwrap();
            spool.append(7, vec![project_record(7); 3]).await.unwrap();
            assert_eq!(spool.project_bytes(7), 3 * frame);
            assert!(matches!(
                spool.append(7, vec![project_record(7)]).await,
                Err(SpoolError::ProjectFull)
            ));
            // Another project has its own share.
            spool.append(8, vec![project_record(8)]).await.unwrap();

            // The ack of the worker gives the share back.
            let read = reader.read(1).unwrap();
            reader.ack(read[0].end, 1).unwrap();
            assert_eq!(spool.project_bytes(7), 2 * frame);
        }

        // A restart counts the records that the worker did not acknowledge.
        let (spool, mut reader) = Spool::open(dir.path(), 1000, 3 * frame).unwrap();
        assert_eq!(spool.project_bytes(7), 2 * frame);
        assert_eq!(spool.project_bytes(8), frame);
        let read = reader.read(10).unwrap();
        reader.rewind();
        let again = reader.read(10).unwrap();
        assert_eq!(read.len(), again.len());
        reader.ack(again[2].end, 3).unwrap();
        assert_eq!(spool.project_bytes(7), 0);
        assert_eq!(spool.project_bytes(8), 0);
    }

    #[test]
    fn the_size_alarm_fires_one_time_for_each_crossing() {
        let mut alarm = SizeAlarm::default();
        let changes: Vec<Option<bool>> = [79, 80, 81, 80, 81, 75, 70, 69, 81, 82]
            .iter()
            .map(|percent| alarm.update(*percent))
            .collect();
        let (high, normal) = (Some(true), Some(false));
        assert_eq!(
            changes,
            [None, high, None, None, None, None, None, normal, high, None]
        );
    }

    #[tokio::test]
    async fn the_spool_marks_81_percent_as_high() {
        let dir = tempfile::tempdir().unwrap();
        let (spool, _reader) = Spool::open(dir.path(), 1000, 1 << 30).unwrap();
        // 792 bytes with the record header: 79 percent.
        spool.append(1, vec![vec![0; 784]]).await.unwrap();
        assert!(!spool.is_high());
        // 810 bytes: 81 percent.
        spool.append(1, vec![vec![0; 10]]).await.unwrap();
        assert!(spool.is_high());
    }

    #[tokio::test]
    async fn a_full_spool_refuses_records() {
        let dir = tempfile::tempdir().unwrap();
        let (spool, _reader) = Spool::open(dir.path(), 10, 1 << 30).unwrap();
        spool.append(1, vec![vec![0; 20]]).await.unwrap();
        assert!(spool.is_full());
        assert!(matches!(
            spool.append(1, vec![b"x".to_vec()]).await,
            Err(SpoolError::Full)
        ));
    }
}
