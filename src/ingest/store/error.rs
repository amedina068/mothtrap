//! The errors of the database writes of the ingest.
//!
//! `WriteError` is the error of a write, with its class. The worker reads
//! the class. It keeps an event in the spool when the database is not
//! available, and it drops an event that the database refuses.
//!
//! The classes are an allowlist. Only the errors that the same event gets
//! again on each write are `Refused`. A Database error that is not in a
//! known class is `Unknown`. Each other error is `Unavailable`.

use std::fmt;

use laravel::db::DatabaseError;

/// The database that returned an error. The error codes of SQLite and
/// Postgres are different.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Sqlite,
    Postgres,
}

/// Why the database refused an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusedReason {
    /// A value that the column cannot hold: Postgres class 22, SQLite
    /// `TOOBIG` or `MISMATCH`, or a value that the driver cannot encode.
    Data,
    /// A constraint of the table: Postgres class 23, SQLite `CONSTRAINT`.
    Constraint,
}

/// A write error with its class.
#[derive(Debug)]
pub enum WriteError {
    /// The database is not available, or the error can go away: a lost
    /// connection, a timeout, a lock, a deadlock, a full disk, or a schema
    /// that does not match. The worker keeps the event and tries again.
    Unavailable(laravel::Error),
    /// The database refused this event. The same event gets the same error
    /// on each write.
    Refused {
        reason: RefusedReason,
        code: Option<String>,
        error: laravel::Error,
    },
    /// A Database error that is not in a known class.
    Unknown {
        code: Option<String>,
        error: laravel::Error,
    },
}

// SQLite primary result codes (https://www.sqlite.org/rescode.html). An
// extended code has the primary code in its low 8 bits.
const SQLITE_ERROR: i64 = 1;
const SQLITE_INTERNAL: i64 = 2;
const SQLITE_PERM: i64 = 3;
const SQLITE_ABORT: i64 = 4;
const SQLITE_BUSY: i64 = 5;
const SQLITE_LOCKED: i64 = 6;
const SQLITE_NOMEM: i64 = 7;
const SQLITE_READONLY: i64 = 8;
const SQLITE_INTERRUPT: i64 = 9;
const SQLITE_IOERR: i64 = 10;
const SQLITE_CORRUPT: i64 = 11;
const SQLITE_FULL: i64 = 13;
const SQLITE_CANTOPEN: i64 = 14;
const SQLITE_PROTOCOL: i64 = 15;
const SQLITE_SCHEMA: i64 = 17;
const SQLITE_TOOBIG: i64 = 18;
const SQLITE_CONSTRAINT: i64 = 19;
const SQLITE_MISMATCH: i64 = 20;
const SQLITE_MISUSE: i64 = 21;
const SQLITE_AUTH: i64 = 23;
const SQLITE_NOTADB: i64 = 26;

/// The Postgres SQLSTATE classes that show a problem of the database, not
/// of one event: connection (08), authorization (28), catalog and schema
/// names (3D, 3F), transaction state and rollback (25, 40), syntax and
/// access (42), resources (53), object state (55), operator intervention
/// (57), system (58), configuration file (F0), and internal (XX).
const PG_UNAVAILABLE_CLASSES: [&str; 13] = [
    "08", "25", "28", "3D", "3F", "40", "42", "53", "55", "57", "58", "F0", "XX",
];

/// The class of a database error code. A database error with no code is `Unknown`.
fn class_of_code(backend: Backend, code: Option<&str>) -> Class {
    match (backend, code) {
        (_, None) => Class::Unknown,
        (Backend::Postgres, Some(code)) => postgres_class(code),
        (Backend::Sqlite, Some(code)) => sqlite_class(code),
    }
}

/// The class of an error code, before the error is attached.
#[derive(Debug, PartialEq, Eq)]
enum Class {
    Unavailable,
    Refused(RefusedReason),
    Unknown,
}

fn postgres_class(code: &str) -> Class {
    match code.get(..2) {
        Some("22") => Class::Refused(RefusedReason::Data),
        Some("23") => Class::Refused(RefusedReason::Constraint),
        Some(class) if PG_UNAVAILABLE_CLASSES.contains(&class) => Class::Unavailable,
        _ => Class::Unknown,
    }
}

