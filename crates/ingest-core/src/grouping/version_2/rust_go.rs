//! The rules for the events of Rust and Go. No other platform has them.
//!
//! - An error of these languages keeps no stack. Its frames are the frames of the capture call, so all
//!   the errors of one central error handler have the same frames. The message of each exception is
//!   in the hash, because only the message and the type tell the fault. A panic has its exact stack,
//!   so its message does not count.
//! - The compiler gives a number to each closure, and the number changes when a person adds another
//!   closure. The hash has the name with no number.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

use super::is_group;
use crate::model::Exception;

/// The mechanism of a panic. Its frames are the frames of the fault.
const PANIC: &str = "panic";

/// The names that the Rust compiler gives to code with no name, with no number. Each `async fn` of a file has
/// the name `{async_fn#0}` when the build has `debug = "line-tables-only"`.
const RUST_BODIES: [&str; 11] = [
    "{closure}",
    "{async_fn}",
    "{async_block}",
    "{async_closure}",
    "{gen_fn}",
    "{gen_block}",
    "{gen_closure}",
    "{async_gen_fn}",
    "{async_gen_block}",
    "{async_gen_closure}",
    "{coroutine}",
];

/// The names that the Go compiler gives to a closure, to a `go` statement and to a `defer` statement.
/// A number comes after each name.
const GO_CLOSURES: [&str; 3] = ["func", "gowrap", "deferwrap"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Rust,
    Go,
}

/// The name of a function with no number of the compiler.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct PlainName {
    pub(super) text: String,
    /// False for a closure and for a frame with no name. Then the source line tells which code it is.
    pub(super) named: bool,
}

impl Language {
    pub(super) fn of(platform: &str) -> Option<Self> {
        match platform {
            "rust" => Some(Self::Rust),
            "go" => Some(Self::Go),
            _ => None,
        }
    }

    pub(super) fn plain_name(self, name: &str) -> PlainName {
        match self {
            Self::Rust => plain_rust_name(name),
            Self::Go => plain_go_name(name),
        }
    }

    /// The module with no number of a closure. A Rust function can be inside a closure:
    /// `shop::run::{closure#1}`. The package of a Go function has no such number.
    pub(super) fn plain_module(self, module: Cow<'_, str>) -> Cow<'_, str> {
        match self {
            Self::Rust if module.contains('{') => Cow::Owned(with_no_rust_number(&module)),
            _ => module,
        }
    }

    /// The parts of a source line that opens a function.
    pub(super) const fn function_starts(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &["|", "fn "],
            Self::Go => &["func(", "func "],
        }
    }
}

/// True when the message of the exception is always in the hash.
///
/// The message of a Go group, for example of `errors.Join`, is the messages of its members in the order
/// in which they ended. The members have their own messages in the hash, so the one of the group does
/// not count. `has_members` is true when the event has an exception that is not a group.
pub(super) fn needs_message(value: &Exception, has_members: bool) -> bool {
    let mechanism = value.mechanism.as_ref();
    let is_panic = mechanism.is_some_and(|mechanism| mechanism.ty == PANIC);
    let members_tell_it = is_group(value) && has_members;
    !is_panic && !members_tell_it
}

