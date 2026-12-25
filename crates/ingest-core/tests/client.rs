//! The user agents of browsers, apps, bots and HTTP libraries, and the client that the parser must
//! give for each one. `-` is no value.

use std::time::{Duration, Instant};

use ingest_core::client::{Client, MAX_USER_AGENT_BYTES, parse};
use proptest::prelude::*;

const CHROME: &str = "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0";
const WEBKIT: &str = "AppleWebKit/605.1.15 (KHTML, like Gecko)";

/// The user agent, the browser, the system and the device. `{chrome}` and `{webkit}` are the texts
/// that many user agents share.
const CASES: &[(&str, &str, &str, &str)] = &[
    // Chrome. Windows 11 says Windows 10, and each new macOS says 10.15.7.
    (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) {chrome} Safari/537.36",
        "Chrome 143",
        "Windows",
        "-",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) {chrome} Safari/537.36",
        "Chrome 143",
        "macOS",
        "-",
    ),
    (
        "Mozilla/5.0 (X11; Linux x86_64) {chrome} Safari/537.36",
        "Chrome 143",
        "Linux",
        "-",
    ),
    (
        "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) {chrome} Safari/537.36",
        "Chrome 143",
        "ChromeOS",
        "-",
    ),
    (
        "Mozilla/5.0 (X11; FreeBSD amd64) {chrome} Safari/537.36",
        "Chrome 143",
        "FreeBSD",
        "-",
    ),
    (
        "Mozilla/5.0 (Linux; Android 10; K) {chrome} Mobile Safari/537.36",
        "Chrome 143",
        "Android",
        "-",
    ),
    (
        "Mozilla/5.0 (Linux; Android 15; Pixel 9) {chrome} Mobile Safari/537.36",
        "Chrome 143",
        "Android 15",
        "Pixel 9",
    ),
    (
        "Mozilla/5.0 (Linux; Android 13; SM-S918B) {chrome} Mobile Safari/537.36",
        "Chrome 143",
        "Android 13",
        "SM-S918B",
    ),
    (
        "Mozilla/5.0 (Linux; Android 11; moto g(60)) {chrome} Mobile Safari/537.36",
        "Chrome 143",
        "Android 11",
        "moto g(60)",
    ),
    (
        "Mozilla/5.0 (Linux; Android 10; SM-A505F) {chrome} Mobile Safari/537.36",
        "Chrome 143",
        "Android 10",
        "SM-A505F",
    ),
    (
        "Mozilla/5.0 (Linux; Android 9; CUBOT X19) {chrome} Mobile Safari/537.36",
        "Chrome 143",
        "Android 9",
        "CUBOT X19",
    ),
    (
        "Mozilla/5.0 (Linux; Android 9; CUBOT) {chrome} Mobile Safari/537.36",
        "Chrome 143",
        "Android 9",
        "CUBOT",
    ),
    (
        "Mozilla/5.0 (Windows NT 6.1; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/109.0.0.0 Safari/537.36",
        "Chrome 109",
        "Windows 7",
        "-",
    ),
    (
        "Mozilla/5.0 (Windows NT 6.3; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/109.0.0.0 Safari/537.36",
        "Chrome 109",
        "Windows 8.1",
        "-",
    ),
    (
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/143.0.0.0 Safari/537.36",
        "Headless Chrome 143",
        "Linux",
        "-",
    ),
    (
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Ubuntu Chromium/80.0.3987.87 Chrome/80.0.3987.87 Safari/537.36",
        "Chromium 80",
        "Linux",
        "-",
    ),
    // Chrome and Firefox on iOS. "Desktop site" says that the phone is a Mac.
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) {webkit} CriOS/143.0.7499.38 Mobile/15E148 Safari/604.1",
        "Chrome 143",
        "iOS 18.2",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (iPad; CPU OS 17_5 like Mac OS X) {webkit} CriOS/143.0.7499.38 Mobile/15E148 Safari/604.1",
        "Chrome 143",
        "iOS 17.5",
        "iPad",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) {webkit} CriOS/143 Version/11.1.1 Safari/605.1.15",
        "Chrome 143",
        "iOS",
        "-",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1_1 like Mac OS X) {webkit} FxiOS/143.0 Mobile/15E148 Safari/605.1.15",
        "Firefox 143",
        "iOS 18.1.1",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) {webkit} FxiOS/146.0 Mobile/15E148 Safari/605.1.15",
        "Firefox 146",
        "iOS",
        "iPhone",
    ),
    // Edge.
    (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) {chrome} Safari/537.36 Edg/143.0.0.0",
        "Edge 143",
        "Windows",
        "-",
    ),
    (
        "Mozilla/5.0 (Linux; Android 10; K) {chrome} Mobile Safari/537.36 EdgA/142.0.0.0",
        "Edge 142",
        "Android",
        "-",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_7 like Mac OS X) {webkit} Version/17.0 EdgiOS/142.0.3595.94 Mobile/15E148 Safari/604.1",
        "Edge 142",
        "iOS 17.7",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/64.0.3282.140 Safari/537.36 Edge/18.17763",
        "Edge 18",
        "Windows",
        "-",
    ),
    (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; Xbox; Xbox One) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36 Edg/122.0.0.0",
        "Edge 122",
        "Windows",
        "Xbox",
    ),
    // Firefox.
    (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:146.0) Gecko/20100101 Firefox/146.0",
        "Firefox 146",
        "Windows",
        "-",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:146.0) Gecko/20100101 Firefox/146.0",
        "Firefox 146",
        "macOS",
        "-",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.14; rv:115.0) Gecko/20100101 Firefox/115.0",
        "Firefox 115",
        "macOS 10.14",
        "-",
    ),
    (
        "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0",
        "Firefox 146",
        "Linux",
        "-",
    ),
    (
        "Mozilla/5.0 (Android 15; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0",
        "Firefox 146",
        "Android 15",
        "-",
    ),
    (
        "Mozilla/5.0 (Android 10; Mobile; rv:146.0) Gecko/146.0 Firefox/146.0",
        "Firefox 146",
        "Android",
        "-",
    ),
    (
        "Mozilla/5.0 (Android; Mobile; rv:40.0) Gecko/40.0 Firefox/40.0",
        "Firefox 40",
        "Android",
        "-",
    ),
    // Safari. An iPad with the usual settings says that it is a Mac. Safari 26 hides the version of iOS.
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) {webkit} Version/18.2 Safari/605.1.15",
        "Safari 18",
        "macOS",
        "-",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_14_6) {webkit} Version/14.1.2 Safari/605.1.15",
        "Safari 14",
        "macOS 10.14.6",
        "-",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) {webkit} Version/18.2 Mobile/15E148 Safari/604.1",
        "Safari 18",
        "iOS 18.2",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) {webkit} Version/18.7 Mobile/15E148 Safari/604.1",
        "Safari 18",
        "iOS 18.7",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) {webkit} Version/26.2 Mobile/15E148 Safari/604.1",
        "Safari 26",
        "iOS",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (iPad; CPU OS 16_6 like Mac OS X) {webkit} Version/16.6 Mobile/15E148 Safari/604.1",
        "Safari 16",
        "iOS 16.6",
        "iPad",
    ),
    (
        "Mozilla/5.0 (iPod touch; CPU iPhone OS 12_0 like Mac OS X) {webkit} Version/12.0 Mobile/15E148 Safari/604.1",
        "Safari 12",
        "iOS 12.0",
        "iPod",
    ),
    // Opera and Samsung Internet.
    (
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) {chrome} Safari/537.36 OPR/125.0.0.0",
        "Opera 125",
        "Windows",
        "-",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) {webkit} Version/17.4 Mobile/15E148 Safari/604.1 OPT/4.6.0",
        "Opera 4",
        "iOS 17.4",
        "iPhone",
    ),
    (
        "Opera/9.80 (Windows NT 6.1; WOW64) Presto/2.12.388 Version/12.18",
        "Opera 12",
        "Windows 7",
        "-",
    ),
    (
        "Opera/9.80 (Android; Opera Mini/36.2.2254/119.132; U; id) Presto/2.12.423 Version/12.16",
        "Opera Mini 36",
        "Android",
        "-",
    ),
    (
        "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/29.0 Chrome/136.0.0.0 Mobile Safari/537.36",
        "Samsung Internet 29",
        "Android",
        "-",
    ),
    (
        "Mozilla/5.0 (Linux; Android 14; SAMSUNG SM-S921B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/24.0 Chrome/117.0.0.0 Mobile Safari/537.36",
        "Samsung Internet 24",
        "Android 14",
        "SM-S921B",
    ),
    // The browsers in apps.
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_6_1 like Mac OS X) {webkit} Mobile/21G93 Instagram 345.0.6.28.93 (iPhone15,2; iOS 17_6_1; es_MX; es; scale=3.00; 1179x2556; 633203166)",
        "Instagram 345",
        "iOS 17.6.1",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (Linux; Android 14; Pixel 8 Build/AP2A.240805.005; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/127.0.6533.103 Mobile Safari/537.36 Instagram 344.0.0.35.92 Android (34/14; 420dpi; 1080x2205; Google/google; Pixel 8; shiba; shiba; en_US; 632403225)",
        "Instagram 344",
        "Android 14",
        "Pixel 8",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5_1 like Mac OS X) {webkit} Mobile/21F90 [FBAN/FBIOS;FBAV/475.0.0.29.108;FBBV/621843163;FBDV/iPhone14,5;FBMD/iPhone;FBSN/iOS;FBSV/17.5.1;FBSS/3;FBID/phone;FBLC/es_LA;FBOP/5;FBRV/624253454]",
        "Facebook 475",
        "iOS 17.5.1",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (Linux; Android 13; SM-A536E Build/TP1A.220624.014; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/127.0.6533.64 Mobile Safari/537.36 [FB_IAB/FB4A;FBAV/475.1.0.46.82;]",
        "Facebook 475",
        "Android 13",
        "SM-A536E",
    ),
    (
        "Mozilla/5.0 (Linux; Android 13; SM-A536E Build/TP1A.220624.014; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/127.0.6533.64 Mobile Safari/537.36 [FB_IAB/Orca-Android;FBAV/470.0.0.1.1;]",
        "Messenger 470",
        "Android 13",
        "SM-A536E",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) {webkit} Mobile/15E148 Twitter for iPhone/10.50",
        "Twitter",
        "iOS 17.5",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) {webkit} GSA/330.0.665236494 Mobile/15E148 Safari/604.1",
        "Google app 330",
        "iOS 17.5",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (Linux; Android 14; Pixel 8 Build/UD1A.230805.019; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/143.0.0.0 Mobile Safari/537.36",
        "Android WebView 143",
        "Android 14",
        "Pixel 8",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) {webkit} Mobile/15E148",
        "WKWebView",
        "iOS 17.5",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) {webkit} Mobile/15E148",
        "WKWebView",
        "iOS",
        "iPhone",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) {webkit} Mobile/15E148",
        "WKWebView",
        "iOS",
        "-",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) my-app/1.4.0 Chrome/142.0.7444.59 Electron/39.1.0 Safari/537.36",
        "Electron 39",
        "macOS",
        "-",
    ),
    // Old browsers and other devices.
    (
        "Mozilla/5.0 (Windows NT 10.0; WOW64; Trident/7.0; rv:11.0) like Gecko",
        "Internet Explorer 11",
        "Windows",
        "-",
    ),
    (
        "Mozilla/4.0 (compatible; MSIE 7.0; Windows NT 6.1; Trident/7.0; SLCC2)",
        "Internet Explorer 11",
        "Windows 7",
        "-",
    ),
    (
        "Mozilla/4.0 (compatible; MSIE 6.0; Windows NT 5.1)",
        "Internet Explorer 6",
        "Windows XP",
        "-",
    ),
    (
        "Mozilla/5.0 (Linux; U; Android 4.0.3; en-us; GT-I9100 Build/IML74K) AppleWebKit/534.30 (KHTML, like Gecko) Version/4.0 Mobile Safari/534.30",
        "Android Browser 4",
        "Android 4.0.3",
        "GT-I9100",
    ),
    (
        "Mozilla/5.0 (Windows Phone 10.0; Android 6.0.1; Microsoft; Lumia 950) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/52.0.2743.116 Mobile Safari/537.36 Edge/15.14977",
        "Edge 15",
        "Windows Phone",
        "-",
    ),
    (
        "Mozilla/5.0 (PlayStation; PlayStation 5/9.00) {webkit} Version/17.4 Safari/605.1.15",
        "-",
        "-",
        "PlayStation 5",
    ),
    (
        "Mozilla/5.0 (Web0S; Linux/SmartTV) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.5359.211 Safari/537.36 WebAppManager",
        "Chrome 108",
        "webOS",
        "-",
    ),
    (
        "Mozilla/5.0 (X11; Linux x86_64) {webkit} Version/18.0 Safari/605.1.15",
        "-",
        "Linux",
        "-",
    ),
    // Bots. The system and the device of a bot are a copy, so they are not true.
    (
        "Mozilla/5.0 (Linux; Android 6.0.1; Nexus 5X Build/MMB29P) {chrome} Mobile Safari/537.36 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
        "Googlebot",
        "-",
        "-",
    ),
    (
        "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm) Chrome/116.0.1938.76 Safari/537.36",
        "Bingbot",
        "-",
        "-",
    ),
    (
        "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; GPTBot/1.2; +https://openai.com/gptbot)",
        "GPTBot",
        "-",
        "-",
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_5) {webkit} Version/13.1.1 Safari/605.1.15 (Applebot/0.1; +http://www.apple.com/go/applebot)",
        "Applebot",
        "-",
        "-",
    ),
    (
        "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)",
        "facebookexternalhit",
        "-",
        "-",
    ),
    (
        "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)",
        "Slackbot",
        "-",
        "-",
    ),
    (
        "Mozilla/5.0 (Windows NT 10.0; compatible; ExampleBot/1.0) {chrome} Safari/537.36",
        "-",
        "-",
        "-",
    ),
    // Commands and HTTP libraries.
    ("curl/8.5.0", "curl 8", "-", "-"),
    (
        "curl/7.54.0 (x86_64-apple-darwin17.0) libcurl/7.54.0",
        "curl 7",
        "-",
        "-",
    ),
    ("Wget/1.21.4", "Wget 1", "-", "-"),
    ("python-requests/2.32.3", "python-requests 2", "-", "-"),
    ("Python/3.12 aiohttp/3.10.5", "aiohttp 3", "-", "-"),
    ("GuzzleHttp/7", "Guzzle 7", "-", "-"),
    ("Go-http-client/1.1", "Go-http-client", "-", "-"),
    ("okhttp/4.12.0", "OkHttp 4", "-", "-"),
    ("axios/1.7.2", "axios 1", "-", "-"),
    ("node", "Node.js", "-", "-"),
    ("PostmanRuntime/7.41.0", "Postman 7", "-", "-"),
    ("reqwest/0.12.5", "reqwest", "-", "-"),
    ("Shop/1 CFNetwork/1410.0.3 Darwin/22.6.0", "CFNetwork", "-", "-"),
    // The app has no browser, but its system is true.
    (
        "Dalvik/2.1.0 (Linux; U; Android 14; Pixel 8 Pro Build/UQ1A.240205.002)",
        "-",
        "Android 14",
        "Pixel 8 Pro",
    ),
    ("ShopApp/3.2 (iPhone; iOS 17.1; Scale/3.00)", "-", "iOS 17.1", "iPhone"),
    // No user agent of a known client.
    ("got lost in the node", "-", "-", "-"),
    ("got (https://github.com/sindresorhus/got)", "got", "-", "-"),
    ("I use Twitter for news and Chrome/143", "-", "-", "-"),
    ("", "-", "-", "-"),
    ("[Filtered]", "-", "-", "-"),
    ("Mozilla/5.0", "-", "-", "-"),
    ("Symfony", "-", "-", "-"),
    ("something else", "-", "-", "-"),
    ("I use Chrome on Windows and an iPhone", "-", "-", "-"),
    ("Chrome Firefox Safari", "-", "-", "-"),
    ("Windows NT 10.0; Android 15; Pixel 9", "-", "-", "-"),
    (
        "Mozilla/5.0 (Linux; Android 15; ana@example.com) {chrome}",
        "Chrome 143",
        "Android 15",
        "-",
    ),
];

