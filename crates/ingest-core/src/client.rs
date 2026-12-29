//! The browser, the system and the device of a user agent, for example `Chrome 143`, `iOS 18.2` and
//! `Pixel 9`.
//!
//! An unknown text gives no value. A wrong value is worse, because a person looks for the fault in
//! the wrong browser. So the parser also gives no version when the browser hides it:
//!
//! - Each browser says `Windows NT 10.0` on Windows 10 and on Windows 11.
//! - Each browser says macOS `10.15.7` (Firefox: `10.15`) on each newer macOS.
//! - Chrome says `Android 10; K` on each phone. Firefox says `Android 10` on Android 10 and older.
//! - Safari 26 and later says iOS 18.6 or 18.7 on each newer iOS.
//!
//! Two cases look the same as a computer, and the parser cannot know them: Safari on an iPad says
//! that it is a Mac, and Chrome on Android with "Desktop site" says Linux.
//!
//! The parser reads the text one time into products (`Chrome/143.0.0.0`) and comment parts
//! (`Android 15`). Then it compares each part with small fixed lists, so the time is linear.

use std::fmt;

use crate::model::StringMap;

/// The longest user agent that the parser reads, in bytes. The longest usual text, of an in-app
/// browser, has about 600. The parser refuses a longer text, because the name of the browser can be
/// at the end.
pub const MAX_USER_AGENT_BYTES: usize = 1024;

/// The longest model name of a device.
const MAX_MODEL_CHARS: usize = 40;

/// The most digits of one part of a version.
const MAX_VERSION_DIGITS: usize = 4;

/// A name with its version, for example `Chrome 143`. The version is absent when the client hides it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// The name with no version.
    pub name: &'static str,
    /// The major version of a browser, or the version of a system.
    pub version: Option<String>,
}

impl Named {
    fn new(name: &'static str, version: Option<String>) -> Self {
        Self { name, version }
    }
}

impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.version {
            Some(version) => write!(f, "{} {version}", self.name),
            None => f.write_str(self.name),
        }
    }
}

/// What a user agent tells about the client of the visitor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Client {
    /// The browser, the app with the browser, the bot or the HTTP library.
    pub browser: Option<Named>,
    /// The operating system.
    pub os: Option<Named>,
    /// The device, for example `iPhone` or `Pixel 9`. A computer has none.
    pub device: Option<String>,
}

/// The value of the `User-Agent` header.
#[must_use]
pub fn user_agent(headers: Option<&StringMap>) -> Option<&String> {
    headers?
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
        .map(|(_, value)| value)
}

/// Reads a user agent. An unknown text, or a text longer than `MAX_USER_AGENT_BYTES`, gives an empty
/// client.
#[must_use]
pub fn parse(text: &str) -> Client {
    if text.len() > MAX_USER_AGENT_BYTES {
        return Client::default();
    }
    let parts = Parts::read(text);
    match parts.robot() {
        // A bot copies the system and the device of a browser, so they are not true.
        Some(Robot::Known(name)) => {
            return Client {
                browser: Some(Named::new(name, None)),
                ..Client::default()
            };
        }
        Some(Robot::Unknown) => return Client::default(),
        None => {}
    }
    if let Some(library) = parts.library() {
        return Client {
            browser: Some(library),
            ..Client::default()
        };
    }
    let (os, device) = parts.system();
    Client {
        browser: parts.browser(os.as_ref().map(|os| os.name)),
        os,
        device,
    }
}

/// Whether the user agent is of a bot, a crawler or a synthetic monitor.
pub fn is_robot(text: &str) -> bool {
    text.len() <= MAX_USER_AGENT_BYTES && Parts::read(text).robot().is_some()
}

const WINDOWS: &str = "Windows";
const MACOS: &str = "macOS";
const IOS: &str = "iOS";
const ANDROID: &str = "Android";
const LINUX: &str = "Linux";

