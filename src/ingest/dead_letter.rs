//! The dead-letter folder: `dead-letter/` in the spool folder.
//!
//! The worker moves a record to this folder when the database returns an
//! unknown error for it many times, when a write of it alone does not end in
//! time many times, or when the process stops each time that the worker reads
//! it. The file holds the spool record with
//! no change: the meta line, a newline, and the event. An operator can
//! read the file and send the event again.
//!
//! The folder has a size limit. After each write, the oldest files are
//! removed until the folder is at or below the limit. The newest file
//! always stays.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

/// The name of the folder in the spool folder.
pub const DIR_NAME: &str = "dead-letter";
/// The size limit of the folder.
pub const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024;
const EXTENSION: &str = "record";

#[derive(Clone)]
pub struct DeadLetter {
    dir: PathBuf,
    max_bytes: u64,
}

impl DeadLetter {
    /// The dead-letter folder of a spool folder.
    pub fn new(spool_dir: &Path, max_bytes: u64) -> Self {
        Self {
            dir: spool_dir.join(DIR_NAME),
            max_bytes,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The number of records in the folder.
    pub fn count(&self) -> usize {
        fs::read_dir(&self.dir).map_or(0, |entries| {
            entries.flatten().filter(|entry| is_record(&entry.path())).count()
        })
    }

    /// Writes one record to a new file and removes the oldest files over
    /// the limit. The name starts with the time, so the order of the names
    /// is the order of the writes.
    pub fn write(&self, now: &DateTime<Utc>, event_id: &str, record: &[u8]) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let id: String = event_id
            .chars()
            .filter(|c| c.is_ascii_hexdigit() || *c == '-')
            .take(36)
            .collect();
        let micros = now.timestamp_micros().max(0);
        let path = self.dir.join(format!("{micros:020}-{id}.{EXTENSION}"));
        if let Err(error) = fs::write(&path, record) {
            // A full disk leaves a part of the record. Nobody can send that part again.
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        // The record is on the disk. A prune error must not make the worker write it again.
        if let Err(error) = self.prune() {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                dir = %self.dir.display(),
                "The dead-letter folder cannot remove its oldest files. It can grow over its limit."
            );
        }
        Ok(path)
    }

    /// Removes the oldest files until the folder is at or below the limit.
    fn prune(&self) -> io::Result<()> {
        let mut files: Vec<(PathBuf, u64)> = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if !is_record(&path) {
                continue;
            }
            files.push((path, entry.metadata()?.len()));
        }
        files.sort();
        let mut total: u64 = files.iter().map(|(_, size)| size).sum();
        let keep_newest = files.len().saturating_sub(1);
        let mut removed = 0_usize;
        let mut result = Ok(());
        for (path, size) in files.into_iter().take(keep_newest) {
            if total <= self.max_bytes {
                break;
            }
            match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
            total -= size;
        }
        if removed > 0 {
            tracing::warn!(
                removed,
                dir = %self.dir.display(),
                max_bytes = self.max_bytes,
                "The dead-letter folder was over its limit. The worker deleted the oldest files, and these events are lost."
            );
        }
        result
    }
}

fn is_record(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some(EXTENSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_oldest_files_go_first() {
        let spool = tempfile::tempdir().unwrap();
        let dead = DeadLetter::new(spool.path(), 25);
        let t0 = Utc.timestamp_opt(1_796_983_200, 0).unwrap();
        let ids = [
            "00000000-0000-4000-8000-000000000001",
            "00000000-0000-4000-8000-000000000002",
            "00000000-0000-4000-8000-000000000003",
        ];
        for (n, id) in ids.iter().enumerate() {
            let at = t0 + chrono::Duration::seconds(n as i64);
            dead.write(&at, id, &[b'x'; 10]).unwrap();
        }
        // 3 files of 10 bytes and a limit of 25: the first file goes.
        let names = names(dead.dir());
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(dead.count(), 2);
        assert!(names[0].ends_with("0002.record"), "{names:?}");
        assert!(names[1].ends_with("0003.record"), "{names:?}");
    }

    #[test]
    fn a_prune_error_does_not_fail_the_write() {
        let spool = tempfile::tempdir().unwrap();
        let dead = DeadLetter::new(spool.path(), 5);
        // A folder with the name of the oldest record: the prune cannot remove it as a file.
        fs::create_dir_all(dead.dir().join(format!("{:020}-a.record", 0))).unwrap();
        let t0 = Utc.timestamp_opt(1_796_983_200, 0).unwrap();
        let path = dead
            .write(&t0, "00000000-0000-4000-8000-000000000001", &[b'x'; 10])
            .unwrap();
        assert_eq!(fs::read(path).unwrap(), vec![b'x'; 10]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_leaves_no_cut_file() {
        let spool = tempfile::tempdir().unwrap();
        let dead = DeadLetter::new(spool.path(), 100);
        let t0 = Utc.timestamp_opt(1_796_983_200, 0).unwrap();
        let id = "00000000-0000-4000-8000-000000000001";
        // `/dev/full` opens, and each write to it fails as on a full disk.
        fs::create_dir_all(dead.dir()).unwrap();
        let path = dead.dir().join(format!("{:020}-{id}.record", t0.timestamp_micros()));
        std::os::unix::fs::symlink("/dev/full", &path).unwrap();

        let error = dead.write(&t0, id, &[b'x'; 10]).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert_eq!(dead.count(), 0, "{:?}", names(dead.dir()));
    }

    #[test]
    fn the_newest_file_stays_when_it_is_over_the_limit() {
        let spool = tempfile::tempdir().unwrap();
        let dead = DeadLetter::new(spool.path(), 5);
        let t0 = Utc.timestamp_opt(1_796_983_200, 0).unwrap();
        let path = dead.write(&t0, "../../etc/passwd", &[b'x'; 10]).unwrap();
        assert!(path.starts_with(dead.dir()), "{path:?}");
        assert_eq!(names(dead.dir()).len(), 1);
        assert_eq!(fs::read(path).unwrap(), vec![b'x'; 10]);
    }
}
