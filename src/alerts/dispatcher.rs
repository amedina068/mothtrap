//! Reads the `issue_signals` rows that the Rust ingest wrote, matches them to the active alert
//! rules, and queues one notification for each channel.
//!
//! A rule matches a signal when:
//!
//! - its trigger is the kind of the signal (a threshold signal names its rule),
//! - its environment is empty or is the environment of the event,
//! - its `min_level` is empty or the issue level is as severe or more severe,
//! - for a threshold rule, the cooldown since the last alert has passed.
//!
//! A muted issue sends no alert. Each signal gets `processed_at`, also when no rule matches. A
//! signal that fails 5 times also gets `processed_at`.
//!
//! The jobs, `last_fired_at` and `processed_at` of a signal commit in one transaction. The queue
//! gets the jobs after the commit. When that push fails, the signal stays processed: a second
//! pass would send again to the channels that got the alert.
//!
//! A `new_issue` signal of a project with a linked repository also queues `FindSuspectCommits` in
//! the same transaction, also when no rule matches.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use laravel::cache;
use laravel::db::{self, Values, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;
use serde_json::Value;

use crate::alerts::json::php_decoded;
use crate::alerts::message::{AlertMessage, SignalParts};
use crate::jobs::send_alert_notification::SendAlertNotification;
use crate::models::{
    AlertRule, AlertRuleChannel, Issue, IssueId, IssueStatus, Level, NotificationChannel, Project, ProjectId,
    SignalKind,
};
use crate::services::suspect_commits;
use crate::support::{transaction, utc};

/// The most signals of one pass.
pub const BATCH: usize = 500;

/// After this many failed passes, a signal gets `processed_at`.
pub const MAX_ATTEMPTS: i16 = 5;

/// The cache lock that lets one dispatcher run at a time. It ends by itself if the process dies.
pub const LOCK: &str = "mothtrap:alert-dispatcher";

/// The seconds that the lock lives after the last refresh.
pub const LOCK_SECONDS: i64 = 120;

/// A pass refreshes the lock before a signal when this time passed since the last refresh.
const REFRESH_AFTER: Duration = Duration::from_secs(30);

/// The counts of one pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct DispatchResult {
    pub signals: u64,
    pub notifications: u64,
    pub skipped: u64,
    pub failed: u64,
}

impl DispatchResult {
    pub fn add(&mut self, other: Self) {
        self.signals += other.signals;
        self.notifications += other.notifications;
        self.skipped += other.skipped;
        self.failed += other.failed;
    }
}

/// One signal row. The kind is text, so a row with an unknown kind fails alone, not the pass.
#[derive(Debug, Clone, db::FromRow)]
struct SignalRow {
    id: i64,
    project_id: ProjectId,
    issue_id: IssueId,
    kind: String,
    event_id: Option<Uuid>,
    alert_rule_id: Option<i64>,
    data: Option<Value>,
    attempts: i16,
}

#[derive(Debug, Clone, Default, db::FromRow)]
struct EventRow {
    environment: Option<String>,
    release: Option<String>,
}

/// An active rule with its active channels.
struct ActiveRule {
    rule: AlertRule,
    channels: Vec<i64>,
}

/// The result of one signal.
enum Outcome {
    /// No rule matched, or the issue or the project is gone. Nothing committed.
    Skipped,
    /// The jobs and the signal committed, and the queue has the jobs.
    Queued(u64),
    /// The jobs and the signal committed, but the queue refused a job after the commit.
    PushFailed(laravel::Error),
}

/// Runs one pass over at most `limit` signals.
pub async fn run(limit: usize) -> laravel::Result<DispatchResult> {
    let lock = cache::lock(LOCK, LOCK_SECONDS.seconds())?;

    if !lock.acquire().await? {
        return Ok(DispatchResult::default());
    }

    let result = run_holding(&lock, limit).await;
    lock.release().await?;

    result
}

