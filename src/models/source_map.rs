use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::models::ProjectId;
use crate::support::utc;

/// One uploaded source map, of a release or with no release. The content is on disk (`services::source_maps`). The
/// ingest worker reads the rows and writes `last_used_at`.
#[model]
pub struct SourceMap {
    pub id: i64,
    pub project_id: ProjectId,
    /// `None` for a map that a build uploaded with no release. An event finds it by its debug id, and the
    /// project has one such map for each debug id.
    pub release_id: Option<i64>,
    /// The name of the map, for example `~/build/assets/app-3f9c2a1b.js.map`. Unique in a release.
    pub name: String,
    /// The name of the minified file that the map serves, for example `~/build/assets/app-3f9c2a1b.js`.
    pub source_file: String,
    /// The debug id of the map, as a lowercase UUID with hyphens.
    pub debug_id: Option<String>,
    /// The SHA-256 of the content, as hex. It names the file on disk.
    pub sha256: String,
    /// The size of the content in bytes.
    pub size: i64,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl SourceMap {
    /// The fields of the release page and the REST API. The content never leaves the server.
    pub fn fields(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "source_file": self.source_file,
            "debug_id": self.debug_id,
            "sha256": self.sha256,
            "size": self.size,
            "last_used_at": utc::iso_opt(self.last_used_at),
            "created_at": utc::iso_opt(self.created_at),
            "updated_at": utc::iso_opt(self.updated_at),
        })
    }
}
