//! Reads the `issue_signals` rows that the Rust ingest wrote, matches them to the active alert
//! rules, and queues one notification for each channel.
//!
//! A rule matches a signal when:
//!
//! - its trigger is the kind of the signal (a threshold signal names its rule),
//! - its environment is empty or is the environment of the event,
//! - its `min_level` is empty or the issue level is as severe or more severe,
//! - for a threshold rule, the cooldown since the last alert of the rule for this issue has passed,
//!   and the rule is below `RULE_LIMIT`.
//!
//! An event can raise the level of an issue. The signal then has `previous_level`, and each
//! `new_issue` rule whose `min_level` is between the two levels matches one time. A `regression`
//! rule matches too when the issue is a regression. A `new_issue` rule sends the alerts for a rise
//! for at most `RULE_LIMIT` issues in `RISE_MINUTES`.
//!
//! The first alert of an issue and each alert of a `regression` rule have no limit. The ingest
//! writes one `new_issue` signal for each issue. An issue comes back, and then rises to the level
//! of a rule, one time for each resolve.
//!
//! A muted issue sends no alert, and a resolved issue sends no alert for a rise. Each signal gets
//! `processed_at`, also when no rule matches. A signal that fails 5 times also gets `processed_at`.
//!
//! The jobs, the times of the last alert and `processed_at` of a signal commit in one transaction.
//! The transaction starts with `processed_at`, so only one dispatcher can send a signal. The queue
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
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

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

/// The most issues that one threshold rule alerts for in one cooldown. Each issue has its own
/// cooldown, so without this limit a fault that touches 300 issues sends 300 alerts at once.
///
/// The alerts of a `new_issue` rule for a rise of the level have the same limit in `RISE_MINUTES`.
pub const RULE_LIMIT: usize = 10;

/// The minutes of the limit of the alerts for a rise. Only a threshold rule has a cooldown in the
/// form, so the other rules use this time.
pub const RISE_MINUTES: i32 = 60;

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

#[derive(Debug, Clone, db::FromRow)]
struct EventRow {
    environment: Option<String>,
    release: Option<String>,
}

/// An active rule with its active channels.
struct ActiveRule {
    rule: AlertRule,
    channels: Vec<i64>,
}

/// The level of the issue when the ingest wrote the signal.
struct SignalLevels {
    level: Level,
    /// The level before the event of the signal, when that event raised it.
    previous: Option<Level>,
}

impl SignalLevels {
    /// A signal of v0.9.2 has no level, so it uses the level of the issue.
    fn of(signal: &SignalRow, issue: &Issue) -> Self {
        let read = |key: &str| {
            let text = signal.data.as_ref()?.get(key)?.as_str()?;
            Level::parse(text)
        };

        Self {
            level: read("level").unwrap_or(issue.level),
            previous: read("previous_level"),
        }
    }

    fn reach(&self, rule: &AlertRule) -> bool {
        rule.min_level
            .is_none_or(|min_level| self.level.severity() >= min_level.severity())
    }

    /// Whether the event of the signal raised the issue to the minimum level of the rule.
    fn cross(&self, rule: &AlertRule) -> bool {
        self.reach(rule)
            && rule
                .min_level
                .zip(self.previous)
                .is_some_and(|(min_level, previous)| previous.severity() < min_level.severity())
    }
}

/// The alerts that a rule with a limit sent in the time of its limit.
enum Sent {
    /// The rule sent an alert for this issue.
    ThisIssue,
    /// The rule sent alerts for this count of other issues.
    Others(usize),
}

/// The result of one signal.
enum Outcome {
    /// Another dispatcher processed the signal first.
    Taken,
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
    let rules = active_rules(&signals).await?;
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
        let project_rules = rules.get(&signal.project_id).map_or(&[][..], Vec::as_slice);

