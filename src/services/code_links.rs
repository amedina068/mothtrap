//! The code link of a stack frame: the URL of the file and the line on GitHub. The issue page, the
//! REST API, the MCP server and the preview of the project settings use it.
//!
//! The link is `{web_url}/{owner}/{name}/blob/{commit or branch}/{path}#L{lineno}`. The commit
//! comes from `release_commits`. With no commit, the link opens the default branch, and
//! `source_ref` is `branch`. The URL holds only the saved link, a hex SHA or the encoded branch,
//! and the encoded path, so a frame from an SDK cannot add a host or a scheme. The link needs no
//! token: the browser of the user opens the repository with the GitHub login of the user.

use serde_json::{Map, Value, json};

use crate::integrations::github::paths::{self, FrameFile, PathRules};
use crate::models::{Event, ProjectId, ProjectRepository};
use crate::services::release_commits;
use crate::support::event_payload;

/// The most frames in the preview of the settings page.
pub const PREVIEW_FRAMES: usize = 20;

/// What the link opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceRef {
    /// The commit of the release. The line is the line of the event.
    Commit,
    /// The default branch. The line can be different.
    Branch,
}

impl SourceRef {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Branch => "branch",
        }
    }
}

/// The code links of one event.
#[derive(Debug, Clone)]
pub struct CodeLinks {
    /// `{web_url}/{owner}/{name}/blob/{ref}/`.
    base: String,
    reference: SourceRef,
    rules: PathRules,
}

impl CodeLinks {
    /// The links of an event of the repository link. `None` when the saved host is not HTTPS.
    pub fn new(link: &ProjectRepository, commit: Option<&str>, project_folder: Option<String>) -> Option<Self> {
        let web_url = link.web_url.trim_end_matches('/');

        if !web_url.starts_with("https://") {
            return None;
        }

        let (reference, tree) = match commit.filter(|sha| release_commits::is_sha(sha)) {
            Some(sha) => (SourceRef::Commit, sha.to_owned()),
            None => (SourceRef::Branch, paths::encode_path(&link.default_branch)),
        };
        let base = format!(
            "{web_url}/{}/{}/blob/{tree}/",
            paths::encode_path(&link.owner),
            paths::encode_path(&link.name)
        );

        Some(Self {
            base,
            reference,
            rules: PathRules::new(link.source_root.as_deref(), &link.strip_prefixes, project_folder),
        })
    }

    pub fn reference(&self) -> SourceRef {
        self.reference
    }

    /// The URL of the frame, or `None` when the frame gets no link.
    pub fn url(&self, frame: FrameFile<'_>, lineno: Option<u64>) -> Option<String> {
        let path = paths::repository_path(frame, &self.rules)?;

        Some(match lineno.filter(|line| *line > 0) {
            Some(line) => format!("{}{path}#L{line}", self.base),
            None => format!("{}{path}", self.base),
        })
    }
}

/// `{web_url}/{owner}/{name}/commit/{sha}`, or `None` when the saved host is not HTTPS or the SHA
/// is not 7 to 40 lowercase hex characters. The URL holds only the saved link and the hex SHA.
pub fn commit_url(link: &ProjectRepository, sha: &str) -> Option<String> {
    let web_url = link.web_url.trim_end_matches('/');

    if !web_url.starts_with("https://") || !release_commits::is_sha(sha) {
        return None;
    }

    Some(format!(
        "{web_url}/{}/{}/commit/{sha}",
        paths::encode_path(&link.owner),
        paths::encode_path(&link.name)
    ))
}

/// The repository link of the project, or `None`.
pub async fn link_for(project_id: ProjectId) -> laravel::Result<Option<ProjectRepository>> {
    ProjectRepository::query()
        .filter(ProjectRepository::project_id.eq(project_id))
        .first()
        .await
}

/// The code links of an event of the project, or `None` when the project has no repository link.
pub async fn for_event(
    project_id: ProjectId,
    release: Option<&str>,
    payload: &Map<String, Value>,
) -> laravel::Result<Option<CodeLinks>> {
    let Some(link) = link_for(project_id).await? else {
        return Ok(None);
    };

    links_for_link(&link, release, payload).await
}

async fn links_for_link(
    link: &ProjectRepository,
    release: Option<&str>,
    payload: &Map<String, Value>,
) -> laravel::Result<Option<CodeLinks>> {
    let commit = match release.filter(|release| !release.is_empty()) {
        Some(release) => release_commits::for_release(link.project_id, release).await?,
        None => None,
    };
    let folder = paths::project_folder(payload_frames(payload).into_iter().map(|frame| frame_file(frame, true)));

    Ok(CodeLinks::new(
        link,
        commit.as_ref().map(|commit| commit.sha.as_str()),
        folder,
    ))
}

/// The `source_url` and the `source_ref` of a frame. Both are null when the frame has no link.
pub fn frame_fields(links: Option<&CodeLinks>, frame: &Value, in_app: bool) -> (Value, Value) {
    let url = links.and_then(|links| {
        let lineno = frame.get("lineno").and_then(Value::as_u64);

        links
            .url(frame_file(frame, in_app), lineno)
            .map(|url| (url, links.reference()))
    });

    match url {
        Some((url, reference)) => (Value::String(url), Value::String(reference.as_str().to_owned())),
        None => (Value::Null, Value::Null),
    }
}

/// The file fields of a payload frame.
pub fn frame_file(frame: &Value, in_app: bool) -> FrameFile<'_> {
    FrameFile {
        filename: frame.get("filename").and_then(Value::as_str),
        abs_path: frame.get("abs_path").and_then(Value::as_str),
        in_app,
    }
}

/// Each frame object of the payload: the frames of each exception, then the frames of the stack
/// trace of a message.
pub fn payload_frames(payload: &Map<String, Value>) -> Vec<&Value> {
    let exceptions = payload
        .get("exception")
        .and_then(|exception| exception.get("values"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| value.get("stacktrace"));

    exceptions
        .chain(payload.get("stacktrace"))
        .filter_map(|stacktrace| stacktrace.get("frames").and_then(Value::as_array))
        .flatten()
        .filter(|frame| frame.is_object())
        .collect()
}

/// The preview of the settings page: the in-app frames of the latest event of the project, the
/// most recent call first, each with its link. `None` when the project has no event.
pub async fn preview(link: &ProjectRepository) -> laravel::Result<Option<Value>> {
    let event = Event::query()
        .filter(Event::project_id.eq(link.project_id))
        .order_by(Event::received_at.desc())
        .order_by(Event::id.desc())
        .first()
        .await?;
    let Some(event) = event else {
        return Ok(None);
    };
    let payload = event_payload::decode(&event.payload).unwrap_or_default();
    let links = links_for_link(link, event.release.as_deref(), &payload).await?;
    let frames: Vec<Value> = payload_frames(&payload)
        .into_iter()
        .rev()
        .filter(|frame| frame.get("in_app").and_then(Value::as_bool) == Some(true))
        .take(PREVIEW_FRAMES)
        .map(|frame| {
            let (source_url, source_ref) = frame_fields(links.as_ref(), frame, true);
            let path = frame
                .get("filename")
                .and_then(Value::as_str)
                .or_else(|| frame.get("abs_path").and_then(Value::as_str));

            json!({
                "path": path,
                "lineno": frame.get("lineno").and_then(Value::as_u64),
                "source_url": source_url,
                "source_ref": source_ref,
            })
        })
        .collect();

    Ok(Some(json!({
        "event_id": event.event_id.to_string(),
        "release": event.release,
        "frames": frames,
    })))
}
