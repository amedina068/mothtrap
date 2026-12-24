//! The short id of an issue: the prefix of `MOTHTRAP_ISSUE_PREFIX`, a dash and the issue id, for
//! example `MOTH-48213`. The issue id is unique in the instance, so the short id has no project
//! part. It needs no column: the app makes it from the id.

use crate::config::mothtrap::Mothtrap;
use crate::models::{Issue, IssueId, ProjectId};

/// The short id of the issue, for example `MOTH-48213`.
pub fn format(id: IssueId) -> String {
    format!("{}-{id}", prefix())
}

/// The issue id of a short id with the prefix of this instance, or `None` when the text is not a
/// short id. The case of the prefix does not matter, and spaces around the text do not count.
pub fn parse(text: &str) -> Option<IssueId> {
    parse_with(&prefix(), text)
}

/// The issue id of an issue id or a short id, for example `48213` or `MOTH-48213`. Other text,
/// and a short id with another prefix, give `None`.
pub fn id_or_short_id(text: &str) -> Option<IssueId> {
    let text = text.trim();

    if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
        return text.parse::<i64>().ok().map(IssueId::new);
    }

    parse(text)
}

/// The issue of the project that the short id names, or `None`. An issue of another project is
/// the same as an id that does not exist.
pub async fn find_in_project(project_id: ProjectId, text: &str) -> laravel::Result<Option<IssueId>> {
    let Some(id) = parse(text) else {
        return Ok(None);
    };
    let issue = Issue::query()
        .filter(Issue::id.eq(id) & Issue::project_id.eq(project_id) & Issue::is_live())
        .first()
        .await?;

    Ok(issue.map(|issue| issue.id))
}

/// The prefix of this instance, for example `MOTH`.
pub fn prefix() -> String {
    laravel::config().section::<Mothtrap>().issue_prefix.to_string()
}

fn parse_with(prefix: &str, text: &str) -> Option<IssueId> {
    let (head, digits) = text.trim().split_once('-')?;

    if !head.eq_ignore_ascii_case(prefix) || digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    digits.parse::<i64>().ok().filter(|id| *id > 0).map(IssueId::new)
}

#[cfg(test)]
mod tests {
    use super::parse_with;
    use crate::models::IssueId;

    #[test]
    fn a_short_id_is_the_prefix_a_dash_and_the_digits() {
        assert_eq!(parse_with("MOTH", "MOTH-48213"), Some(IssueId::new(48213)));
        assert_eq!(parse_with("MOTH", "moth-7"), Some(IssueId::new(7)));
        assert_eq!(parse_with("MOTH", " MOTH-7 "), Some(IssueId::new(7)));
        assert_eq!(parse_with("SHOP", "SHOP-12"), Some(IssueId::new(12)));
    }

    #[test]
    fn other_text_is_not_a_short_id() {
        for text in [
            "",
            "48213",
            "MOTH",
            "MOTH-",
            "MOTH-0",
            "MOTH-12abc",
            "MOTH-1-2",
            "MOTH--1",
            "MOTH-+1",
            "SHOP-12",
            "MOTHS-12",
            "MOTH 12",
            "MOTH-99999999999999999999",
        ] {
            assert_eq!(parse_with("MOTH", text), None, "{text}");
        }
    }
}
