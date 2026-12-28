//! The source maps of JavaScript frames. The worker gives the uploaded maps through [`Maps`], and
//! [`symbolicate`] writes the original position of each frame that has a map.
//!
//! `docs/event-model.md`, "Source maps", gives the rules. This module does no I/O: the worker reads
//! the files and parses them with [`parse`].

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use sourcemap::DecodedMap;
pub use sourcemap::SourceMap;

use crate::grouping::has_no_name;
use crate::limits::{MAX_CONTEXT_LINE_CHARS, MAX_CONTEXT_LINES, MAX_PATH_CHARS, MAX_SYMBOL_CHARS};
use crate::model::{Event, Frame, FrameNotes, Stacktrace};
use crate::normalize::cut;
use crate::normalize::mothtrap::javascript_module;
use crate::scope::{Scope, Scopes};

/// The most debug images that the model keeps.
pub const MAX_DEBUG_IMAGES: usize = 100;

/// The type of a debug image of a source map.
pub const SOURCEMAP_IMAGE: &str = "sourcemap";

/// The extensions of a minified script. A frame of another file gets no lookup.
const SCRIPT_EXTENSIONS: [&str; 4] = [".js", ".mjs", ".cjs", ".jsx"];

/// The names of the files that have only code of Vite 8 and Rolldown. The bundler makes no source map for
/// them, and it adds a content hash to the name.
const BUNDLER_FILES: [&str; 3] = ["preload-helper", "modulepreload-polyfill", "rolldown-runtime"];

/// The source maps of one event.
pub trait Maps {
    /// The map of the minified file at `url`. `debug_id` is the debug id of the file from
    /// `debug_meta`, when the event has one. `None` when no map matches.
    fn map_for(&mut self, url: &str, debug_id: Option<&str>) -> Option<Arc<SourceMap>>;

    /// True when the last `map_for` found the map by the debug id. The map is then of exactly this file. A
    /// map of the release and the name of the file can be of another build.
    fn by_debug_id(&self) -> bool {
        false
    }

    /// True when the last `map_for` gave no map because the event is over its limit of map files.
    fn over_limit(&self) -> bool {
        false
    }
}

/// No maps: each frame stays as it is.
pub struct NoMaps;

impl Maps for NoMaps {
    fn map_for(&mut self, _url: &str, _debug_id: Option<&str>) -> Option<Arc<SourceMap>> {
        None
    }
}

/// The error of a map that does not parse.
#[derive(Debug, thiserror::Error)]
#[error("the source map does not parse: {0}")]
pub struct ParseError(String);

/// Parses a source map. An index map (with `sections`) becomes one flat map.
///
/// # Errors
///
/// Returns `ParseError` when the bytes are not a source map of version 3.
pub fn parse(bytes: &[u8]) -> Result<SourceMap, ParseError> {
    match sourcemap::decode_slice(bytes).map_err(|error| ParseError(error.to_string()))? {
        DecodedMap::Regular(map) => Ok(map),
        DecodedMap::Index(index) => index.flatten().map_err(|error| ParseError(error.to_string())),
        DecodedMap::Hermes(hermes) => Ok((*hermes).clone()),
    }
}

