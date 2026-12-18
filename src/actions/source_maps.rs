//! The writes of the source maps: the upload of a release, the delete of one map and the prune.
//! `services::source_maps` has the name rules and the files on disk.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use laravel::db::{self, col, values};
use laravel::http::UploadedFile;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::models::{Project, ProjectId, Release, SourceMap};
use crate::services::source_maps::{self, MapHeader};
use crate::support::{transaction, utc};

/// The longest release version, the limit of the ingest.
pub const MAX_RELEASE_CHARS: usize = ingest_core::limits::MAX_RELEASE_CHARS;

/// The text of the error for a release version that is not valid.
pub const BAD_RELEASE: &str =
    "Give the release version that the SDK sends: 1 to 200 characters with no control character.";

/// The text of the error for two files with the same name in one upload.
pub const SAME_NAME: &str = "Two files of the upload have the same name.";

/// The seconds of one day. The retention counts days of 24 hours in UTC.
const SECONDS_PER_DAY: i64 = 86_400;

/// A temporary file of an upload that stops before its rename. The prune removes it after one hour.
const TEMPORARY_SECONDS: u64 = 3600;

/// The release of an upload and its stored maps.
#[derive(Debug, Clone)]
pub struct Uploaded {
    pub release: Release,
    pub maps: Vec<SourceMap>,
}

/// One file of an upload, after the checks.
#[derive(Clone)]
struct Checked {
    name: String,
    header: MapHeader,
    sha256: String,
    size: i64,
    path: PathBuf,
}

/// Stores the maps of an upload in the release with the version. The upload creates the release
/// when it does not exist. A name that exists in the release gets the new content.
///
/// # Errors
///
/// Returns a validation error (422) for a bad release, a bad name, a file that is not a source map,
/// or a project over its limit. Nothing is stored then.
pub async fn upload(
    project: &Project,
    version: &str,
    url_prefix: &str,
    files: &[UploadedFile],
) -> laravel::Result<Uploaded> {
    if version.is_empty() || version.chars().count() > MAX_RELEASE_CHARS || version.chars().any(char::is_control) {
        return Err(InvalidInput::new().with("release", BAD_RELEASE).into());
    }

    let checked = check_files(url_prefix, files).await?;
    for file in &checked {
        source_maps::write(project.id, &file.sha256, &file.path).await?;
    }
    let names: Vec<String> = checked.iter().map(|file| file.name.clone()).collect();

    let project_id = project.id;
    let version = version.to_owned();
    let release = transaction::write(async move |_| {
        let release = find_or_create_release(project_id, &version).await?;
        check_project_limit(project_id, release.id, &checked).await?;
        let now = utc::now();
        for file in &checked {
            db::table("source_maps")
                .upsert(
                    values! {
                        project_id: project_id,
                        release_id: release.id,
                        name: file.name.as_str(),
                        source_file: source_maps::source_file(&file.name, file.header.file.as_deref()),
                        debug_id: file.header.debug_id.as_deref(),
                        sha256: file.sha256.as_str(),
                        size: file.size,
                        created_at: now,
                        updated_at: now,
                    },
                    ["release_id", "name"],
                    ["source_file", "debug_id", "sha256", "size", "updated_at"],
                )
                .await?;
        }

        Ok(release)
    })
    .await?;

    let maps = SourceMap::query()
        .filter(SourceMap::release_id.eq(release.id) & SourceMap::name.is_in(names))
        .order_by(SourceMap::name.asc())
        .get()
        .await?;

    Ok(Uploaded { release, maps })
}

/// Removes one map of the project. The file on disk goes too when no other map of the project has
/// the same content. A map of another project answers 404.
///
/// # Errors
///
/// Returns the error of the database, or 404.
pub async fn delete(project_id: ProjectId, id: i64) -> laravel::Result<()> {
    let Some(map) = SourceMap::query()
        .filter(SourceMap::id.eq(id) & SourceMap::project_id.eq(project_id))
        .first()
        .await?
    else {
        laravel::abort!(404);
    };

    db::table("source_maps").filter(col("id").eq(map.id)).delete().await?;
    remove_unused_file(project_id, &map.sha256).await;

    Ok(())
}

/// What the prune removed, or would remove with `dry_run`.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Pruned {
    /// The rows of maps that were not used in the retention of their project.
    pub maps: u64,
    /// The files on disk that no row names.
    pub files: u64,
    /// The bytes of these files.
    pub bytes: u64,
    pub dry_run: bool,
}

/// Removes each map whose `last_used_at`, else `created_at`, is older than the event retention of
/// its project. Then removes each file and each project folder on disk that no row names.
///
/// # Errors
///
/// Returns the error of the database or of the disk.
pub async fn prune(dry_run: bool) -> laravel::Result<Pruned> {
    let mut pruned = Pruned {
        dry_run,
        ..Pruned::default()
    };
    let now = laravel::now().timestamp().as_second();
    let projects = Project::query().order_by(Project::id.asc()).get().await?;

    let mut removed_rows: HashSet<i64> = HashSet::new();
    for project in &projects {
        let cutoff_second = now - i64::from(project.event_retention_days) * SECONDS_PER_DAY;
        let cutoff = utc::civil(Timestamp::from_second(cutoff_second)?);
        let project_id = project.id;
        let ids: Vec<i64> = db::query!(
            "SELECT id FROM source_maps WHERE project_id = {project_id} AND COALESCE(last_used_at, created_at) < {cutoff}"
        )
        .select_as::<i64>()
        .await?;
        pruned.maps += ids.len() as u64;
        if !dry_run && !ids.is_empty() {
            db::query!("DELETE FROM source_maps WHERE id IN ({...ids})")
                .delete()
                .await?;
        }
        removed_rows.extend(ids);
    }

    let live: HashSet<ProjectId> = projects.iter().map(|project| project.id).collect();
    let Ok(mut entries) = tokio::fs::read_dir(source_maps::folder()).await else {
        return Ok(pruned);
    };
    while let Some(entry) = entries.next_entry().await? {
        let Some(project_id) = entry.file_name().to_str().and_then(|name| name.parse::<i64>().ok()) else {
            continue;
        };
        let project_id = ProjectId::new(project_id);
        let is_live = live.contains(&project_id);
        let used = if is_live {
            used_files(project_id, &removed_rows).await?
        } else {
            BTreeSet::new()
        };
        sweep_folder(&entry.path(), &used, dry_run, &mut pruned).await?;
        if !is_live && !dry_run {
            let _ = tokio::fs::remove_dir(entry.path()).await;
        }
    }

    Ok(pruned)
}