/// Runs one pass with `lock`, which the caller holds. The pass refreshes the lock before the first
/// signal and then each 30 seconds. When a refresh fails, the pass stops before the next signal,
/// because another dispatcher can hold the lock now.
pub async fn run_holding(lock: &cache::Lock, limit: usize) -> laravel::Result<DispatchResult> {
    let mut result = DispatchResult::default();
    let limit = i64::try_from(limit.max(1)).unwrap_or(i64::MAX);

    let signals: Vec<SignalRow> = db::query!(
        "SELECT id, project_id, issue_id, kind, event_id, alert_rule_id, data, attempts FROM issue_signals \
         WHERE processed_at IS NULL ORDER BY id LIMIT {limit}"
    )
    .select_as::<SignalRow>()
    .await?;

    if signals.is_empty() {
        return Ok(result);
    }

    let issues = issues(&signals).await?;
    let projects = projects(&issues).await?;
    let mut rules = active_rules(&signals).await?;
    let mut finds_suspects: HashMap<ProjectId, bool> = HashMap::new();
    let mut refreshed_at: Option<Instant> = None;

    for signal in signals {
        if refreshed_at.is_none_or(|at| at.elapsed() >= REFRESH_AFTER) {
            if !lock.refresh().await? {
                tracing::warn!(
                    signal = signal.id,
                    "The alert dispatcher lost its lock and stopped the pass."
                );
                break;
            }

            refreshed_at = Some(Instant::now());
        }

        result.signals += 1;

        let issue = issues.get(&signal.issue_id);
        let project = issue.and_then(|issue| projects.get(&issue.project_id));
        let project_rules = rules.get_mut(&signal.project_id).map_or(&mut [][..], Vec::as_mut_slice);

        match dispatch(&signal, issue, project, project_rules, &mut finds_suspects).await {
            Ok(Outcome::Skipped) => {
                result.skipped += 1;
                mark(&signal, true).await;
            }
            // Only the suspect commit job: no alert went out.
            Ok(Outcome::Queued(0)) => {
                result.skipped += 1;
            }
            Ok(Outcome::Queued(sent)) => {
                result.notifications += sent;
            }
            Ok(Outcome::PushFailed(error)) => {
                result.failed += 1;
                tracing::error!(
                    signal = signal.id,
                    error = %format_args!("{error:#}"),
                    "The queue refused an alert job after the commit. The signal does not run again."
                );
            }
            Err(error) => {
                result.failed += 1;

                let attempts = signal.attempts.saturating_add(1);
                let done = attempts >= MAX_ATTEMPTS;

                if done {
                    tracing::error!(
                        signal = signal.id,
                        attempts,
                        error = %format_args!("{error:#}"),
                        "The alert dispatcher stopped a signal."
                    );
                } else {
                    tracing::warn!(
                        signal = signal.id,
                        attempts,
                        error = %format_args!("{error:#}"),
                        "The alert dispatcher failed a signal."
                    );
                }

                mark(&signal, done).await;
            }
        }
    }

    Ok(result)
}

/// Adds one attempt, and sets `processed_at` when `done`. Only a signal that committed nothing comes
/// here, so a failed write only logs: the next pass reads the signal again.
async fn mark(signal: &SignalRow, done: bool) {
    if let Err(error) = write_mark(signal, done).await {
        tracing::warn!(
            signal = signal.id,
            error = %format_args!("{error:#}"),
            "The alert dispatcher could not mark a signal."
        );
    }
}

async fn write_mark(signal: &SignalRow, done: bool) -> laravel::Result<()> {
    let attempts = signal.attempts.saturating_add(1);
    let processed_at = done.then(utc::now);
    let id = signal.id;

    db::query!("UPDATE issue_signals SET processed_at = {processed_at}, attempts = {attempts} WHERE id = {id}")
        .update()
        .await?;

    Ok(())
}

async fn issues(signals: &[SignalRow]) -> laravel::Result<HashMap<IssueId, Issue>> {
    let ids: HashSet<IssueId> = signals.iter().map(|signal| signal.issue_id).collect();
    let issues = Issue::query().filter(Issue::id.is_in(ids)).get().await?;

    Ok(issues.into_iter().map(|issue| (issue.id, issue)).collect())
}

