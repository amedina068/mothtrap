//! How safe the file path of a frame is. The sender writes the path, and an agent can put it in a
//! shell command or in a tool that opens files. There are three levels:
//!
//! - `Plain`: letters, digits and `/ . _ - @ +` in their usual places. The path is one name in
//!   bash, zsh and PowerShell, with quotes and with no quotes. Most real paths are here.
//! - `Quoted`: a path that also has a mark such as `$`, `(`, `[`, `~`, `&` or a space, for example
//!   `app/(shop)/[slug]/users.$id.tsx`. The path is one name in single quotes in bash, zsh and
//!   PowerShell, and in a tool that opens files. PowerShell commands read `[slug]` as a wildcard,
//!   also in single quotes, so they need `-LiteralPath` too.
//! - `Unsafe`: all the other paths. A path with a quote can end the quotes, and a path with `..`
//!   leaves the folder.
//!
//! The levels do not promise more. A `Quoted` path with no quotes, or in double quotes, can be a
//! command, a variable or more than one path: with no quotes, bash runs `id` for `src/a&id`. The
//! rules below find the usual forms of this, because an agent can forget the quotes, but such a
//! list is never complete. Single quotes do nothing in `cmd.exe`. Also, `Plain` and `Quoted` do not
//! tell that the file is in the repository: `/etc/passwd` is `Plain`.

use crate::mcp::text::has_hidden;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Plain,
    Quoted,
    Unsafe,
}

/// The level of the path or the URL of a frame.
pub fn level(path: &str) -> Level {
    if path.is_empty() {
        return Level::Plain;
    }

    if has_hidden(path) {
        return Level::Unsafe;
    }

    if is_web(path) {
        return url_level(path);
    }

    // The runtime has no file for a frame such as `<anonymous>`.
    if let Some(name) = path.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')) {
        let is_name = !name.is_empty() && !name.contains(['/', '\\']);

        return if is_name {
            path_level(name).max(Level::Quoted)
        } else {
            Level::Unsafe
        };
    }

    match path.split_once(':') {
        Some(("file", rest)) => file_level(rest),
        // `webpack:///./src/pay.js?1a2b`, `node:internal/timers` or `blob:https://...`.
        Some((scheme, rest)) if SCHEMES.contains(&scheme) => {
            if is_web(rest) {
                return url_level(rest);
            }

            let (file, query) = match rest.split_once('?') {
                Some((file, query)) if rest.starts_with("//") => (file, query),
                _ => (rest, ""),
            };

            path_level(file.trim_start_matches('/')).max(url_level(query))
        }
        // `C:\shop\Pay.cs`.
        Some((drive, rest)) if is_drive(drive) && rest.starts_with(['/', '\\']) => path_level(rest),
        Some(_) => Level::Unsafe,
        None => path_level(path),
    }
}

/// The path with `/` as its separator, or `None` when it is not a safe path of the repository.
pub fn in_repository(path: &str) -> Option<String> {
    // A path with a warning has no other form that is safe.
    if path_level(path) == Level::Unsafe {
        return None;
    }

    let path = path.replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    let is_relative = !path.is_empty() && !path.starts_with('/');
    let has_dot_folder = path.split('/').any(|segment| segment == ".");
    let is_safe = !has_hidden(path) && path_level(path) < Level::Unsafe;

    (is_relative && !has_dot_folder && is_safe).then(|| path.to_owned())
}

fn is_web(path: &str) -> bool {
    path.starts_with("https://") || path.starts_with("http://")
}

fn is_drive(name: &str) -> bool {
    name.len() == 1 && name.starts_with(|char: char| char.is_ascii_alphabetic())
}