/// The start of the name of a bot or of a synthetic monitor, and the name to show.
const ROBOTS: [(&str, &str); 41] = [
    ("googlebot", "Googlebot"),
    ("adsbot-google", "AdsBot-Google"),
    ("mediapartners-google", "Mediapartners-Google"),
    ("google-inspectiontool", "Google-InspectionTool"),
    ("googleother", "GoogleOther"),
    ("storebot-google", "Storebot-Google"),
    ("bingbot", "Bingbot"),
    ("bingpreview", "BingPreview"),
    ("yandexbot", "YandexBot"),
    ("baiduspider", "Baiduspider"),
    ("duckduckbot", "DuckDuckBot"),
    ("applebot", "Applebot"),
    ("facebookexternalhit", "facebookexternalhit"),
    ("meta-externalagent", "meta-externalagent"),
    ("twitterbot", "Twitterbot"),
    ("linkedinbot", "LinkedInBot"),
    ("slackbot", "Slackbot"),
    ("discordbot", "Discordbot"),
    ("telegrambot", "TelegramBot"),
    ("pinterestbot", "Pinterestbot"),
    ("gptbot", "GPTBot"),
    ("chatgpt-user", "ChatGPT-User"),
    ("oai-searchbot", "OAI-SearchBot"),
    ("claudebot", "ClaudeBot"),
    ("claude-user", "Claude-User"),
    ("perplexitybot", "PerplexityBot"),
    ("amazonbot", "Amazonbot"),
    ("bytespider", "Bytespider"),
    ("petalbot", "PetalBot"),
    ("ccbot", "CCBot"),
    ("ahrefsbot", "AhrefsBot"),
    ("semrushbot", "SemrushBot"),
    ("mj12bot", "MJ12bot"),
    ("dotbot", "DotBot"),
    ("seznambot", "SeznamBot"),
    ("uptimerobot", "UptimeRobot"),
    ("pingdom", "Pingdom"),
    ("chrome-lighthouse", "Lighthouse"),
    ("google-read-aloud", "Google-Read-Aloud"),
    ("datadogsynthetics", "Datadog Synthetics"),
    ("ptst", "WebPageTest"),
];

/// The first product of an HTTP library or of a command, the name to show, and if its version is the
/// version of the library.
const LIBRARIES: [(&str, &str, bool); 33] = [
    ("curl", "curl", true),
    ("libcurl", "libcurl", true),
    ("wget", "Wget", true),
    ("httpie", "HTTPie", true),
    ("postmanruntime", "Postman", true),
    ("insomnia", "Insomnia", true),
    ("k6", "k6", true),
    ("python-requests", "python-requests", true),
    ("python-httpx", "python-httpx", true),
    ("python-urllib", "Python-urllib", true),
    ("python-urllib3", "urllib3", true),
    ("aiohttp", "aiohttp", true),
    ("node", "Node.js", true),
    ("node.js", "Node.js", true),
    ("undici", "undici", true),
    ("node-fetch", "node-fetch", true),
    ("axios", "axios", true),
    ("got", "got", true),
    ("deno", "Deno", true),
    ("bun", "Bun", true),
    ("guzzlehttp", "Guzzle", true),
    ("okhttp", "OkHttp", true),
    ("apache-httpclient", "Apache HttpClient", true),
    // The versions of these two are the version of HTTP and of the old Java names.
    ("go-http-client", "Go-http-client", false),
    ("java", "Java", false),
    ("java-http-client", "Java-http-client", true),
    ("ruby", "Ruby", false),
    ("faraday", "Faraday", false),
    ("libwww-perl", "libwww-perl", true),
    ("reqwest", "reqwest", true),
    ("ureq", "ureq", true),
    ("dart", "Dart", true),
    ("whatsapp", "WhatsApp", false),
];

