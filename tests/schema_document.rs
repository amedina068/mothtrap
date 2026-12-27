//! `docs/schema.md` is the contract between the dashboard and the Rust ingest. These tests fail
//! when a documented table has a column, a type or a null rule that is not the one of the migrated
//! database. They run on SQLite and on Postgres, and each run checks the type column of its own
//! database. A port of `tests/Feature/Database/SchemaDocumentTest.php` (php-final).

use std::collections::BTreeMap;

use laravel::db;
use laravel::testing::prelude::*;

/// The tables that the ingest reads or writes. Each one must have a section in the document.
const INGEST_TABLES: [&str; 17] = [
    "migrations",
    "projects",
    "project_keys",
    "issues",
    "events",
    "event_tags",
    "issue_hourly_counts",
    "issue_sampled_counts",
    "project_event_losses",
    "issue_environments",
    "issue_releases",
    "issue_clients",
    "issue_terms",
    "issue_signals",
    "releases",
    "environments",
    "alert_rules",
];

const WRITERS: [&str; 3] = ["Laravel", "Rust", "Laravel, Rust"];

const LARAVEL_ONLY: &str = "## Tables that only Laravel uses";

/// One row of a column table of the document.
#[derive(Debug)]
struct Documented {
    column: String,
    sqlite: String,
    postgres: String,
    nullable: bool,
    writer: String,
}

fn document() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/schema.md")).expect("docs/schema.md")
}

/// The text between the backticks of `cell`, when the cell is only one code span.
fn code(cell: &str) -> Option<&str> {
    cell.trim().strip_prefix('`')?.strip_suffix('`')
}

/// The column rows of each "### `table`" section.
fn documented_tables() -> BTreeMap<String, Vec<Documented>> {
    let mut tables = BTreeMap::new();
    let mut current: Option<String> = None;

    for line in document().lines() {
        if let Some(heading) = line.strip_prefix("### ") {
            current = code(heading).map(str::to_owned);
            if let Some(table) = &current {
                tables.insert(table.clone(), Vec::new());
            }
            continue;
        }

        if line.starts_with("## ") {
            current = None;
            continue;
        }

        let Some(table) = &current else {
            continue;
        };
        let cells: Vec<&str> = line.split('|').collect();
        if cells.len() < 7 {
            continue;
        }
        let (Some(column), Some(sqlite), Some(postgres)) = (code(cells[1]), code(cells[2]), code(cells[3])) else {
            continue;
        };
        let nullable = match cells[4].trim() {
            "yes" => true,
            "no" => false,
            _ => continue,
        };

        tables.get_mut(table).expect("the section exists").push(Documented {
            column: column.to_owned(),
            sqlite: sqlite.to_owned(),
            postgres: postgres.to_owned(),
            nullable,
            writer: cells[5].trim().to_owned(),
        });
    }

    tables
}

fn is_postgres() -> bool {
    std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres"))
}

#[laravel::test]
fn the_document_has_each_table_that_the_ingest_uses(_app: Application) {
    let tables = documented_tables();
    let missing: Vec<&str> = INGEST_TABLES
        .into_iter()
        .filter(|table| !tables.contains_key(*table))
        .collect();

    assert!(missing.is_empty(), "docs/schema.md has no section for {missing:?}");
}

#[laravel::test]
async fn each_table_that_only_laravel_uses_exists(_app: Application) -> laravel::Result<()> {
    let text = document();
    let section = text
        .split_once(LARAVEL_ONLY)
        .and_then(|(_, rest)| rest.trim_start().lines().next())
        .expect("docs/schema.md lists the tables that only Laravel uses");
    // The code spans that are table names. The section also names `database/migrations`.
    let names: Vec<&str> = section
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|name| name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'))
        .collect();
    assert!(!names.is_empty(), "{section}");

    let connection = db::default_connection()?;
    let mut missing = Vec::new();
    for name in names {
        if !connection.schema().has_table(name).await? {
            missing.push(name);
        }
    }

    assert!(
        missing.is_empty(),
        "docs/schema.md lists tables that the database does not have: {missing:?}"
    );

    Ok(())
}

#[laravel::test]
async fn the_document_matches_the_database(_app: Application) -> laravel::Result<()> {
    let driver = if is_postgres() { "Postgres" } else { "SQLite" };
    let connection = db::default_connection()?;
    let mut errors = Vec::new();

    for (table, rows) in documented_tables() {
        let columns = connection.schema().columns(table.as_str()).await?;
        let mut actual: Vec<&str> = columns.iter().map(|column| column.name.as_str()).collect();
        let mut documented: Vec<&str> = rows.iter().map(|row| row.column.as_str()).collect();
        actual.sort_unstable();
        documented.sort_unstable();

        if actual != documented {
            errors.push(format!(
                "{table}: the database has {actual:?}, the document has {documented:?}"
            ));
            continue;
        }

        for column in &columns {
            let row = rows
                .iter()
                .find(|row| row.column == column.name)
                .expect("the names match");
            let documented_type = if is_postgres() { &row.postgres } else { &row.sqlite };
            let name = &column.name;

            // SQLite reports the declared type in upper case (`INTEGER`). The document uses lower
            // case, as the PHP schema builder reported it.
            if !column.type_name.eq_ignore_ascii_case(documented_type) {
                errors.push(format!(
                    "{table}.{name}: the {driver} type is `{}`, the document has `{documented_type}`",
                    column.type_name
                ));
            }
            if column.nullable != row.nullable {
                errors.push(format!(
                    "{table}.{name}: the null rule is {}, the document has {}",
                    column.nullable, row.nullable
                ));
            }
            if !WRITERS.contains(&row.writer.as_str()) {
                errors.push(format!("{table}.{name}: the writer must be one of {WRITERS:?}"));
            }
        }
    }

    assert!(
        errors.is_empty(),
        "docs/schema.md does not match the database:\n{}",
        errors.join("\n")
    );

    Ok(())
}