/// The projects of the issues. A project with a started delete is left out, so its signals send
/// nothing.
async fn projects(issues: &HashMap<IssueId, Issue>) -> laravel::Result<HashMap<ProjectId, Project>> {
    let ids: HashSet<ProjectId> = issues.values().map(|issue| issue.project_id).collect();
    let projects = Project::query()
        .filter(Project::id.is_in(ids) & Project::is_live())
        .get()
        .await?;

    Ok(projects.into_iter().map(|project| (project.id, project)).collect())
}

/// The active rules of the projects of the signals, with their active channels.
async fn active_rules(signals: &[SignalRow]) -> laravel::Result<HashMap<ProjectId, Vec<ActiveRule>>> {
    let project_ids: HashSet<ProjectId> = signals.iter().map(|signal| signal.project_id).collect();
    let rules = AlertRule::query()
        .filter(AlertRule::is_active.eq(true) & AlertRule::project_id.is_in(project_ids))
        .order_by(AlertRule::id.asc())
        .get()
        .await?;

    let rule_ids: Vec<i64> = rules.iter().map(|rule| rule.id).collect();
    let links = AlertRuleChannel::query()
        .filter(AlertRuleChannel::alert_rule_id.is_in(rule_ids))
        .get()
        .await?;
    let channel_ids: HashSet<i64> = links.iter().map(|link| link.notification_channel_id).collect();
    let mut active_channels: Vec<i64> = NotificationChannel::query()
        .filter(NotificationChannel::id.is_in(channel_ids) & NotificationChannel::is_active.eq(true))
        .pluck(NotificationChannel::id)
        .await?;
    active_channels.sort_unstable();

    let mut grouped: HashMap<ProjectId, Vec<ActiveRule>> = HashMap::new();

    for rule in rules {
        let mut channels: Vec<i64> = links
            .iter()
            .filter(|link| {
                link.alert_rule_id == rule.id && active_channels.binary_search(&link.notification_channel_id).is_ok()
            })
            .map(|link| link.notification_channel_id)
            .collect();
        channels.sort_unstable();

        grouped
            .entry(rule.project_id)
            .or_default()
            .push(ActiveRule { rule, channels });
    }

    Ok(grouped)
}