        match dispatch(&signal, issue, project, project_rules, &mut finds_suspects).await {
            Ok(Outcome::Skipped) => {
                result.skipped += 1;
                mark(&signal, true).await;
            }
            // `Queued(0)` is only the suspect commit job: no alert went out.
            Ok(Outcome::Taken | Outcome::Queued(0)) => {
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
/// here, so a failed write only logs: the next pass reads the signal again. The write does not touch
/// a signal that another dispatcher processed, because that signal would then send again.
async fn mark(signal: &SignalRow, done: bool) {
    if let Err(error) = write_mark(signal.id, signal.attempts, done).await {
        tracing::warn!(
            signal = signal.id,
            error = %format_args!("{error:#}"),
            "The alert dispatcher could not mark a signal."
        );
    }
}

/// Marks the signal `id`, which had `attempts` when the pass read it. The tests use it to show that
/// a signal that another dispatcher processed after that read stays processed.
pub async fn write_mark(id: i64, attempts: i16, done: bool) -> laravel::Result<()> {
    let attempts = attempts.saturating_add(1);
    let processed_at = done.then(utc::now);

    db::query!(
        "UPDATE issue_signals SET processed_at = {processed_at}, attempts = {attempts} \
         WHERE id = {id} AND processed_at IS NULL"
    )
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

/// Queues the notifications of one signal, and the suspect commit job of a new issue.
/// `finds_suspects` keeps the answer of each project for the pass.
async fn dispatch(
    signal: &SignalRow,
    issue: Option<&Issue>,
    project: Option<&Project>,
    rules: &[ActiveRule],
    finds_suspects: &mut HashMap<ProjectId, bool>,
) -> laravel::Result<Outcome> {
    let kind = parse_kind(&signal.kind)?;

    let (Some(issue), Some(project)) = (issue, project) else {
        return Ok(Outcome::Skipped);
    };

    if issue.status == IssueStatus::Muted || (issue.status == IssueStatus::Resolved && kind == SignalKind::Escalation) {
        return Ok(Outcome::Skipped);
    }

    let event = event(signal).await?;
    let levels = SignalLevels::of(signal, issue);
    // A rule with no active channel sends nothing, so it does not count as fired. Else its
    // "Last alert" shows a time when no alert went out, for example on the default "New issues"
    // rule of a new project.
    let matched: Vec<&ActiveRule> = rules
        .iter()
        .filter(|rule| !rule.channels.is_empty() && matches(&rule.rule, kind, signal, issue, &levels, event.as_ref()))
        .collect();
    let raised = levels.previous.is_some();
    let mut data = match kind {
        SignalKind::Threshold | SignalKind::Escalation => signal.data.clone().map_or(Value::Null, php_decoded),
        SignalKind::Regression if raised => signal.data.clone().map_or(Value::Null, php_decoded),
        // The level is for the dispatcher. The webhook body of these signals has no data.
        SignalKind::NewIssue | SignalKind::Regression => Value::Null,
    };

    if kind == SignalKind::Threshold
        && let Value::Object(data) = &mut data
    {
        // The level of the counted event is for the dispatcher only.
        data.remove("level");
    }

    let mut sending: Vec<&ActiveRule> = Vec::new();
    let mut limited_ids: Vec<i64> = Vec::new();

    for active in matched {
        let rule = &active.rule;
        let Some(minutes) = limit_minutes(rule, kind) else {
            sending.push(active);
            continue;
        };

        match sent(rule, issue.id, minutes).await? {
            Sent::ThisIssue if kind == SignalKind::Threshold => continue,
            Sent::ThisIssue => {}
            Sent::Others(count) if count >= RULE_LIMIT => {
                tracing::warn!(
                    rule = rule.id,
                    issue = issue.id.get(),
                    limit = RULE_LIMIT,
                    minutes,
                    "An alert rule is at its limit. The issue sends no alert."
                );
                continue;
            }
            Sent::Others(count) => {
                if count + 1 == RULE_LIMIT
                    && let Value::Object(data) = &mut data
                {
                    data.insert(
                        "rule_limit".to_owned(),
                        json!({ "alerts": RULE_LIMIT, "cooldown_minutes": minutes }),
                    );
                }
            }
        }

        limited_ids.push(rule.id);
        sending.push(active);
    }

    let find_suspects = kind == SignalKind::NewIssue && project_finds_suspects(project.id, finds_suspects).await?;

    if sending.is_empty() && !find_suspects {
        return Ok(Outcome::Skipped);
    }

    let mut channels: Vec<i64> = Vec::new();

    for rule in &sending {
        for channel in &rule.channels {
            if !channels.contains(channel) {
                channels.push(*channel);
            }
        }
    }

    let rule_name = sending
        .iter()
        .map(|rule| rule.rule.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let rule_ids: Vec<i64> = sending.iter().map(|rule| rule.rule.id).collect();
    // The issue page opens on the newest event, and that event can be a `warning` of an issue that
    // is `fatal` now. Link to the event of the signal while the database still has it.
    let links_event = event.is_some() && (raised || kind == SignalKind::Threshold);
    let event = event.unwrap_or(EventRow {
        environment: None,
        release: None,
    });
    let message = AlertMessage::from_signal(
        SignalParts {
            kind: &signal.kind,
            event_id: signal.event_id.map(|id| id.to_string()),
            links_event,
            environment: event.environment,
            release: event.release,
            data,
        },
        issue,
        project,
        Some(rule_name),
    );
    let count = channels.len() as u64;
    let (signal_id, attempts) = (signal.id, signal.attempts.saturating_add(1));
    let now = utc::now();

    let (issue_id, event_id) = (issue.id, signal.event_id);

    let committed = transaction::write(async |_| {
        // The lock of a dispatcher that stopped for more than 2 minutes can go to another
        // dispatcher. Only the first one changes this row, and only that one sends.
        let claimed = db::query!(
            "UPDATE issue_signals SET processed_at = {now}, attempts = {attempts} \
             WHERE id = {signal_id} AND processed_at IS NULL"
        )
        .update()
        .await?;

        if claimed == 0 {
            return Ok(false);
        }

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

        for rule_id in &limited_ids {
            db::query!(
                "INSERT INTO alert_rule_issues (alert_rule_id, issue_id, last_fired_at) \
                 VALUES ({rule_id}, {issue_id}, {now}) ON CONFLICT (alert_rule_id, issue_id) \
                 DO UPDATE SET last_fired_at = excluded.last_fired_at"
            )
            .statement()
            .await?;
        }

        if find_suspects {
            suspect_commits::queue(issue_id, event_id).await?;
        }

        Ok(true)
    })
    .await;

    match committed {
        Ok(true) => Ok(Outcome::Queued(count)),
        Ok(false) => Ok(Outcome::Taken),
        Err(error) if error.is::<db::AfterCommitError>() => Ok(Outcome::PushFailed(error)),
        Err(error) => Err(error),
    }
}

/// The minutes of the limit of a rule for a signal that it matches, or `None` when the alert has no
/// limit: the first alert of an issue, and each alert of a `regression` rule. An issue rises to the
/// level of that rule one time for each resolve, so these alerts cannot flood a channel.
fn limit_minutes(rule: &AlertRule, kind: SignalKind) -> Option<i32> {
    match (rule.trigger, kind) {
        (_, SignalKind::Threshold) => (rule.cooldown_minutes > 0).then_some(rule.cooldown_minutes),
        (SignalKind::NewIssue, SignalKind::Escalation | SignalKind::Regression) => Some(RISE_MINUTES),
        _ => None,
    }
}

/// Reads the alerts that a rule sent in the last `minutes`. `alert_rule_issues` has one row for
/// each issue, so the count of the rows is the count of the issues.
async fn sent(rule: &AlertRule, issue_id: IssueId, minutes: i32) -> laravel::Result<Sent> {
    let rule_id = rule.id;
    let start = utc::civil(Timestamp::from_second(
        laravel::now().timestamp().as_second() - i64::from(minutes) * 60,
    )?);
    let alerted: Vec<i64> = db::query!(
        "SELECT issue_id FROM alert_rule_issues WHERE alert_rule_id = {rule_id} AND last_fired_at > {start}"
    )
    .select_as::<i64>()
    .await?;

    Ok(if alerted.contains(&issue_id.get()) {
        Sent::ThisIssue
    } else {
        Sent::Others(alerted.len())
    })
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
        "escalation" => Ok(SignalKind::Escalation),
        other => Err(laravel::Error::msg(format!("The signal kind {other} does not exist."))),
    }
}

fn matches(
    rule: &AlertRule,
    kind: SignalKind,
    signal: &SignalRow,
    issue: &Issue,
    levels: &SignalLevels,
    event: Option<&EventRow>,
) -> bool {
    let triggered = match (rule.trigger, kind) {
        (SignalKind::NewIssue, SignalKind::NewIssue) | (SignalKind::Regression, SignalKind::Regression) => {
            levels.reach(rule)
        }
        (SignalKind::Threshold, SignalKind::Threshold) => signal.alert_rule_id == Some(rule.id) && levels.reach(rule),
        (SignalKind::NewIssue, SignalKind::Escalation | SignalKind::Regression) => levels.cross(rule),
        (SignalKind::Regression, SignalKind::Escalation) => issue.is_regression && levels.cross(rule),
        _ => false,
    };

    triggered
        && rule
            .environment
            .as_ref()
            .is_none_or(|environment| event.and_then(|event| event.environment.as_ref()) == Some(environment))
}

/// The event of the signal, or `None` when the retention job deleted it.
async fn event(signal: &SignalRow) -> laravel::Result<Option<EventRow>> {
    let Some(event_id) = signal.event_id else {
        return Ok(None);
    };
    let project_id = signal.project_id;

    Ok(db::query!(
        "SELECT environment, \"release\" FROM events WHERE project_id = {project_id} AND event_id = {event_id} LIMIT 1"
    )
    .select_as::<EventRow>()
    .await?
    .into_iter()
    .next())
}
