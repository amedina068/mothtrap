//! The recent use of the Sentry and Rollbar keys. v0.4.0 deprecates both protocols. The project
//! notice, the badge of the Projects page and the `legacy_protocols` check of `doctor` read it.
//! The data is `project_keys.kind` and `project_keys.last_used_at`, so no table is new.

use std::collections::BTreeMap;

use laravel::db::col;
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::models::{KeyKind, Project, ProjectId, ProjectKey};
use crate::support::utc;

/// A key use in this number of days counts as recent.
pub const RECENT_DAYS: i64 = 7;

/// The last use of one legacy protocol in one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyUse {
    pub project_id: ProjectId,
    /// `Sentry` or `Rollbar`.
    pub protocol: KeyKind,
    pub last_used_at: Timestamp,
}

impl LegacyUse {
    /// The name of the protocol for a person: `Sentry` or `Rollbar`.
    pub fn label(&self) -> &'static str {
        protocol_label(self.protocol)
    }
}

/// The name of a legacy protocol for a person.
pub fn protocol_label(kind: KeyKind) -> &'static str {
    match kind {
        KeyKind::Rollbar => "Rollbar",
        _ => "Sentry",
    }
}

/// The time where "recent" starts: `RECENT_DAYS` before now.
pub fn recent_since() -> Timestamp {
    let now = laravel::now().timestamp();

    // A `Timestamp` takes no calendar units, so the span is in hours.
    now.checked_sub((RECENT_DAYS * 24).hours()).unwrap_or(now)
}

/// The legacy protocols that each live project used in the last `RECENT_DAYS` days, with the
/// last use of each one. `projects` limits the list to these projects. The list is in the order
/// of the project id, then Rollbar before Sentry.
pub async fn recent(projects: Option<Vec<ProjectId>>) -> laravel::Result<Vec<LegacyUse>> {
    if projects.as_ref().is_some_and(Vec::is_empty) {
        return Ok(Vec::new());
    }

    let mut query = ProjectKey::query()
        .filter(ProjectKey::kind.is_in(vec![KeyKind::Sentry, KeyKind::Rollbar]))
        .filter(col("last_used_at").ge(utc::civil(recent_since())));
    if let Some(projects) = projects {
        query = query.filter(ProjectKey::project_id.is_in(projects));
    }
    let keys = query.get().await?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<ProjectId> = keys.iter().map(|key| key.project_id).collect();
    let live: Vec<ProjectId> = Project::query()
        .filter(Project::id.is_in(ids) & Project::is_live())
        .pluck(Project::id)
        .await?;

    let mut uses: BTreeMap<(ProjectId, &'static str), LegacyUse> = BTreeMap::new();
    for key in keys {
        let Some(last_used_at) = key.last_used_at else {
            continue;
        };
        if !live.contains(&key.project_id) {
            continue;
        }
        uses.entry((key.project_id, protocol_label(key.kind)))
            .and_modify(|current| current.last_used_at = current.last_used_at.max(last_used_at))
            .or_insert(LegacyUse {
                project_id: key.project_id,
                protocol: key.kind,
                last_used_at,
            });
    }

    Ok(uses.into_values().collect())
}
