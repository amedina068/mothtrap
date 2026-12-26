//! Version 2 of the default hash. The goal: one cause is one issue. If a rule helps one case and
//! harms another, the rule that makes a second issue wins, because an issue with two causes hides a
//! new error.
//!
//! The hash reads these facts:
//!
//! - The type of each exception, and each frame of the app: its place and its function.
//! - A source map with the original source gives the function and the classes around it
//!   (`crate::scope`), so the names of the build do not count.
//! - A function with no name gives its source line, and the line that opens the function. If the
//!   newest frame has no name and no source line, the message goes into the hash. The same applies to
//!   a name of 1 or 2 characters in a script of a browser: a build gives it to many functions.
//! - An event with no frame of the app gives the message and all the frames of each exception. It
//!   has no second hash, so its library frames never join it to an issue.
//!
//! The code of the bundler is not code of the app, and the next build can put it into another file. So
//! its frames count only in the hash of all the frames, which finds the older issues.
//!
//! A repeated frame counts one time, so the depth of a recursion does not change the hash.
//!
//! The issues of the projects have these hashes. If a change of this file or of a file of `message/`
//! changes a hash, it needs a new version of the grouping. `tests/grouping_pinned.rs` tests it.

use std::borrow::Cow;
use std::cell::LazyCell;
use std::collections::HashSet;

use sha2::{Digest, Sha256};

use super::{exception_message, exception_type, frames_of, lower_hex, message, message_text};
use crate::model::{Event, Exception, Frame};
use crate::normalize::mothtrap::javascript_module;

/// The modules that Python gives to the script that it runs, also in a child process of
/// `multiprocessing`. They name no file.
const PYTHON_MAIN: [&str; 2] = ["__main__", "__mp_main__"];

/// The mark of an anonymous class in the PHP names `RuntimeException@anonymous` and
/// `Rule@anonymous/srv/app/a.php:3$0::check`.
const ANONYMOUS_CLASS: &str = "@anonymous";

/// The start of each PHP closure name: `{closure}` and `{closure:routes/web.php:9}`.
const CLOSURE_START: &str = "{closure";

/// The mechanism of a PHP fatal error. Its one frame is the line that PHP ran at that time.
const PHP_SHUTDOWN: &str = "php.shutdown";

/// A longer source line is the output of a build, and it changes with each build.
const MAX_LINE_BYTES: usize = 300;

/// The parts of a source line that opens a function in JavaScript, PHP or Python.
const FUNCTION_STARTS: [&str; 6] = ["=>", "function", "fn(", "fn (", "def ", "lambda"];

const SCRIPT_EXTENSIONS: [&str; 4] = [".js", ".mjs", ".cjs", ".jsx"];

/// The default hash and the hash of all the frames.
pub(super) fn hashes(event: &Event) -> (String, Option<String>) {
    let values: &[Exception] = event
        .exception
        .as_ref()
        .map(|list| list.values.as_slice())
        .unwrap_or_default();
    if values.is_empty() {
        return (hash("message", &[vec![message::normalize(message_text(event))]]), None);
    }
    if !values.iter().flat_map(frames_of).any(|frame| frame.in_app) {
        let blocks = values.iter().map(library_error).collect();
        return (hash("message", &in_order(values, blocks)), None);
    }

    let (app, all) = values.iter().map(app_error).unzip();
    let app = hash("exception", &in_order(values, app));
    (app, Some(hash("frames", &in_order(values, all))))
}

/// The exception that tells the cause: the last one, or the first cause in an exception group.
pub(super) fn main_exception(event: &Event) -> Option<&Exception> {
    let values = &event.exception.as_ref()?.values;
    let last = values.last()?;
    if !is_group(last) {
        return Some(last);
    }
    values.iter().rev().find(|value| !is_group(value)).or(Some(last))
}

/// True for an exception that only holds other exceptions, for example `ExceptionGroup`.
fn is_group(value: &Exception) -> bool {
    let mechanism = value.mechanism.as_ref();
    mechanism.is_some_and(|mechanism| mechanism.is_exception_group == Some(true))
}

/// The tasks of an exception group end in any order, and two tasks can have the same error. So the
/// exceptions of a group get a fixed order and no copies.
fn in_order(values: &[Exception], mut blocks: Vec<Vec<String>>) -> Vec<Vec<String>> {
    if values.iter().any(is_group) {
        blocks.sort_unstable();
        blocks.dedup();
    }
    blocks
}

