//! The platforms that a user can choose for a project. The platform is a label. It selects the SDK
//! snippets of the first-run page.

use serde::Serialize;

/// The value and the label of each platform, in the order of the select.
pub const ALL: [(&str, &str); 8] = [
    ("laravel", "Laravel"),
    ("php", "PHP"),
    ("javascript", "JavaScript (browser)"),
    ("vue", "Vue"),
    ("react", "React"),
    ("node", "Node.js"),
    ("python", "Python"),
    ("other", "Other"),
];

/// One choice of the platform select.
#[derive(Debug, Clone, Serialize)]
pub struct PlatformOption {
    pub value: &'static str,
    pub label: &'static str,
}

/// The choices of the platform select: `[{value, label}]`.
pub fn options() -> Vec<PlatformOption> {
    ALL.iter()
        .map(|&(value, label)| PlatformOption { value, label })
        .collect()
}