/// The product of an app that has a browser in it, and the name of the app.
const APPS: [(&str, &str); 14] = [
    ("Instagram", "Instagram"),
    ("Barcelona", "Threads"),
    ("TikTok", "TikTok"),
    ("BytedanceWebview", "TikTok"),
    ("Snapchat", "Snapchat"),
    ("Pinterest", "Pinterest"),
    ("LinkedInApp", "LinkedIn"),
    ("MicroMessenger", "WeChat"),
    ("Line", "LINE"),
    ("KAKAOTALK", "KakaoTalk"),
    ("GSA", "Google app"),
    ("TwitterAndroid", "Twitter"),
    ("Electron", "Electron"),
    ("jsdom", "jsdom"),
];

/// The product that names a browser, before the products of `Chrome`, `Firefox` and `Safari` that
/// many browsers copy.
const BROWSERS: [(&str, &str); 34] = [
    ("Edg", "Edge"),
    ("EdgA", "Edge"),
    ("EdgiOS", "Edge"),
    ("Edge", "Edge"),
    ("OPR", "Opera"),
    ("OPiOS", "Opera"),
    ("OPT", "Opera"),
    ("OPX", "Opera GX"),
    ("SamsungBrowser", "Samsung Internet"),
    ("CriOS", "Chrome"),
    ("FxiOS", "Firefox"),
    ("Focus", "Firefox Focus"),
    ("DuckDuckGo", "DuckDuckGo"),
    ("Ddg", "DuckDuckGo"),
    ("Brave", "Brave"),
    ("Vivaldi", "Vivaldi"),
    ("YaBrowser", "Yandex Browser"),
    ("UCBrowser", "UC Browser"),
    ("Silk", "Amazon Silk"),
    ("MiuiBrowser", "Mi Browser"),
    ("OculusBrowser", "Meta Quest Browser"),
    ("HuaweiBrowser", "Huawei Browser"),
    ("HeyTapBrowser", "HeyTap Browser"),
    ("VivoBrowser", "Vivo Browser"),
    ("QQBrowser", "QQ Browser"),
    ("MQQBrowser", "QQ Browser"),
    ("Whale", "Whale"),
    ("Konqueror", "Konqueror"),
    ("SeaMonkey", "SeaMonkey"),
    ("PaleMoon", "Pale Moon"),
    ("Waterfox", "Waterfox"),
    ("HeadlessChrome", "Headless Chrome"),
    ("Chromium", "Chromium"),
    ("Firefox", "Firefox"),
];

/// The names of iOS browsers. They stay when the page asks for the site of a computer, and the
/// system is then `Macintosh`.
const IOS_PRODUCTS: [&str; 8] = ["CriOS", "FxiOS", "EdgiOS", "OPiOS", "OPT", "OPX", "GSA", "Mobile"];

enum Robot {
    Known(&'static str),
    /// A name with the end `bot`, `spider` or `crawler` that the list does not have.
    Unknown,
}

/// A part of the text outside the comments, for example `Chrome/143.0.0.0`.
#[derive(Clone, Copy)]
struct Product<'a> {
    name: &'a str,
    version: Option<&'a str>,
}

/// The parts of a user agent.
struct Parts<'a> {
    products: Vec<Product<'a>>,
    /// The parts of the first comment. A browser writes the system there.
    first: Vec<&'a str>,
    /// The parts of the other comments.
    others: Vec<&'a str>,
}

impl<'a> Parts<'a> {
    /// Splits the text one time. A comment can have a comment in it, for example the model
    /// `moto g(60)`. A comment with no end goes to the end of the text.
    fn read(text: &'a str) -> Self {
        let mut parts = Self {
            products: Vec::new(),
            first: Vec::new(),
            others: Vec::new(),
        };
        let mut comments = 0_usize;
        let mut depth = 0_usize;
        let mut start = 0;
        for (index, byte) in text.bytes().enumerate() {
            match (byte, depth) {
                (b'(', 1..) => {
                    depth += 1;
                    continue;
                }
                (b')', 2..) => {
                    depth -= 1;
                    continue;
                }
                (b'(' | b' ' | b'\t' | b';' | b'[' | b']', 0) | (b')' | b';', 1) => {}
                _ => continue,
            }
            parts.add(text.get(start..index), depth, comments);
            start = index + 1;
            if byte == b'(' {
                depth = 1;
                comments += 1;
            } else if byte == b')' {
                depth = 0;
            }
        }
        parts.add(text.get(start..), depth, comments);
        parts
    }

