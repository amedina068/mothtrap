use laravel::db::Transaction;

// The source maps that a CI job uploads through `/api/v1`. One row is one map file of a release. The
// content is on disk, in `MOTHTRAP_SOURCE_MAP_DIR`, named by its SHA-256. The ingest worker reads the
// rows to symbolicate JavaScript frames, and it writes `last_used_at`.
//
// `name` is unique in a release: a second upload of the same name replaces the row. `source_file` is
// the name of the minified file that the map serves. The worker finds a map by (release_id,
// source_file), or by (project_id, debug_id).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("source_maps", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("release_id").constrained().cascade_on_delete();
            table.string("name").length(1024);
            table.string("source_file").length(1024);
            table.string("debug_id").length(36).nullable();
            table.string("sha256").length(64);
            table.big_integer("size");
            table.timestamp("last_used_at").nullable();
            table.timestamps();

            table.unique(["release_id", "name"]);
            table.index(["release_id", "source_file"]);
            table.index(["project_id", "debug_id"]);
        })
        .await
}