fn sqlite_class(code: &str) -> Class {
    let Ok(code) = code.parse::<i64>() else {
        return Class::Unknown;
    };
    match code & 0xff {
        SQLITE_CONSTRAINT => Class::Refused(RefusedReason::Constraint),
        SQLITE_TOOBIG | SQLITE_MISMATCH => Class::Refused(RefusedReason::Data),
        SQLITE_ERROR | SQLITE_INTERNAL | SQLITE_PERM | SQLITE_ABORT | SQLITE_BUSY | SQLITE_LOCKED | SQLITE_NOMEM
        | SQLITE_READONLY | SQLITE_INTERRUPT | SQLITE_IOERR | SQLITE_CORRUPT | SQLITE_FULL | SQLITE_CANTOPEN
        | SQLITE_PROTOCOL | SQLITE_SCHEMA | SQLITE_MISUSE | SQLITE_AUTH | SQLITE_NOTADB => Class::Unavailable,
        _ => Class::Unknown,
    }
}

impl WriteError {
    /// Gives a class to an error of a write. A database error gives its class by its code. A value
    /// that the driver cannot encode is refused. Each other error, also a lost connection or a
    /// pool timeout, is `Unavailable`.
    pub fn classify(backend: Backend, error: laravel::Error) -> Self {
        let (class, code) = match error.downcast_ref::<DatabaseError>() {
            Some(DatabaseError::Database(server)) => {
                let code = server.code.clone();
                (class_of_code(backend, code.as_deref()), code)
            }
            Some(DatabaseError::Encode(_)) => (Class::Refused(RefusedReason::Data), None),
            _ => (Class::Unavailable, None),
        };
        match class {
            Class::Unavailable => Self::Unavailable(error),
            Class::Refused(reason) => Self::Refused { reason, code, error },
            Class::Unknown => Self::Unknown { code, error },
        }
    }

    /// The SQLSTATE of Postgres, or the extended result code of SQLite.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Unavailable(_) => None,
            Self::Refused { code, .. } | Self::Unknown { code, .. } => code.as_deref(),
        }
    }

    /// The name of the class: `unavailable`, `refused` or `unknown`. The
    /// worker names the reason of a refused event (`metrics::Dropped`).
    pub fn class(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "unavailable",
            Self::Refused { .. } => "refused",
            Self::Unknown { .. } => "unknown",
        }
    }

    pub fn into_inner(self) -> laravel::Error {
        match self {
            Self::Unavailable(error) | Self::Refused { error, .. } | Self::Unknown { error, .. } => error,
        }
    }
}

/// The text of `Refused` and `Unknown` has the class and the code only. The
/// message of the database can contain a value of the event, and the
/// worker never logs the event.
impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(error) => error.fmt(f),
            Self::Refused { reason, .. } => write!(
                f,
                "the database refused an event ({reason:?}, code {})",
                self.code().unwrap_or("none")
            ),
            Self::Unknown { .. } => write!(
                f,
                "the database returned an unknown error for an event (code {})",
                self.code().unwrap_or("none")
            ),
        }
    }
}