fn full(text: &str) -> String {
    text.replace("{chrome}", CHROME).replace("{webkit}", WEBKIT)
}

/// The browser, the system and the device as the page shows them.
fn shown(client: &Client) -> [String; 3] {
    let or_none = |value: Option<String>| value.unwrap_or_else(|| "-".into());
    [
        or_none(client.browser.as_ref().map(ToString::to_string)),
        or_none(client.os.as_ref().map(ToString::to_string)),
        or_none(client.device.clone()),
    ]
}

#[test]
fn each_user_agent_gives_its_client() {
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|&(text, browser, os, device)| {
            let found = shown(&parse(&full(text)));
            (found != [browser, os, device])
                .then(|| format!("{text}\n  want {:?}\n  got  {found:?}", [browser, os, device]))
        })
        .collect();
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_text_over_the_limit_gives_nothing() {
    let start = "curl/8.5.0 ";
    let longest = format!("{start}{}", "a".repeat(MAX_USER_AGENT_BYTES - start.len()));
    assert_ne!(parse(&longest), Client::default());
    assert_eq!(parse(&format!("{longest}a")), Client::default());
}

/// The worst texts of the largest size: many products, many comment parts and many brackets.
#[test]
fn a_hostile_text_is_fast() {
    for part in [
        "(",
        ")",
        "()",
        "a ",
        "a/1 ",
        "(a;",
        ";",
        "[",
        "(a ",
        "K;",
        "Android ",
        "Chrome/1 ",
        "bot ",
        "OS 1_",
        "é",
        "1",
    ] {
        let limit = |part: &str| MAX_USER_AGENT_BYTES / part.len();
        for start in [
            "",
            "Mozilla/5.0 (Linux; Android 15; ",
            "Mozilla/5.0 (iPhone; CPU iPhone ",
        ] {
            let mut text = format!("{start}{}", part.repeat(limit(part)));
            while text.len() > MAX_USER_AGENT_BYTES {
                text.pop();
            }
            let clock = Instant::now();
            for _ in 0..100 {
                std::hint::black_box(parse(std::hint::black_box(&text)));
            }
            // The debug build needs about 0.2 ms for one text. The limit is large for a slow computer.
            assert!(
                clock.elapsed() < Duration::from_secs(1),
                "{start}{part}: {:?}",
                clock.elapsed()
            );
        }
    }
}

/// Texts from the parts of real user agents, in a wrong order.
fn mixed() -> impl Strategy<Value = String> {
    let parts: Vec<String> = CASES
        .iter()
        .flat_map(|case| {
            full(case.0)
                .split_inclusive([' ', ';', '(', ')'])
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    proptest::collection::vec(proptest::sample::select(parts), 0..30).prop_map(|parts| parts.concat())
}

fn check(text: &str) -> Result<(), TestCaseError> {
    let client = parse(text);
    prop_assert_eq!(&client, &parse(text));
    for named in [&client.browser, &client.os].into_iter().flatten() {
        let version = named.version.as_deref().unwrap_or("1");
        prop_assert!(version.len() <= 14, "{named}");
    }
    if let Some(device) = &client.device {
        // The device is a part of the text, and it has no character that can be an address or a tag.
        prop_assert!(text.contains(device.as_str()) || device == "iPod", "{device}");
        prop_assert!(!device.contains(['@', '<', '>', '/', ':', '=', '"', '\n']), "{device}");
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn any_text_gives_a_short_and_clean_client(text in any::<String>()) {
        check(&text)?;
    }

    #[test]
    fn mixed_parts_give_a_short_and_clean_client(text in mixed()) {
        check(&text)?;
    }
}
