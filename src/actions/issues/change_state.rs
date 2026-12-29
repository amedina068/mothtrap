//! Applies one `IssueStateChange` to issues. The action locks the rows, reads the state again and
//! writes only the state columns that change. It never writes a column of the Rust ingest, for
//! example `last_seen` or `times_seen`. Each changed part (the status or the assignee) writes one
//! activity row. A change that changes no column writes nothing.
//!
//! Undo is a plain change with only the fields of the first change. The last change wins.

use laravel::db::{self, Values, col};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::alert_incidents;
use crate::models::{
    ActivityKind, CommitRef, IssueId, IssueStatus, MuteCondition, OrganizationUser, Project, ProjectId, User, UserId,
};
use crate::queries::issue_list;
use crate::services::project_access;
use crate::support::{transaction, utc};

use super::{IssueStateChange, MuteEnd, worse};

pub const NOT_A_MEMBER: &str = "The assignee must be a member who can open the project.";
pub const NO_RELEASE: &str = "The issue has no release. Resolve it with no release.";

/// The most issues of one bulk change.
pub const BULK_LIMIT: usize = 100;

/// Who changes an issue (`.council/github-integration/PLAN.md`, section 7.5).
#[derive(Debug, Clone, Copy)]
pub enum Actor<'a> {
    /// A member of the organization of the project. The action checks the role.
    User(&'a User),
    /// A commit of the repository link of the project. The action does not check a role: the
    /// caller has checked the repository link. The activity row has no user and holds the commit.
    Commit(&'a CommitRef),
}

impl<'a> From<&'a User> for Actor<'a> {
    fn from(user: &'a User) -> Self {
        Self::User(user)
    }
}

impl Actor<'_> {
    fn user_id(self) -> Option<UserId> {
        match self {
            Self::User(user) => Some(user.id),
            Self::Commit(_) => None,
        }
    }
}

/// The state columns of an issue after a change.
#[derive(Debug, Clone, db::FromRow)]
pub struct IssueState {
    pub id: IssueId,
    pub project_id: ProjectId,
    pub status: IssueStatus,
    pub is_regression: bool,
    pub resolved_at: Option<Timestamp>,
    pub resolved_in_release: Option<String>,
    pub resolved_in_next_release: bool,
    pub muted_until: Option<Timestamp>,
    pub mute_condition: Option<MuteCondition>,
    pub mute_target: Option<i64>,
    pub assigned_user_id: Option<UserId>,
    pub last_release: Option<String>,
    pub first_seen: Timestamp,
}

impl IssueState {
    /// True when the issue has this mute. The same mute again does not start the count again.
    fn has_mute(&self, end: MuteEnd) -> bool {
        self.status == IssueStatus::Muted
            && self.mute_condition == Some(end.condition())
            && match end {
                MuteEnd::Worse => true,
                MuteEnd::Events(count) => self.mute_target == Some(count),
            }
    }
}

const STATE_COLUMNS: [&str; 13] = [
    "id",
    "project_id",
    "status",
    "is_regression",
    "resolved_at",
    "resolved_in_release",
    "resolved_in_next_release",
    "muted_until",
    "mute_condition",
    "mute_target",
    "assigned_user_id",
    "last_release",
    "first_seen",
];

#[derive(Debug, Clone)]
struct Assignee {
    id: UserId,
    name: String,
}

pub(crate) struct ActivityRow {
    pub(crate) issue_id: IssueId,
    pub(crate) kind: ActivityKind,
    pub(crate) data: Option<Value>,
}

/// Applies the change to one issue of the project and returns its new state.
pub async fn change_one<'a>(
    project: &Project,
    issue_id: IssueId,
    actor: impl Into<Actor<'a>>,
    change: &IssueStateChange,
) -> laravel::Result<IssueState> {
    let actor = actor.into();
    authorize_actor(project, actor).await?;

    let state = transaction::write(async |_| {
        let assignee = resolve_assignee(project, change).await?;
        let current = locked(project.id, &[issue_id]).await?.pop().or_abort(404)?;
        let applied = apply(current, change, assignee.as_ref(), actor).await?;

        if applied.changed {
            forget_totals_after_commit(project.id).await?;
            close_incidents(change, &[issue_id]).await?;
        }

        record(actor, applied.activity).await?;

        Ok(applied.state)
    })
    .await?;

    Ok(state)
}

