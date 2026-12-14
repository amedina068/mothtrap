//! MiniJinja functions for the root view.

use std::path::Path;

use laravel::view::minijinja::{Environment, Value};
use serde_json::Value as Json;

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

fn render_fonts(public: &Path) -> Option<String> {
    let hot = public.join("hot").is_file();
    let manifest_path = if hot {
        public.join("fonts-manifest.dev.json")
    } else {
        public.join("build/fonts-manifest.json")
    };
    let manifest: Json = serde_json::from_str(&std::fs::read_to_string(manifest_path).ok()?).ok()?;

    let mut tags: Vec<String> = manifest["preloads"]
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

    if let Some(css) = css.filter(|css| !css.is_empty()) {
        let nonce = laravel::view::csp_nonce()
            .map(|nonce| format!(r#" nonce="{}""#, escape(&nonce)))
            .unwrap_or_default();

        tags.push(format!("<style{nonce}>{}</style>", css.replace("</", "<\\/")));
    }

    Some(tags.join("\n"))
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