/// A debug id as a lowercase UUID with hyphens. The value can have no hyphens, or an appendix
/// after the UUID, as in the Sentry format.
pub fn debug_id(text: &str) -> Option<String> {
    let hex: String = text.trim().chars().filter(|char| *char != '-').take(32).collect();
    if hex.len() != 32 || !hex.chars().all(|char| char.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_lowercase();
    let part = |range: std::ops::Range<usize>| hex.get(range).unwrap_or_default().to_owned();

    Some(format!(
        "{}-{}-{}-{}-{}",
        part(0..8),
        part(8..12),
        part(12..16),
        part(16..20),
        part(20..32)
    ))
}

/// The URL of the minified file of a frame: `abs_path`, else `filename`, with no query and no
/// fragment. Only a script file has a URL.
pub fn frame_url(frame: &Frame) -> Option<&str> {
    let url = frame.abs_path.as_deref().or(frame.filename.as_deref())?;
    let url = without_query(url);
    SCRIPT_EXTENSIONS
        .iter()
        .any(|extension| url.ends_with(extension))
        .then_some(url)
}

/// The names of an uploaded map that can serve the URL, best first: the full URL, then `~/` and
/// the path of the URL. `https://shop.example.com/build/app.js` gives
/// `https://shop.example.com/build/app.js` and `~/build/app.js`.
pub fn candidates(url: &str) -> Vec<String> {
    let url = without_query(url);
    let mut names = vec![url.to_owned()];
    let path = match url.split_once("://") {
        Some((_, rest)) => rest.find('/').map(|slash| rest.get(slash..).unwrap_or_default()),
        None => url.starts_with('/').then_some(url),
    };
    if let Some(path) = path
        .map(|path| path.trim_start_matches('/'))
        .filter(|path| !path.is_empty())
    {
        names.push(format!("~/{path}"));
    }
    names
}

/// True when the event has a frame with a script URL. The worker looks up maps only for these
/// events.
pub fn has_script_frames(event: &Event) -> bool {
    stacks(event).any(|stack| stack.frames.iter().any(|frame| frame_url(frame).is_some()))
}

/// True when a source map can change the event: the event has a script frame, and a release or a
/// debug id that can select a map.
pub fn can_change(event: &Event) -> bool {
    has_script_frames(event) && (event.release.is_some() || !needed_debug_ids(event).is_empty())
}

/// The debug ids of `debug_meta`, by the URL of their file. For a file with two images, the first one
/// wins.
pub fn debug_ids(event: &Event) -> HashMap<String, String> {
    let mut ids = HashMap::new();
    let images = event.debug_meta.iter().flat_map(|meta| &meta.images);
    for image in images.filter(|image| image.ty == SOURCEMAP_IMAGE) {
        ids.entry(without_query(&image.code_file).to_owned())
            .or_insert_with(|| image.debug_id.clone());
    }
    ids
}

/// The debug ids of the files that a stack trace of the event has, in order and each one time. The
/// other images of `debug_meta` cannot select a map.
pub fn needed_debug_ids(event: &Event) -> Vec<String> {
    let mut ids = debug_ids(event);
    if ids.is_empty() {
        return Vec::new();
    }
    let urls = stacks(event).flat_map(|stack| &stack.frames).filter_map(frame_url);
    let needed: BTreeSet<String> = urls.filter_map(|url| ids.remove(url)).collect();
    needed.into_iter().collect()
}

/// A URL with no query and no fragment.
pub fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// Applies the maps to each stack trace of the event. A stack trace with at least one changed frame
/// keeps its minified frames in `raw_stacktrace`. Returns the count of changed frames.
pub fn symbolicate(event: &mut Event, maps: &mut impl Maps) -> usize {
    if !has_script_frames(event) {
        return 0;
    }
    let debug_ids = debug_ids(event);
    let mut scopes = Scopes::default();
    let mut changed = 0;

    // The last exception is the most important one, so it has the first part of the work...
    if let Some(list) = event.exception.as_mut() {
        for exception in list.values.iter_mut().rev() {
            if let Some(stack) = exception.stacktrace.as_mut()
                && let Some((raw, count)) = symbolicate_stack(stack, &debug_ids, maps, &mut scopes)
            {
                exception.raw_stacktrace = Some(raw);
                changed += count;
            }
        }
    }
    if let Some(stack) = event.stacktrace.as_mut()
        && let Some((raw, count)) = symbolicate_stack(stack, &debug_ids, maps, &mut scopes)
    {
        event.raw_stacktrace = Some(raw);
        changed += count;
    }

    changed
}

/// The original path of a source of a map, relative to the project folder.
/// `webpack://shop/./resources/js/app.ts` and `../../resources/js/app.ts` give
/// `resources/js/app.ts`.
pub fn source_path(source: &str) -> String {
    let mut path = source;
    for prefix in ["webpack:///", "vite://"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            path = rest;
        }
    }
    if let Some(rest) = path.strip_prefix("webpack://") {
        path = rest
            .find('/')
            .map_or(rest, |slash| rest.get(slash + 1..).unwrap_or_default());
    }
    loop {
        let next = path
            .strip_prefix("./")
            .or_else(|| path.strip_prefix("../"))
            .unwrap_or(path);
        if next.len() == path.len() {
            break;
        }
        path = next;
    }
    cut(path, MAX_PATH_CHARS)
}