    fn add(&mut self, part: Option<&'a str>, depth: usize, comments: usize) {
        let Some(part) = part.map(str::trim).filter(|part| !part.is_empty()) else {
            return;
        };
        match (depth, comments) {
            (0, _) => self.products.push(product(part)),
            (_, 1) => self.first.push(part),
            _ => self.others.push(part),
        }
    }

    fn product(&self, name: &str) -> Option<Product<'a>> {
        self.products.iter().copied().find(|product| product.name == name)
    }

    fn has(&self, name: &str) -> bool {
        self.product(name).is_some()
    }

    /// The major version of a product. Some apps write it after a space: `Instagram 300.0.0`.
    fn major(&self, name: &str) -> Option<String> {
        let index = self.products.iter().position(|product| product.name == name)?;
        match self.products.get(index)?.version {
            Some(version) => major(version),
            None => major(self.products.get(index + 1)?.name),
        }
    }

    /// The bot. Many bots copy the text of a browser and add their name in a comment.
    fn robot(&self) -> Option<Robot> {
        let in_comments = self.first.iter().chain(&self.others).map(|part| product(part).name);
        let names = self.products.iter().map(|product| product.name).chain(in_comments);
        let mut unknown = None;
        for name in names {
            if let Some((_, robot)) = ROBOTS.iter().find(|(start, _)| starts_with(name, start)) {
                return Some(Robot::Known(robot));
            }
            // CUBOT makes phones.
            if ["bot", "spider", "crawler"].iter().any(|end| ends_with(name, end)) && !ends_with(name, "cubot") {
                unknown = Some(Robot::Unknown);
            }
        }
        unknown
    }

    /// The HTTP library. It is the first product, or it comes after the language or the app.
    fn library(&self) -> Option<Named> {
        let first = self.products.first()?;
        if first.version.is_none() && self.products.len() > 1 {
            return None;
        }
        let known = |product: &Product<'_>| {
            let (_, name, versioned) = LIBRARIES
                .iter()
                .find(|(library, ..)| library.eq_ignore_ascii_case(product.name))?;
            let version = product.version.filter(|_| *versioned).and_then(major);
            Some(Named::new(name, version))
        };
        if first.name == "Python" {
            return self.products.get(1).and_then(known);
        }
        if self.has("CFNetwork") && self.has("Darwin") {
            return Some(Named::new("CFNetwork", None));
        }
        known(first)
    }

    /// The system and the device, from the first comment.
    fn system(&self) -> (Option<Named>, Option<String>) {
        let find = |start: &str| self.first.iter().copied().find(|part| part.starts_with(start));
        let is = |name: &str| self.first.contains(&name);
        let only = |name: &'static str| (Some(Named::new(name, None)), None);
        let versioned = |name: &'static str, start: &str| {
            let version = find(start).and_then(|part| part.get(start.len()..)).and_then(version);
            (Some(Named::new(name, version)), None)
        };

        // A Windows phone also says that it is an Android phone and an iPhone.
        if find("Windows Phone").is_some() {
            return only("Windows Phone");
        }
        if let Some(device) = self.apple_device() {
            return (Some(Named::new(IOS, self.ios_version())), Some(device.into()));
        }
        if self.first.iter().any(|part| part.contains("HarmonyOS")) {
            return only("HarmonyOS");
        }
        if find("OpenHarmony").is_some() {
            return versioned("HarmonyOS", "OpenHarmony");
        }
        if let Some(index) = self.first.iter().position(|part| is_android(part)) {
            let version = self.android_version(index);
            let model = self
                .first
                .get(index + 1..)
                .unwrap_or_default()
                .iter()
                .find_map(|part| model(part));
            return (Some(Named::new(ANDROID, version)), model);
        }
        if let Some(part) = find("Windows") {
            let device = find("Xbox").map(|_| "Xbox".to_owned());
            return (Some(Named::new(WINDOWS, windows_version(part))), device);
        }
        if is("Macintosh") {
            if IOS_PRODUCTS.iter().any(|name| self.has(name)) {
                return only(IOS);
            }
            return (Some(Named::new(MACOS, self.macos_version())), None);
        }
        if let Some(part) = find("PlayStation") {
            return (None, playstation(find("PlayStation ").unwrap_or(part)));
        }
        if find("Nintendo Switch").is_some() {
            return (None, Some("Nintendo Switch".into()));
        }
        if find("CrOS").is_some() {
            return only("ChromeOS");
        }
        if find("Tizen").is_some() {
            return versioned("Tizen", "Tizen");
        }
        if find("Web0S").is_some() {
            return only("webOS");
        }
        if let Some(product) = self.product("KAIOS") {
            return (Some(Named::new("KaiOS", product.version.and_then(version))), None);
        }
        for system in ["FreeBSD", "OpenBSD", "NetBSD"] {
            if find(system).is_some() {
                return only(system);
            }
        }
        if self
            .first
            .iter()
            .any(|part| *part == LINUX || part.starts_with("Linux "))
        {
            return only(LINUX);
        }
        (None, None)
    }

    /// The Apple device. An app can write the number of the model: `iPhone15,2`.
    fn apple_device(&self) -> Option<&'static str> {
        ["iPhone", "iPad", "iPod"].into_iter().find(|device| {
            self.first.iter().any(|part| {
                part.strip_prefix(device).is_some_and(|rest| {
                    rest.is_empty() || rest == " touch" || rest.starts_with(|c: char| c.is_ascii_digit())
                })
            })
        })
    }

    /// The version in `CPU iPhone OS 18_2 like Mac OS X`, `CPU OS 18_2 like Mac OS X` or `iOS 18.2`.
    fn ios_version(&self) -> Option<String> {
        let found = self.first.iter().find_map(|part| {
            let (_, rest) = part.split_once("OS ")?;
            version(rest)
        })?;
        let mut numbers = found.split('.').map(|number| number.parse::<u32>().unwrap_or(0));
        // Safari 26 and later says 18.6 or 18.7. A real iOS 18 has Safari 18.
        let can_be_newer = numbers.next() == Some(18) && numbers.next().is_some_and(|minor| minor >= 6);
        let is_real = self.major("Version").as_deref() == Some("18");
        (!can_be_newer || is_real).then_some(found)
    }

    /// The version of the part `Android 15` at `index`.
    fn android_version(&self, index: usize) -> Option<String> {
        let found = version(self.first.get(index)?.strip_prefix(ANDROID)?)?;
        let is_hidden = found == "10" && (self.first.contains(&"K") || self.has("Firefox"));
        (!is_hidden).then_some(found)
    }

    fn macos_version(&self) -> Option<String> {
        let found = self.first.iter().find_map(|part| {
            let (_, rest) = part.split_once("Mac OS X ")?;
            version(rest)
        })?;
        (!matches!(found.as_str(), "10.15" | "10.15.7" | "10.16")).then_some(found)
    }

    fn browser(&self, os: Option<&str>) -> Option<Named> {
        // Each browser starts with `Mozilla/5.0`, and an old Opera with `Opera/9.80`.
        let start = self.products.first().filter(|product| product.version.is_some())?;
        let named = |name: &'static str, product: &str| Named::new(name, self.major(product));

        if start.name == "Opera" {
            if let Some(mini) = self.first.iter().find_map(|part| part.strip_prefix("Opera Mini/")) {
                return Some(Named::new("Opera Mini", major(mini)));
            }
            let product = if self.has("Version") { "Version" } else { "Opera" };
            return Some(named("Opera", product));
        }
        if start.name != "Mozilla" {
            return None;
        }
        if let Some(app) = self.product("FBAN").or_else(|| self.product("FB_IAB")) {
            let app = app.version.unwrap_or_default();
            let app = app.to_ascii_lowercase();
            let is_messenger = app.contains("messenger") || app.contains("orca");
            return Some(named(if is_messenger { "Messenger" } else { "Facebook" }, "FBAV"));
        }
        // `Twitter for iPhone`
        if self.has("Twitter") && self.has("for") {
            return Some(Named::new("Twitter", None));
        }
        if let Some((product, name)) = APPS.iter().find(|(product, _)| self.has(product)) {
            return Some(named(name, product));
        }
        if let Some(tiktok) = self.products.iter().find_map(|product| tiktok(*product)) {
            return Some(tiktok);
        }
        if let Some(browser) = self.xiaomi() {
            return Some(browser);
        }
        if let Some((product, name)) = BROWSERS.iter().find(|(product, _)| self.has(product)) {
            return Some(named(name, product));
        }
        if let Some(explorer) = self.internet_explorer() {
            return Some(explorer);
        }
        let is_android = os == Some(ANDROID);
        if self.has("Chrome") {
            let is_view = self.first.contains(&"wv") || (is_android && self.has("Version"));
            return Some(named(if is_view { "Android WebView" } else { "Chrome" }, "Chrome"));
        }
        if !self.has("AppleWebKit") {
            return None;
        }
        match (self.has("Safari"), self.has("Version")) {
            (true, true) if is_android => Some(named("Android Browser", "Version")),
            (true, true) if matches!(os, Some(IOS | MACOS | WINDOWS)) => Some(named("Safari", "Version")),
            (false, false) if matches!(os, Some(IOS | MACOS)) => Some(Named::new("WKWebView", None)),
            _ => None,
        }
    }

    /// `XiaoMi/MiuiBrowser/14.4.0` or `XiaoMi/Mint Browser/3.9.3`.
    fn xiaomi(&self) -> Option<Named> {
        let browser = self.product("XiaoMi")?.version?;
        if browser == "Mint" {
            return Some(Named::new("Mint Browser", self.major("Browser")));
        }
        let version = browser.strip_prefix("MiuiBrowser/")?;
        Some(Named::new("Mi Browser", major(version)))
    }

    /// `Trident/7.0` is Internet Explorer 11, also when the browser says `MSIE 7.0` for an old page.
    fn internet_explorer(&self) -> Option<Named> {
        let name = "Internet Explorer";
        let find = |start: &str| self.first.iter().find_map(|part| part.strip_prefix(start));
        if let Some(engine) = find("Trident/")
            .and_then(major)
            .and_then(|text| text.parse::<u32>().ok())
        {
            return Some(Named::new(name, Some((engine + 4).to_string())));
        }
        find("MSIE ").map(|text| Named::new(name, major(text)))
    }
}