/// The schemes of the frames of real tools: the bundlers, the JavaScript runtimes, the browsers and
/// their extensions, the mobile apps, PHP and Dart. PowerShell reads each other scheme as a drive:
/// `env:NAME` is a secret of the environment.
const SCHEMES: [&str; 23] = [
    "app",
    "blob",
    "bun",
    "capacitor",
    "chrome-extension",
    "dart",
    "deno",
    "ext",
    "ionic",
    "moz-extension",
    "ng",
    "node",
    "package",
    "phar",
    "safari-extension",
    "safari-web-extension",
    "tauri",
    "turbopack",
    "vite",
    "wasm",
    "webkit-masked-url",
    "webpack",
    "webpack-internal",
];

/// The level of `///app/server.mjs?t=1` or `///C:/shop/server.mjs`: a file of this computer, with
/// the scheme `file`. `//host/share` is a network share, and an encoded separator can make one.
fn file_level(rest: &str) -> Level {
    let (file, query) = rest.split_once('?').unwrap_or((rest, ""));
    let encoded = file.to_ascii_lowercase();

    match file.strip_prefix("//") {
        Some(path) if path.starts_with('/') && !["%2e", "%2f", "%5c"].iter().any(|mark| encoded.contains(mark)) => {
            let path = match path[1..].split_once(':') {
                Some((drive, path)) if is_drive(drive) && path.starts_with('/') => path,
                _ => path,
            };

            path_level(path).max(url_level(query))
        }
        _ => Level::Unsafe,
    }
}

/// A URL is not a file, so it can have `..`. A quote, a space, `<`, `>`, `|`, `$(` and `${` are
/// `Unsafe`, because a browser encodes them.
fn url_level(url: &str) -> Level {
    if url.contains("$(") {
        return Level::Unsafe;
    }

    level_of_marks(url, |char| match char {
        '-' | '.' | '_' | '@' | '+' | '/' | ':' | '?' | '=' | '%' => Level::Plain,
        '&' | '$' | '(' | ')' | ';' | '*' | '!' | '#' | '[' | ']' | ',' | '~' => Level::Quoted,
        _ => Level::Unsafe,
    })
}

/// The level of a path with no scheme and no drive.
fn path_level(path: &str) -> Level {
    let level = level_of_marks(path, |char| match char {
        '/' | '.' | '_' | '-' | '@' | '+' => Level::Plain,
        '\\' | '$' | '(' | ')' | '[' | ']' | ',' | '=' | '~' | '!' | '#' | '&' | '%' | '{' | '}' | ' ' => Level::Quoted,
        _ => Level::Unsafe,
    });

    if level == Level::Unsafe || !has_safe_start_and_end(path) || !has_safe_words(path) {
        return Level::Unsafe;
    }

    if !has_safe_segments(path) || !has_safe_segments(&without_items(path)) {
        return Level::Unsafe;
    }

    if level == Level::Quoted && !has_safe_marks(path) {
        return Level::Unsafe;
    }

    // PowerShell reads `@name` at the start of a word as a variable.
    if path.starts_with('@') {
        return Level::Quoted;
    }

    level
}

/// The highest level of the characters. A letter or a digit is `Plain`.
fn level_of_marks(text: &str, level_of: impl Fn(char) -> Level) -> Level {
    text.chars()
        .map(|char| if is_letter(char) { Level::Plain } else { level_of(char) })
        .max()
        .unwrap_or(Level::Plain)
}

/// Two separators at the start are a network share. A `\` at the end can join the next word.
fn has_safe_start_and_end(path: &str) -> bool {
    let separators = path.chars().take_while(|char| matches!(char, '/' | '\\')).count();

    separators < 2 && !path.ends_with('\\') && !path.starts_with(' ') && !path.ends_with(' ')
}

/// With no quotes, a shell reads each word as one argument. A word can be a second path outside of
/// the folder, an option (`-x`), a home folder (`~`) or a command in zsh (`=x` and `x(+code)`).
fn has_safe_words(path: &str) -> bool {
    path.split(' ').enumerate().all(|(index, word)| {
        let is_dash = word == "-";
        let is_outside = index > 0 && word.starts_with(['/', '\\', '$', ',']);
        let is_special = word.starts_with(['-', '~', '=']) && !is_dash;
        // `(index)` is a folder. `x(+code)` runs code in zsh.
        let is_qualifier = word.strip_suffix(')').is_some_and(|word| {
            let inside = word.rsplit('(').next().unwrap_or(word);

            !inside.chars().all(|char| is_letter(char) || matches!(char, '_' | '-'))
        });

        !is_outside && !is_special && !is_qualifier
    })
}

