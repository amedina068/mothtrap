//! The platforms of a project. The platform is a label. It selects the SDK snippets of the first-run
//! page. A person chooses it, or the first event sets it.

use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// A platform of the project forms. The serde name is the value that the forms send and that
/// `projects.platform` stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Laravel,
    Php,
    Javascript,
    Vue,
    React,
    Node,
    Python,
    Django,
    Fastapi,
    Rust,
    Go,
    Other,
}

impl Platform {
    /// The platforms in the order of the select.
    pub const ALL: [Self; 12] = [
        Self::Laravel,
        Self::Php,
        Self::Javascript,
        Self::Vue,
        Self::React,
        Self::Node,
        Self::Python,
        Self::Django,
        Self::Fastapi,
        Self::Rust,
        Self::Go,
        Self::Other,
    ];

    /// The value in `projects.platform`, for example `javascript`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Laravel => "laravel",
            Self::Php => "php",
            Self::Javascript => "javascript",
            Self::Vue => "vue",
            Self::React => "react",
            Self::Node => "node",
            Self::Python => "python",
            Self::Django => "django",
            Self::Fastapi => "fastapi",
            Self::Rust => "rust",
            Self::Go => "go",
            Self::Other => "other",
        }
    }

    /// The text of the select, for example `JavaScript (browser)`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Laravel => "Laravel",
            Self::Php => "PHP",
            Self::Javascript => "JavaScript (browser)",
            Self::Vue => "Vue",
            Self::React => "React",
            Self::Node => "Node.js",
            Self::Python => "Python",
            Self::Django => "Django",
            Self::Fastapi => "FastAPI",
            Self::Rust => "Rust",
            Self::Go => "Go",
            Self::Other => "Other",
        }
    }
}

/// The section of the SDK documentation that tells how to send the user of the app. `platform` is
/// the value of `projects.platform`.
pub fn user_docs(platform: Option<&str>) -> &'static str {
    match platform {
        Some("laravel") => "https://github.com/amedina068/mothtrap-laravel#identify-the-user",
        Some("php") => "https://github.com/amedina068/mothtrap-php#identify-the-user",
        Some("python" | "django" | "fastapi") => "https://github.com/amedina068/mothtrap-python#identify-the-user",
        Some("rust") => "https://github.com/amedina068/mothtrap-rust#identify-the-user",
        Some("go") => "https://github.com/amedina068/mothtrap-go#identify-the-user",
        Some("node") => "https://github.com/amedina068/mothtrap-js/tree/main/node#identify-the-user",
        Some("vue") => "https://github.com/amedina068/mothtrap-js/tree/main/vue#identify-the-user",
        Some("react") => "https://github.com/amedina068/mothtrap-js/tree/main/react#identify-the-user",
        _ => "https://github.com/amedina068/mothtrap-js/tree/main/browser#identify-the-user",
    }
}

/// One choice of the platform select.
#[derive(Debug, Clone, Serialize)]
pub struct PlatformOption {
    pub value: &'static str,
    pub label: &'static str,
}

/// The choices of the platform select: `[{value, label}]`.
pub fn options() -> Vec<PlatformOption> {
    Platform::ALL
        .iter()
        .map(|platform| PlatformOption {
            value: platform.as_str(),
            label: platform.label(),
        })
        .collect()
}

/// The platform of a project whose first event has this SDK and this platform. An SDK of Mothtrap
/// says more than the platform of the event: the Laravel SDK sends `php`. `None` when Mothtrap does
/// not know the platform, for example for a test event of `curl`.
pub fn of_event(sdk: Option<&str>, platform: &str) -> Option<Platform> {
    let sdk = sdk.and_then(|name| {
        name.strip_prefix("mothtrap.")
            .or_else(|| name.strip_prefix("rustybar."))
    });

    match (sdk, platform) {
        (Some("php.laravel"), _) => Some(Platform::Laravel),
        (Some("javascript.vue"), _) => Some(Platform::Vue),
        (Some("javascript.react"), _) => Some(Platform::React),
        (_, "php") => Some(Platform::Php),
        (_, "javascript") => Some(Platform::Javascript),
        (_, "node") => Some(Platform::Node),
        (_, "python") => Some(Platform::Python),
        (_, "rust") => Some(Platform::Rust),
        (_, "go") => Some(Platform::Go),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Platform, of_event, user_docs};

    /// The value of a platform is its serde name, the value that the forms send.
    #[test]
    fn a_platform_value_is_its_serde_name() {
        for platform in Platform::ALL {
            assert_eq!(serde_json::to_value(platform).unwrap(), platform.as_str());
        }
    }

    #[test]
    fn rust_and_go_have_their_own_sdk() {
        for (name, platform) in [("rust", Platform::Rust), ("go", Platform::Go)] {
            assert_eq!(of_event(Some(&format!("mothtrap.{name}")), name), Some(platform));
            assert_eq!(of_event(None, name), Some(platform));
            assert_eq!(
                user_docs(Some(name)),
                format!("https://github.com/amedina068/mothtrap-{name}#identify-the-user")
            );
        }
    }
}