/// Applies the change to at most 100 issues of the project in one transaction, and returns how
/// many issues of the project it found. Ids of another project are ignored. The rows lock in the
/// order of their id, so two bulk changes always lock in the same order, and the activity rows go
/// in with one insert.
pub async fn change_many<'a>(
    project: &Project,
    ids: &[IssueId],
    actor: impl Into<Actor<'a>>,
    change: &IssueStateChange,
) -> laravel::Result<usize> {
    let actor = actor.into();
    authorize_actor(project, actor).await?;
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();

    let count = transaction::write(async |_| {
        let assignee = resolve_assignee(project, change).await?;
        let issues = locked(project.id, &ids).await?;
        let count = issues.len();
        let found: Vec<IssueId> = issues.iter().map(|issue| issue.id).collect();
        let mut activity = Vec::new();
        let mut changed = false;

        for current in issues {
            let applied = apply(current, change, assignee.as_ref(), actor).await?;
            changed |= applied.changed;
            activity.extend(applied.activity);
        }

        if changed {
            forget_totals_after_commit(project.id).await?;
            close_incidents(change, &found).await?;
        }

        record(actor, activity).await?;

        Ok(count)
    })
    .await?;

    Ok(count)
}

/// Applies the change to one locked issue of the project, inside the transaction of the caller,
/// and returns its new state, or `None` when the change wrote nothing. It changes no assignee. The
/// resolve by commit uses it after its own checks.
pub(crate) async fn change_locked(
    project_id: ProjectId,
    current: IssueState,
    actor: Actor<'_>,
    change: &IssueStateChange,
) -> laravel::Result<Option<IssueState>> {
    let issue_id = current.id;
    let applied = apply(current, change, None, actor).await?;

    if !applied.changed {
        return Ok(None);
    }

    forget_totals_after_commit(project_id).await?;
    close_incidents(change, &[issue_id]).await?;
    record(actor, applied.activity).await?;

    Ok(Some(applied.state))
}

/// A user must be able to open the project. A commit needs no role.
async fn authorize_actor(project: &Project, actor: Actor<'_>) -> laravel::Result<()> {
    match actor {
        Actor::User(user) => authorize(project, user).await,
        Actor::Commit(_) => Ok(()),
    }
}

/// Each member who can open the project can change its issues. Else 403.
pub(crate) async fn authorize(project: &Project, actor: &User) -> laravel::Result<()> {
    project_access::role_in(actor.id, project)
        .await?
        .or_abort(403)
        .map(|_| ())
}

/// The assignee among the members who can open the project. A user who does not exist, a user of
/// another organization and a member with no access get the same error, so the error does not show
/// which users exist.
///
/// Call it inside the transaction of the change. It locks the membership row, so a removal of the
/// member, or of the access of the member (`teams::unassign_lost_access`), waits for the commit and
/// then removes the new assignment too.
async fn resolve_assignee(project: &Project, change: &IssueStateChange) -> laravel::Result<Option<Assignee>> {
    let Some(user_id) = change.assignee_id.filter(|_| change.changes_assignee) else {
        return Ok(None);
    };

    let is_member = OrganizationUser::query()
        .filter(OrganizationUser::organization_id.eq(project.organization_id) & OrganizationUser::user_id.eq(user_id))
        .lock_for_update()
        .first()
        .await?
        .is_some();
    // The query runs after the lock, so it sees the access that no other request can change now.
    let user = if is_member {
        User::query()
            .filter(User::id.eq(user_id) & project_access::can_open(project.id))
            .first()
            .await?
    } else {
        None
    };

    match user {
        Some(user) => Ok(Some(Assignee {
            id: user.id,
            name: user.name,
        })),
        None => invalid!(assignee_id => NOT_A_MEMBER),
    }
}

/// The id of the member with this email, in any case, who can open the project. An unknown email,
/// the email of a user of another organization and the email of a member with no access all give
/// `None`. The REST API and the MCP tool `assign-issue` read `assignee_email` with it.
pub async fn member_by_email(project_id: ProjectId, email: &str) -> laravel::Result<Option<UserId>> {
    let email = email.trim().to_lowercase();

    db::table("users")
        .filter(project_access::can_open(project_id))
        .filter(db::raw!("lower(users.email) = {email}"))
        .value::<UserId>("users.id")
        .await
}

/// The state of the issues of the project that no person deleted, locked until the end of the transaction.
pub(crate) async fn locked(project_id: ProjectId, ids: &[IssueId]) -> laravel::Result<Vec<IssueState>> {
    db::table("issues")
        .select(STATE_COLUMNS)
        .filter(col("project_id").eq(project_id) & col("deleted_at").is_null())
        .filter(col("id").is_in(ids))
        .order_by(col("id").asc())
        .lock_for_update()
        .get()
        .await
}

