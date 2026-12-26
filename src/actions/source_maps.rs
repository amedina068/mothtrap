//! The writes of the source maps: the upload, the maps that a build does not have to upload again, the
//! delete of one map and the prune.
//! `services::source_maps` has the name rules and the files on disk.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use laravel::db::{self, FromRow, col, values};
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

/// The fewest days that a map stays with no use. A person who keeps the events for a week does not
/// expect that the maps of the live build go after a week.
const LEAST_DAYS: i64 = 90;

/// A full project keeps each map that a build used in this time.
const KEEP_SECONDS: i64 = SECONDS_PER_DAY;

/// How many times an upload to a full project chooses the maps that go.
const ROOM_TRIES: u32 = 2;

/// The time between two marks of a map that the builds use, in seconds.
const MARK_EVERY_SECONDS: i64 = 3600;

/// The most ids of one query.
const QUERY_IDS: usize = 500;

/// The seconds of one day. The retention counts days of 24 hours in UTC.
const SECONDS_PER_DAY: i64 = 86_400;

/// A temporary file of an upload that stops before its rename. The prune removes it after one hour.
const TEMPORARY_SECONDS: u64 = 3600;

/// The release of an upload, if it has one, and its stored maps.
#[derive(Debug, Clone)]
pub struct Uploaded {
    pub release: Option<Release>,
    pub maps: Vec<SourceMap>,
    /// The number of old maps that the upload removed, because the project was full.
    pub removed: usize,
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

/// Stores the maps of an upload.
///
/// With a version, the maps go into the release. The upload creates the release when it does not exist,
/// and a name that exists in the release gets the new content.
///
/// With no version, each map needs a debug id. A debug id that the project has with no release gets the
/// new content.
///
/// If the project is over its limit, the upload removes old maps with no release first.
///
/// # Errors
///
/// Returns a validation error (422) for a bad release, a bad name, a file that is not a source map, a
/// map with no release and no debug id, or a project over its limit. Nothing is stored then.
pub async fn upload(
    project: &Project,
    version: Option<&str>,
    url_prefix: &str,
    files: &[UploadedFile],
) -> laravel::Result<Uploaded> {
    if version.is_some_and(|version| {
        version.is_empty() || version.chars().count() > MAX_RELEASE_CHARS || version.chars().any(char::is_control)
    }) {
        return Err(InvalidInput::new().with("release", BAD_RELEASE).into());
    }

    let checked = check_files(url_prefix, files).await?;
    if version.is_none()
        && let Some(index) = checked.iter().position(|file| file.header.debug_id.is_none())
    {
        let message = format!(
            "Give the release version. An upload with no release needs a debug id in each map, and {} has none.",
            files[index].client_name()
        );
        return Err(InvalidInput::new().with("release", message).into());
    }
    write_files(project.id, &checked).await?;

    let project_id = project.id;
    let (release, removed) = {
        let (checked, version) = (checked.clone(), version.map(str::to_owned));
        transaction::write(async move |_| store(project_id, version.as_deref(), &checked).await).await?
    };
    if !removed.is_empty() {
        tracing::info!(
            %project_id,
            removed = removed.len(),
            "The project reached its limit of source maps, so an upload removed the oldest maps with no release."
        );
        for sha256 in &removed {
            remove_unused_file(project_id, sha256).await;
        }
    }
    // A delete or a prune can remove a file before the rows of the upload name it. Now they do.
    write_files(project_id, &checked).await?;

    let of_upload = match &release {
        Some(release) => {
            let names: Vec<String> = checked.iter().map(|file| file.name.clone()).collect();
            SourceMap::release_id.eq(release.id) & SourceMap::name.is_in(names)
        }
        None => {
            let ids: Vec<String> = checked.iter().filter_map(|file| file.header.debug_id.clone()).collect();
            SourceMap::project_id.eq(project_id) & SourceMap::release_id.is_null() & SourceMap::debug_id.is_in(ids)
        }
    };
    let maps = SourceMap::query()
        .filter(of_upload)
        .order_by(SourceMap::name.asc())
        .get()
        .await?;

    Ok(Uploaded {
        release,
        maps,
        removed: removed.len(),
    })
}

async fn write_files(project_id: ProjectId, files: &[Checked]) -> laravel::Result<()> {
    for file in files {
        source_maps::write(project_id, &file.sha256, &file.path).await?;
    }

    Ok(())
}

/// Writes the rows of an upload in a transaction. Returns the release, and the SHA-256 of each old map
/// that made room.
async fn store(
    project_id: ProjectId,
    version: Option<&str>,
    files: &[Checked],
) -> laravel::Result<(Option<Release>, Vec<String>)> {
    let now = utc::now();
    let Some(version) = version else {
        let ids: Vec<&str> = files
            .iter()
            .filter_map(|file| file.header.debug_id.as_deref())
            .collect();
        let replaced = db::query!(
            "SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT) FROM source_maps \
             WHERE project_id = {project_id} AND release_id IS NULL AND debug_id IN ({...ids})"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        let removed = make_room(project_id, replaced, files, &ids).await?;
        for file in files {
            let source_file = source_maps::source_file(&file.name, file.header.file.as_deref());
            let (name, debug_id) = (&file.name, &file.header.debug_id);
            let (sha256, size) = (&file.sha256, file.size);
            // The query builder has no conflict target for a partial index.
            db::query!(
                "INSERT INTO source_maps \
                 (project_id, release_id, name, source_file, debug_id, sha256, size, created_at, updated_at) \
                 VALUES ({project_id}, NULL, {name}, {source_file}, {debug_id}, {sha256}, {size}, {now}, {now}) \
                 ON CONFLICT (project_id, debug_id) WHERE release_id IS NULL DO UPDATE SET \
                 name = excluded.name, source_file = excluded.source_file, sha256 = excluded.sha256, \
                 size = excluded.size, updated_at = excluded.updated_at"
            )
            .insert()
            .await?;
        }
        return Ok((None, removed));
    };

    let release = find_or_create_release(project_id, version).await?;
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    let release_id = release.id;
    let replaced = db::query!(
        "SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT) FROM source_maps \
         WHERE release_id = {release_id} AND name IN ({...names})"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let removed = make_room(project_id, replaced, files, &[]).await?;
    for file in files {
        db::table("source_maps")
            .upsert(
                values! {
                    project_id: project_id,
                    release_id: release_id,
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

    Ok((Some(release), removed))
}

/// One map of a build: its debug id and the SHA-256 of its content.
#[derive(Debug, Clone)]
pub struct KnownMap {
    pub debug_id: String,
    pub sha256: String,
}

/// The newest map of a debug id.
#[derive(FromRow)]
struct Newest {
    id: i64,
    debug_id: String,
    sha256: String,
}

/// The debug ids that a build must upload, in the order of the build and each one time. An id is missing
/// when the project has no map with it, when its newest map has another content, or when the file of the
/// map is not on the disk.
///
/// A map that is not missing gets the mark of an upload (`updated_at`), so the prune and a full project
/// keep the maps of a live build. The map is the newest one of its id before the mark, and it stays so.
/// The mark is not `last_used_at`, because each person who can send an event can write that time.
///
/// # Errors
///
/// Returns the error of the database.
pub async fn missing(project_id: ProjectId, maps: &[KnownMap]) -> laravel::Result<Vec<String>> {
    // The same id in two forms is one id.
    let asked: Vec<(String, &KnownMap)> = maps
        .iter()
        .map(|map| (source_maps::debug_id(&map.debug_id).unwrap_or_default(), map))
        .collect();
    let ids: Vec<&str> = asked
        .iter()
        .map(|(id, _)| id.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let mut newest: HashMap<String, Newest> = HashMap::new();
    for ids in ids.chunks(QUERY_IDS) {
        // The last row of an id wins. It is the map that the ingest uses (`debug_id_maps`).
        let rows = db::query!(
            "SELECT id, debug_id, sha256 FROM source_maps \
             WHERE project_id = {project_id} AND debug_id IN ({...ids}) ORDER BY updated_at, id"
        )
        .select_as::<Newest>()
        .await?;
        newest.extend(rows.into_iter().map(|row| (row.debug_id.clone(), row)));
    }
    let folder = source_maps::project_folder(project_id);
    let newest = tokio::task::spawn_blocking(move || {
        newest.retain(|_, map| source_maps::file_in(&folder, &map.sha256).exists());
        newest
    })
    .await
    .map_err(|error| laravel::Error::msg(error.to_string()))?;

    let same = |id: &str, map: &KnownMap| {
        let row = newest.get(id)?;
        row.sha256.eq_ignore_ascii_case(&map.sha256).then_some(row.id)
    };
    let known: BTreeSet<i64> = asked.iter().filter_map(|(id, map)| same(id, map)).collect();
    let known: Vec<i64> = known.into_iter().collect();
    let now = utc::now();
    let marked = seconds_ago(MARK_EVERY_SECONDS)?;
    let mut stored: HashSet<i64> = HashSet::new();
    for ids in known.chunks(QUERY_IDS) {
        db::query!(
            "UPDATE source_maps SET updated_at = {now} \
             WHERE id IN ({...ids}) AND (updated_at IS NULL OR updated_at < {marked})"
        )
        .update()
        .await?;
        // An upload to a full project can remove a map before it has the mark, and not after.
        stored.extend(
            db::query!("SELECT id FROM source_maps WHERE id IN ({...ids})")
                .select_as::<i64>()
                .await?,
        );
    }

    let mut missing = Vec::new();
    let mut seen = HashSet::new();
    for (id, map) in &asked {
        if !same(id, map).is_some_and(|row| stored.contains(&row)) && seen.insert(id) {
            missing.push(map.debug_id.clone());
        }
    }

    Ok(missing)
}

fn seconds_ago(seconds: i64) -> laravel::Result<laravel::time::civil::DateTime> {
    let second = laravel::now().timestamp().as_second() - seconds;

    Ok(utc::civil(Timestamp::from_second(second)?))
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

/// Removes the maps of the old builds. A map goes when no upload, no build and no event used it for the
/// event retention of its project, or for 90 days when the retention is shorter.
///
/// The days end at the newest build of the project, not today. A site can run the same build for
/// months, and the first error of a file can come late. So the maps of the newest build always stay.
///
/// Then the prune removes each file and each project folder on disk that no row names.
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
        let project_id = project.id;
        let newest: Option<Timestamp> = SourceMap::query()
            .filter(SourceMap::project_id.eq(project_id) & SourceMap::updated_at.is_not_null())
            .order_by(SourceMap::updated_at.desc())
            .first()
            .await?
            .and_then(|map| map.updated_at);
        let end = newest.map_or(now, |newest| newest.as_second().min(now));
        let days = i64::from(project.event_retention_days).max(LEAST_DAYS);
        let cutoff = utc::civil(Timestamp::from_second(end - days * SECONDS_PER_DAY)?);
        // One statement chooses and removes the rows, so a map that a build marks now stays.
        let old = if dry_run {
            db::query!(
                "SELECT id FROM source_maps WHERE project_id = {project_id} \
                 AND COALESCE(last_used_at, created_at) < {cutoff} AND COALESCE(updated_at, created_at) < {cutoff}"
            )
        } else {
            db::query!(
                "DELETE FROM source_maps WHERE project_id = {project_id} \
                 AND COALESCE(last_used_at, created_at) < {cutoff} AND COALESCE(updated_at, created_at) < {cutoff} \
                 RETURNING id"
            )
        };
        let ids: Vec<i64> = old.select_as::<i64>().await?;
        pruned.maps += ids.len() as u64;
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

/// The bytes of the project over its limit after the upload. `replaced` is the size of the maps that the
/// upload replaces. The number is 0 or less when the upload fits.
async fn bytes_over_limit(project_id: ProjectId, replaced: i64, files: &[Checked]) -> laravel::Result<i64> {
    let stored =
        db::query!("SELECT CAST(COALESCE(SUM(size), 0) AS BIGINT) FROM source_maps WHERE project_id = {project_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    let added: i64 = files.iter().map(|file| file.size).sum();
    let limit = i64::try_from(source_maps::project_limit_bytes()).unwrap_or(i64::MAX);

    Ok((stored - replaced + added).saturating_sub(limit))
}

fn project_is_full() -> laravel::Error {
    let message = format!(
        "The upload puts the project over its limit of {} MB of source maps. Remove old maps, or increase MOTHTRAP_SOURCE_MAP_PROJECT_MB.",
        source_maps::project_limit_bytes() / (1024 * 1024)
    );

    InvalidInput::new().with("files", message).into()
}

/// A map that a full project can lose.
#[derive(FromRow)]
struct OldMap {
    id: i64,
    debug_id: Option<String>,
    size: i64,
}

/// A map that a full project lost.
#[derive(FromRow)]
struct RemovedMap {
    size: i64,
    sha256: String,
}

/// Makes room for an upload: it removes maps with no release until the upload fits. `replaced` is the
/// size of the maps that the upload replaces, and `ids` are the debug ids of the maps with no release
/// that it writes. Returns the SHA-256 of each removed map.
///
/// A map of a release stays, because a person gave it a name. A map that a build used in the last 24
/// hours stays too, because it can be a part of the same build.
///
/// On Postgres, a build can use a map, or another upload can remove it, after this upload chose it. The
/// removal then leaves the map out, and the upload chooses again one time.
async fn make_room(
    project_id: ProjectId,
    replaced: i64,
    files: &[Checked],
    ids: &[&str],
) -> laravel::Result<Vec<String>> {
    let recent = seconds_ago(KEEP_SECONDS)?;
    let mut removed = Vec::new();
    for _ in 0..ROOM_TRIES {
        let mut over = bytes_over_limit(project_id, replaced, files).await?;
        if over <= 0 {
            return Ok(removed);
        }
        let old = maps_to_remove(project_id, over, &recent, ids).await?;
        for old in old.chunks(QUERY_IDS) {
            let gone = db::query!(
                "DELETE FROM source_maps WHERE id IN ({...old}) AND COALESCE(updated_at, created_at) < {recent} \
                 RETURNING CAST(size AS BIGINT) AS size, sha256"
            )
            .select_as::<RemovedMap>()
            .await?;
            over -= gone.iter().map(|map| map.size).sum::<i64>();
            removed.extend(gone.into_iter().map(|map| map.sha256));
        }
        if over <= 0 {
            return Ok(removed);
        }
    }

    Err(project_is_full())
}

/// The ids of the old maps with the size `over` together. If there are not enough maps, the project is
/// full.
///
/// First go the maps that no event used in the last 24 hours, the oldest use first. Then go the others,
/// the oldest build first. An event cannot protect a map: the debug ids are in the public files of the
/// site, so any person can send an event for each map and stop each new build.
async fn maps_to_remove(
    project_id: ProjectId,
    mut over: i64,
    recent: &laravel::time::civil::DateTime,
    ids: &[&str],
) -> laravel::Result<Vec<i64>> {
    let old = db::query!(
        "SELECT id, debug_id, CAST(size AS BIGINT) AS size FROM source_maps \
         WHERE project_id = {project_id} AND release_id IS NULL AND COALESCE(updated_at, created_at) < {recent} \
         ORDER BY CASE WHEN last_used_at >= {recent} THEN 1 ELSE 0 END, \
         CASE WHEN last_used_at > updated_at AND last_used_at < {recent} THEN last_used_at ELSE updated_at END, id"
    )
    .select_as::<OldMap>()
    .await?;
    let ids: HashSet<&str> = ids.iter().copied().collect();
    let mut chosen = Vec::new();
    for map in old {
        if over <= 0 {
            break;
        }
        // The upload replaces this map, and `replaced` has its size.
        if map.debug_id.as_deref().is_some_and(|id| ids.contains(id)) {
            continue;
        }
        over -= map.size;
        chosen.push(map.id);
    }
    if over > 0 {
        return Err(project_is_full());
    }

    Ok(chosen)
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
