//! The dialect layer. A query is written one time with `?` placeholders.
//! A placeholder can name the type of its column, because Postgres needs a
//! cast from the text that the ingest binds:
//!
//! | Template | SQLite | Postgres |
//! |---|---|---|
//! | `?` | `?` | `$n` |
//! | `?ts` | `?` | `$n::timestamp` |
//! | `?uuid` | `?` | `$n::uuid` |
//! | `?json` | `?` | `$n::json` |
//!
//! Each converted query is made one time and kept for the life of the
//! process, so sqlx can reuse its prepared statement.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

type Cache = Mutex<HashMap<(&'static str, bool), &'static str>>;

static CACHE: LazyLock<Cache> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Returns the query for SQLite (`pg = false`) or Postgres (`pg = true`).
pub fn query(template: &'static str, pg: bool) -> &'static str {
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    cache
        .entry((template, pg))
        .or_insert_with(|| Box::leak(convert(template, pg).into_boxed_str()))
}

pub fn convert(template: &str, pg: bool) -> String {
    let mut output = String::with_capacity(template.len() + 16);
    let mut number = 0;
    let mut rest = template;
    while let Some(index) = rest.find('?') {
        output.push_str(&rest[..index]);
        rest = &rest[index + 1..];
        let suffix_len = rest.chars().take_while(char::is_ascii_alphabetic).count();
        let suffix = &rest[..suffix_len];
        rest = &rest[suffix_len..];
        if pg {
            number += 1;
            output.push('$');
            output.push_str(&number.to_string());
            match suffix {
                "ts" => output.push_str("::timestamp"),
                "uuid" => output.push_str("::uuid"),
                "json" => output.push_str("::json"),
                _ => output.push_str(suffix),
            }
        } else {
            output.push('?');
            if !matches!(suffix, "ts" | "uuid" | "json") {
                output.push_str(suffix);
            }
        }
    }
    output.push_str(rest);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_follow_the_dialect() {
        let template = "INSERT INTO t (a, b, c, d) VALUES (?, ?ts, ?uuid, ?json)";
        assert_eq!(
            convert(template, false),
            "INSERT INTO t (a, b, c, d) VALUES (?, ?, ?, ?)"
        );
        assert_eq!(
            convert(template, true),
            "INSERT INTO t (a, b, c, d) VALUES ($1, $2::timestamp, $3::uuid, $4::json)"
        );
    }

    #[test]
    fn the_cache_returns_the_same_text() {
        let a = query("SELECT ?", true);
        let b = query("SELECT ?", true);
        assert_eq!(a, "SELECT $1");
        assert!(std::ptr::eq(a, b));
    }
}