/// Splits `Chrome/143.0.0.0` into the name and the version.
fn product(part: &str) -> Product<'_> {
    match part.split_once('/') {
        Some((name, version)) => Product {
            name,
            version: Some(version),
        },
        None => Product {
            name: part,
            version: None,
        },
    }
}

/// The iOS app of `TikTok` joins its old name and its version: `musical_ly_34.3.1`.
fn tiktok(product: Product<'_>) -> Option<Named> {
    let rest = product.name.strip_prefix("musical_ly")?;
    let version = product.version.or_else(|| rest.strip_prefix('_'));
    Some(Named::new("TikTok", version.and_then(major)))
}

fn starts_with(text: &str, start: &str) -> bool {
    text.get(..start.len())
        .is_some_and(|text| text.eq_ignore_ascii_case(start))
}

fn ends_with(text: &str, end: &str) -> bool {
    let start = text.len().checked_sub(end.len());
    start
        .and_then(|start| text.get(start..))
        .is_some_and(|text| text.eq_ignore_ascii_case(end))
}

/// The major version at the start of the text. `0.12` has none, because `0` tells nothing.
fn major(text: &str) -> Option<String> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let digits = text.get(..end)?;
    let is_version = (1..=MAX_VERSION_DIGITS).contains(&digits.len()) && !digits.starts_with('0');
    is_version.then(|| digits.to_owned())
}

