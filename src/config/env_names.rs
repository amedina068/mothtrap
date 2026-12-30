//! The `MOTHTRAP_*` variables and their old `RUSTYBAR_*` names.
//!
//! v0.5.0 renamed rustybar to Mothtrap. Each variable of this app now starts with `MOTHTRAP_`.
//! Until v1.0.0, the old name stays valid: the app reads `MOTHTRAP_X` first, then `RUSTYBAR_X`.
//! Each read of a renamed variable goes through this module. When an old name has a value, the
//! server logs one warning at start, and `doctor` lists the old name with its new name.
//!
//! The scripts of the Docker image (`env.sh`) and `install.sh` do the same for the variables that
//! only they read.

use std::fmt::Display;
use std::str::FromStr;

use laravel::config::Env;
use serde::Serialize;

/// The prefix of each variable of this app.
pub const PREFIX: &str = "MOTHTRAP_";
/// The prefix of the same variables before v0.5.0.
pub const OLD_PREFIX: &str = "RUSTYBAR_";

/// Each variable of the app and of the scripts of its Docker image that also works with its old
/// `RUSTYBAR_*` name. A variable that is newer than v0.5.0 is not in this list. `install.sh` and the
/// compose files read more names, and they do their own fallback.
pub const NAMES: [&str; 20] = [
    // The app.
    "MOTHTRAP_SETUP_NONCE_FILE",
    "MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS",
    "MOTHTRAP_API_RATE_LIMIT",
    "MOTHTRAP_INGEST",
    "MOTHTRAP_INGEST_HEALTH_URL",
    "MOTHTRAP_CONTAINER",
    "MOTHTRAP_TOKEN",
    // The ingest.
    "MOTHTRAP_SPOOL_DIR",
    "MOTHTRAP_SPOOL_MAX_MB",
    "MOTHTRAP_INGEST_BATCH",
    "MOTHTRAP_DEFAULT_RATE_LIMIT",
    "MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT",
    "MOTHTRAP_BROWSER_RATE_LIMIT",
    // The scripts of the Docker image.
    "MOTHTRAP_DATA_DIR",
    "MOTHTRAP_DB_WAIT_SECONDS",
    "MOTHTRAP_MIGRATE",
    "MOTHTRAP_ALERTS",
    "MOTHTRAP_QUEUE_WORKER",
    "MOTHTRAP_QUEUE_VERBOSE",
    "MOTHTRAP_SCHEDULER",
];

/// An old variable name that has a value, and the name that replaces it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OldName {
    pub old: String,
    pub new: &'static str,
}

/// The old name of a variable: `MOTHTRAP_X` becomes `RUSTYBAR_X`.
pub fn old_name(name: &str) -> String {
    debug_assert!(NAMES.contains(&name), "{name} is not in env_names::NAMES");

    match name.strip_prefix(PREFIX) {
        Some(rest) => format!("{OLD_PREFIX}{rest}"),
        None => name.to_owned(),
    }
}

/// Reads a variable with `read`, then its old name. An empty value is the same as no value.
pub fn lookup(name: &str, read: impl Fn(&str) -> Option<String>) -> Option<String> {
    let present = |key: &str| read(key).filter(|value| !value.trim().is_empty());

    present(name).or_else(|| present(&old_name(name)))
}

/// Reads a variable of the process, then its old name.
pub fn var(name: &str) -> Option<String> {
    lookup(name, |key| std::env::var(key).ok())
}

/// Reads a variable of the app environment as `T`, then its old name.
pub fn get<T>(env: &Env, name: &str) -> Option<T>
where
    T: FromStr,
    T::Err: Display,
{
    env.get(name).or_else(|| env.get(&old_name(name)))
}

/// The old names that have a value in the app environment, in the order of [`NAMES`]. The
/// `Mothtrap` config section reads it with `#[env(with = ..)]`, so it returns an `Option`.
pub fn in_use(env: &Env) -> Option<Vec<OldName>> {
    let names = NAMES
        .iter()
        .filter_map(|&new| {
            let old = old_name(new);
            env.get::<String>(&old).map(|_| OldName { old, new })
        })
        .collect();

    Some(names)
}

