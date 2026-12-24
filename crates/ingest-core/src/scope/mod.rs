//! The functions and the classes around a line of an original source file. A source map gives the
//! original line of a frame, but often no name of its function. The grouping needs a name that is the
//! same in each build, and that is different for `CartStore.load` and `WishStore.load`.
//!
//! The reader has no parser. It goes up from the line and reads the lines with less space at their
//! start: in a formatted file, these lines open the functions and the classes around the line.

mod lines;

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use lines::{Above, Work, indent};
use sourcemap::{SourceMap, SourceView};

use crate::limits::MAX_SYMBOL_CHARS;
use crate::normalize::cut;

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

/// The text of the line, with the lines above it that start the call: a formatter writes `app.post(`,
/// `'/cart',` and `async (req, res) => {` on three lines.
fn statement(mut above: Above<'_>, text: &str, work: &mut Work) -> String {
    /// The most lines above the line.
    const MAX_LINES: usize = 3;

    let mut whole = text.to_owned();
    for _ in 0..MAX_LINES {
        let Some(line) = above.next(work).map(str::trim) else {
            break;
        };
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

/// A line of a source: the address of the map, the number of the source in the map, and the line.
type Place = (usize, u32, u32);

/// Reads the scopes of the frames of one event. It reads each line one time, because a recursion has
/// the same line in many frames.
///
/// The key is the map and not the URL of the script. One map can serve each host, and a visitor can send
/// a frame for each of 2,500 hosts.
#[derive(Default)]
pub struct Scopes {
    found: HashMap<Place, Option<Scope>>,
    names: HashMap<(Place, String), bool>,
    /// The maps of the keys. A `Weak` keeps the address of a map that the cache of the worker drops, so
    /// no other map gets it during the event.
    maps: HashMap<usize, Weak<SourceMap>>,
    work: Work,
}

impl Scopes {
    /// The scope of a line, which counts from 0. `None` when no function and no class is around it.
    pub fn around(&mut self, map: &Arc<SourceMap>, source: u32, line: u32) -> Option<Scope> {
        let place = self.place(map, source, line);
        if let Some(scope) = self.found.get(&place) {
            return scope.clone();
        }
        if !self.work.next_frame() {
            return None;
        }
        let view = map.get_source_view(source)?;
        let scope = around(view, line, &mut self.work);
        self.found.insert(place, scope.clone());
        scope
    }

    /// True when the source has the name as a full word, in the line or in the text before it.
    pub fn has_name(&mut self, map: &Arc<SourceMap>, source: u32, line: u32, name: &str) -> bool {
        let key = (self.place(map, source, line), name.to_owned());
        if let Some(found) = self.names.get(&key) {
            return *found;
        }
        if !self.work.next_frame() {
            return false;
        }
        let texts = map
            .get_source_view(source)
            .and_then(|view| lines::near(view, line, &mut self.work));
        let found = texts.is_some_and(|texts| texts.iter().any(|text| has_word(text, name)));
        self.names.insert(key, found);
        found
    }

    fn place(&mut self, map: &Arc<SourceMap>, source: u32, line: u32) -> Place {
        let address = Arc::as_ptr(map).addr();
        self.maps.entry(address).or_insert_with(|| Arc::downgrade(map));
        (address, source, line)
    }
}

/// The scope of a line.
fn around(view: &SourceView, line: u32, work: &mut Work) -> Option<Scope> {
    let (own, mut above) = lines::at(view, line, work)?;
    let mut inner = indent(own);
    let mut parts = Vec::new();
    let mut named = false;
    // The last line of a signature with several lines, for example `): Promise<Cart> {`. The line that
    // starts it does not end with a brace.
    let mut end = None;

    while inner > 0
        && parts.len() < MAX_PARTS
        && let Some(raw) = above.next(work)
    {
        let space = indent(raw);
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
        work.search_name(text);
        let end = end.take();
        if (end.is_some() || opens_block(text))
            && let Some(opened) = opened(text, end)
        {
            let (function, part) = match opened {
                Opened::Function(name) => (true, name),
                Opened::Other(name) => (false, name),
                Opened::NoName => (false, statement(above.clone(), text, work)),
            };
            if parts.is_empty() {
                named = function && !holds_function(own);
            }
            parts.push(cut(&part, MAX_SYMBOL_CHARS));
        }
    }
    parts.reverse();
    (!parts.is_empty()).then_some(Scope { parts, named })
}

/// True when the text has the name as a full word.
fn has_word(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(start, _)| {
        let before = text.get(..start).and_then(|text| text.chars().next_back());
        let after = text.get(start + name.len()..).and_then(|text| text.chars().next());
        !before.is_some_and(is_name_char) && !after.is_some_and(is_name_char)
    })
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
    use serde_json::json;

    use super::lines::{MAX_EVENT_WORK, MAX_SEARCH_BYTES, MAX_WORK};
    use super::*;
    use crate::symbolicate::parse;

    /// A map with one source.
    fn map(source: &str) -> Arc<SourceMap> {
        let map =
            json!({ "version": 3, "names": [], "sources": ["a.ts"], "sourcesContent": [source], "mappings": "AAAA" });
        Arc::new(parse(map.to_string().as_bytes()).unwrap())
    }

    /// The number of the line with the mark `!`.
    fn marked(source: &str) -> u32 {
        let line = source.lines().take_while(|line| !line.contains('!')).count();
        u32::try_from(line).unwrap()
    }

    /// The scope of the line with the mark `!`, and the work of its read.
    fn read(source: &str) -> (Option<Scope>, usize) {
        let mut scopes = Scopes::default();
        let scope = scopes.around(&map(source), 0, marked(source));
        (scope, scopes.work.units())
    }

    fn scope(source: &str) -> Option<Scope> {
        read(source).0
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
            let (scope, work) = read(&source);
            assert_eq!(scope, None);
            assert!(work < 2 * MAX_WORK, "{line:?}: {work}");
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

    /// Each place where the reader reads a line has a long line here. `lines` has the only way to the text
    /// of a line, and this test fails when a way has no cost.
    #[test]
    fn each_read_of_a_line_counts() {
        const LONG: usize = 256 * 1024;
        let long = "a".repeat(LONG);
        let wide = "\u{3000}".repeat(LONG / 3);
        for (place, source) in [
            ("the line of the frame", format!("function pay() {{\n  x!{long}")),
            ("a line of the function", format!("function pay() {{\n  {long}\n  x!;")),
            ("a comment", format!("function pay() {{\n// {long}\n  x!;")),
            (
                "the end of a signature",
                format!("function pay(\n) {{ // {long}\n  x!;"),
            ),
            (
                "the line that opens the function",
                format!("function pay(a = '{long}') {{\n  x!;"),
            ),
            ("the line above a call", format!("{long}(\non(() => {{\n  x!;")),
            (
                "the second line above a call",
                format!("{long}(\na,\non(() => {{\n  x!;"),
            ),
            (
                "the third line above a call",
                format!("{long}(\na,\nb,\non(() => {{\n  x!;"),
            ),
            ("the space above a call", format!("x{wide}\na,\non(() => {{\n  x!;")),
        ] {
            let (_, work) = read(&source);
            assert!(work >= LONG / 64, "{place}: {work}");
        }

        let source = format!("{long}\nx!{long}");
        let mut scopes = Scopes::default();
        scopes.has_name(&map(&source), 0, 1, "pay");
        assert!(scopes.work.units() >= 2 * MAX_SEARCH_BYTES / 64);
    }

    /// Nobody reads a line that uses up the work of its frame.
    #[test]
    fn a_very_long_line_ends_the_frame() {
        let long = "a".repeat(3 * MAX_WORK * 64);
        assert_eq!(scope(&format!("function pay() {{\n  x!{long}")), None);
        let (scope, work) = read(&format!("{long}(\n{long}(\non(() => {{\n  x!;"));
        assert_eq!(scope.unwrap().parts, ["on(() => {"]);
        assert!(work < 4 * MAX_WORK, "{work}");
    }

    #[test]
    fn the_frames_of_one_event_share_one_limit() {
        let lines = 40_000;
        let map = map(&format!("function pay() {{\n{}}}\n", "  a();\n".repeat(lines)));
        let mut scopes = Scopes::default();
        let near = scopes.around(&map, 0, 2);
        assert_eq!(near.as_ref().and_then(Scope::name).as_deref(), Some("pay"));
        assert!(scopes.has_name(&map, 0, 2, "pay"));

        // 2,500 frames deep in the file use up the work...
        for line in 20_000..22_500 {
            assert_eq!(scopes.around(&map, 0, line), None);
            assert!(!scopes.has_name(&map, 0, line, "refund"));
        }
        let work = scopes.work.units();
        assert!(work < MAX_EVENT_WORK + 2 * MAX_WORK, "{work}");

        // ...a known line still has its scope, and a new line has none.
        assert_eq!(scopes.around(&map, 0, 2), near);
        assert!(scopes.has_name(&map, 0, 2, "pay"));
        assert_eq!(scopes.around(&map, 0, 3), None);
        assert!(!scopes.has_name(&map, 0, 3, "pay"));
        assert_eq!(scopes.work.units(), work);
    }

    /// The worker gives the same map for each host, and the cache of the worker can drop a map during the
    /// event.
    #[test]
    fn a_line_of_a_map_has_one_read() {
        let mut scopes = Scopes::default();
        let cart = map("function pay() {\n  x!;");
        scopes.around(&cart, 0, 1);
        scopes.has_name(&cart, 0, 1, "pay");
        let work = scopes.work.units();
        for _ in 0..2_500 {
            assert_eq!(scopes.around(&Arc::clone(&cart), 0, 1).unwrap().parts, ["pay"]);
            assert!(scopes.has_name(&Arc::clone(&cart), 0, 1, "pay"));
        }
        assert_eq!(scopes.work.units(), work);

        drop(cart);
        for index in 0..100 {
            let name = format!("load{index}");
            let other = map(&format!("function {name}() {{\n  x!;"));
            assert_eq!(scopes.around(&other, 0, 1).unwrap().parts, [name]);
        }
    }
}
