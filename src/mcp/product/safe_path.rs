//! Which file path of a frame is safe. The sender writes the path, and an agent can put it in a
//! shell command or in a tool that opens files.
//!
//! The rule is a list of permitted characters, because a list of bad characters always misses one.
//! A letter or a digit of each script is permitted. The marks of real paths are permitted where
//! they are usual: `[slug]`, `(shop)`, `@modal`, `+page.svelte`, `users.$id.tsx`, `Program Files
//! (x86)`. In these places, no shell reads them as a command, a variable or a second path that
//! leaves the folder.

use crate::mcp::text::has_hidden;

/// Whether the path has only permitted text. A URL and a name such as `<anonymous>` are safe to
/// show, but they are not files of the repository. An absolute path is usual on a server.
pub fn is_safe(path: &str) -> bool {
    if path.is_empty() {
        return true;
    }

    if has_hidden(path) {
        return false;
    }

    if is_web(path) {
        return is_url(path);
    }

    // The module folder of Go writes a capital letter as `!` and the small letter.
    if path.contains('!') && !path.contains("/pkg/mod/") {
        return false;
    }

    // The runtime has no file for these frames.
    if let Some(name) = path.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')) {
        return !name.is_empty() && !name.contains(['/', '\\']) && is_plain(name);
    }

    match path.split_once(':') {
        // `webpack:///./src/pay.js?1a2b`, `node:internal/timers` or `blob:https://...`.
        Some((scheme, rest)) if is_scheme(scheme) => {
            if is_web(rest) {
                return is_url(rest);
            }

            let (rest, query) = match rest.split_once('?') {
                Some((file, query)) if rest.starts_with("//") => (file, query),
                _ => (rest, ""),
            };

            is_url(query) && is_plain(rest.trim_start_matches('/'))
        }
        // `C:\shop\Pay.cs`.
        Some((drive, rest)) if drive.len() == 1 && drive.starts_with(|char: char| char.is_ascii_alphabetic()) => {
            rest.starts_with(['/', '\\']) && is_plain(rest.trim_start_matches(['/', '\\']))
        }
        Some(_) => false,
        // `\\host\share` is a file of another computer.
        None if is_network_share(path) => false,
        None => is_plain(path.trim_start_matches(['/', '\\'])),
    }
}

/// The path with `/` as its separator, or `None` when it is not a safe path of the repository.
pub fn in_repository(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    let is_relative = !path.is_empty() && !path.starts_with('/') && !path.contains([':', '!']);
    let has_dots = path.split('/').any(|segment| segment == ".");

    (is_relative && !has_dots && !has_hidden(path) && is_plain(path)).then(|| path.to_owned())
}

fn is_web(path: &str) -> bool {
    path.starts_with("https://") || path.starts_with("http://")
}

fn is_network_share(path: &str) -> bool {
    let start = path.get(..2).unwrap_or_default();

    start.contains('\\') && start.chars().all(|char| matches!(char, '/' | '\\'))
}

