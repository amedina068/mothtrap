//! A value that the app reads from a file on each request, kept in memory until the file changes.
//!
//! Each web page read `public/hot` and the font manifest, and the font CSS, from the disk. In
//! production these files never change, and in development they change only when Vite starts,
//! stops or builds. The cache reads the file again only when its modification time or its size
//! changes. A missing file is a state too: the cache keeps that state until the file appears.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

/// The state of a file: its modification time and its size, or `None` for a missing file.
type Stamp = Option<(SystemTime, u64)>;

/// One cached value for one file.
#[derive(Debug)]
pub struct FileCache<T> {
    entry: Mutex<Option<(PathBuf, Stamp, T)>>,
}

impl<T: Clone> FileCache<T> {
    pub const fn new() -> Self {
        Self {
            entry: Mutex::new(None),
        }
    }

    /// The value of `load` for the file at `path`. `load` runs again only when the path, the
    /// modification time or the size of the file changes.
    pub fn get(&self, path: &Path, load: impl FnOnce() -> T) -> T {
        let stamp = stamp(path);
        let mut entry = self.entry.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some((cached_path, cached_stamp, value)) = entry.as_ref()
            && cached_path == path
            && *cached_stamp == stamp
        {
            return value.clone();
        }

        let value = load();
        *entry = Some((path.to_path_buf(), stamp, value.clone()));

        value
    }
}

impl<T: Clone> Default for FileCache<T> {
    fn default() -> Self {
        Self::new()
    }
}

fn stamp(path: &Path) -> Stamp {
    let metadata = std::fs::metadata(path).ok()?;

    Some((metadata.modified().ok()?, metadata.len()))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::FileCache;

    #[test]
    fn the_value_loads_again_only_when_the_file_changes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("hot");
        let cache: FileCache<Option<String>> = FileCache::new();
        let loads = Cell::new(0);
        let read = || {
            loads.set(loads.get() + 1);
            std::fs::read_to_string(&path).ok()
        };

        assert_eq!(cache.get(&path, read), None);
        assert_eq!(cache.get(&path, read), None);
        assert_eq!(loads.get(), 1);

        std::fs::write(&path, "http://[::1]:5173").unwrap();
        assert_eq!(cache.get(&path, read).as_deref(), Some("http://[::1]:5173"));
        assert_eq!(cache.get(&path, read).as_deref(), Some("http://[::1]:5173"));
        assert_eq!(loads.get(), 2);

        std::fs::remove_file(&path).unwrap();
        assert_eq!(cache.get(&path, read), None);
        assert_eq!(loads.get(), 3);
    }
}
