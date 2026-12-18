//! The path in the repository of a stack frame. `.council/github-integration/PLAN.md`, section
//! 5.2, gives the rules:
//!
//! 1. Only an in-app frame gets a path.
//! 2. A relative `filename` is the path.
//! 3. Else `abs_path` loses the first prefix of the link that matches. A `*` matches one segment.
//! 4. Else `abs_path` loses the project folder of the event.
//! 5. A leading `./` and the `webpack://` and `vite://` prefixes go.
//! 6. The source root of a monorepo goes in front.
//! 7. An empty, absolute or too long path, a `..` segment and a control character give no path.
//! 8. Each segment is encoded for a URL.
//!
//! The SDK sends the frame, so each value here is untrusted. The result has only encoded segments,
//! so a frame cannot add a host, a scheme, a query or a fragment to the link.

/// The longest path in bytes, before the encoding.
pub const MAX_PATH_BYTES: usize = 1024;

/// The file fields of one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameFile<'a> {
    pub filename: Option<&'a str>,
    pub abs_path: Option<&'a str>,
    pub in_app: bool,
}

/// The path rules of one repository link and one event.
#[derive(Debug, Clone, Default)]
pub struct PathRules {
    /// The folder of the app in a monorepo, with no slash at the start or at the end.
    source_root: Option<String>,
    /// Each prefix of the link, split at each `*`. Each prefix ends with a `/`.
    prefixes: Vec<Vec<String>>,
    /// The project folder of the event, with its last `/`.
    project_folder: Option<String>,
}

impl PathRules {
    pub fn new(source_root: Option<&str>, strip_prefixes: &[String], project_folder: Option<String>) -> Self {
        let source_root = source_root
            .map(|root| root.trim_matches('/'))
            .filter(|root| !root.is_empty())
            .map(str::to_owned);
        let prefixes = strip_prefixes
            .iter()
            .filter(|prefix| !prefix.is_empty())
            .map(|prefix| {
                let prefix = if prefix.ends_with('/') {
                    prefix.clone()
                } else {
                    format!("{prefix}/")
                };

                prefix.split('*').map(str::to_owned).collect()
            })
            .collect();

        Self {
            source_root,
            prefixes,
            project_folder,
        }
    }
}

/// The encoded path of the frame in the repository, or `None` when the frame gets no link.
pub fn repository_path(frame: FrameFile<'_>, rules: &PathRules) -> Option<String> {
    plain_path(frame, rules).map(|path| encode_path(&path))
}

/// The path of the frame in the repository, not encoded, or `None` when the frame gets no link.
/// The GitHub API takes this form in a query parameter and in a GraphQL variable.
pub fn plain_path(frame: FrameFile<'_>, rules: &PathRules) -> Option<String> {
    if !frame.in_app {
        return None;
    }

    let path = relative_filename(frame.filename).or_else(|| from_abs_path(frame, rules))?;
    let path = without_bundler_prefix(path);
    let path = match &rules.source_root {
        Some(root) => format!("{root}/{path}"),
        None => path.to_owned(),
    };

    is_safe(&path).then_some(path)
}

/// The project folder of an event, with its last `/`: the part of `abs_path` before the relative
/// `filename` of a frame. sentry-php sends the relative `filename` with a leading `/`.
pub fn project_folder<'a>(frames: impl IntoIterator<Item = FrameFile<'a>>) -> Option<String> {
    frames.into_iter().find_map(|frame| {
        let (abs_path, filename) = (frame.abs_path?, frame.filename?);
        let relative = filename.trim_start_matches('/');

        if relative.is_empty() || filename == abs_path {
            return None;
        }

        let folder = abs_path.strip_suffix(relative)?;

        (folder.ends_with('/') && folder.len() > 1).then(|| folder.to_owned())
    })
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Encodes each segment of a path for a URL. Only the unreserved characters of RFC 3986 stay.
pub fn encode_path(path: &str) -> String {
    path.split('/').map(encode_segment).collect::<Vec<_>>().join("/")
}

fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());

    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }

    encoded
}

/// Rule 2: the `filename` when it is relative.
fn relative_filename(filename: Option<&str>) -> Option<&str> {
    let filename = without_bundler_prefix(filename?);

    (!filename.is_empty() && !is_absolute(filename)).then_some(filename)
}