/// The text of the warning for the old names, or `None` when no old name has a value.
pub fn warning(names: &[OldName]) -> Option<String> {
    if names.is_empty() {
        return None;
    }

    let list: Vec<String> = names
        .iter()
        .map(|name| format!("{} (use {})", name.old, name.new))
        .collect();

    Some(format!(
        "These variables have an old name: {}. The old names work until v1.0.0. Rename them.",
        list.join(", ")
    ))
}

/// Makes one reader for each field of a config section. `reader => "MOTHTRAP_X"` makes
/// `fn reader<T>(env: &Env) -> Option<T>`, which reads the variable with [`get`]. A field uses it
/// with `#[env(with = reader)]`.
macro_rules! readers {
    ($($reader:ident => $name:literal),* $(,)?) => {
        $(
            fn $reader<T>(env: &::laravel::config::Env) -> ::std::option::Option<T>
            where
                T: ::std::str::FromStr,
                T::Err: ::std::fmt::Display,
            {
                $crate::config::env_names::get(env, $name)
            }
        )*
    };
}

pub(crate) use readers;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_name_comes_first() {
        let env = Env::from_iter([("MOTHTRAP_SPOOL_DIR", "/new"), ("RUSTYBAR_SPOOL_DIR", "/old")]);
        assert_eq!(get::<String>(&env, "MOTHTRAP_SPOOL_DIR").as_deref(), Some("/new"));

        let old = Env::from_iter([("RUSTYBAR_SPOOL_DIR", "/old")]);
        assert_eq!(get::<String>(&old, "MOTHTRAP_SPOOL_DIR").as_deref(), Some("/old"));

        let empty = Env::from_iter([("MOTHTRAP_SPOOL_DIR", ""), ("RUSTYBAR_SPOOL_DIR", "/old")]);
        assert_eq!(get::<String>(&empty, "MOTHTRAP_SPOOL_DIR").as_deref(), Some("/old"));
    }

    #[test]
    fn lookup_reads_the_old_name() {
        let found = lookup("MOTHTRAP_TOKEN", |key| {
            (key == "RUSTYBAR_TOKEN").then(|| "t".to_owned())
        });
        assert_eq!(found.as_deref(), Some("t"));
        assert_eq!(lookup("MOTHTRAP_TOKEN", |_| Some(" ".to_owned())), None);
    }

    #[test]
    fn in_use_lists_each_old_name_with_a_value() {
        let env = Env::from_iter([
            ("RUSTYBAR_SPOOL_DIR", "/old"),
            ("MOTHTRAP_SPOOL_DIR", "/new"),
            ("RUSTYBAR_MIGRATE", "false"),
            ("RUSTYBAR_CONTAINER", ""),
        ]);

        assert_eq!(
            in_use(&env).unwrap(),
            vec![
                OldName {
                    old: "RUSTYBAR_SPOOL_DIR".into(),
                    new: "MOTHTRAP_SPOOL_DIR",
                },
                OldName {
                    old: "RUSTYBAR_MIGRATE".into(),
                    new: "MOTHTRAP_MIGRATE",
                },
            ]
        );
    }

    #[test]
    fn the_warning_names_each_old_name() {
        assert_eq!(warning(&[]), None);

        let text = warning(&[OldName {
            old: "RUSTYBAR_SPOOL_DIR".into(),
            new: "MOTHTRAP_SPOOL_DIR",
        }])
        .unwrap();
        assert!(text.contains("RUSTYBAR_SPOOL_DIR (use MOTHTRAP_SPOOL_DIR)"), "{text}");
    }

    #[test]
    fn each_name_has_the_prefix() {
        for name in NAMES {
            assert!(name.starts_with(PREFIX), "{name}");
        }
    }
}
