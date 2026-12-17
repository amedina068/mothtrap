//! The platforms that a user can choose for a project. The platform is a label. It selects the SDK
//! snippets of the first-run page.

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
    Other,
}

impl Platform {
    /// The platforms in the order of the select.
    pub const ALL: [Self; 8] = [
        Self::Laravel,
        Self::Php,
        Self::Javascript,
        Self::Vue,
        Self::React,
        Self::Node,
        Self::Python,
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
            Self::Other => "Other",
        }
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

#[cfg(test)]
mod tests {
    use super::Platform;

    /// The value of a platform is its serde name, the value that the forms send.
    #[test]
    fn a_platform_value_is_its_serde_name() {
        for platform in Platform::ALL {
            assert_eq!(serde_json::to_value(platform).unwrap(), platform.as_str());
        }
    }
}
