//! The functions and the classes around a line of an original source file. A source map gives the
//! original line of a frame, but often no name of its function. The grouping needs a name that is the
//! same in each build, and that is different for `CartStore.load` and `WishStore.load`.
//!
//! The reader has no parser. It goes up from the line and reads the lines with less space at their
//! start: in a formatted file, these lines open the functions and the classes around the line.

use std::collections::HashMap;

use sourcemap::SourceView;

use crate::limits::MAX_SYMBOL_CHARS;
use crate::normalize::cut;

/// The work for one frame: one unit for each line, for each space at its start and for each
/// `BYTES_OF_ONE_UNIT` of its text. It is about 4,000 lines of usual code. The limit is a count and not
/// a time, so a slow server gives the same hash.
const MAX_WORK: usize = 32 * 1024;

/// The work for one event. An event can have 2,500 frames, and a visitor of a web page can send it.
/// When it is used up, the older frames have no scope, and their source line tells the function.
const MAX_EVENT_WORK: usize = 8 * MAX_WORK;

const BYTES_OF_ONE_UNIT: usize = 64;
const BYTES_OF_A_NAME_UNIT: usize = 16;

/// The text before a line where the reader searches a name.
const MAX_SEARCH_BYTES: usize = 64 * 1024;

/// The most functions and classes of one frame.
const MAX_PARTS: usize = 16;

/// The words that can come before the name of a function, a class or a variable.
const MODIFIERS: [&str; 17] = [
    "export",
    "default",
    "declare",
    "abstract",
    "public",
    "private",
    "protected",
    "static",
    "override",
    "readonly",
    "async",
    "get",
    "set",
    "const",
    "let",
    "var",
    "function",
];

/// The words of a block that is not a function. The block has no name, and it is no part of the
/// scope.
const CONTROL: [&str; 11] = [
    "if", "else", "for", "while", "do", "switch", "case", "try", "catch", "finally", "with",
];

/// The words that come before a value, so they are no name.
const VALUES: [&str; 6] = ["return", "await", "yield", "new", "throw", "void"];

/// The functions and the classes around the line of a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    /// The names from the outside to the inside. A function with no name has the text of the line
    /// that opens it, for example `app.get('/cart', async (req, res) => {`.
    pub parts: Vec<String>,
    /// True when the parts tell the function of the line. False for the line of a function with no
    /// name, and for a line outside each function.
    pub named: bool,
}

impl Scope {
    /// The names for a person, for example `CartStore.load`. `None` when the function has no name.
    pub fn name(&self) -> Option<String> {
        let names = self.parts.iter().rev().take_while(|part| is_name(part));
        let mut names: Vec<&str> = names.map(String::as_str).collect();
        names.reverse();
        (self.named && !names.is_empty()).then(|| names.join("."))
    }
}

/// The text of the line, with the lines before it that start the call: a formatter writes `app.post(`,
/// `'/cart',` and `async (req, res) => {` on three lines.
fn statement<'a>(before: impl Iterator<Item = &'a str>, text: &str) -> String {
    /// The most lines before the line.
    const MAX_LINES: usize = 3;

    let mut whole = text.to_owned();
    for line in before.take(MAX_LINES).map(str::trim) {
        if !line.ends_with([',', '(']) || line.len() > MAX_SYMBOL_CHARS {
            break;
        }
        whole = format!("{line} {whole}");
        if line.ends_with('(') {
            return whole;
        }
    }
    text.to_owned()
}

/// What a line opens.
enum Opened {
    /// A function with its name.
    Function(String),
    /// A class or an object with its name.
    Other(String),
    /// A function, a class or an object with no name.
    NoName,
}

/// Reads the scopes of the frames of one event. It reads each line one time, because a recursion has
/// the same line in many frames.
#[derive(Default)]
pub struct Scopes {
    /// By the URL of the script, the number of the source in its map, and the line.
    found: HashMap<(String, u32, u32), Option<Scope>>,
    work: usize,
}

impl Scopes {
    /// The scope of a line, which counts from 0. `None` when no function and no class is around it.
    pub fn around(&mut self, (url, source): (&str, u32), view: &SourceView, line: u32) -> Option<Scope> {
        let key = (url.to_owned(), source, line);
        if let Some(scope) = self.found.get(&key) {
            return scope.clone();
        }
        if self.work >= MAX_EVENT_WORK {
            return None;
        }
        let (scope, work) = around(view, line).unwrap_or_default();
        self.work += work;
        self.found.insert(key, scope.clone());
        scope
    }

