//! The source maps of a project: the name rules of an upload, the header of a map, and the files on
//! disk.
//!
//! The content of a map is in `MOTHTRAP_SOURCE_MAP_DIR` (default `storage/app/source-maps`), at
//! `<folder>/<project id>/<sha256>.map`. The name of an upload is never part of a path, so a name
//! cannot point outside the folder. Two rows with the same content share one file.

use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::IgnoredAny;
use sha2::{Digest, Sha256};

use crate::config::mothtrap::Mothtrap;
use crate::models::ProjectId;

/// The largest upload request: 50 MiB.
pub const MAX_REQUEST_BYTES: usize = 50 * 1024 * 1024;

/// The longest name of a map, in bytes.
pub const MAX_NAME_BYTES: usize = 1024;

/// The prefix of a name when the upload gives none: the root of each host.
pub const DEFAULT_URL_PREFIX: &str = "~/";

/// The extension of a file on disk.
const EXTENSION: &str = "map";

/// The folder of all the maps.
pub fn folder() -> PathBuf {
    laravel::config().section::<Mothtrap>().source_map_path()
}

/// The folder of the maps of one project.
pub fn project_folder(project_id: ProjectId) -> PathBuf {
    folder().join(project_id.get().to_string())
}

/// The file of one map content.
pub fn file_path(project_id: ProjectId, sha256: &str) -> PathBuf {
    project_folder(project_id).join(format!("{sha256}.{EXTENSION}"))
}

/// The most bytes of maps that one project can hold.
pub fn project_limit_bytes() -> u64 {
    laravel::config()
        .section::<Mothtrap>()
        .source_map_project_mb
        .saturating_mul(1024 * 1024)
}

/// The SHA-256 of the content, as lowercase hex.
pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The text of the error for a name that is not safe.
pub const BAD_NAME: &str = "Use a name that is relative or starts with ~/, http://, https:// or app://, with no \"..\" segment, no backslash and no control character, and at most 1024 bytes.";

/// The name of an uploaded map: the prefix, then the file name of the part.
///
/// # Errors
///
/// Returns the text of the validation error when the name is not safe.
pub fn name(url_prefix: &str, file_name: &str) -> Result<String, &'static str> {
    let prefix = if url_prefix.is_empty() || url_prefix.ends_with('/') {
        url_prefix.to_owned()
    } else {
        format!("{url_prefix}/")
    };
    let name = format!("{prefix}{file_name}");
    check_name(&name)?;

    Ok(name)
}

fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES || name.contains('\\') || name.chars().any(char::is_control) {
        return Err(BAD_NAME);
    }
    let path = path_of(name).ok_or(BAD_NAME)?;
    if path.is_empty()
        || path
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err(BAD_NAME);
    }

    Ok(())
}

/// The path part of a name, after `~/` or the origin of a URL. A name with another scheme, or an
/// absolute path, gives `None`.
fn path_of(name: &str) -> Option<&str> {
    if let Some(path) = name.strip_prefix("~/") {
        return Some(path);
    }
    for scheme in ["http://", "https://", "app://"] {
        if let Some(rest) = name.strip_prefix(scheme) {
            let slash = rest.find('/')?;
            return (slash > 0 || scheme == "app://").then(|| &rest[slash + 1..]);
        }
    }
    if name.contains("://") || name.starts_with('/') {
        return None;
    }

    Some(name)
}

/// The name of the minified file that a map serves. A name that ends with `.map` loses the suffix.
/// Else the `file` key of the map names a file in the folder of the map. Else the name itself.
pub fn source_file(name: &str, map_file: Option<&str>) -> String {
    if let Some(stem) = name.strip_suffix(".map") {
        return stem.to_owned();
    }
    let file = map_file.and_then(|file| file.rsplit('/').next()).filter(|file| {
        !file.is_empty() && *file != "." && *file != ".." && !file.contains('\\') && !file.chars().any(char::is_control)
    });
    match (file, name.rsplit_once('/')) {
        (Some(file), Some((folder, _))) => format!("{folder}/{file}"),
        (Some(file), None) => file.to_owned(),
        (None, _) => name.to_owned(),
    }
}

/// The keys of a map that the upload reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapHeader {
    /// The `debugId` (or `debug_id`) of the map, as a lowercase UUID with hyphens.
    pub debug_id: Option<String>,
    /// The `file` key: the name of the minified file.
    pub file: Option<String>,
}

/// The text of the error for a file that is not a source map.
pub const NOT_A_SOURCE_MAP: &str = "The file is not a source map of version 3.";

/// The text of the error for a debug id that is not a UUID.
pub const BAD_DEBUG_ID: &str = "The debugId of the map is not a UUID.";

#[derive(Deserialize)]
struct RawHeader {
    version: Option<u8>,
    file: Option<String>,
    #[serde(rename = "debugId")]
    debug_id_camel: Option<String>,
    debug_id: Option<String>,
    mappings: Option<IgnoredAny>,
    sections: Option<IgnoredAny>,
}