/// The marks that make a path a command, a variable or a list of paths.
fn has_safe_marks(path: &str) -> bool {
    let after = |mark: char| path.split(mark).skip(1);
    // `$(`, `${` and `$[` run code or read a variable. A shell sets variables such as `$HOME`.
    let has_bad_variable = after('$').any(|rest| rest.starts_with(['(', '{', '[']) || is_environment_name(rest))
        || is_only_variables(path);
    // `=(` runs a command in zsh, and `=~` is a home folder.
    let has_bad_value = after('=').any(|rest| rest.starts_with(['(', '~']));
    // `a,../b` is two paths in PowerShell, and `{a,b}` is two paths in bash.
    let has_list = after(',').any(|rest| rest.starts_with(['.', '/', '\\', '$', '~']))
        || path.split_once('{').is_some_and(|(_, rest)| rest.contains(','));
    // `(ni a)/x` runs a command in PowerShell.
    let has_command = path
        .split_once('(')
        .and_then(|(_, rest)| rest.rsplit_once(')'))
        .is_some_and(|(inside, _)| {
            inside
                .split(')')
                .any(|part| part.rsplit('(').next().is_some_and(|part| part.contains(' ')))
        });

    !has_bad_variable && !has_bad_value && !has_list && !has_command && !has_cmd_variable(path)
}

/// `HOME` or `IFS`: 2 or more capital letters, digits and `_`, up to the end of the name.
fn is_environment_name(rest: &str) -> bool {
    let end = rest
        .find(|char: char| !char.is_ascii_alphanumeric() && char != '_')
        .unwrap_or(rest.len());
    let name = &rest[..end];

    name.len() > 1
        && name.starts_with(|char: char| char.is_ascii_uppercase() || char == '_')
        && !name.contains(|char: char| char.is_ascii_lowercase())
}

/// `%NAME%` is a variable in `cmd.exe`. `%E3%81` is a letter in a URL.
fn has_cmd_variable(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split('%').skip(1).collect();
    parts.pop();

    parts.iter().any(|name| {
        name.starts_with(|char: char| char.is_ascii_alphabetic() || char == '_')
            && name.chars().all(|char| char.is_ascii_alphanumeric() || char == '_')
            && !(name.len() == 2 && name.bytes().all(|byte| byte.is_ascii_hexdigit()))
    })
}

/// A path with no name: when the variables are empty, it is another folder.
fn is_only_variables(path: &str) -> bool {
    [without_variables(path), without_variables(&without_items(path))]
        .iter()
        .any(|start| start.is_empty() || (start.starts_with(['/', '\\']) && !path.starts_with(['/', '\\'])))
}

/// The path with no `$name[...]`. zsh reads `$x[1.5]` and `$x[1/2]` as one variable, also in double
/// quotes. The other shells read only `$x`, so the rules use the path with and with no such text.
fn without_items(path: &str) -> String {
    // With a `]` at the end, each text is read one time, also in a path of 1 MB.
    let (mut rest, end) = path.split_at(path.rfind(']').map_or(0, |last| last + 1));
    let mut kept = String::new();

    while let Some(start) = rest.find('$') {
        let name = &rest[start..];
        let end = name.find(['.', '/', '\\', ' ', '[']).unwrap_or(name.len());
        let mut after = &name[end..];
        let mut has_items = false;

        // `$x[1][2]` has two items.
        while let Some(end) = item_end(after) {
            after = &after[end..];
            has_items = true;
        }

        kept.push_str(&rest[..start]);

        if !has_items {
            kept.push_str(&name[..end]);
        }

        rest = after;
    }

    kept + rest + end
}

