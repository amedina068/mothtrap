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

#[laravel::test]
async fn a_path_that_can_run_a_command_or_leave_the_repository_has_a_warning(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let paths = [
        "<(touch PWNED) #>",
        "=(touch PWNED)",
        "$HOME/.ssh/id_rsa",
        "$HOME$IFS.ssh",
        "x$IFS/etc/passwd",
        "x$[1]",
        "a#$(x)",
        ".\\./.\\./.ssh/id_rsa",
        "src\\.\\./.\\./.ssh/id_rsa",
        ".{.,.}/.{.,.}/secret",
        "{/etc/passwd,x}",
        "{touch,PWNED}",
        ".?/.?/secret",
        ".[.]/.[.]/secret",
        "src/*",
        "$env:USERPROFILE\\.ssh\\id_rsa",
        "%USERPROFILE%\\.ssh\\id_rsa",
        "x y=~/s",
        "x .ssh/../../s",
        "=id",
        "x =id",
        "src/~/x",
        "a(e:x:)/b",
        "a(+id) b/c.php",
        "app/x.php\ttouch",
        "x\nid",
        "a!b",
        "webpack:///./src/$(touch PWNED).js",
        "file:/etc/passwd",
    ];

    for (path, (location, frame)) in paths.iter().zip(shown(issue, &caller, &frames(&paths)).await?) {
        assert!(location["path_warning"].is_string(), "{path:?}: {location}");
        assert!(location.get("repository_path").is_none(), "{path:?}: {location}");
        // The path stays, so the agent and the user see what the sender wrote.
        assert!(location["filename"].is_string(), "{path:?}: {location}");
        assert!(frame["path_warning"].is_string(), "{path:?}: {frame}");
    }

    Ok(())
}

#[laravel::test]
async fn a_url_that_can_run_a_command_has_a_warning(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let urls = [
        "https://x/$(touch PWNED).js",
        "https://x/$(id).js",
        "https://x/${IFS}.js",
        "http://x;id",
        "https://x/`id`",
        "http://x|sh",
        "https://x/a.js>y",
        "https://x/<(id)",
        "https://a.example/\";id;\"",
        "https://a.example/'x'",
        "https://a.example/a b.js",
    ];

    for (url, (location, frame)) in urls.iter().zip(shown(issue, &caller, &frames(&urls)).await?) {
        assert!(location["path_warning"].is_string(), "{url:?}: {location}");
        assert!(frame["path_warning"].is_string(), "{url:?}: {frame}");
    }

    Ok(())
}

/// The path of each common tool. `true` tells that the path is in the repository.
const REAL_PATHS: [(&str, bool); 62] = [
    // PHP and Laravel.
    ("app/Http/Controllers/OrderController.php", true),
    ("/var/www/html/app/Order.php", false),
    ("phar:///usr/bin/composer/src/Composer.php", false),
    ("[internal]", true),
    // Next.js, Remix, TanStack, Nuxt and SvelteKit.
    ("app/(shop)/[slug]/page.tsx", true),
    ("app/@modal/(.)photo/[id]/page.tsx", true),
    ("app/(..)(..)photo/page.tsx", true),
    ("app/docs/[[...rest]]/page.tsx", true),
    ("app/routes/users.$id.tsx", true),
    ("app/routes/files.$.tsx", true),
    ("app/routes/($lang)._index.tsx", true),
    ("app/routes/sitemap[.]xml.tsx", true),
    ("pages/[...slug].vue", true),
    ("src/routes/+page.svelte", true),
    ("+layout@(app).svelte", true),
    ("src/routes/[[lang]]/[id=integer]/+page.server.ts", true),
    ("webpack:///./src/checkout.js", true),
    ("webpack://_N_E/./src/pay.ts?1a2b", false),
    ("webpack-internal:///(app-pages-browser)/./src/pay.tsx", false),
    ("turbopack:///[project]/src/app/page.tsx", false),
    (
        "node_modules/.pnpm/next@14.0.0_react@18/node_modules/next/dist/x.js",
        true,
    ),
    ("node_modules/@babel/core/lib/index.js", true),
    ("node:internal/process/task_queues", false),
    ("app:///main.jsbundle", false),
    (".storybook/main.ts", true),
    ("/app/.output/server/chunks/nitro.mjs", false),
    ("https://shop.example.com/a.js?a=1&b=2#top", false),
    ("http://localhost:5173/src/App.vue?t=1700000000", false),
    ("https://shop.example.com/%5Bslug%5D/(shop)/[id].js", false),
    ("blob:https://shop.example.com/0f1e-22", false),
    // Ruby, Python, Go, Rust, Java and .NET.
    ("app/models/concerns/billable.rb", true),
    ("/usr/local/bundle/gems/rack-2.2.3/lib/rack.rb", false),
    ("billing/charge.py", true),
    ("/usr/lib/python3.11/site-packages/django/core/handlers/base.py", false),
    ("<frozen importlib._bootstrap>", false),
    ("<ipython-input-3-ab12>", false),
    ("<__array_function__ internals>", false),
    ("<anonymous>", false),
    ("/root/go/pkg/mod/github.com/acme/pay@v1.2.3+incompatible/pay.go", false),
    ("/root/go/pkg/mod/github.com/!burnt!sushi/toml@v1.2.0/decode.go", false),
    ("github.com/acme/pay/internal/pay.go", true),
    ("/rustc/ab12cd/library/std/src/panicking.rs", false),
    ("OrderService.java", true),
    ("/_/src/Acme.Pay/Pay.cs", false),
    // Windows.
    ("app\\Http\\Kernel.php", true),
    (".\\src\\Pay.cs", true),
    ("C:\\inetpub\\shop\\Pay.cs", false),
    ("C:/inetpub/shop/Pay.cs", false),
    ("C:\\Program Files (x86)\\Shop\\Pay.cs", false),
    ("C:\\Users\\RUNNER~1\\AppData\\Pay.cs", false),
    // Spaces, other scripts and marks.
    ("src/My App/Pay Page.swift", true),
    ("src/My App - Copy/Pay.swift", true),
    ("src/Old (copy)/Pay.swift", true),
    ("src/año/pagó.php", true),
    ("src/pago\u{301}.php", true),
    ("src/支払い/注文.rb", true),
    ("src/заказ/оплата.py", true),
    ("src/हिन्दी/भुगतान.py", true),
    // Marks that are usual in a name.
    ("data/year=2026/load.py", true),
    ("src/a,b.php", true),
    ("src/pay~old.php", true),
    ("./src/pay.php", true),
];

#[laravel::test]
async fn a_real_path_has_no_warning(_app: Application) -> laravel::Result<()> {
    let (issue, caller) = issue_and_caller().await?;
    let paths: Vec<&str> = REAL_PATHS.iter().map(|path| path.0).collect();

    for ((path, in_repository), (location, frame)) in
        REAL_PATHS.iter().zip(shown(issue, &caller, &frames(&paths)).await?)
    {
        assert_eq!(location["filename"], json!(path));
        assert!(location.get("path_warning").is_none(), "{path:?}: {location}");
        assert!(frame.get("path_warning").is_none(), "{path:?}: {frame}");
        assert_eq!(
            location.get("repository_path").is_some(),
            *in_repository,
            "{path:?}: {location}"
        );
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
    assert!(summary["notice"].as_str().unwrap_or_default().contains("single quotes"));

    Ok(())
}