impl std::error::Error for WriteError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// The class and the refused reason of an error.
    type Pair = (&'static str, Option<RefusedReason>);
    const DATA: Pair = ("refused", Some(RefusedReason::Data));
    const CONSTRAINT: Pair = ("refused", Some(RefusedReason::Constraint));
    const UNAVAILABLE: Pair = ("unavailable", None);
    const UNKNOWN: Pair = ("unknown", None);

    fn pair(class: &Class) -> Pair {
        match class {
            Class::Refused(reason) => ("refused", Some(*reason)),
            Class::Unavailable => UNAVAILABLE,
            Class::Unknown => UNKNOWN,
        }
    }

    fn class(backend: Backend, code: &'static str) -> Pair {
        pair(&class_of_code(backend, Some(code)))
    }

    fn class_of(error: DatabaseError) -> Pair {
        let error = WriteError::classify(Backend::Postgres, laravel::Error::from(error));
        let reason = match &error {
            WriteError::Refused { reason, .. } => Some(*reason),
            WriteError::Unavailable(_) | WriteError::Unknown { .. } => None,
        };
        (error.class(), reason)
    }

    #[test]
    fn postgres_codes() {
        let pg = |code| class(Backend::Postgres, code);
        // Data exceptions: a NUL byte, a value too long, a bad number.
        assert_eq!(pg("22021"), DATA);
        assert_eq!(pg("22001"), DATA);
        assert_eq!(pg("22003"), DATA);
        // Integrity constraints.
        assert_eq!(pg("23505"), CONSTRAINT);
        assert_eq!(pg("23502"), CONSTRAINT);
        assert_eq!(pg("23514"), CONSTRAINT);
        // Deadlock, serialization, disk full, connection, read-only
        // replica, missing table, shutdown.
        assert_eq!(pg("40P01"), UNAVAILABLE);
        assert_eq!(pg("40001"), UNAVAILABLE);
        assert_eq!(pg("53100"), UNAVAILABLE);
        assert_eq!(pg("08006"), UNAVAILABLE);
        assert_eq!(pg("25006"), UNAVAILABLE);
        assert_eq!(pg("42P01"), UNAVAILABLE);
        assert_eq!(pg("57P01"), UNAVAILABLE);
        // Not in a known class: a trigger exception, an index row that is
        // too large.
        assert_eq!(pg("P0001"), UNKNOWN);
        assert_eq!(pg("54000"), UNKNOWN);
    }

    #[test]
    fn sqlite_codes() {
        let sqlite = |code| class(Backend::Sqlite, code);
        // CONSTRAINT and its extended codes: UNIQUE, NOTNULL, CHECK,
        // FOREIGNKEY, TRIGGER.
        assert_eq!(sqlite("19"), CONSTRAINT);
        assert_eq!(sqlite("2067"), CONSTRAINT);
        assert_eq!(sqlite("1299"), CONSTRAINT);
        assert_eq!(sqlite("275"), CONSTRAINT);
        assert_eq!(sqlite("787"), CONSTRAINT);
        assert_eq!(sqlite("1811"), CONSTRAINT);
        assert_eq!(sqlite("18"), DATA);
        assert_eq!(sqlite("20"), DATA);
        // BUSY, BUSY_SNAPSHOT, LOCKED, FULL, IOERR_WRITE, READONLY, ERROR.
        assert_eq!(sqlite("5"), UNAVAILABLE);
        assert_eq!(sqlite("517"), UNAVAILABLE);
        assert_eq!(sqlite("6"), UNAVAILABLE);
        assert_eq!(sqlite("13"), UNAVAILABLE);
        assert_eq!(sqlite("778"), UNAVAILABLE);
        assert_eq!(sqlite("8"), UNAVAILABLE);
        assert_eq!(sqlite("1"), UNAVAILABLE);
        // NOTFOUND is not in a known class. A code that is not a number
        // is not in a known class.
        assert_eq!(sqlite("12"), UNKNOWN);
        assert_eq!(sqlite("abc"), UNKNOWN);
        // A database error with no code is not in a known class.
        assert_eq!(pair(&class_of_code(Backend::Sqlite, None)), UNKNOWN);
    }

    #[test]
    fn other_errors() {
        assert_eq!(class_of(DatabaseError::PoolTimedOut), UNAVAILABLE);
        assert_eq!(class_of(DatabaseError::PoolClosed), UNAVAILABLE);
        assert_eq!(class_of(DatabaseError::Protocol("x".into())), UNAVAILABLE);
        assert_eq!(class_of(DatabaseError::Io(std::io::Error::other("reset"))), UNAVAILABLE);
        assert_eq!(class_of(DatabaseError::Encode("bad value".into())), DATA);
        assert_eq!(
            pair(
                &match WriteError::classify(Backend::Sqlite, laravel::Error::msg("no database")) {
                    WriteError::Unavailable(_) => Class::Unavailable,
                    _ => Class::Unknown,
                }
            ),
            UNAVAILABLE
        );
    }

    #[test]
    fn the_text_has_no_value_of_the_event() {
        let error = WriteError::Refused {
            reason: RefusedReason::Data,
            code: Some("22021".into()),
            error: laravel::Error::msg("value \"secret@example.com\" is not valid"),
        };
        assert_eq!(error.code(), Some("22021"));
        let text = error.to_string();
        assert!(!text.contains("example.com"), "{text}");
        assert!(text.contains("22021"), "{text}");
    }
}