/// Queues the notifications of one signal, and the suspect commit job of a new issue. On success,
/// `rules` gets the new `last_fired_at`, so the cooldown of a threshold rule also applies to the
/// next signals of the same pass. `finds_suspects` keeps the answer of each project for the pass.
async fn dispatch(
    signal: &SignalRow,
    issue: Option<&Issue>,
    project: Option<&Project>,
    rules: &mut [ActiveRule],
    finds_suspects: &mut HashMap<ProjectId, bool>,
) -> laravel::Result<Outcome> {
    let kind = parse_kind(&signal.kind)?;

    let (Some(issue), Some(project)) = (issue, project) else {
        return Ok(Outcome::Skipped);
    };

    if issue.status == IssueStatus::Muted {
        return Ok(Outcome::Skipped);
    }

    let event = event(signal).await?;
    // A rule with no active channel sends nothing, so it does not count as fired. Else its
    // "Last alert" shows a time when no alert went out, for example on the default "New issues"
    // rule of a new project.
    let matched: Vec<&ActiveRule> = rules
        .iter()
        .filter(|rule| !rule.channels.is_empty() && matches(&rule.rule, kind, signal, issue, &event))
        .collect();

    let find_suspects = kind == SignalKind::NewIssue && project_finds_suspects(project.id, finds_suspects).await?;

    if matched.is_empty() && !find_suspects {
        return Ok(Outcome::Skipped);
    }

    let mut channels: Vec<i64> = Vec::new();

    for rule in &matched {
        for channel in &rule.channels {
            if !channels.contains(channel) {
                channels.push(*channel);
            }
        }
    }

    let rule_name = matched
        .iter()
        .map(|rule| rule.rule.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let rule_ids: Vec<i64> = matched.iter().map(|rule| rule.rule.id).collect();
    let message = AlertMessage::from_signal(
        SignalParts {
            kind: &signal.kind,
            event_id: signal.event_id.map(|id| id.to_string()),
            environment: event.environment,
            release: event.release,
            data: signal.data.clone().map_or(Value::Null, php_decoded),
        },
        issue,
        project,
        Some(rule_name),
    );
    let count = channels.len() as u64;
    let (signal_id, attempts) = (signal.id, signal.attempts.saturating_add(1));
    let fired_at = laravel::now().timestamp();
    let now = utc::civil(fired_at);

    let (issue_id, event_id) = (issue.id, signal.event_id);

    let committed = transaction::write(async |_| {
        for channel_id in &channels {
            SendAlertNotification {
                channel_id: *channel_id,
                message: message.clone(),
            }
            .dispatch()
            .await?;
        }

        if !rule_ids.is_empty() {
            db::table("alert_rules")
                .filter(col("id").is_in(rule_ids.clone()))
                .update(Values::new().set("last_fired_at", now).set("updated_at", now))
                .await?;
        }

        if find_suspects {
            suspect_commits::queue(issue_id, event_id).await?;
        }

        db::query!("UPDATE issue_signals SET processed_at = {now}, attempts = {attempts} WHERE id = {signal_id}")
            .update()
            .await?;

        Ok(())
    })
    .await;

    let outcome = match committed {
        Ok(()) => Outcome::Queued(count),
        Err(error) if error.is::<db::AfterCommitError>() => Outcome::PushFailed(error),
        Err(error) => return Err(error),
    };

    for rule in rules.iter_mut().filter(|rule| rule_ids.contains(&rule.rule.id)) {
        rule.rule.last_fired_at = Some(fired_at);
    }

    Ok(outcome)
}

/// Whether the project has a linked repository, from the answers of this pass or from the database.
async fn project_finds_suspects(project_id: ProjectId, known: &mut HashMap<ProjectId, bool>) -> laravel::Result<bool> {
    if let Some(finds) = known.get(&project_id) {
        return Ok(*finds);
    }

    let finds = suspect_commits::finds_suspects(project_id).await?;
    known.insert(project_id, finds);

    Ok(finds)
}

fn parse_kind(kind: &str) -> laravel::Result<SignalKind> {
    match kind {
        "new_issue" => Ok(SignalKind::NewIssue),
        "regression" => Ok(SignalKind::Regression),
        "threshold" => Ok(SignalKind::Threshold),
        other => Err(laravel::Error::msg(format!("The signal kind {other} does not exist."))),
    }
}

fn matches(rule: &AlertRule, kind: SignalKind, signal: &SignalRow, issue: &Issue, event: &EventRow) -> bool {
    if rule.trigger != kind {
        return false;
    }

    if kind == SignalKind::Threshold {
        if signal.alert_rule_id != Some(rule.id) {
            return false;
        }

        if let Some(last_fired_at) = rule.last_fired_at {
            let cooldown_ends = last_fired_at.as_second() + i64::from(rule.cooldown_minutes) * 60;

            if cooldown_ends > laravel::now().timestamp().as_second() {
                return false;
            }
        }
    }

    if let Some(environment) = &rule.environment
        && event.environment.as_ref() != Some(environment)
    {
        return false;
    }

    rule.min_level
        .is_none_or(|min_level| severity(issue.level) >= severity(min_level))
}

/// The severity of a level: debug 1 to fatal 6. The Rollbar level `critical` is between `error`
/// and `fatal`.
pub fn severity(level: Level) -> u8 {
    match level {
        Level::Debug => 1,
        Level::Info => 2,
        Level::Warning => 3,
        Level::Error => 4,
        Level::Critical => 5,
        Level::Fatal => 6,
    }
}

/// The environment and the release of the event of the signal. The retention job can delete the
/// event, then both are `None`.
async fn event(signal: &SignalRow) -> laravel::Result<EventRow> {
    let Some(event_id) = signal.event_id else {
        return Ok(EventRow::default());
    };
    let project_id = signal.project_id;

    let row = db::query!(
        "SELECT environment, \"release\" FROM events WHERE project_id = {project_id} AND event_id = {event_id} LIMIT 1"
    )
    .select_as::<EventRow>()
    .await?
    .into_iter()
    .next();

    Ok(row.unwrap_or_default())
}
