//! The file paths of the frames. The sender writes them, so a path can run a command in a shell or
//! leave the repository.

use crate::sizes::{answer, issue_and_caller};
use crate::support::*;
use app::mcp::Caller;
use app::models::IssueId;
use laravel::testing::prelude::*;
use serde_json::Value;

/// The location and the frame of each path, in the order of `frames`.
async fn shown(issue: IssueId, caller: &Caller, frames: &[Value]) -> laravel::Result<Vec<(Value, Value)>> {
    let mut shown = Vec::new();

    // The summary has a limit for the locations, so each event has some of the frames.
    for frames in frames.chunks(6) {
        let mut event = fixture("message-only");
        // An event has the oldest frame first, and the answer has the newest one first.
        let newest_last: Vec<&Value> = frames.iter().rev().collect();
        event["exception"] = json!({ "values": [{
            "type": "Error", "value": "x", "stacktrace": { "frames": newest_last },
        }] });
        let (_, event_id) = create_event(issue, event).await?;
        let answer = answer(caller, "get-event", json!({ "event_id": event_id })).await;
        let data = &answer["untrusted_event_data"];

        for index in 0..frames.len() {
            shown.push((
                data["code_locations"][index].clone(),
                data["exceptions"][0]["frames"][index].clone(),
            ));
        }
    }

    Ok(shown)
}

fn frames(paths: &[&str]) -> Vec<Value> {
    paths
        .iter()
        .enumerate()
        .map(|(line, path)| json!({ "filename": path, "lineno": line, "in_app": true }))
        .collect()
}

/// PowerShell reads `[slug]` as a wildcard, also in single quotes.
const LITERAL_PATH: &str = "In PowerShell, also use -LiteralPath.";

#[test]
fn each_text_about_the_quotes_names_the_literal_path() {
    let tools: Value = serde_json::from_str(include_str!("../../resources/mcp/product-tools.json")).expect("JSON");
    let about_quotes: Vec<&str> = tools
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["description"].as_str())
        .filter(|text| text.contains("path_note"))
        .collect();
    let instructions = include_str!("../../resources/mcp/product-instructions.md").replace('`', "");

    assert_eq!(about_quotes.len(), 2);
    for text in about_quotes.into_iter().chain([instructions.as_str()]) {
        assert!(text.contains(LITERAL_PATH), "{text}");
    }
}