/// The original position of one minified frame.
struct Original {
    path: Option<String>,
    line: u32,
    column: u32,
    /// The name at the minified position: the name of the function that this frame calls.
    name: Option<String>,
    context: Option<Context>,
    scope: Option<Scope>,
    /// True when the name of the frame in the minified file is a name of the original source.
    real_name: bool,
}

/// What the source maps say about one frame.
enum Lookup {
    /// The original position of the frame.
    Original(Box<Original>),
    /// The bundler wrote the code of the file, and it makes no map for it.
    Bundler,
    /// The map has no source for the position. It is the code that the bundler puts between the
    /// modules, or a module of the app whose plugin gave no map.
    NoSource,
    /// No map, or a position that the map does not have. The frame stays as the event sent it.
    Unknown,
}

struct Context {
    pre: Vec<String>,
    line: String,
    post: Vec<String>,
}

fn symbolicate_stack(
    stack: &mut Stacktrace,
    debug_ids: &HashMap<String, String>,
    maps: &mut impl Maps,
    scopes: &mut Scopes,
) -> Option<(Stacktrace, usize)> {
    // True after a frame of the app with a source. The code around an `import()` always has such a
    // newer frame. A frame of a library is no proof: a module with no map can call a library too, and
    // the event then had no frame of the app.
    let mut newer_source = false;
    // The newest frame first, because the work for the scopes has a limit...
    let newest_first = stack.frames.iter_mut().rev();
    let mut lookups: Vec<Lookup> = newest_first
        .map(|frame| {
            let mut skipped = false;
            let lookup = lookup(frame, debug_ids, maps, scopes, &mut skipped);
            frame.source_map_skipped = skipped;
            match lookup {
                Lookup::NoSource if newer_source && !names_a_function(frame.function.as_deref()) => Lookup::Bundler,
                Lookup::Original(original) => {
                    newer_source |= frame.in_app && !original.path.as_deref().is_some_and(is_library);
                    Lookup::Original(original)
                }
                other => other,
            }
        })
        .collect();
    lookups.reverse();
    let changed = lookups
        .iter()
        .filter(|lookup| matches!(lookup, Lookup::Original(_)))
        .count();
    let raw = (changed > 0).then(|| Stacktrace {
        frames: stack.frames.iter().map(raw_frame).collect(),
    });
    for (frame, lookup) in stack.frames.iter_mut().zip(&lookups) {
        if matches!(lookup, Lookup::Bundler) {
            frame.notes.bundler = true;
            frame.notes.inline_script = false;
            frame.notes.outside_app |= frame.in_app;
            frame.in_app = false;
        }
    }
    let raw = raw?;

    // The frames are oldest first, so the caller of a frame is the frame before it. The name at
    // the call site of the caller is the original name of the function of the frame...
    let mut caller_name: Option<String> = None;
    for (frame, lookup) in stack.frames.iter_mut().zip(lookups) {
        let name = caller_name.take();
        let Lookup::Original(original) = lookup else {
            // A bundle frame with no mapping, for example the wrapper of the bundle, gets the module
            // of its URL with no content hash, so the grouping does not change with the build...
            if frame.module.is_none() {
                frame.module = frame_url(frame).and_then(javascript_module);
            }
            continue;
        };
        caller_name.clone_from(&original.name);
        apply(frame, *original, name);
    }

    Some((raw, changed))
}