/// Reads the header of a map. The map must be a JSON object with `version: 3` and `mappings` or
/// `sections`. The parser skips the other keys, so a large map costs little memory.
///
/// # Errors
///
/// Returns the text of the validation error.
pub fn read_header(bytes: &[u8]) -> Result<MapHeader, &'static str> {
    let bytes = bytes.strip_prefix(b")]}'".as_slice()).unwrap_or(bytes);
    let raw: RawHeader = serde_json::from_slice(bytes).map_err(|_| NOT_A_SOURCE_MAP)?;
    if raw.version != Some(3) || (raw.mappings.is_none() && raw.sections.is_none()) {
        return Err(NOT_A_SOURCE_MAP);
    }
    let debug_id = match raw.debug_id_camel.or(raw.debug_id) {
        Some(text) => Some(debug_id(&text).ok_or(BAD_DEBUG_ID)?),
        None => None,
    };

    Ok(MapHeader {
        debug_id,
        file: raw.file,
    })
}

/// A debug id as a lowercase UUID with hyphens. The value can have no hyphens, or an appendix
/// after the UUID, as in the Sentry format.
pub fn debug_id(text: &str) -> Option<String> {
    let hex: String = text.trim().chars().filter(|char| *char != '-').take(32).collect();
    if hex.len() != 32 || !hex.chars().all(|char| char.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_lowercase();

    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// Copies the content of a map to its file. The copy goes to a temporary name in the same folder
/// first, then a rename moves it, so a reader never sees a partial file. A file that exists has
/// the same content, so the copy does nothing.
///
/// # Errors
///
/// Returns the error of the disk.
pub async fn write(project_id: ProjectId, sha256: &str, source: &Path) -> io::Result<()> {
    let target = file_path(project_id, sha256);
    if tokio::fs::try_exists(&target).await? {
        return Ok(());
    }
    let folder = project_folder(project_id);
    tokio::fs::create_dir_all(&folder).await?;
    let temporary = folder.join(format!(".{sha256}.{}.tmp", uuid::Uuid::new_v4().simple()));
    if let Err(error) = tokio::fs::copy(source, &temporary).await {
        let _ = tokio::fs::remove_file(&temporary).await;
        return Err(error);
    }

    tokio::fs::rename(&temporary, &target).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gets_the_prefix_and_a_slash() {
        assert_eq!(name("~/", "app.js.map").as_deref(), Ok("~/app.js.map"));
        assert_eq!(
            name("~/build/assets", "app.js.map").as_deref(),
            Ok("~/build/assets/app.js.map")
        );
        assert_eq!(
            name("https://cdn.example.com/assets/", "app.js.map").as_deref(),
            Ok("https://cdn.example.com/assets/app.js.map")
        );
        assert_eq!(name("app:///", "main.js.map").as_deref(), Ok("app:///main.js.map"));
        assert_eq!(name("", "app.js.map").as_deref(), Ok("app.js.map"));
    }

    #[test]
    fn a_name_that_is_not_safe_is_refused() {
        for (prefix, file) in [
            ("~/", "../app.js.map"),
            ("~/a/../", "app.js.map"),
            ("~/", "a\\b.map"),
            ("~/", "a\u{0}.map"),
            ("~/", ""),
            ("~//", "app.js.map"),
            ("/var/www/", "app.js.map"),
            ("file:///etc/", "passwd"),
            ("https://", "app.js.map"),
        ] {
            assert_eq!(name(prefix, file), Err(BAD_NAME), "{prefix}{file}");
        }
        assert_eq!(name("~/", &"a".repeat(MAX_NAME_BYTES)), Err(BAD_NAME));
    }

    #[test]
    fn the_source_file_drops_the_map_suffix_or_reads_the_file_key() {
        assert_eq!(source_file("~/assets/app-1a2b.js.map", None), "~/assets/app-1a2b.js");
        assert_eq!(
            source_file("~/assets/app.sourcemap", Some("app-1a2b.js")),
            "~/assets/app-1a2b.js"
        );
        assert_eq!(
            source_file("~/assets/app.sourcemap", Some("../../x/app.js")),
            "~/assets/app.js"
        );
        assert_eq!(source_file("app.sourcemap", Some("app.js")), "app.js");
        assert_eq!(
            source_file("~/assets/app.sourcemap", Some("..")),
            "~/assets/app.sourcemap"
        );
        assert_eq!(source_file("~/assets/app.sourcemap", None), "~/assets/app.sourcemap");
    }

    #[test]
    fn the_header_reads_the_version_the_file_and_the_debug_id() {
        let header = read_header(
            br#"{"version":3,"file":"app.js","mappings":"AAAA","debugId":"8B0F2C1D3E4F45A6B7C8D9E0F1A2B3C4"}"#,
        )
        .expect("a map");
        assert_eq!(header.file.as_deref(), Some("app.js"));
        assert_eq!(header.debug_id.as_deref(), Some("8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4"));

        let index = read_header(br#"{"version":3,"sections":[],"debug_id":"8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4-1"}"#)
            .expect("an index map");
        assert_eq!(index.debug_id.as_deref(), Some("8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4"));
    }

    #[test]
    fn a_file_that_is_not_a_map_is_refused() {
        assert_eq!(read_header(b"console.log(1)"), Err(NOT_A_SOURCE_MAP));
        assert_eq!(read_header(br#"{"version":2,"mappings":""}"#), Err(NOT_A_SOURCE_MAP));
        assert_eq!(read_header(br#"{"version":3}"#), Err(NOT_A_SOURCE_MAP));
        assert_eq!(read_header(br"[1]"), Err(NOT_A_SOURCE_MAP));
        assert_eq!(
            read_header(br#"{"version":3,"mappings":"","debugId":"nope"}"#),
            Err(BAD_DEBUG_ID)
        );
    }
}