/// The parts of one exception of an event with a frame of the app: with the frames of the app, and
/// with all the frames. The newest frame comes first.
///
/// The code of the bundler was code of the app before v0.12. The hash of all the frames keeps that
/// rule for the message, so an event finds the issue that it had before.
fn app_error(value: &Exception) -> (Vec<String>, Vec<String>) {
    let mut app = vec![type_part(value)];
    let mut all = app.clone();
    let mut seen_app = HashSet::new();
    let mut seen = HashSet::new();
    let mut newest_of_all = true;
    let message = LazyCell::new(|| message_part(value));

    for frame in frames_of(value).iter().rev() {
        let code = Code::of(frame);
        if frame.in_app && seen_app.is_empty() && needs_message(value, frame, &code) {
            app.push(message.clone());
        }
        let was_app = frame.in_app || (frame.notes.bundler && frame.notes.outside_app);
        if was_app && std::mem::take(&mut newest_of_all) && needs_message(value, frame, &code) {
            all.push(message.clone());
        }
        let part = frame_part(frame, &code);
        if frame.in_app && seen_app.insert(part.clone()) {
            app.push(part.clone());
        }
        if seen.insert(part.clone()) {
            all.push(part);
        }
    }
    (app, all)
}

/// True when the newest frame of the app does not tell the fault: its function has no name, and
/// the event has no source line of it. The line of a PHP fatal error is not enough: a memory limit
/// and a time limit can stop the same line. A short name of a bundle with no source map is the name of
/// many functions.
fn needs_message(value: &Exception, frame: &Frame, code: &Code<'_>) -> bool {
    let mechanism = value.mechanism.as_ref();
    let fatal = mechanism.is_some_and(|mechanism| mechanism.ty == PHP_SHUTDOWN);
    let url = frame.abs_path.as_deref().or(frame.filename.as_deref());
    match code {
        Code::Line { line, .. } => fatal || line.is_none(),
        Code::Name(name) => name.len() < 3 && frame.notes.scope.is_none() && url.is_some_and(is_web_url),
    }
}

/// The parts of one exception of an event with no frame of the app. The errors of a library often
/// have one newest frame, for example the function that runs each query, so all the frames count. The
/// message is in the hash, so the source line of a library adds only noise. The code of the bundler does
/// not count, because its file changes with the build.
fn library_error(value: &Exception) -> Vec<String> {
    let mut parts = vec![type_part(value), message_part(value)];
    let mut seen = HashSet::new();
    let counts = |frame: &&Frame| !frame.notes.bundler && place(frame).is_some();
    for frame in frames_of(value).iter().rev().filter(counts) {
        let code = match Code::of(frame) {
            Code::Line { name, .. } => Code::Line {
                name,
                line: None,
                start: None,
            },
            named @ Code::Name(_) => named,
        };
        let part = frame_part(frame, &code);
        if seen.insert(part.clone()) {
            parts.push(part);
        }
    }
    parts
}

fn type_part(value: &Exception) -> String {
    format!("type:{}", plain_class(exception_type(value)))
}

fn message_part(value: &Exception) -> String {
    format!("message:{}", message::normalize(exception_message(value)))
}

fn frame_part(frame: &Frame, code: &Code<'_>) -> String {
    let place = place(frame).unwrap_or_default();
    match code {
        Code::Name(name) => format!("frame:{place}:{name}"),
        Code::Line { name, line, start } => {
            let (line, start) = (line.unwrap_or_default(), start.unwrap_or_default());
            format!("code:{place}:{name}\n{line}\n{start}")
        }
    }
}

/// What the hash knows about the code of a frame.
enum Code<'a> {
    /// The name of the function, with the names around it when a source map gives them.
    Name(Cow<'a, str>),
    /// The function has no name that stays the same in each build. So the source line of the frame
    /// tells which function it is.
    Line {
        /// The method of an anonymous class, the names around the function, or an empty text.
        name: Cow<'a, str>,
        line: Option<&'a str>,
        /// The line that opens the function.
        start: Option<&'a str>,
    },
}

impl<'a> Code<'a> {
    fn of(frame: &'a Frame) -> Self {
        if let Some(scope) = &frame.notes.scope {
            let name = Cow::Owned(scope.parts.join("\n"));
            return if scope.named {
                Self::Name(name)
            } else {
                Self::Line {
                    name,
                    line: source_line(frame.context_line.as_deref()),
                    start: None,
                }
            };
        }
        let name = frame.function.as_deref().unwrap_or("");
        let name = if has_no_name(name) || frame.notes.build_name {
            Cow::Borrowed("")
        } else if name.contains(ANONYMOUS_CLASS) {
            plain_class(name)
        } else {
            return Self::Name(Cow::Borrowed(name));
        };
        let line = source_line(frame.context_line.as_deref());
        Self::Line {
            name,
            line,
            start: line.and_then(|_| function_start(frame)),
        }
    }
}

/// True for a function that has no name in the code, and for the code outside each function.
pub(super) fn has_no_name(name: &str) -> bool {
    // `Timeout._onTimeout` is the callback of each `setTimeout`. Firefox ends the name of a function
    // with no name with `/<`. Python writes `<lambda>` and `<module>`.
    matches!(name, "" | "?" | "Timeout._onTimeout")
        || name.contains("<anonymous>")
        || name.contains(CLOSURE_START)
        || name.ends_with("/<")
        || (name.ends_with('>') && name.rsplit('.').next().is_some_and(|last| last.starts_with('<')))
}