async fn check_files(url_prefix: &str, files: &[UploadedFile]) -> laravel::Result<Vec<Checked>> {
    let mut errors = InvalidInput::new();
    let mut checked = Vec::with_capacity(files.len());
    let mut names = HashSet::new();

    for (index, file) in files.iter().enumerate() {
        let field = format!("files.{index}");
        let name = match source_maps::name(url_prefix, file.client_name()) {
            Ok(name) => name,
            Err(message) => {
                errors = errors.with(field, message);
                continue;
            }
        };
        if !names.insert(name.clone()) {
            errors = errors.with(field, SAME_NAME);
            continue;
        }
        let bytes = file.bytes().await?;
        let (header, sha256) =
            tokio::task::spawn_blocking(move || (source_maps::read_header(&bytes), source_maps::sha256(&bytes)))
                .await
                .map_err(|error| laravel::Error::msg(error.to_string()))?;
        match header {
            Ok(header) => checked.push(Checked {
                name,
                header,
                sha256,
                size: i64::try_from(file.size()).unwrap_or(i64::MAX),
                path: file.path().to_path_buf(),
            }),
            Err(message) => errors = errors.with(field, message),
        }
    }

    if errors.is_empty() {
        Ok(checked)
    } else {
        Err(errors.into())
    }
}

/// The release with the version. The ingest can create the same row at the same time, so the
/// insert ignores a conflict.
async fn find_or_create_release(project_id: ProjectId, version: &str) -> laravel::Result<Release> {
    let now = utc::now();
    db::table("releases")
        .insert_or_ignore(values! {
            project_id: project_id,
            version: version,
            created_at: now,
            updated_at: now,
        })
        .await?;

    Release::query()
        .filter(Release::project_id.eq(project_id) & Release::version.eq(version))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("the release row of the upload is missing"))
}

/// Refuses an upload that puts the project over its limit. A map that the upload replaces does not
/// count.
async fn check_project_limit(project_id: ProjectId, release_id: i64, files: &[Checked]) -> laravel::Result<()> {
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    let stored: i64 = SourceMap::query()
        .filter(SourceMap::project_id.eq(project_id))
        .get()
        .await?
        .iter()
        .map(|map| map.size)
        .sum();
    let replaced: i64 = SourceMap::query()
        .filter(SourceMap::release_id.eq(release_id) & SourceMap::name.is_in(names))
        .get()
        .await?
        .iter()
        .map(|map| map.size)
        .sum();
    let added: i64 = files.iter().map(|file| file.size).sum();
    let total = u64::try_from(stored - replaced + added).unwrap_or(0);
    let limit = source_maps::project_limit_bytes();

    if total > limit {
        let message = format!(
            "The upload puts the project over its limit of {} MB of source maps. Remove old maps, or increase MOTHTRAP_SOURCE_MAP_PROJECT_MB.",
            limit / (1024 * 1024)
        );
        return Err(InvalidInput::new().with("files", message).into());
    }

    Ok(())
}

/// The files that the rows of the project name, without the rows that the prune removes.
async fn used_files(project_id: ProjectId, removed: &HashSet<i64>) -> laravel::Result<BTreeSet<String>> {
    let rows = SourceMap::query()
        .filter(SourceMap::project_id.eq(project_id))
        .get()
        .await?;

    Ok(rows
        .into_iter()
        .filter(|map| !removed.contains(&map.id))
        .map(|map| map.sha256)
        .collect())
}

async fn sweep_folder(
    folder: &Path,
    used: &BTreeSet<String>,
    dry_run: bool,
    pruned: &mut Pruned,
) -> laravel::Result<()> {
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else {
        return Ok(());
    };
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let metadata = entry.metadata().await?;
        if !metadata.is_file() {
            continue;
        }
        let unused = match name.strip_suffix(".map") {
            Some(sha256) if !name.starts_with('.') => !used.contains(sha256),
            _ => {
                Path::new(&name).extension().is_some_and(|extension| extension == "tmp")
                    && metadata
                        .modified()
                        .ok()
                        .and_then(|time| time.elapsed().ok())
                        .is_some_and(|age| age.as_secs() > TEMPORARY_SECONDS)
            }
        };
        if !unused {
            continue;
        }
        pruned.files += 1;
        pruned.bytes += metadata.len();
        if !dry_run {
            tokio::fs::remove_file(entry.path()).await?;
        }
    }

    Ok(())
}

async fn remove_unused_file(project_id: ProjectId, sha256: &str) {
    let used = db::table("source_maps")
        .filter(col("project_id").eq(project_id) & col("sha256").eq(sha256))
        .exists()
        .await;
    if matches!(used, Ok(false))
        && let Err(error) = tokio::fs::remove_file(source_maps::file_path(project_id, sha256)).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, project_id = %project_id, "The file of a removed source map stays on disk.");
    }
}
