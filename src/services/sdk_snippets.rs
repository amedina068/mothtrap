//! The setup snippets of the Mothtrap SDKs.
//!
//! `resources/data/sdk-snippets.json` holds the text. A group has snippets, or child groups. The
//! first-run page of a project shows all the groups with the values of the project. README.md
//! shows the groups and the test event, with example values, between the sdk-snippets markers. A
//! test makes sure that the two copies are the same.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const README_START: &str = "<!-- sdk-snippets:start -->";

pub const README_END: &str = "<!-- sdk-snippets:end -->";

const DATA: &str = include_str!("../../resources/data/sdk-snippets.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Data {
    pub placeholders: BTreeMap<String, Placeholder>,
    pub groups: Vec<Group>,
    pub test_event: TestEvent,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Placeholder {
    pub description: String,
    pub readme: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub label: String,
    pub summary: String,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    /// The child groups. The first-run page shows them in a section that is closed at first.
    #[serde(default)]
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub label: String,
    pub package: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub title: String,
    pub language: String,
    pub code: String,
    /// The code for another kind of file, in place of `code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<OtherCode>,
    /// The app starts the SDK with the code of this step. A person can miss it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starts_sdk: bool,
    /// The first error arrives with no optional step. These steps are the last ones.
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtherCode {
    pub title: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestEvent {
    pub title: String,
    pub description: String,
    pub language: String,
    pub code: String,
}

/// The `snippets` prop: the groups and the test event with each placeholder replaced.
#[derive(Debug, Clone, Serialize)]
pub struct Rendered {
    pub groups: Vec<Group>,
    pub test_event: TestEvent,
}

/// The data file. The build embeds it, so a broken file fails the tests, not a page.
pub fn data() -> laravel::Result<Data> {
    serde_json::from_str(DATA).map_err(|error| {
        laravel::Error::msg(format!(
            "The file resources/data/sdk-snippets.json is not valid: {error}"
        ))
    })
}

/// The groups and the test event, with each `{{NAME}}` replaced by its value.
pub fn render(values: &BTreeMap<&str, String>) -> laravel::Result<Rendered> {
    let data = data()?;
    let replace = |code: &str| {
        values.iter().fold(code.to_owned(), |code, (name, value)| {
            code.replace(&format!("{{{{{name}}}}}"), value)
        })
    };

    let groups = data
        .groups
        .into_iter()
        .map(|group| render_group(group, &replace))
        .collect();
    let test_event = TestEvent {
        code: replace(&data.test_event.code),
        ..data.test_event
    };

    Ok(Rendered { groups, test_event })
}

fn render_group(group: Group, replace: &impl Fn(&str) -> String) -> Group {
    Group {
        snippets: group
            .snippets
            .into_iter()
            .map(|snippet| Snippet {
                steps: snippet
                    .steps
                    .into_iter()
                    .map(|step| Step {
                        code: replace(&step.code),
                        other: step.other.map(|other| OtherCode {
                            code: replace(&other.code),
                            ..other
                        }),
                        ..step
                    })
                    .collect(),
                ..snippet
            })
            .collect(),
        groups: group
            .groups
            .into_iter()
            .map(|child| render_group(child, replace))
            .collect(),
        ..group
    }
}

/// The README block, markers included, with the example values.
pub fn readme_block() -> laravel::Result<String> {
    let data = data()?;
    let values = data
        .placeholders
        .iter()
        .map(|(name, placeholder)| (name.as_str(), placeholder.readme.clone()))
        .collect();
    let rendered = render(&values)?;

    let mut lines = vec![
        README_START.to_owned(),
        "<!-- resources/data/sdk-snippets.json makes this block. If you change the file, change this block to match. `cargo test --test sdk_snippets` compares them. -->".to_owned(),
        String::new(),
    ];

    for group in &rendered.groups {
        readme_group(group, 3, &mut lines);
    }

    let test = &rendered.test_event;
    lines.extend([
        format!("### {}", test.title),
        String::new(),
        test.description.clone(),
        String::new(),
        format!("```{}", test.language),
        test.code.clone(),
        "```".to_owned(),
        README_END.to_owned(),
    ]);

    Ok(lines.join("\n"))
}

/// The lines of one group: a heading of the given level, the summary, a `<details>` block for
/// each snippet, then each child group one level lower.
fn readme_group(group: &Group, level: usize, lines: &mut Vec<String>) {
    lines.extend([
        format!("{} {}", "#".repeat(level), group.label),
        String::new(),
        group.summary.clone(),
        String::new(),
    ]);

    for snippet in &group.snippets {
        lines.push("<details>".to_owned());
        lines.push(format!(
            "<summary><b>{}</b> (<code>{}</code>)</summary>",
            snippet.label, snippet.package
        ));
        lines.push(String::new());

        if let Some(note) = &snippet.note {
            lines.extend([note.clone(), String::new()]);
        }

        let first_optional = snippet.steps.iter().position(|step| step.optional);

        for (number, step) in snippet.steps.iter().enumerate() {
            if first_optional == Some(number) {
                lines.extend(["**Optional**".to_owned(), String::new()]);
            }

            lines.extend([format!("{}. {}", number + 1, step.title), String::new()]);
            readme_code(&step.language, &step.code, lines);

            if let Some(other) = &step.other {
                lines.extend([format!("   {}", other.title), String::new()]);
                readme_code(&step.language, &other.code, lines);
            }
        }

        lines.extend(["</details>".to_owned(), String::new()]);
    }

    for child in &group.groups {
        readme_group(child, level + 1, lines);
    }
}

/// A code block inside a step of the list.
fn readme_code(language: &str, code: &str, lines: &mut Vec<String>) {
    lines.push(format!("   ```{language}"));
    lines.extend(code.split('\n').map(|line| {
        if line.is_empty() {
            String::new()
        } else {
            format!("   {line}")
        }
    }));
    lines.extend(["   ```".to_owned(), String::new()]);
}