fn lookup(
    frame: &Frame,
    debug_ids: &HashMap<String, String>,
    maps: &mut impl Maps,
    scopes: &mut Scopes,
    skipped: &mut bool,
) -> Lookup {
    let Some((url, line, column)) = position(frame) else {
        return Lookup::Unknown;
    };
    let Some(map) = maps.map_for(url, debug_ids.get(url).map(String::as_str)) else {
        if is_bundler_file(url) {
            return Lookup::Bundler;
        }
        *skipped = maps.over_limit();
        return Lookup::Unknown;
    };
    // A position with no token can come from a wrong map, so a person must see it. The map of a debug id is
    // the map of this file, so there the position has no source.
    let exact = maps.by_debug_id();
    let Some(token) = map
        .lookup_token(line, column)
        .filter(|token| token.get_dst_line() == line)
    else {
        return if exact { Lookup::NoSource } else { Lookup::Unknown };
    };
    if !token.has_source() {
        return Lookup::NoSource;
    }
    let view = token.get_source_view();
    let (source, source_line) = (token.get_src_id(), token.get_src_line());
    let scope = scopes.around(&map, source, source_line);
    let real_name = scope.is_none()
        && long_name(frame.function.as_deref())
            .is_some_and(|name| view.is_none() || scopes.has_name(&map, source, source_line, name));

    Lookup::Original(Box::new(Original {
        path: token.get_source().map(source_path),
        line: token.get_src_line().saturating_add(1),
        column: token.get_src_col().saturating_add(1),
        name: token.get_name().map(|name| cut(name, MAX_SYMBOL_CHARS)),
        context: view.and_then(|view| context(view, token.get_src_line())),
        scope,
        real_name,
    }))
}

/// The URL, the line and the column of a frame in its minified file. The line and the column start at 0.
fn position(frame: &Frame) -> Option<(&str, u32, u32)> {
    let url = frame_url(frame)?;
    let line = u32::try_from(frame.lineno?.checked_sub(1)?).ok()?;
    let column = u32::try_from(frame.colno.unwrap_or(1).saturating_sub(1)).ok()?;
    Some((url, line, column))
}

/// True for a file of a browser that has only code of the bundler: `preload-helper-Cz78mqem.js` or
/// `preload-helper.Cz78mqem.js`. A file with no content hash in its name can be a file of the app.
fn is_bundler_file(url: &str) -> bool {
    let file = url.rsplit('/').next().unwrap_or(url);
    // The module of the file has no content hash.
    let module = javascript_module(file).filter(|module| module != file);
    let name = module.as_deref().and_then(|module| module.rsplit_once('.'));
    url.contains("://") && name.is_some_and(|(name, _)| BUNDLER_FILES.contains(&name))
}

/// The last part of the name of a function, when a person possibly wrote it. A compiler keeps the
/// names, and a minifier gives short names. `UsersService.findProfile` is real when the source has the
/// word `findProfile`. With no source, the length decides.
fn long_name(function: Option<&str>) -> Option<&str> {
    /// A minifier uses the names of one and two characters first.
    const MIN_CHARS: usize = 3;

    let name = function?.rsplit('.').next()?;
    (name.chars().count() >= MIN_CHARS).then_some(name)
}

fn context(view: &sourcemap::SourceView, line: u32) -> Option<Context> {
    let text = |index: u32| view.get_line(index).map(|text| cut(text, MAX_CONTEXT_LINE_CHARS));
    let current = text(line)?;
    let count = u32::try_from(MAX_CONTEXT_LINES).unwrap_or(5);
    let pre = (line.saturating_sub(count)..line).filter_map(text).collect();
    let post = (line.saturating_add(1)..line.saturating_add(count + 1))
        .map_while(text)
        .collect();

    Some(Context {
        pre,
        line: current,
        post,
    })
}

fn apply(frame: &mut Frame, original: Original, caller_name: Option<String>) {
    frame.notes.inline_script = false;
    frame.lineno = Some(u64::from(original.line));
    frame.colno = Some(u64::from(original.column));
    if let Some(path) = original.path.filter(|path| !path.is_empty()) {
        if is_library(&path) {
            frame.in_app = false;
        }
        frame.module = Some(cut(&path, MAX_SYMBOL_CHARS));
        frame.filename = Some(path);
    }
    if let Some(name) = caller_name.filter(|name| !name.is_empty()) {
        frame.function = Some(name);
    } else {
        frame.notes.build_name = !original.real_name;
    }
    frame.notes.scope = original.scope;
    let (pre, line, post) = match original.context {
        Some(context) => (Some(context.pre), Some(context.line), Some(context.post)),
        None => (None, None, None),
    };
    frame.pre_context = pre.filter(|lines| !lines.is_empty());
    frame.context_line = line;
    frame.post_context = post.filter(|lines| !lines.is_empty());
}