/// The name of a class or a method with no path of an anonymous class.
/// `Rule@anonymous/srv/app/a.php:3$0::check` becomes `Rule@anonymous::check`.
fn plain_class(name: &str) -> Cow<'_, str> {
    let Some((class, rest)) = name.split_once(ANONYMOUS_CLASS) else {
        return Cow::Borrowed(name);
    };
    let method = rest
        .find("::")
        .and_then(|method| rest.get(method..))
        .unwrap_or_default();
    if method.len() == rest.len() {
        return Cow::Borrowed(name);
    }
    Cow::Owned(format!("{class}{ANONYMOUS_CLASS}{method}"))
}

/// The text of a source line that a person wrote. `None` for no line and for the line of a bundle.
fn source_line(line: Option<&str>) -> Option<&str> {
    line.map(str::trim)
        .filter(|line| !line.is_empty() && line.len() <= MAX_LINE_BYTES)
}

/// The line that opens the function of the frame, from the lines before it. It has less space at
/// its start than the lines of the function.
fn function_start(frame: &Frame) -> Option<&str> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut inner = indent(frame.context_line.as_deref()?);
    for line in frame.pre_context.iter().flatten().rev() {
        let Some(text) = source_line(Some(line)) else {
            continue;
        };
        if indent(line) < inner {
            if FUNCTION_STARTS.iter().any(|start| text.contains(start)) {
                return Some(text);
            }
            inner = indent(line);
        }
    }
    None
}

/// The module, or the path of the file with no name of a build or of a release folder. `None` for a
/// frame of native code.
///
/// A bundle at a URL has the hash of its content in its name, for example `app-BSAFX8RB.js`. A server
/// file does not: `user-SignedUp.js` and `user-LoggedIn.js` are two files.
fn place(frame: &Frame) -> Option<Cow<'_, str>> {
    let path = frame.filename.as_deref().or(frame.abs_path.as_deref());
    let path = path.map(|path| path.split(['?', '#']).next().unwrap_or(path));
    let script = path.filter(|path| SCRIPT_EXTENSIONS.iter().any(|extension| path.ends_with(extension)));
    let module = frame.module.as_deref().filter(|module| !PYTHON_MAIN.contains(module));
    // The ingest gives a module with no hash to each script of a browser. Only a URL can have it.
    let of_the_ingest = |module: &str| {
        let url = frame.abs_path.as_deref().or(frame.filename.as_deref());
        url.is_some_and(|url| !is_web_url(url) && javascript_module(url).as_deref() == Some(module))
    };
    if let Some(module) = module.filter(|module| script.is_none() || !of_the_ingest(module)) {
        return Some(Cow::Borrowed(module));
    }
    let module = script.filter(|path| is_web_url(path)).and_then(javascript_module);
    module
        .map_or_else(
            || path.map(plain_library).map(Cow::Borrowed),
            |module| Some(Cow::Owned(module)),
        )
        .map(plain_release)
}

/// The path of a library file from its last `node_modules`. The folders before it can have the version
/// of the library: `node_modules/.pnpm/pg@8.11.3/node_modules/pg/lib/client.js`.
fn plain_library(path: &str) -> &str {
    const FOLDER: &str = "node_modules/";
    path.rfind(FOLDER).and_then(|start| path.get(start..)).unwrap_or(path)
}

fn is_web_url(path: &str) -> bool {
    path.contains("://") && !path.contains("file://")
}

/// The path with no number of a release: `/srv/app/releases/20261224/a.php` becomes
/// `/srv/app/releases/*/a.php`. A folder such as `releases/v2` stays, because it can be code.
fn plain_release(path: Cow<'_, str>) -> Cow<'_, str> {
    const FOLDER: &str = "releases/";
    let starts_a_folder = |start: usize| start == 0 || path.as_bytes().get(start - 1) == Some(&b'/');
    let Some((start, _)) = path.match_indices(FOLDER).find(|(start, _)| starts_a_folder(*start)) else {
        return path;
    };
    let name = start + FOLDER.len();
    let Some((release, _)) = path.get(name..).and_then(|rest| rest.split_once('/')) else {
        return path;
    };
    let digits = release.bytes().filter(u8::is_ascii_digit).count();
    let marks = release
        .bytes()
        .filter(|byte| matches!(byte, b'-' | b'_' | b'.'))
        .count();
    let number = digits > 0 && digits + marks == release.len();
    let commit = release.len() >= 7 && release.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !number && !commit {
        return path;
    }
    let (before, after) = (path.get(..name), path.get(name + release.len()..));
    Cow::Owned(format!("{}*{}", before.unwrap_or_default(), after.unwrap_or_default()))
}

/// The SHA-256 of the version, the kind and the parts of each exception. The length comes before
/// each part, so no text of an event can look like two parts.
fn hash(kind: &str, blocks: &[Vec<String>]) -> String {
    let mut hasher = Sha256::new();
    let mut add = |text: &str| {
        hasher.update((text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    };
    add("v2");
    add(kind);
    for block in blocks {
        add("exception");
        for part in block {
            add(part);
        }
    }
    lower_hex(&hasher.finalize())
}