/// The end of the `[...]` at the start of the text, which has a `]` at its end. An item can have an
/// item: `[$y[1]]`. zsh reads the mark in `\[` and `\]` as a character of the item.
fn item_end(text: &str) -> Option<usize> {
    if !text.starts_with('[') {
        return None;
    }

    let mut depth = 0_usize;
    let mut chars = text.char_indices();

    while let Some((index, char)) = chars.next() {
        match char {
            '\\' => {
                chars.next();
            }
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }

        if depth == 0 {
            return Some(index + 1);
        }
    }

    // The marks are not in pairs, so all the text is the item.
    Some(text.len())
}

/// The text that is left when each variable is empty. A shell takes the characters after `$` as the
/// name, and each shell has its own rule, so the name goes up to the next dot, separator or space.
fn without_variables(text: &str) -> String {
    let mut is_name = false;

    text.chars()
        .filter(|char| {
            is_name = match char {
                '$' => true,
                '.' | '/' | '\\' | ' ' => false,
                _ => is_name,
            };

            !is_name
        })
        .collect()
}

/// No segment is `..` in a file tool, and no segment can become `..` in a shell. A shell removes `\`
/// and the empty variables, and it reads `.[.]` as a pattern.
fn has_safe_segments(path: &str) -> bool {
    let has_backslash = path.contains('\\');
    let mut segments = path.split(['/', '\\']).enumerate().peekable();

    while let Some((index, segment)) = segments.next() {
        let next = segments.peek().map_or("", |next| next.1);

        // `./src` and `.\src` are usual, and `.\.` is `..` in bash.
        if segment == "." && (!has_backslash || (index == 0 && !next.starts_with('.'))) {
            continue;
        }

        let text = without_variables(segment);

        if text.split([' ', '=', ',', '&']).any(is_only_dots) {
            return false;
        }

        if text.starts_with('.') && text.contains(['[', '(', '{']) {
            return false;
        }
    }

    true
}