/// Resets the cached issue totals of the project after the commit. A change of many issues
/// registers it one time.
pub(crate) async fn forget_totals_after_commit(project_id: ProjectId) -> laravel::Result<()> {
    db::after_commit(async move || issue_list::forget_totals(project_id).await).await
}

/// Closes the open incidents of the issues when the change resolves or mutes them.
async fn close_incidents(change: &IssueStateChange, issues: &[IssueId]) -> laravel::Result<()> {
    match change.status {
        Some(IssueStatus::Resolved | IssueStatus::Muted) => alert_incidents::close(issues).await,
        Some(IssueStatus::Unresolved) | None => Ok(()),
    }
}

/// The result of a change to one issue.
struct Applied {
    state: IssueState,
    activity: Vec<ActivityRow>,
    /// True when the change wrote a column.
    changed: bool,
}

/// Writes the changed columns of one issue and returns its new state and its activity rows.
async fn apply(
    current: IssueState,
    change: &IssueStateChange,
    assignee: Option<&Assignee>,
    actor: Actor<'_>,
) -> laravel::Result<Applied> {
    if change.in_next_release && current.last_release.is_none() {
        invalid!(in_next_release => NO_RELEASE);
    }

    let now = utc::now();
    let mut columns = Columns::default();

    match change.status {
        Some(IssueStatus::Resolved) => {
            columns.set(
                "status",
                current.status != IssueStatus::Resolved,
                IssueStatus::Resolved.as_str(),
            );
            columns.set("is_regression", current.is_regression, false);
            columns.set("resolved_at", current.resolved_at.map(utc::civil) != Some(now), now);

            if !change.in_next_release {
                columns.set(
                    "resolved_in_release",
                    current.resolved_in_release != change.in_release,
                    change.in_release.clone(),
                );
            }

            columns.set(
                "resolved_in_next_release",
                current.resolved_in_next_release != change.in_next_release,
                change.in_next_release,
            );

            columns.set("muted_until", current.muted_until.is_some(), None::<String>);
            columns.remove_mute_end(&current);
        }
        Some(IssueStatus::Unresolved) => {
            columns.set(
                "status",
                current.status != IssueStatus::Unresolved,
                IssueStatus::Unresolved.as_str(),
            );
            columns.set("resolved_at", current.resolved_at.is_some(), None::<String>);
            columns.set(
                "resolved_in_release",
                current.resolved_in_release.is_some(),
                None::<String>,
            );
            columns.set("resolved_in_next_release", current.resolved_in_next_release, false);
            columns.set("muted_until", current.muted_until.is_some(), None::<String>);
            columns.remove_mute_end(&current);
        }
        Some(IssueStatus::Muted) => {
            let until = change.muted_until.map(utc::civil);
            columns.set(
                "status",
                current.status != IssueStatus::Muted,
                IssueStatus::Muted.as_str(),
            );
            columns.set("muted_until", current.muted_until.map(utc::civil) != until, until);

            match change.mute_end {
                Some(end) if current.has_mute(end) => {}
                // The same mute again does not start its count again.
                None if until.is_some() && columns.names.is_empty() => {}
                None if until.is_some() => columns.set_mute(None, None, None, now),
                Some(end) => {
                    let usual = match end {
                        MuteEnd::Worse => Some(worse::usual_events(current.id, current.first_seen).await?),
                        MuteEnd::Events(_) => None,
                    };
                    columns.set_mute_end(end, usual, now);
                }
                None => columns.remove_mute_end(&current),
            }
        }
        None => {}
    }

    // One UPDATE reads the release in the database, so a release that the ingest writes at this
    // time is not lost.
    if change.in_next_release {
        columns.set("resolved_in_release", true, col("last_release"));
    }

    let status_changed = !columns.names.is_empty();
    let new_assignee = assignee.map(|assignee| assignee.id);

    if change.changes_assignee {
        columns.set(
            "assigned_user_id",
            current.assigned_user_id != new_assignee,
            new_assignee,
        );
    }

    if columns.names.is_empty() {
        return Ok(Applied {
            state: current,
            activity: Vec::new(),
            changed: false,
        });
    }

    let assignee_changed = columns.names.contains(&"assigned_user_id");
    let values = columns.values.set("updated_at", now);
    db::table("issues")
        .filter(col("id").eq(current.id))
        .update(values)
        .await?;

    let state: IssueState = db::table("issues")
        .select(STATE_COLUMNS)
        .filter(col("id").eq(current.id))
        .first()
        .await?
        .or_abort(404)?;
    let mut activity = Vec::new();

    if let Some(status) = change.status.filter(|_| status_changed) {
        activity.push(status_activity(&state, status, actor));
    }

    if assignee_changed {
        activity.push(match assignee {
            Some(assignee) => ActivityRow {
                issue_id: state.id,
                kind: ActivityKind::Assigned,
                data: Some(json!({ "assignee_id": assignee.id, "assignee_name": assignee.name })),
            },
            None => ActivityRow {
                issue_id: state.id,
                kind: ActivityKind::Unassigned,
                data: None,
            },
        });
    }

    Ok(Applied {
        state,
        activity,
        changed: true,
    })
}