    /// True when the source has the name as a full word, in the line or in the text before it.
    pub fn has_name(&mut self, view: &SourceView, line: u32, name: &str) -> bool {
        if self.work >= MAX_EVENT_WORK {
            return false;
        }
        // A search needs less time for a byte than the reader of the scopes.
        self.work += MAX_SEARCH_BYTES.min(view.source().len()) / 4 + 1;
        has_name(view, line, name)
    }
}

/// The scope of a line, and the work of the read.
fn around(view: &SourceView, line: u32) -> Option<(Option<Scope>, usize)> {
    let (before, own) = split_at_line(view, line)?;
    let mut inner = indent(own);
    let mut parts = Vec::new();
    let mut named = false;
    // The last line of a signature with several lines, for example `): Promise<Cart> {`. The line that
    // starts it does not end with a brace.
    let mut end = None;
    let mut work = 0;

    let mut lines = before.lines().rev();
    while let Some(raw) = lines.next() {
        let space = indent(raw);
        work += space + 1 + raw.len() / BYTES_OF_ONE_UNIT;
        if inner == 0 || work > MAX_WORK || parts.len() == MAX_PARTS {
            break;
        }
        if space >= inner {
            continue;
        }
        let text = raw.trim_ascii();
        if text.is_empty() || is_comment(text) {
            continue;
        }
        if text.starts_with([')', '}', ']']) {
            if opens_block(text) {
                end = Some(text);
                inner = space + 1;
            }
            continue;
        }
        inner = space;
        // The search for the name reads the line some times more.
        work += text.len() / BYTES_OF_A_NAME_UNIT;
        let end = end.take();
        if (end.is_some() || opens_block(text))
            && let Some(opened) = opened(text, end)
        {
            let (function, part) = match opened {
                Opened::Function(name) => (true, name),
                Opened::Other(name) => (false, name),
                Opened::NoName => (false, statement(lines.clone(), text)),
            };
            if parts.is_empty() {
                named = function && !holds_function(own);
            }
            parts.push(cut(&part, MAX_SYMBOL_CHARS));
        }
    }
    parts.reverse();
    Some(((!parts.is_empty()).then_some(Scope { parts, named }), work))
}

fn has_name(view: &SourceView, line: u32, name: &str) -> bool {
    let Some((before, own)) = split_at_line(view, line) else {
        return false;
    };
    let start = before.floor_char_boundary(before.len().saturating_sub(MAX_SEARCH_BYTES));
    let own = own.get(..own.floor_char_boundary(MAX_SEARCH_BYTES)).unwrap_or(own);
    has_word(own, name) || has_word(before.get(start..).unwrap_or_default(), name)
}

/// The text before the line, and the line.
fn split_at_line(view: &SourceView, line: u32) -> Option<(&str, &str)> {
    let own = view.get_line(line)?;
    // The line is a part of the source, so the difference of the addresses is its place.
    let start = own.as_ptr().addr() - view.source().as_ptr().addr();
    Some((view.source().get(..start)?, own))
}

/// True when the text has the name as a full word.
fn has_word(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(start, _)| {
        let before = text.get(..start).and_then(|text| text.chars().next_back());
        let after = text.get(start + name.len()..).and_then(|text| text.chars().next());
        !before.is_some_and(is_name_char) && !after.is_some_and(is_name_char)
    })
}

/// The bytes of space at the start of a line.
fn indent(line: &str) -> usize {
    line.bytes()
        .take(MAX_WORK)
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count()
}

fn is_comment(text: &str) -> bool {
    text.starts_with("//") || text.starts_with("/*") || text.starts_with('*')
}

fn opens_block(text: &str) -> bool {
    let code = text.split(" //").next().unwrap_or(text).trim_ascii_end();
    code.ends_with('{') || code.ends_with("=>")
}

fn holds_function(text: &str) -> bool {
    text.contains("=>") || has_word(text, "function")
}

fn is_name_char(char: char) -> bool {
    char.is_alphanumeric() || matches!(char, '_' | '$' | '#')
}

fn is_name(text: &str) -> bool {
    text.chars().all(|char| is_name_char(char) || char == '.')
}

