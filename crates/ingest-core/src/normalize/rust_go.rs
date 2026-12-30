//! The library frames of `rust` and `go` events (`docs/event-model.md`, "In-app frames"). A frame of
//! the standard library or of a dependency is not code of the app.
//!
//! The Rust SDK sends the path of a library as the compiler wrote it. The Go SDK sends
//! `$GOROOT/src/net/http/server.go` and `github.com/gin-gonic/gin@v1.10.0/context.go`.

/// The crates of the standard library, the usual runtimes and the usual web frameworks. A frame with
/// no path is not code of the app when its module is in one of them.
const RUST_LIBRARIES: [&str; 28] = [
    "std",
    "core",
    "alloc",
    "actix_http",
    "actix_rt",
    "actix_server",
    "actix_service",
    "actix_web",
    "anyhow",
    "axum",
    "axum_core",
    "futures_core",
    "futures_executor",
    "futures_util",
    "h2",
    "hyper",
    "hyper_util",
    "mothtrap",
    "rayon",
    "rayon_core",
    "rocket",
    "tokio",
    "tokio_util",
    "tonic",
    "tower",
    "tower_http",
    "tower_service",
    "tracing",
];

/// True when the path is of the standard library or of a dependency of the language. Any other
/// platform gives false.
pub(super) fn is_library_path(platform: &str, abs_path: Option<&str>, filename: Option<&str>) -> bool {
    match platform {
        "rust" => [abs_path, filename].into_iter().flatten().any(rust_library_path),
        // The folder of the app can have a version too: `/srv/shop@v1.2.3/main.go`. So `abs_path`
        // counts only when the frame has no `file`.
        "go" => filename.or(abs_path).is_some_and(go_library_path),
        _ => false,
    }
}

/// True for the module of a Rust library. A release build can have no debug information. Then its
/// frames have no path, and only the module tells the crate.
pub(super) fn is_library_module(platform: &str, module: Option<&str>) -> bool {
    platform == "rust" && module.is_some_and(rust_library_module)
}

/// True for these paths:
///
/// - `/rustc/<hash>/library/`, `/rustlib/src/rust/library/` and `/rust/deps/`, the standard library
///   and the crates in it.
/// - `registry/src/<index>-<hash>/` and `git/checkouts/<repository>-<hash>/`, the folders of Cargo.
///   The hash must be there: `crates/registry/src/lib.rs` is code of an app.
/// - A `vendor` folder.
fn rust_library_path(path: &str) -> bool {
    let path = path.replace('\\', "/");
    let segments: Vec<&str> = path.split('/').collect();
    let of_cargo = segments.windows(3).any(|folders| {
        matches!(folders, ["registry", "src", name] | ["git", "checkouts", name] if ends_with_cargo_hash(name))
    });
    let of_std = matches!(
        segments.as_slice(),
        ["", "rustc", _, "library", ..] | ["", "rust", "deps", ..]
    ) || path.contains("/rustlib/src/rust/library/");
    of_cargo || of_std || segments.contains(&"vendor")
}

