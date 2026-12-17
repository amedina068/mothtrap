//! Typed ids of the tenancy records (checklist TYP-1). A function that takes an organization id and
//! a user id cannot get the two values in the wrong order: the swap does not compile.
//!
//! Each id is an `i64` in the database, in JSON and in a route parameter. `Newtype` binds and
//! decodes the inner value, and `serde(transparent)` keeps the JSON a bare number.

use std::fmt;

use laravel::prelude::*;
use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($($(#[$meta:meta])* $name:ident;)+) => {$(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Newtype)]
        #[serde(transparent)]
        pub struct $name(i64);

        impl $name {
            pub const fn new(value: i64) -> Self {
                Self(value)
            }

            /// The `i64` of the database.
            pub const fn get(self) -> i64 {
                self.0
            }
        }

        impl From<i64> for $name {
            fn from(value: i64) -> Self {
                Self(value)
            }
        }

        impl From<$name> for i64 {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(formatter)
            }
        }
    )+};
}

ids! {
    /// `users.id`.
    UserId;
    /// `organizations.id`.
    OrganizationId;
    /// `projects.id`, also the project id of a Sentry DSN.
    ProjectId;
    /// `issues.id`.
    IssueId;
}

#[cfg(test)]
mod tests {
    use super::{IssueId, ProjectId};

    #[test]
    fn an_id_is_a_bare_number_in_json() {
        assert_eq!(serde_json::to_string(&ProjectId::new(42)).ok().as_deref(), Some("42"));
        assert_eq!(serde_json::from_str::<IssueId>("7").ok(), Some(IssueId::new(7)));
        assert!(serde_json::from_str::<IssueId>("\"7\"").is_err());
    }

    #[test]
    fn an_id_shows_as_its_number() {
        assert_eq!(
            format!("/projects/{}/issues/{}", ProjectId::new(3), IssueId::new(9)),
            "/projects/3/issues/9"
        );
    }
}
