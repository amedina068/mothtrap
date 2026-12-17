use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
    println!("cargo::rerun-if-changed=database/schema");

    // The names of the migrations, for the pending count of `status`. The dependency layer of the
    // Dockerfile builds with no migrations folder, so a missing folder is a warning, not an error.
    let mut names: Vec<String> = match std::fs::read_dir("database/migrations") {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                let stem = path.file_stem()?.to_str()?.to_owned();

                (path.extension()? == "rs" && stem != "mod").then_some(stem)
            })
            .collect(),
        Err(error) => {
            println!(
                "cargo::warning=The build cannot read database/migrations ({error}). `status` shows no pending migrations."
            );
            Vec::new()
        }
    };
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
