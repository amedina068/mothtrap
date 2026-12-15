use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
    println!("cargo::rerun-if-changed=database/schema");

    // The names of the migrations, for the pending count of `rustybar:status`.
    let mut names: Vec<String> = std::fs::read_dir("database/migrations")
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let path = entry.path();
                    let stem = path.file_stem()?.to_str()?.to_owned();

                    (path.extension()? == "rs" && stem != "mod").then_some(stem)
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();

    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let list = names
        .iter()
        .map(|name| format!("{name:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        Path::new(&out).join("migration_names.rs"),
        format!("pub const MIGRATION_NAMES: &[&str] = &[{list}];\n"),
    )
    .expect("OUT_DIR is writable");
}