/// A scheme that is not `file`, with 2 or more characters. One letter is a Windows drive.
fn is_scheme(scheme: &str) -> bool {
    scheme.len() > 1
        && scheme.starts_with(|char: char| char.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
        && !scheme.eq_ignore_ascii_case("file")
}

/// The characters of a URL, with no quote, no `;` and no `$(`.
fn is_url(url: &str) -> bool {
    let mut chars = url.chars().peekable();

    while let Some(char) = chars.next() {
        let permitted = match char {
            '$' => chars.peek() != Some(&'('),
            '-' | '.' | '_' | '~' | ':' | '/' | '?' | '#' | '[' | ']' | '@' | '!' | '&' | '(' | ')' | '*' | '+'
            | ',' | '=' | '%' => true,
            char => is_letter(char),
        };

        if !permitted {
            return false;
        }
    }

    true
}

/// Whether each character is permitted in its place, and no segment leaves the folder. `path` has
/// no root and no scheme.
fn is_plain(path: &str) -> bool {
    // The start of the path is the start of a segment.
    let mut before = '/';
    let mut chars = path.chars().enumerate().peekable();

    while let Some((index, char)) = chars.next() {
        let next = chars.peek().map(|next| next.1);

        if !is_permitted(index, before, char, next) {
            return false;
        }

        before = char;
    }

    has_safe_segments(path)
}

fn is_permitted(index: usize, before: char, char: char, next: Option<char>) -> bool {
    let starts_segment = matches!(before, '/' | '\\');

    // A word after a space can be a second path, an option or a variable.
    if before == ' ' {
        return is_letter(char) || matches!(char, '_' | '(' | '[') || (char == '-' && next == Some(' '));
    }

    match char {
        '/' | '\\' | '.' | '_' | ',' | '@' | '+' | '[' | ']' => true,
        // An option of a command starts with `-`.
        '-' => index > 0,
        // `users.$id.tsx` and `files.$.tsx`. `$HOME`, `$(` and `$[` are not permitted.
        '$' => index > 0 && next.is_some_and(|next| next.is_ascii_lowercase() || next == '.'),
        // A home folder, also after `=`.
        '~' => is_letter(before) || matches!(before, '_' | '-' | '.'),
        // zsh reads `=name` as the path of a command, and runs `=(name)`.
        '=' => !starts_segment && next != Some('('),
        // `/go/pkg/mod/github.com/!burnt!sushi/toml@v1.2.0`.
        '!' => next.is_some_and(|next| next.is_ascii_lowercase()) && (starts_segment || is_letter(before)),
        // `Program Files (x86)`.
        ' ' => !starts_segment && next.is_some(),
        // `@(.)` is a pattern of a shell, and `(.)photo` is a folder.
        '(' => !(matches!(before, '@' | '+') && next == Some('.')),
        // zsh runs the code in `file(e:code:)` and in `file(+code)` at the end of a word.
        ')' => next.is_some_and(|next| next != ' '),
        char => is_letter(char),
    }
}

/// A shell removes `\`, and it reads `.[.]` as a pattern, so `.\.` and `.[.]` can be `..`.
fn has_safe_segments(path: &str) -> bool {
    let has_backslash = path.contains('\\');
    let mut segments = path.split(['/', '\\']).enumerate().peekable();

    while let Some((index, segment)) = segments.next() {
        let next = segments.peek().map_or("", |next| next.1);
        let is_here = segment == "." && (!has_backslash || (index == 0 && !next.starts_with('.')));

        if !is_here && segment.split(' ').any(is_only_dots) {
            return false;
        }

        if segment.starts_with('.') && segment.contains(['[', '(']) {
            return false;
        }
    }

    true
}

fn is_only_dots(word: &str) -> bool {
    let word = word.trim_matches(['(', ')', '[', ']', '@', '+']);

    !word.is_empty() && word.bytes().all(|byte| byte == b'.')
}

/// A letter, a digit or a mark that belongs to the letter before it. macOS writes `é` as `e` and
/// U+0301, and the scripts of India write vowels as marks.
fn is_letter(char: char) -> bool {
    char.is_alphanumeric() || matches!(char, '\u{0300}'..='\u{036F}' | '\u{0900}'..='\u{0EFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_ascii_mark_is_permitted_only_in_its_place() {
        let bad = [
            '*', '?', '"', '\'', '`', ';', '|', '&', '<', '>', '{', '}', '#', '%', '^', '\n', '\t', '\u{0}',
        ];

        for mark in bad {
            for path in [
                format!("{mark}a"),
                format!("a{mark}b"),
                format!("src/a{mark}"),
                format!("a/{mark}/b"),
            ] {
                assert!(!is_safe(&path), "{path:?}");
                assert_eq!(in_repository(&path), None, "{path:?}");
            }
        }
    }

    #[test]
    fn a_path_that_leaves_the_folder_is_not_safe() {
        for path in [
            "..",
            "a/..",
            "a/../b",
            "a\\..\\b",
            ".\\.",
            ".\\./x",
            "a/.\\./x",
            "\\.\\./x",
            "...",
            "(..)/x",
            "[..]/x",
            ".. x/y",
            "a/.. b",
            "a/ b",
            "a  b",
            "a ",
            " a",
            "a /etc/passwd",
            "a ~/x",
            "a $home/x",
            "a -x",
            "a +x",
            "a @x",
            "\\\\host\\share",
            "/\\host\\share",
            "$id.tsx",
            "a@(.)./x",
            "smb://host/../x",
            "C:x",
            "a:b",
            "webpack:///../a.js",
            "<../x>",
            "<>",
        ] {
            assert!(!is_safe(path), "{path:?}");
            assert_eq!(in_repository(path), None, "{path:?}");
        }
    }

    #[test]
    fn a_windows_path_of_the_repository_has_slashes() {
        assert_eq!(
            in_repository("app\\Http\\Kernel.php").as_deref(),
            Some("app/Http/Kernel.php")
        );
        assert_eq!(in_repository(".\\src\\Pay.cs").as_deref(), Some("src/Pay.cs"));
        assert_eq!(in_repository("/etc/passwd"), None);
        assert_eq!(in_repository("C:\\shop\\Pay.cs"), None);
        assert_eq!(in_repository("<anonymous>"), None);
    }

    /// `bash` gives each safe path back with no change, or with an empty variable. It runs nothing.
    #[test]
    #[cfg(unix)]
    fn a_shell_runs_nothing_for_a_safe_path() {
        let pieces = [
            "a", "B", "7", "/", "\\", ".", "..", "_", "-", "@", "+", "=", ",", "~", " ", "(", ")", "[", "]", "$", "!",
            "{", "}", "*", "?", ";", "&", "|", "<", ">", "`", "id", "$(id)", ":", "#", "%", "'", "\"",
        ];
        // A simple generator, so each run has the same paths.
        let mut state = 7_u64;
        let mut random = |most: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(state >> 40).unwrap_or(0) % most
        };
        let mut paths = Vec::new();

        while paths.len() < 1000 {
            let path: String = (0..=random(9)).map(|_| pieces[random(pieces.len())]).collect();

            if in_repository(&path).is_some() {
                paths.push(path);
            }
        }

        for paths in paths.chunks(250) {
            // `eval` keeps a syntax error in its own line. A `(` with no quotes is one.
            let lines: Vec<String> = paths
                .iter()
                .filter_map(|path| in_repository(path))
                .map(|path| format!("eval \"$(cat <<'END'\nprintf '%s ' {path}\nEND\n)\" 2>/dev/null; echo\n"))
                .collect();
            let output = std::process::Command::new("bash")
                .args(["--norc", "-c", &lines.concat()])
                .current_dir("/")
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", "/home/ada")
                .output()
                .expect("bash runs");
            let shown = String::from_utf8_lossy(&output.stdout);
            let shown: Vec<&str> = shown.lines().collect();
            assert_eq!(shown.len(), paths.len());

            for (path, shown) in paths.iter().zip(shown) {
                assert!(
                    !shown.contains("uid=") && !shown.contains("/home/ada"),
                    "{path:?}: {shown}"
                );
                assert!(
                    !shown.split(['/', ' ']).any(|segment| segment == ".."),
                    "{path:?}: {shown}"
                );
                assert!(!shown.starts_with('/') && !shown.contains(" /"), "{path:?}: {shown}");
            }
        }
    }
}