/// A path that no quote makes safe, or that a shell reads as more than one path.
#[laravel::test]
async fn a_dangerous_path_has_a_warning(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let paths = [
        "<(touch PWNED) #>",
        "=(touch PWNED)",
        "$HOME/.ssh/id_rsa",
        "$HOME$IFS.ssh",
        "x$IFS/etc/passwd",
        "x$[1]",
        "a#$(x)",
        ".$x./secret",
        "src/.$x.$y/secret",
        ".$@./secret",
        "$home/.ssh/id_rsa",
        ".\\./.\\./.ssh/id_rsa",
        "src\\.\\./.\\./.ssh/id_rsa",
        ".{.,.}/.{.,.}/secret",
        ".{.,x}/secret",
        "{/etc/passwd,x}",
        "{touch,PWNED}",
        ".?/.?/secret",
        ".[.]/.[.]/secret",
        "src/*",
        "$env:USERPROFILE\\.ssh\\id_rsa",
        "%USERPROFILE%\\.ssh\\id_rsa",
        "x y=~/s",
        "x /etc/passwd",
        "=id",
        "x =id",
        "(ni PWNED)/x",
        "x/a(e[touch PWNED])\\",
        "src\\",
        "x,../secret",
        "x,/etc/passwd",
        "x,$home",
        "a(e:x:)/b",
        "a(+id)",
        "//host/share",
        "\\\\host\\share",
        "/\\host/share",
        "app/x.php\ttouch",
        "x\nid",
        "it's.php",
        "a\u{2019}; id; \u{2019}b",
        "webpack:///./src/$(touch PWNED).js",
        "file:/etc/passwd",
        "file://host/share/x.js",
        "file:////host/share/x.js",
        "env:AWS_SECRET_ACCESS_KEY",
        "Env:/AWS_SECRET_ACCESS_KEY",
        "HKLM:/SOFTWARE",
        "function:prompt",
        "smb://host/share",
        ".$x[1.5]./secret",
        ".$x[1/2]./secret",
        "src/.$x[1.5]./secret",
        "$x[1.5]/etc/passwd",
    ];

    for (path, (location, frame)) in paths.iter().zip(shown(issue, &caller, &frames(&paths)).await?) {
        assert!(location["path_warning"].is_string(), "{path:?}: {location}");
        assert!(location.get("repository_path").is_none(), "{path:?}: {location}");
        // The path stays, so the agent and the user see what the sender wrote.
        assert!(location["filename"].is_string(), "{path:?}: {location}");

        for value in [location, frame] {
            assert!(value["path_warning"].is_string(), "{path:?}: {value}");
            assert!(value.get("path_note").is_none(), "{path:?}: {value}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn a_url_has_the_level_of_its_marks(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let urls = [
        ("https://shop.example.com:8080/a-b_c.js?a=1", ""),
        ("https://shop.example.com/%5Bslug%5D/@x+y.js", ""),
        ("http://localhost:5173/src/App.vue?t=1700000000", ""),
        ("https://x/&id", "path_note"),
        ("https://shop.example.com/a.js?a=1&b=2#top", "path_note"),
        ("https://shop.example.com/(shop)/[id].js", "path_note"),
        ("http://x;id", "path_note"),
        ("https://x/#!/a,b*$c", "path_note"),
        ("https://x/$(touch PWNED).js", "path_warning"),
        ("https://x/$(id).js", "path_warning"),
        ("https://x/${IFS}.js", "path_warning"),
        ("https://x/`id`", "path_warning"),
        ("http://x|sh", "path_warning"),
        ("https://x/a.js>y", "path_warning"),
        ("https://x/<(id)", "path_warning"),
        ("https://a.example/\";id;\"", "path_warning"),
        ("https://a.example/'x'", "path_warning"),
        ("https://a.example/a b.js", "path_warning"),
    ];
    let paths: Vec<&str> = urls.iter().map(|url| url.0).collect();

    for ((url, level), (location, frame)) in urls.iter().zip(shown(issue, &caller, &frames(&paths)).await?) {
        for value in [location, frame] {
            assert_eq!(level_of(&value), *level, "{url:?}: {value}");
        }
    }

    Ok(())
}

/// `path_note`, `path_warning` or an empty text for a plain path.
fn level_of(value: &Value) -> &'static str {
    ["path_note", "path_warning"]
        .into_iter()
        .find(|key| value[*key].is_string())
        .unwrap_or("")
}

/// The path of each common tool. The first `bool` tells that the path is in the repository, and the
/// second one that it has a mark that needs quotes.
const REAL_PATHS: [(&str, bool, bool); 82] = [
    // PHP and Laravel.
    ("app/Http/Controllers/OrderController.php", true, false),
    ("/var/www/html/app/Order.php", false, false),
    ("phar:///usr/bin/composer/src/Composer.php", false, false),
    ("[internal]", true, true),
    // Next.js, Remix, TanStack, Nuxt and SvelteKit.
    ("app/(shop)/[slug]/page.tsx", true, true),
    ("app/@modal/(.)photo/[id]/page.tsx", true, true),
    ("app/(..)(..)photo/page.tsx", true, true),
    ("app/docs/[[...rest]]/page.tsx", true, true),
    ("app/routes/users.$id.tsx", true, true),
    ("app/routes/files.$.tsx", true, true),
    ("app/routes/($lang)._index.tsx", true, true),
    ("app/routes/sitemap[.]xml.tsx", true, true),
    ("app/routes/$lang[.]json.tsx", true, true),
    ("app/routes/$lang[.]json", true, true),
    ("app/routes/docs.$id[.]pdf/route.tsx", true, true),
    ("pages/[...slug].vue", true, true),
    ("src/routes/+page.svelte", true, false),
    ("+layout@(app).svelte", true, true),
    ("src/routes/[[lang]]/[id=integer]/+page.server.ts", true, true),
    ("webpack:///./src/checkout.js", true, false),
    ("webpack://_N_E/./src/pay.ts?1a2b", false, false),
    ("webpack-internal:///(app-pages-browser)/./src/pay.tsx", false, true),
    ("turbopack:///[project]/src/app/page.tsx", false, true),
    (
        "node_modules/.pnpm/next@14.0.0_react@18/node_modules/next/dist/x.js",
        true,
        false,
    ),
    ("node_modules/@babel/core/lib/index.js", true, false),
    ("node:internal/process/task_queues", false, false),
    ("app:///main.jsbundle", false, false),
    ("file:///app/src/server.mjs", false, false),
    ("file:///app/src/server.mjs?t=1700000000", false, false),
    ("file:///C:/shop/src/server.mjs", false, false),
    ("ext:core/01_core.js", false, false),
    ("package:shop/pay.dart", false, false),
    ("wasm://wasm/0012abcd", false, false),
    (".storybook/main.ts", true, false),
    ("/app/.output/server/chunks/nitro.mjs", false, false),
    ("https://shop.example.com/a.js?a=1&b=2#top", false, true),
    ("http://localhost:5173/src/App.vue?t=1700000000", false, false),
    ("https://shop.example.com/%5Bslug%5D/(shop)/[id].js", false, true),
    ("blob:https://shop.example.com/0f1e-22", false, false),
    // Ruby, Python, Go, Rust, Java and .NET.
    ("app/models/concerns/billable.rb", true, false),
    ("/usr/local/bundle/gems/rack-2.2.3/lib/rack.rb", false, false),
    ("billing/charge.py", true, false),
    (
        "/usr/lib/python3.11/site-packages/django/core/handlers/base.py",
        false,
        false,
    ),
    ("<frozen importlib._bootstrap>", false, true),
    ("<ipython-input-3-ab12>", false, true),
    ("<__array_function__ internals>", false, true),
    ("<anonymous>", false, true),
    (
        "/root/go/pkg/mod/github.com/acme/pay@v1.2.3+incompatible/pay.go",
        false,
        false,
    ),
    (
        "/root/go/pkg/mod/github.com/!burnt!sushi/toml@v1.2.0/decode.go",
        false,
        true,
    ),
    ("github.com/acme/pay/internal/pay.go", true, false),
    ("/rustc/ab12cd/library/std/src/panicking.rs", false, false),
    ("OrderService.java", true, false),
    ("/_/src/Acme.Pay/Pay.cs", false, false),
    // Windows.
    ("app\\Http\\Kernel.php", true, true),
    (".\\src\\Pay.cs", true, true),
    ("C:\\inetpub\\shop\\Pay.cs", false, true),
    ("C:/inetpub/shop/Pay.cs", false, false),
    ("C:\\Program Files (x86)\\Shop\\Pay.cs", false, true),
    ("C:\\Users\\RUNNER~1\\AppData\\Pay.cs", false, true),
    // Spaces, other scripts and marks.
    ("src/My App/Pay Page.swift", true, true),
    ("src/My App - Copy/Pay.swift", true, true),
    ("src/Old (copy)/Pay.swift", true, true),
    ("src/año/pagó.php", true, false),
    ("src/pago\u{301}.php", true, false),
    ("src/支払い/注文.rb", true, false),
    ("src/заказ/оплата.py", true, false),
    ("src/हिन्दी/भुगतान.py", true, false),
    // Marks that are usual in a name.
    ("data/year=2026/load.py", true, true),
    ("src/a,b.php", true, true),
    ("src/pay~old.php", true, true),
    ("./src/pay.php", true, false),
    // Paths that had a false warning.
    ("src/C#/Pay.cs", true, true),
    ("src/R&D/pay.py", true, true),
    ("webpack:///./~/react/index.js", false, true),
    ("src/node_modules/~/react/index.js", true, true),
    ("(index)", true, true),
    ("src/100% real/pay.py", true, true),
    ("app/routes/{-$lang}/about.tsx", true, true),
    ("$id.tsx", true, true),
    ("src/a!b.php", true, true),
    ("@modal/page.tsx", true, true),
    ("Microsoft .NET/Pay.cs", true, true),
];

#[laravel::test]
async fn a_real_path_has_no_warning(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let paths: Vec<&str> = REAL_PATHS.iter().map(|path| path.0).collect();

    for ((path, in_repository, needs_quotes), (location, frame)) in
        REAL_PATHS.iter().zip(shown(issue, &caller, &frames(&paths)).await?)
    {
        assert_eq!(location["filename"], json!(path));
        assert_eq!(
            location.get("repository_path").is_some(),
            *in_repository,
            "{path:?}: {location}"
        );

        for value in [location, frame] {
            // The note is short, because each frame of a Windows app has one. The notice explains it.
            let note = if *needs_quotes { json!("quote") } else { Value::Null };
            assert_eq!(value["path_note"], note, "{path:?}: {value}");
            assert!(value.get("path_warning").is_none(), "{path:?}: {value}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn each_frame_of_each_exception_can_have_a_warning(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let mut event = fixture("message-only");
    let frames = json!([
        { "filename": "lib/ok.py", "lineno": 1, "in_app": false },
        { "filename": "../../library", "lineno": 2, "in_app": false },
        { "filename": "app/ok.py", "abs_path": "/srv/../../root/x", "lineno": 3, "in_app": true },
        { "filename": "app/pay.py", "lineno": 4, "in_app": true },
    ]);
    let exception = |name: &str| {
        json!({
            "type": name, "value": "x", "stacktrace": { "frames": frames }, "raw_stacktrace": { "frames": frames },
        })
    };
    event["exception"] = json!({ "values": [exception("Cause"), exception("Error")] });
    let (_, event_id) = create_event(issue, event).await?;
    let section = json!({ "event_id": event_id, "section": "exceptions" });
    let section = answer(&caller, "get-event", section).await;

    for exception in 0..2 {
        for key in ["frames", "raw_frames"] {
            let frames = &section["untrusted_event_data"]["exceptions"][exception][key];
            let warned: Vec<bool> = (0..4).map(|index| frames[index]["path_warning"].is_string()).collect();

            assert_eq!(warned, [false, true, true, false], "{exception} {key}");
        }
    }

    // The library frame has its warning in the summary too.
    let summary = answer(&caller, "get-event", json!({ "event_id": event_id })).await;
    let frames = &summary["untrusted_event_data"]["exceptions"][0]["frames"];
    assert_eq!(frames[2]["filename"], "../../library");
    assert!(frames[2]["path_warning"].is_string());
    let notice = summary["notice"].as_str().unwrap_or_default();
    assert!(
        notice.contains("path_note") && notice.contains("single quotes"),
        "{notice}"
    );
    assert!(notice.contains(LITERAL_PATH), "{notice}");

    Ok(())
}
