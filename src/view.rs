//! MiniJinja functions for the root view.

use std::path::Path;

use laravel::view::minijinja::{Environment, Value};
use serde_json::Value as Json;

use crate::support::file_cache::FileCache;

pub fn register(environment: &mut Environment<'static>) {
    environment.add_function("fonts", fonts);
}

/// The font tags of `laravel-vite-plugin` (the `fonts` option in `vite.config.ts`), as the
/// `@fonts` Blade directive renders them: a preload link for each font file, then the
/// `@font-face` CSS. The framework has no such helper, so this function reads the font manifest
/// of the dev server (`public/fonts-manifest.dev.json`) or of the build
/// (`public/build/fonts-manifest.json`).
fn fonts() -> Value {
    Value::from_safe_string(render_fonts(&laravel::config().app.base_path.join("public")).unwrap_or_default())
}

/// The preload tags and the `@font-face` CSS of the font manifest.
#[derive(Clone, Debug, Default)]
struct Fonts {
    tags: Vec<String>,
    css: Option<String>,
}

/// The fonts of the last manifest that a page read. The manifest and the CSS change only when Vite
/// starts or builds, so a page reads them again only when the manifest file changes.
static FONTS: FileCache<Option<Fonts>> = FileCache::new();

fn render_fonts(public: &Path) -> Option<String> {
    let hot = public.join("hot").is_file();
    let manifest_path = if hot {
        public.join("fonts-manifest.dev.json")
    } else {
        public.join("build/fonts-manifest.json")
    };
    let fonts = FONTS.get(&manifest_path, || read_fonts(public, &manifest_path))?;
    let mut tags = fonts.tags;

    if let Some(css) = fonts.css {
        let nonce = laravel::view::csp_nonce()
            .map(|nonce| format!(r#" nonce="{}""#, escape(&nonce)))
            .unwrap_or_default();

        tags.push(format!("<style{nonce}>{css}</style>"));
    }

    Some(tags.join("\n"))
}

fn read_fonts(public: &Path, manifest_path: &Path) -> Option<Fonts> {
    let manifest: Json = serde_json::from_str(&std::fs::read_to_string(manifest_path).ok()?).ok()?;

    let tags: Vec<String> = manifest["preloads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|preload| {
            let url = match (preload["url"].as_str(), preload["file"].as_str()) {
                (Some(url), _) => url.to_owned(),
                (None, Some(file)) => format!("/build/{file}"),
                (None, None) => return None,
            };

            Some(format!(
                r#"<link rel="preload" href="{}" as="font" type="{}" crossorigin="anonymous">"#,
                escape(&url),
                escape(preload["type"].as_str().unwrap_or("font/woff2")),
            ))
        })
        .collect();

    let style = &manifest["style"];
    let css = match (style["inline"].as_str(), style["file"].as_str()) {
        (Some(inline), _) => Some(inline.to_owned()),
        (None, Some(file)) => std::fs::read_to_string(public.join("build").join(file)).ok(),
        (None, None) => None,
    };

    Some(Fonts {
        tags,
        css: css.filter(|css| !css.is_empty()).map(|css| css.replace("</", "<\\/")),
    })
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