fn status_activity(state: &IssueState, status: IssueStatus, actor: Actor<'_>) -> ActivityRow {
    if let (Actor::Commit(commit), IssueStatus::Resolved) = (actor, status) {
        let mut data = commit.activity_data(state.resolved_in_release.as_deref());

        if state.resolved_in_next_release {
            data["next_release"] = json!(true);
        }

        return ActivityRow {
            issue_id: state.id,
            kind: ActivityKind::ResolvedByCommit,
            data: Some(data),
        };
    }

    let (kind, data) = match status {
        IssueStatus::Resolved => match &state.resolved_in_release {
            None => (ActivityKind::Resolved, None),
            Some(release) if state.resolved_in_next_release => (
                ActivityKind::ResolvedInRelease,
                Some(json!({ "release": release, "next_release": true })),
            ),
            Some(release) => (ActivityKind::ResolvedInRelease, Some(json!({ "release": release }))),
        },
        IssueStatus::Unresolved => (ActivityKind::Unresolved, None),
        IssueStatus::Muted => (
            ActivityKind::Muted,
            match (state.muted_until, state.mute_condition) {
                (Some(until), _) => Some(json!({ "until": utc::iso(until) })),
                (None, Some(condition)) => Some(json!({ "condition": condition, "count": state.mute_target })),
                (None, None) => None,
            },
        ),
    };

    ActivityRow {
        issue_id: state.id,
        kind,
        data,
    }
}

/// Writes the activity rows with one insert. A row of a commit has no user.
pub(crate) async fn record(actor: Actor<'_>, activity: Vec<ActivityRow>) -> laravel::Result<()> {
    if activity.is_empty() {
        return Ok(());
    }

    let now = utc::now();
    let rows: Vec<Values> = activity
        .into_iter()
        .map(|row| {
            Values::new()
                .set("issue_id", row.issue_id)
                .set("user_id", actor.user_id())
                .set("type", row.kind.as_str())
                .set("data", row.data)
                .set("created_at", now)
        })
        .collect();

    db::table("issue_activity").insert(rows).await?;

    Ok(())
}

/// The columns that a change writes, and their names.
#[derive(Default)]
struct Columns {
    names: Vec<&'static str>,
    values: Values,
}

impl Columns {
    fn set(&mut self, name: &'static str, changed: bool, value: impl db::IntoExpr) {
        if changed {
            self.names.retain(|existing| *existing != name);
            self.names.push(name);
            self.values = std::mem::take(&mut self.values).set(name, value);
        }
    }

    /// Starts a mute that the ingest ends.
    fn set_mute_end(&mut self, end: MuteEnd, usual: Option<i64>, now: civil::DateTime) {
        let target = match end {
            MuteEnd::Worse => worse::target(usual.unwrap_or_default()),
            MuteEnd::Events(count) => count,
        };
        self.set_mute(Some(end.condition()), Some(target), usual, now);
    }

    /// Starts a mute that has an end. The database gives `times_seen`, so an event that the ingest
    /// writes at this time is not lost.
    fn set_mute(
        &mut self,
        condition: Option<MuteCondition>,
        target: Option<i64>,
        usual: Option<i64>,
        now: civil::DateTime,
    ) {
        self.set("mute_condition", true, condition.map(MuteCondition::as_str));
        self.set("mute_target", true, target);
        self.set("mute_usual", true, usual);
        self.set("mute_baseline", true, col("times_seen"));
        self.set("muted_at", true, now);
    }

    fn remove_mute_end(&mut self, current: &IssueState) {
        if current.mute_condition.is_some() || current.muted_until.is_some() {
            self.set("mute_condition", true, None::<String>);
            self.set("mute_target", true, None::<i64>);
            self.set("mute_usual", true, None::<i64>);
            self.set("mute_baseline", true, None::<i64>);
            self.set("muted_at", true, None::<String>);
        }
    }
}