/// Rules 3 and 4: `abs_path` (else `filename`) with no prefix or no project folder.
fn from_abs_path<'a>(frame: FrameFile<'a>, rules: &PathRules) -> Option<&'a str> {
    let abs_path = frame.abs_path.or(frame.filename)?;

    rules
        .prefixes
        .iter()
        .find_map(|pieces| strip_glob(abs_path, pieces))
        .or_else(|| {
            rules
                .project_folder
                .as_deref()
                .and_then(|folder| abs_path.strip_prefix(folder))
        })
}

/// The rest of `path` after a prefix. Each `*` between two pieces matches one segment.
fn strip_glob<'a>(path: &'a str, pieces: &[String]) -> Option<&'a str> {
    let (first, rest) = pieces.split_first()?;
    let path = path.strip_prefix(first.as_str())?;

    match_rest(path, rest)
}

fn match_rest<'a>(path: &'a str, pieces: &[String]) -> Option<&'a str> {
    let Some((piece, rest)) = pieces.split_first() else {
        return Some(path);
    };
    let segment_end = path.find('/').unwrap_or(path.len());

    // The `*` takes one or more characters of the segment. The next piece must follow it.
    (1..=segment_end)
        .filter(|end| path.is_char_boundary(*end))
        .find_map(|end| {
            path[end..]
                .strip_prefix(piece.as_str())
                .and_then(|after| match_rest(after, rest))
        })
}

/// Rule 5: no `webpack:///`, `webpack://<name>/`, `vite://` and no leading `./`.
fn without_bundler_prefix(path: &str) -> &str {
    let mut path = path;

    if let Some(rest) = path.strip_prefix("webpack://") {
        path = match rest.strip_prefix('/') {
            Some(rest) => rest,
            None => rest.split_once('/').map_or("", |(_, rest)| rest),
        };
    } else if let Some(rest) = path.strip_prefix("vite://") {
        path = rest;
    }

    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }

    path
}

fn is_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';

    path.starts_with('/') || path.starts_with('\\') || drive || path.contains("://")
}