#[expect(
    clippy::expect_used,
    reason = "the pattern is a constant, and each test of a Rust name compiles it"
)]
static RUST_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{([^{}#]+)\}\}|\{([^{}#]+)#\d+\}").expect("a valid pattern"));

/// The name with `{closure}` for `{{closure}}` and for `{closure#1}`. The compiler has two forms of the
/// names. The second one is the default of the newer versions.
fn with_no_rust_number(name: &str) -> String {
    RUST_PART.replace_all(name, "{${1}${2}}").into_owned()
}

/// The code of an `async fn` is in a closure: `shop::pay::{closure#0}`. So the closures at the end do
/// not count, and the function keeps its name.
fn plain_rust_name(name: &str) -> PlainName {
    let mut text = with_no_rust_number(name);
    let outer = |text: &str| {
        let (outer, last) = text.rsplit_once("::")?;
        RUST_BODIES.contains(&last).then_some(outer.len())
    };
    while let Some(length) = outer(&text) {
        text.truncate(length);
    }
    let named = !matches!(text.as_str(), "" | "?" | "<unknown>") && !RUST_BODIES.contains(&text.as_str());
    PlainName { text, named }
}

/// `(*Server).handle.func2.1` becomes `(*Server).handle.func.func`. Go 1.27 writes the same closure as
/// `(*Server).handle.func2.func1`.
///
/// `handle-range1` is the body of a loop in `handle`, and `handle-fm` is `handle` as a value.
fn plain_go_name(name: &str) -> PlainName {
    let mut parts: Vec<Cow<'_, str>> = Vec::new();
    let mut ends_with_closure = false;
    let mut before = None;
    for part in name.split('.') {
        let mut marks = part.split('-');
        let base = marks.next().unwrap_or_default();
        let closure = go_closure(base, before);
        before = Some(part);
        ends_with_closure = closure.is_some();
        // `init.1` is the second `init` of the package.
        if closure == Some("") {
            continue;
        }
        let mut plain = Cow::Borrowed(closure.unwrap_or(base));
        for mark in marks.filter(|mark| *mark != "fm") {
            let mark = numbered(mark, "range").unwrap_or(mark);
            plain = Cow::Owned(format!("{plain}-{mark}"));
        }
        parts.push(plain);
    }
    PlainName {
        text: parts.join("."),
        named: !ends_with_closure && !matches!(name, "" | "?"),
    }
}

/// The name of a part that the compiler made, with no number. `None` for a part that a person wrote. The
/// first part and the part after a receiver, for example `(*Server).func1`, are names of a person.
fn go_closure<'a>(part: &'a str, before: Option<&str>) -> Option<&'a str> {
    let before = before.filter(|before| !before.ends_with(')'))?;
    if is_number(part) {
        return Some(if before == "init" { "" } else { "func" });
    }
    GO_CLOSURES.iter().find_map(|name| numbered(part, name))
}

/// The name when the text is the name and a number.
fn numbered<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let number = text.strip_prefix(name)?;
    if is_number(number) {
        text.get(..name.len())
    } else {
        None
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::Language;

    fn plain(language: Language, name: &str) -> (String, bool) {
        let name = language.plain_name(name);
        (name.text, name.named)
    }

    #[test]
    fn a_go_name_has_no_number_of_the_compiler() {
        for (name, text, named) in [
            ("main", "main", true),
            ("(*Server).handle", "(*Server).handle", true),
            ("Map[...]", "Map[...]", true),
            ("(*List[...]).Push", "(*List[...]).Push", true),
            // The name of a version before Go 1.27, and of Go 1.27.
            ("(*Server).handle.func2.1", "(*Server).handle.func.func", false),
            ("(*Server).handle.func2.func1", "(*Server).handle.func.func", false),
            ("Map[...].func1", "Map[...].func", false),
            ("(*List[...]).Push.func3", "(*List[...]).Push.func", false),
            ("main.func1", "main.func", false),
            ("main.gowrap1", "main.gowrap", false),
            ("main.func1.deferwrap2", "main.func.deferwrap", false),
            // A closure of a function that the compiler put into another function.
            ("main.WithLog.func3", "main.WithLog.func", false),
            ("main.func1.WithLog.2", "main.func.WithLog.func", false),
            // A closure outside each function, and an `init`.
            ("glob..func4", "glob..func", false),
            ("init.func4", "init.func", false),
            ("init.0", "init", false),
            ("init.1.func2", "init.func", false),
            // The body of a loop and a method as a value.
            ("main-range1", "main-range", true),
            ("main-range2.func1", "main-range.func", false),
            ("main.func1-range1", "main.func-range", false),
            ("(*Server).save-fm", "(*Server).save", true),
            // A person can write these names.
            ("func1", "func1", true),
            ("(*Server).func1", "(*Server).func1", true),
            ("main.function1", "main.function1", true),
            ("Step2", "Step2", true),
            ("", "", false),
            ("?", "?", false),
        ] {
            assert_eq!(plain(Language::Go, name), (text.to_owned(), named), "{name}");
        }
    }

    #[test]
    fn a_rust_name_has_no_number_and_no_closure_at_its_end() {
        for (name, text, named) in [
            ("pay", "pay", true),
            ("Order::total", "Order::total", true),
            ("<shop::Order>::total::<&str>", "<shop::Order>::total::<&str>", true),
            ("pay::{{closure}}", "pay", true),
            ("pay::{closure#0}", "pay", true),
            ("pay::{closure#0}::{closure#3}", "pay", true),
            ("pay::{{closure}}::{{closure}}", "pay", true),
            ("pay::{closure#2}::inner", "pay::{closure}::inner", true),
            ("pay::{{closure}}::inner", "pay::{closure}::inner", true),
            ("run::<shop::main::{closure#4}>", "run::<shop::main::{closure}>", true),
            ("call_once::{shim:vtable#0}", "call_once::{shim:vtable}", true),
            ("call_once{{vtable.shim}}", "call_once{vtable.shim}", true),
            ("{{closure}}", "{closure}", false),
            ("{closure#7}", "{closure}", false),
            ("{closure#7}::{closure#0}", "{closure}", false),
            ("<unknown>", "<unknown>", false),
            // With `debug = "line-tables-only"`, a name has no module and no function around it.
            ("{async_fn#0}", "{async_fn}", false),
            ("{async_block#2}", "{async_block}", false),
            ("{async_closure#0}", "{async_closure}", false),
            ("{gen_block#0}", "{gen_block}", false),
            ("{async_fn#0}::{closure#1}", "{async_fn}", false),
            ("pay::{async_fn#0}", "pay", true),
            ("pay::{async_block#0}::{closure#1}", "pay", true),
            ("{impl#3}::pay", "{impl}::pay", true),
            ("", "", false),
        ] {
            assert_eq!(plain(Language::Rust, name), (text.to_owned(), named), "{name}");
        }
    }

    #[test]
    fn only_rust_and_go_have_these_rules() {
        assert_eq!(Language::of("rust"), Some(Language::Rust));
        assert_eq!(Language::of("go"), Some(Language::Go));
        for platform in ["php", "javascript", "node", "python", "other", "golang", ""] {
            assert_eq!(Language::of(platform), None, "{platform}");
        }
    }
}
