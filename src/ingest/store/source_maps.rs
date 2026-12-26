//! The reads of the uploaded source maps, and `last_used_at` of a map. The app writes the rows
//! (`actions::source_maps`).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use laravel::db::{self, Row};

use super::{connection, db_time, sql};

/// One row of `source_maps`: the columns that the worker reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapRow {
    pub id: i64,
    /// The name of the minified file that the map serves, for example `~/build/assets/app.js`.
    pub source_file: String,
    /// The SHA-256 of the content: the name of the file on disk.
    pub sha256: String,
    pub size: i64,
}

/// The maps of the release with the version in the project.
pub async fn release_maps(project_id: i64, version: &str) -> laravel::Result<Vec<MapRow>> {
    let (connection, pg) = connection()?;
    let rows = connection
        .query(sql::query(
            "SELECT source_maps.id, source_maps.source_file, source_maps.sha256, CAST(source_maps.size AS BIGINT) \
             FROM source_maps JOIN releases ON releases.id = source_maps.release_id \
             WHERE source_maps.project_id = ? AND releases.project_id = ? AND releases.version = ? \
             ORDER BY source_maps.id DESC",
            pg,
        ))
        .bind(project_id)
        .bind(project_id)
        .bind(version)
        .select()
        .await?;
    rows.iter().map(map_row).collect()
}

/// The newest map of each debug id of the project, with its id. An id with no map is not in the list.
/// The newest map is the one that a build uploaded last, in a release or with no release.
pub async fn debug_id_maps(project_id: i64, debug_ids: &[String]) -> laravel::Result<HashMap<String, MapRow>> {
    let rows = db::query!(
        "SELECT id, source_file, sha256, CAST(size AS BIGINT), debug_id FROM source_maps \
         WHERE project_id = {project_id} AND debug_id IN ({...debug_ids}) ORDER BY updated_at, id"
    )
    .select()
    .await?;

    // The last row of an id wins.
    rows.iter().map(|row| Ok((row.try_get(4)?, map_row(row)?))).collect()
}

/// Sets `source_maps.last_used_at` of one map. It does not change `updated_at`.
pub async fn touch_map(id: i64, used_at: &DateTime<Utc>) -> laravel::Result<()> {
    let (connection, pg) = connection()?;
    connection
        .query(sql::query("UPDATE source_maps SET last_used_at = ?ts WHERE id = ?", pg))
        .bind(db_time(used_at))
        .bind(id)
        .update()
        .await?;
    Ok(())
}

fn map_row(row: &Row) -> laravel::Result<MapRow> {
    Ok(MapRow {
        id: row.try_get(0)?,
        source_file: row.try_get(1)?,
        sha256: row.try_get(2)?,
        size: row.try_get(3)?,
    })
}