/// What the line opens. `None` for `if (paid) {`, and for an object that is a value in a call, for
/// example `send({`. `end` is the last line of a signature with several lines.
fn opened(text: &str, end: Option<&str>) -> Option<Opened> {
    let mut rest = text;
    let mut function = false;
    let name = loop {
        rest = rest.trim_start_matches([' ', '*']);
        let length = rest
            .find(|char: char| !is_name_char(char) && char != '.')
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at_checked(length)?;
        rest = after.trim_start();
        if CONTROL.contains(&word) || (word == "default" && rest.starts_with(':')) {
            return None;
        }
        if word == "class" {
            let end = rest.find(|char: char| !is_name_char(char)).unwrap_or(rest.len());
            let name = rest.get(..end).unwrap_or_default();
            let has_name = !matches!(name, "" | "extends" | "implements");
            return Some(if has_name {
                Opened::Other(name.to_owned())
            } else {
                Opened::NoName
            });
        }
        // `get(path) {` is a method with the name of a modifier.
        let is_method = rest.starts_with(['(', ':', '=', '<']) && !matches!(word, "function" | "default");
        if !MODIFIERS.contains(&word) || is_method {
            break word;
        }
        function |= word == "function";
    };
    let callback = holds_function(end.unwrap_or(rest));
    if name.is_empty() || VALUES.contains(&name) {
        return if function || callback || (name.is_empty() && text != "{") {
            Some(Opened::NoName)
        } else {
            None
        };
    }
    let value = rest.strip_prefix('=').or_else(|| rest.strip_prefix(':'));
    if value.is_some_and(|value| !value.starts_with('>')) {
        let opened = if holds_function(rest) || callback {
            Opened::Function
        } else {
            Opened::Other
        };
        return Some(opened(name.to_owned()));
    }
    // `load(id) {` opens the method `load`. `app.get('/', () => {` calls a function, and the function
    // that it opens has no name. `send(cart, {` opens only an object.
    let arrow = end.unwrap_or(rest).trim_end_matches('{').trim_end().ends_with("=>");
    let whole = end.is_some() || rest.matches('(').count() == rest.matches(')').count();
    if function || (whole && !name.contains('.') && !arrow && rest.starts_with(['(', '<', '?'])) {
        return Some(Opened::Function(name.to_owned()));
    }
    if !whole && !callback {
        None
    } else {
        Some(Opened::NoName)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: (&str, u32) = ("https://shop.example.com/app.js", 0);

    /// The scope of the line with the mark `!`.
    fn scope(source: &str) -> Option<Scope> {
        let line = source.lines().take_while(|line| !line.contains('!')).count();
        Scopes::default().around(
            FILE,
            &SourceView::from_string(source.to_owned()),
            u32::try_from(line).ok()?,
        )
    }

    fn name(source: &str) -> Option<String> {
        scope(source)?.name()
    }

    #[test]
    fn a_function_has_its_name_and_the_names_around_it() {
        for (source, expected) in [
            (
                "export class CartStore {\n  items = [];\n\n  async load(id: string): Promise<void> {\n    if (id) {\n      this.x!();",
                "CartStore.load",
            ),
            ("export class A extends B {\n  get total() {\n    return x!;", "A.total"),
            (
                "class A {\n  async find(\n    id: string,\n    on: () => void,\n  ): Promise<A> {\n    return x!;",
                "A.find",
            ),
            (
                "export const useCart = defineStore('cart', () => {\n  const load = async () => {\n    x!;",
                "useCart.load",
            ),
            (
                "export const cart = {\n  actions: {\n    async load() {\n      x!;",
                "cart.actions.load",
            ),
            (
                "export default function Checkout({\n  cart,\n}: Props) {\n  const onPay = useCallback(async (event) => {\n    x!;",
                "Checkout.onPay",
            ),
            (
                "function pay(cart) {\n  try {\n    a();\n  } catch (error) {\n    x!;",
                "pay",
            ),
            ("function pay(cart) {\n  switch (a) {\n    default: {\n      x!;", "pay"),
            ("function pay(cart) {\n  return {\n    total: x!,", "pay"),
            ("function pay(cart) {\n  send(cart, {\n    total: x!,", "pay"),
            ("export async function* pages() { // each page\n  x!;", "pages"),
            ("this.load = function () {\n\tx!;", "this.load"),
            ("const get = {\n  get(path) {\n    x!;", "get.get"),
        ] {
            assert_eq!(name(source).as_deref(), Some(expected), "{source}");
        }
    }

    #[test]
    fn a_function_with_no_name_has_the_line_that_opens_it() {
        for (source, parts) in [
            (
                "app.post('/a', async (req, res) => {\n  x!;",
                &["app.post('/a', async (req, res) => {"][..],
            ),
            (
                "app.post(\n  '/a',\n  async (req, res) => {\n    x!;",
                &["app.post( '/a', async (req, res) => {"],
            ),
            (
                "on(\n  a,\n  b,\n  c,\n  async (req, res) => {\n    x!;",
                &["async (req, res) => {"],
            ),
            ("app.post('/a', (\n  req,\n  res,\n) => {\n  x!;", &["app.post('/a', ("]),
            (
                "function pay() {\n  return new Promise((done) => {\n    x!;",
                &["pay", "return new Promise((done) => {"],
            ),
            ("export default {\n  total: x!,", &["export default {"]),
        ] {
            let scope = scope(source).expect(source);
            assert_eq!(
                (scope.parts.as_slice(), scope.named),
                (
                    parts
                        .iter()
                        .map(|part| (*part).to_owned())
                        .collect::<Vec<_>>()
                        .as_slice(),
                    false
                ),
                "{source}"
            );
        }
    }

    /// The line itself opens a function, so its scope is not the function of the frame.
    #[test]
    fn a_line_with_a_function_has_no_name() {
        for source in [
            "class A {\n  load() { return x!; }",
            "function pay() {\n  items.map((item) => x!);",
        ] {
            assert!(!scope(source).expect(source).named, "{source}");
        }
    }

    #[test]
    fn a_line_outside_each_function_has_no_scope() {
        assert_eq!(scope("import a from 'a';\n\nx!;"), None);
        assert_eq!(scope("function a() {\n  b();\n}\nx!;"), None);
        assert_eq!(scope("function a(){b()}function c(){x!}"), None);
    }

    /// The frames of an event must need little time, also at the end of a large file.
    #[test]
    fn a_large_file_has_a_limit() {
        for line in ["  a();\n", "\n", &format!("{}\n", " ".repeat(5_000)), "      }) {\n"] {
            let source = format!("function a() {{\n{}  x!;", line.repeat(2_000_000 / line.len()));
            let view = SourceView::from_string(source);
            let last = u32::try_from(view.line_count() - 1).unwrap();
            let start = std::time::Instant::now();
            for _ in 0..50 {
                assert_eq!(Scopes::default().around(FILE, &view, last), None);
            }
            assert!(start.elapsed().as_secs() < 5, "{line:?}: {:?}", start.elapsed());
        }
    }

    /// A source map can have lines of many kilobytes.
    #[test]
    fn a_long_line_is_more_work() {
        let source = |lines: usize| {
            format!(
                "function pay() {{\n{}  x!;",
                format!("//{}\n", "a".repeat(10_000)).repeat(lines)
            )
        };
        assert_eq!(name(&source(100)).as_deref(), Some("pay"));
        assert_eq!(name(&source(300)), None);
    }

    #[test]
    fn the_frames_of_one_event_share_one_limit() {
        let lines = 40_000;
        let source = format!("function pay() {{\n{}}}\n", "  a();\n".repeat(lines));
        let view = SourceView::from_string(source);
        let mut scopes = Scopes::default();
        let near = scopes.around(FILE, &view, 2);
        assert_eq!(near.as_ref().and_then(Scope::name).as_deref(), Some("pay"));

        // 2,500 frames deep in the file use up the work...
        for line in 20_000..22_500 {
            assert_eq!(scopes.around(FILE, &view, line), None);
            assert!(!scopes.has_name(&view, line, "refund"));
        }
        assert!(scopes.work < MAX_EVENT_WORK + MAX_SEARCH_BYTES, "{}", scopes.work);

        // ...a known line still has its scope, and a new line has none.
        assert_eq!(scopes.around(FILE, &view, 2), near);
        assert_eq!(scopes.around(FILE, &view, 3), None);
        assert!(!scopes.has_name(&view, 3, "pay"));
    }
}