/// True for the name of a Cargo folder, for example `index.crates.io-1949cf8c6b5b557f`.
fn ends_with_cargo_hash(name: &str) -> bool {
    name.rsplit_once('-').is_some_and(|(name, hash)| {
        !name.is_empty() && hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

/// True for `$GOROOT/src/`, for a folder with the version of a module (`gin@v1.10.0`), and for a
/// `vendor` folder. An import path cannot have an `@`, so no package of the app has it.
fn go_library_path(path: &str) -> bool {
    let is_module = |segment: &str| {
        segment.split_once("@v").is_some_and(|(name, version)| {
            !name.is_empty() && version.starts_with(|first: char| first.is_ascii_digit())
        })
    };
    path.starts_with("$GOROOT/") || path.split('/').any(|segment| segment == "vendor" || is_module(segment))
}

/// True when the crate of the module is a library. The module of a method can name a type and a
/// trait: `<alloc::vec::Vec<T> as shop::Total>`. Rust permits such code only in the crate of the type
/// or in the crate of the trait. So the frame is of a library only when both crates are libraries.
fn rust_library_module(module: &str) -> bool {
    let is_library = |name: &str| RUST_LIBRARIES.contains(&name);
    let Some(inner) = module.strip_prefix('<') else {
        return is_library(module.split("::").next().unwrap_or(module));
    };
    let (ty, of_trait) = type_and_trait(inner);
    // A type such as `T` or `fn()` has no crate. Then the crate of the trait has the code.
    let mut crates = [Some(ty), of_trait]
        .into_iter()
        .flatten()
        .filter_map(crate_of)
        .peekable();
    crates.peek().is_some() && crates.all(is_library)
}

/// The two parts of `Type as Trait>`. An `as` inside `<...>` is a part of the type.
fn type_and_trait(inner: &str) -> (&str, Option<&str>) {
    let mut depth = 0_usize;
    let mut before = ' ';
    for (index, char) in inner.char_indices() {
        match char {
            '<' => depth += 1,
            // The arrow of `fn() -> T` closes nothing.
            '>' if before != '-' => match depth.checked_sub(1) {
                Some(less) => depth = less,
                None => return (inner.get(..index).unwrap_or(inner), None),
            },
            _ if depth == 0 => {
                if let Some(of_trait) = inner.get(index..).and_then(|rest| rest.strip_prefix(" as ")) {
                    return (inner.get(..index).unwrap_or(inner), Some(of_trait));
                }
            }
            _ => {}
        }
        before = char;
    }
    (inner, None)
}

/// The crate of a type, for example `shop` of `&mut dyn shop::Order`. `None` for a type with no path.
fn crate_of(path: &str) -> Option<&str> {
    let mut path = path;
    while let Some(rest) = ["&", "*", "(", "[", "<", "mut ", "const ", "dyn "]
        .iter()
        .find_map(|mark| path.strip_prefix(mark))
    {
        path = rest;
    }
    let (name, _) = path.split_once("::")?;
    let is_name = !name.is_empty() && name.chars().all(|char| char.is_alphanumeric() || char == '_');
    is_name.then_some(name)
}

#[cfg(test)]
mod tests {
    use super::{is_library_module, is_library_path};

    fn of_library(platform: &str, path: &str) -> bool {
        is_library_path(platform, None, Some(path))
    }

    #[test]
    fn a_rust_path_of_the_standard_library_or_of_a_crate_is_a_library() {
        for path in [
            "/rustc/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/library/std/src/panicking.rs",
            r"/rustc/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf\library\core\src\option.rs",
            "/home/ana/.rustup/toolchains/stable-x86_64-unknown-linux-gnu/lib/rustlib/src/rust/library/core/src/option.rs",
            "/rust/deps/hashbrown-0.15.2/src/raw/mod.rs",
            "/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.40.0/src/runtime/task/core.rs",
            r"C:\Users\ana\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\axum-0.8.1\src\serve.rs",
            "/home/ana/.cargo/git/checkouts/tower-9d0c4b1f0a2e3c5d/abc1234/tower/src/util.rs",
            "/srv/shop/vendor/serde/src/lib.rs",
            r"C:\shop\vendor\serde\src\lib.rs",
            "vendor/serde/src/lib.rs",
        ] {
            assert!(of_library("rust", path), "{path}");
            assert!(is_library_path("rust", Some(path), Some("src/lib.rs")), "{path}");
        }
        for path in [
            "src/main.rs",
            "/srv/shop/src/orders.rs",
            // A workspace can have a crate with the name `registry`, and a CI can have these folders.
            "crates/registry/src/lib.rs",
            "/srv/shop/crates/registry/src/http/mod.rs",
            "/srv/git/checkouts/shop/src/main.rs",
            "/rustc/src/main.rs",
            "src/vendors.rs",
        ] {
            assert!(!of_library("rust", path), "{path}");
        }
        assert!(!is_library_path("rust", None, None));
    }

    #[test]
    fn a_go_path_of_the_standard_library_or_of_a_module_is_a_library() {
        for path in [
            "$GOROOT/src/net/http/server.go",
            "$GOROOT/src/runtime/panic.go",
            "github.com/gin-gonic/gin@v1.10.0/context.go",
            "github.com/aws/aws-sdk-go-v2/service/s3@v1.50.0/api_op_GetObject.go",
            "github.com/docker/docker@v27.0.1+incompatible/client/client.go",
            "golang.org/x/net@v0.0.0-20240101000000-abcdef123456/http2/server.go",
            "vendor/github.com/gin-gonic/gin/context.go",
        ] {
            assert!(of_library("go", path), "{path}");
        }
        for path in [
            "main.go",
            "orders/handler.go",
            "internal/goroot/src/a.go",
            "mail@vendor/a.go",
        ] {
            assert!(!of_library("go", path), "{path}");
        }
        // The version is in the folder of the deploy, not in the path of a module.
        assert!(!is_library_path(
            "go",
            Some("/srv/shop@v1.2.3/orders/a.go"),
            Some("orders/a.go")
        ));
        assert!(is_library_path(
            "go",
            Some("/root/go/pkg/mod/golang.org/x/sync@v0.8.0/errgroup/errgroup.go"),
            None
        ));
        assert!(!is_library_path("go", None, None));
    }

    #[test]
    fn a_rule_of_one_language_does_not_touch_another_platform() {
        let rust = "/rustc/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/library/std/src/panicking.rs";
        for platform in ["go", "php", "javascript", "node", "python", "other"] {
            assert!(!of_library(platform, rust), "{platform}");
            assert!(!is_library_module(platform, Some("std::panicking")), "{platform}");
        }
        for platform in ["rust", "php", "javascript", "node", "python", "other"] {
            assert!(!of_library(platform, "$GOROOT/src/runtime/panic.go"), "{platform}");
        }
    }

    #[test]
    fn a_rust_module_of_a_known_crate_is_a_library() {
        for module in [
            "std::panicking",
            "core::ops::function",
            "alloc::boxed",
            "tokio::runtime::task::harness",
            "tokio",
            "axum::routing",
            "<alloc::boxed::Box<dyn shop::Job> as core::ops::function::FnOnce<()>>",
            "<core::pin::Pin<P> as core::future::future::Future>",
            "<F as core::ops::function::FnOnce<A>>",
            "<fn() -> i32 as core::ops::function::FnOnce<()>>",
            "<&mut tokio::runtime::Runtime as core::fmt::Debug>",
            "<tokio::runtime::Runtime>",
        ] {
            assert!(is_library_module("rust", Some(module)), "{module}");
        }
        for module in [
            "shop::orders",
            "shop",
            "tokio_shop::jobs",
            "stdlib::x",
            // The crate of the app has the type or the trait, so it has the code.
            "<shop::Order as core::fmt::Display>",
            "<alloc::vec::Vec<shop::Order> as shop::Total>",
            "<T as shop::Total>",
            "<shop::Order>",
            "<T>",
            "<",
            "",
        ] {
            assert!(!is_library_module("rust", Some(module)), "{module}");
        }
        assert!(!is_library_module("rust", None));
    }
}