/// Rule 7.
fn is_safe(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PATH_BYTES
        && !is_absolute(path)
        && !path.chars().any(char::is_control)
        && !path.split(['/', '\\']).any(|segment| segment == "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_frame<'a>(filename: Option<&'a str>, abs_path: Option<&'a str>) -> FrameFile<'a> {
        FrameFile {
            filename,
            abs_path,
            in_app: true,
        }
    }

    fn rules(prefixes: &[&str]) -> PathRules {
        let prefixes: Vec<String> = prefixes.iter().map(|prefix| (*prefix).to_owned()).collect();

        PathRules::new(None, &prefixes, None)
    }

    #[test]
    fn rule_1_only_an_in_app_frame_gets_a_path() {
        let frame = FrameFile {
            filename: Some("vendor/laravel/framework/src/Kernel.php"),
            abs_path: None,
            in_app: false,
        };

        assert_eq!(repository_path(frame, &PathRules::default()), None);
    }

    #[test]
    fn rule_2_a_relative_filename_is_the_path() {
        let frame = app_frame(
            Some("app/Services/Payments.php"),
            Some("/var/www/html/app/Services/Payments.php"),
        );

        assert_eq!(
            repository_path(frame, &rules(&["/somewhere/else/"])).as_deref(),
            Some("app/Services/Payments.php")
        );
    }

    #[test]
    fn rule_3_the_first_matching_prefix_goes() {
        let frame = app_frame(None, Some("/var/www/html/app/X.php"));

        assert_eq!(
            repository_path(frame, &rules(&["/srv/", "/var/www/html/", "/var/"])).as_deref(),
            Some("app/X.php")
        );
    }

    #[test]
    fn rule_3_a_star_matches_one_segment() {
        let frame = app_frame(None, Some("/home/forge/shop/releases/20261216100000/app/X.php"));
        let rules = rules(&["/home/forge/shop/releases/*/"]);

        assert_eq!(repository_path(frame, &rules).as_deref(), Some("app/X.php"));

        // The star matches exactly one segment, and it does not match an empty segment.
        let nested = app_frame(None, Some("/home/forge/shop/releases/2026/12/app/X.php"));
        assert_eq!(repository_path(nested, &rules).as_deref(), Some("12/app/X.php"));
        let empty = app_frame(None, Some("/home/forge/shop/releases//app/X.php"));
        assert_eq!(repository_path(empty, &rules).as_deref(), None);
    }

    #[test]
    fn rule_3_a_prefix_with_no_last_slash_gets_one() {
        let frame = app_frame(None, Some("/var/task/app/X.php"));

        assert_eq!(
            repository_path(frame, &rules(&["/var/task"])).as_deref(),
            Some("app/X.php")
        );

        let other = app_frame(None, Some("/var/tasks/app/X.php"));
        assert_eq!(repository_path(other, &rules(&["/var/task"])), None);
    }

    #[test]
    fn rule_3_reads_an_absolute_filename_when_there_is_no_abs_path() {
        let frame = app_frame(Some("/var/www/html/app/X.php"), None);

        assert_eq!(
            repository_path(frame, &rules(&["/var/www/html/"])).as_deref(),
            Some("app/X.php")
        );
    }

    #[test]
    fn rule_4_the_project_folder_comes_from_another_frame() {
        let frames = [
            app_frame(
                Some("/var/www/html/routes/web.php"),
                Some("/var/www/html/routes/web.php"),
            ),
            app_frame(Some("app/Jobs/Sync.php"), Some("/var/www/html/app/Jobs/Sync.php")),
        ];
        let folder = project_folder(frames);
        assert_eq!(folder.as_deref(), Some("/var/www/html/"));

        let rules = PathRules::new(None, &[], folder);
        assert_eq!(repository_path(frames[0], &rules).as_deref(), Some("routes/web.php"));
    }

    #[test]
    fn rule_4_a_sentry_php_filename_with_a_leading_slash_gives_the_folder() {
        let frame = app_frame(
            Some("/app/Services/InvoiceMailer.php"),
            Some("/var/www/html/app/Services/InvoiceMailer.php"),
        );
        let folder = project_folder([frame]);
        assert_eq!(folder.as_deref(), Some("/var/www/html/"));

        let rules = PathRules::new(None, &[], folder);
        assert_eq!(
            repository_path(frame, &rules).as_deref(),
            Some("app/Services/InvoiceMailer.php")
        );
    }

    #[test]
    fn rule_4_a_frame_with_the_same_two_paths_gives_no_folder() {
        let frame = app_frame(Some("/app/src/deliver.js"), Some("/app/src/deliver.js"));

        assert_eq!(project_folder([frame]), None);
        assert_eq!(repository_path(frame, &PathRules::default()), None);
    }

    #[test]
    fn rule_5_bundler_prefixes_and_dot_slash_go() {
        for (filename, expected) in [
            ("./app/X.php", "app/X.php"),
            ("webpack:///src/main.ts", "src/main.ts"),
            ("webpack://shop/./src/main.ts", "src/main.ts"),
            ("vite://resources/js/app.ts", "resources/js/app.ts"),
        ] {
            let frame = app_frame(Some(filename), None);

            assert_eq!(
                repository_path(frame, &PathRules::default()).as_deref(),
                Some(expected),
                "{filename}"
            );
        }
    }

    #[test]
    fn rule_6_the_source_root_goes_in_front() {
        let frame = app_frame(Some("app/X.php"), None);

        for root in ["apps/shop", "/apps/shop/", "apps/shop/"] {
            let rules = PathRules::new(Some(root), &[], None);

            assert_eq!(repository_path(frame, &rules).as_deref(), Some("apps/shop/app/X.php"));
        }
    }

    #[test]
    fn rule_7_an_unsafe_path_gets_no_link() {
        let long = "a/".repeat(600);

        for filename in [
            "../etc/passwd",
            "app/../../secret.php",
            "app\\..\\secret.php",
            "app/X\u{0}.php",
            "app/X\n.php",
            long.as_str(),
            "https://shop.example.com/build/app.js",
            "C:\\shop\\app\\X.php",
        ] {
            let frame = app_frame(Some(filename), None);

            assert_eq!(repository_path(frame, &PathRules::default()), None, "{filename:?}");
        }

        // An absolute path after all the rules.
        let frame = app_frame(None, Some("/srv/shop/app/X.php"));
        assert_eq!(repository_path(frame, &rules(&["/var/www/"])), None);
        // An empty path.
        let frame = app_frame(None, Some("/var/www/"));
        assert_eq!(repository_path(frame, &rules(&["/var/www/"])), None);
    }

    #[test]
    fn rule_8_each_segment_is_encoded() {
        let frame = app_frame(Some("app/My File#1.php"), None);

        assert_eq!(
            repository_path(frame, &PathRules::default()).as_deref(),
            Some("app/My%20File%231.php")
        );
        assert_eq!(encode_path("app/ünï?x=1&y.php"), "app/%C3%BCn%C3%AF%3Fx%3D1%26y.php");
    }
}