fn is_only_dots(word: &str) -> bool {
    let mut marks = word
        .chars()
        .filter(|char| !matches!(char, '(' | ')' | '[' | ']' | '{' | '}' | '@' | '+'))
        .peekable();

    marks.peek().is_some() && marks.all(|char| char == '.')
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
    fn a_mark_with_no_safe_place_is_unsafe() {
        for mark in [
            '*', '?', '"', '\'', '`', ';', '|', '<', '>', '^', '\n', '\t', '\u{0}', '\u{2019}', '\u{A0}',
        ] {
            for path in [
                format!("{mark}a"),
                format!("a{mark}b"),
                format!("src/a{mark}"),
                format!("a/{mark}/b"),
            ] {
                assert_eq!(level(&path), Level::Unsafe, "{path:?}");
                assert_eq!(in_repository(&path), None, "{path:?}");
            }
        }
    }

    #[test]
    fn a_path_that_leaves_the_folder_is_unsafe() {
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
            "a /b",
            " a",
            "a ",
            "a ~/x",
            "a $home/x",
            "a -x",
            "~/x",
            "~ada/x",
            "$home/x",
            "$x",
            ".$x.",
            "a/$x..$y/b",
            "a=../b",
            "a@(.)./../x",
            ".@(.)/x",
            ".{x}./y",
            "smb://host/../x",
            "C:x",
            "C:\\\\x",
            "a:b",
            "webpack:///../a.js",
            "file:///app/../x",
            "file:////host/share",
            "file:///\\host/share",
            "file:///%5C%5Chost/share",
            "file:///app/%2e%2E/x",
            "file://host/share",
            "file:\\\\host\\share",
            "file:/x",
            "file:x",
            "file://",
            ".$x[1.5]./secret",
            ".$x[1/2]./secret",
            ".$x[1][1.5]./secret",
            ".$x[$y[1.5]]./secret",
            ".$x[1 + 1.5]./secret",
            ".$=x[1.5]./secret",
            "a/.$x[.]$y/b",
            "$x[1.5]/etc/passwd",
            "$x[1.5]",
            "<../x>",
            "<>",
            // zsh reads `\\]` as a character of the item, so the item ends at the second `]`.
            ".$x[1.5+##\\]+1]./secret",
            "a/.$x[\\[]./secret",
        ] {
            assert_eq!(level(path), Level::Unsafe, "{path:?}");
            assert_eq!(in_repository(path), None, "{path:?}");
        }
    }

    /// PowerShell reads `env:` and `cert:` as a drive, and each module can add a drive.
    #[test]
    fn only_a_known_scheme_is_safe() {
        for scheme in SCHEMES {
            assert_eq!(level(&format!("{scheme}:///a/b.js")), Level::Plain, "{scheme}");
            assert_eq!(level(&format!("{scheme}:///../b.js")), Level::Unsafe, "{scheme}");
        }

        for scheme in [
            "env",
            "Env",
            "ENV",
            "variable",
            "function",
            "alias",
            "cert",
            "HKLM",
            "HKCU",
            "wsman",
            "temp",
            "smb",
            "ftp",
            "data",
            "javascript",
            "unknown",
            "FILE",
            "Webpack",
        ] {
            for path in [
                format!("{scheme}:NAME"),
                format!("{scheme}:/a/b.js"),
                format!("{scheme}:///a/b.js"),
                format!("{scheme}:https://a.example/b.js"),
            ] {
                assert_eq!(level(&path), Level::Unsafe, "{path}");
            }
        }
    }

    #[test]
    fn a_long_path_is_fast() {
        let start = std::time::Instant::now();

        for part in ["$x[", "$x", "$x[1]", "[", "$x[1].", "$"] {
            assert_eq!(level(&format!("a/{}]/../b", part.repeat(20_000))), Level::Unsafe);
            level(&format!("a/{}]/b", part.repeat(20_000)));
            level(&format!("a/{}/b", part.repeat(20_000)));
        }

        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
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

    /// Random paths that are not `Unsafe`, from marks that are special in a shell.
    fn random_paths(count: usize) -> Vec<(Level, String)> {
        let pieces = [
            "a", "B", "7", "ñ", "/", "\\", ".", "..", "_", "-", "@", "+", "=", ",", "~", " ", "(", ")", "[", "]", "$",
            "!", "{", "}", "*", "?", ";", "&", "|", "<", ">", "`", "id", "$(id)", ":", "#", "%", "'", "\"", "HOME",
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

        while paths.len() < count {
            // Each second path has only the first pieces, so there are enough `Plain` paths.
            let most = if paths.len() % 2 == 0 { 12 } else { pieces.len() };
            let path: String = (0..=random(9)).map(|_| pieces[random(most)]).collect();
            let level = path_level(&path);

            if level < Level::Unsafe {
                paths.push((level, path));
            }
        }

        paths
    }

    /// The argument that bash gives to a command is the path itself.
    #[test]
    #[cfg(unix)]
    fn a_safe_path_is_one_name_in_bash() {
        for paths in random_paths(2000).chunks(500) {
            let mut expected = Vec::new();
            let mut script = Vec::new();

            for (level, path) in paths {
                script.push(format!("printf '<%s>' '{path}'; echo\n"));
                expected.push(format!("<{path}>"));

                if *level == Level::Plain {
                    script.push(format!("printf '<%s>' {path}; echo\n"));
                    expected.push(format!("<{path}>"));
                }
            }

            let output = std::process::Command::new("bash")
                .args(["--norc", "-c", &script.concat()])
                .output()
                .expect("bash runs");
            let shown = String::from_utf8_lossy(&output.stdout);

            assert_eq!(shown.lines().collect::<Vec<_>>(), expected);
            assert!(expected.len() > paths.len() + 100);
        }
    }
}