/// True for the name of the function that ran. Firefox also gives the function that started an async call:
/// `promise callback*o`. This function is not the caller, and the code of Vite has such a frame.
fn names_a_function(function: Option<&str>) -> bool {
    function.is_some_and(|name| !has_no_name(name) && !name.contains('*'))
}

/// True for the source of a package.
fn is_library(path: &str) -> bool {
    path.split('/').any(|segment| segment == "node_modules")
}

/// The minified frame with only the position fields.
fn raw_frame(frame: &Frame) -> Frame {
    Frame {
        filename: frame.filename.clone(),
        abs_path: frame.abs_path.clone(),
        module: frame.module.clone(),
        function: frame.function.clone(),
        lineno: frame.lineno,
        colno: frame.colno,
        in_app: frame.in_app,
        pre_context: None,
        context_line: None,
        post_context: None,
        vars: None,
        source_map_skipped: false,
        notes: FrameNotes::default(),
    }
}

fn stacks(event: &Event) -> impl Iterator<Item = &Stacktrace> {
    event
        .exception
        .iter()
        .flat_map(|list| list.values.iter())
        .filter_map(|exception| exception.stacktrace.as_ref())
        .chain(event.stacktrace.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_candidates_are_the_full_url_then_the_tilde_path() {
        assert_eq!(
            candidates("https://shop.example.com/build/assets/app-1a2b.js?v=3#x"),
            [
                "https://shop.example.com/build/assets/app-1a2b.js",
                "~/build/assets/app-1a2b.js"
            ]
        );
        assert_eq!(candidates("app:///main.js"), ["app:///main.js", "~/main.js"]);
        assert_eq!(candidates("/build/app.js"), ["/build/app.js", "~/build/app.js"]);
        assert_eq!(candidates("app.js"), ["app.js"]);
        assert_eq!(candidates("https://shop.example.com"), ["https://shop.example.com"]);
    }

    #[test]
    fn the_source_path_loses_the_bundler_prefixes_and_the_parent_folders() {
        assert_eq!(
            source_path("../../resources/js/pages/Checkout.vue"),
            "resources/js/pages/Checkout.vue"
        );
        assert_eq!(source_path("webpack://shop/./src/app.ts"), "src/app.ts");
        assert_eq!(source_path("webpack:///./src/app.ts"), "src/app.ts");
        assert_eq!(source_path("vite://src/main.ts"), "src/main.ts");
        assert_eq!(source_path("./../src/a.js"), "src/a.js");
        assert_eq!(source_path("/srv/app/src/a.js"), "/srv/app/src/a.js");
    }

    #[test]
    fn only_a_script_frame_has_a_url() {
        let frame = |path: &str| Frame {
            filename: None,
            abs_path: Some(path.to_owned()),
            module: None,
            function: None,
            lineno: Some(1),
            colno: Some(1),
            in_app: true,
            pre_context: None,
            context_line: None,
            post_context: None,
            vars: None,
            source_map_skipped: false,
            notes: FrameNotes::default(),
        };
        assert_eq!(
            frame_url(&frame("https://a.test/app.js?v=1")),
            Some("https://a.test/app.js")
        );
        assert_eq!(
            frame_url(&frame("https://a.test/app.mjs")),
            Some("https://a.test/app.mjs")
        );
        assert_eq!(frame_url(&frame("/var/www/app/Http/Kernel.php")), None);
        assert_eq!(frame_url(&frame("<anonymous>")), None);
    }

    #[test]
    fn a_debug_id_is_a_lowercase_uuid() {
        assert_eq!(
            debug_id("8B0F2C1D3E4F45A6B7C8D9E0F1A2B3C4").as_deref(),
            Some("8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4")
        );
        assert_eq!(
            debug_id("8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4-7").as_deref(),
            Some("8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4")
        );
        assert_eq!(debug_id("nope"), None);
    }
}