/// The version at the start of the text, with at most 3 parts: `18_2_1 like Mac` gives `18.2.1`.
fn version(text: &str) -> Option<String> {
    let text = text.trim_start();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '_')))
        .unwrap_or(text.len());
    let numbers: Vec<&str> = text
        .get(..end)?
        .split(['.', '_'])
        .take(3)
        .take_while(|number| (1..=MAX_VERSION_DIGITS).contains(&number.len()))
        .collect();
    (!numbers.is_empty()).then(|| numbers.join("."))
}

/// Windows 10 and Windows 11 have the same number, so they get no version.
fn windows_version(part: &str) -> Option<String> {
    let version = match part.strip_prefix("Windows NT ")? {
        "6.3" => "8.1",
        "6.2" => "8",
        "6.1" => "7",
        "6.0" => "Vista",
        "5.1" | "5.2" => "XP",
        _ => return None,
    };
    Some(version.into())
}

fn is_android(part: &str) -> bool {
    part.strip_prefix(ANDROID)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// `PlayStation 5/2.26` gives `PlayStation 5`.
fn playstation(part: &str) -> Option<String> {
    let name = product(part).name;
    ["PlayStation 5", "PlayStation 4", "PlayStation"]
        .into_iter()
        .find(|known| name.starts_with(known))
        .map(str::to_owned)
}

/// The model of an Android device: `SM-S921B Build/UP1A` gives `SM-S921B`.
fn model(part: &str) -> Option<String> {
    /// The parts that are not a model. `K` is in the text of each phone with Chrome.
    const OTHER_PARTS: [&str; 9] = [
        "U",
        "K",
        "wv",
        "Mobile",
        "Tablet",
        "TV",
        "Touch",
        "compatible",
        "Desktop",
    ];

    let name = part.split("Build/").next().unwrap_or_default().trim();
    let name = name.strip_prefix("SAMSUNG ").unwrap_or(name);
    let is_other = OTHER_PARTS.contains(&name)
        || is_locale(name)
        || ["rv:", "arm", "x86", "Linux", "HMSCore", "Android"]
            .iter()
            .any(|start| name.starts_with(start));
    let has_valid_chars = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '+' | '.' | '(' | ')'));
    let is_model = !is_other
        && (2..=MAX_MODEL_CHARS).contains(&name.len())
        && has_valid_chars
        && name.contains(|c: char| c.is_ascii_alphabetic());
    is_model.then(|| name.to_owned())
}

/// `en-us`, `es_419`, `zh-Hans-CN` or `en`. Some phones leave a part empty: `en-` or `-us`.
fn is_locale(text: &str) -> bool {
    let is_word = |part: &str, length: usize| part.len() == length && part.bytes().all(|b| b.is_ascii_alphabetic());
    let is_language = |part: &str| part.is_empty() || is_word(part, 2);
    let is_country = |part: &str| is_language(part) || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()));
    let parts: Vec<&str> = text.split(['-', '_']).collect();
    match *parts.as_slice() {
        [language] => is_word(language, 2) && language.bytes().all(|b| b.is_ascii_lowercase()),
        [language, country] => text.len() > 1 && is_language(language) && is_country(country),
        [language, script, country] => is_word(language, 2) && is_word(script, 4) && is_country(country),
        _ => false,
    }
}
