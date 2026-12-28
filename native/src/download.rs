//! Asset downloads: the network half of the asset cache, for the desktop app, headless renders, the
//! render service and the Node CLI (`r-interface assets`). The web build has none (it draws its bundle).
//!
//! - `rbxassetid://N` (and `roblox.com/asset/?id=N`, bare ids) from asset delivery: the public route
//!   first; for an asset it refuses with 401 or 403, Open Cloud's asset delivery route with the API key
//!   when one is configured; then with the account. The CDN location it answers is downloaded without
//!   credentials. Many ids are located first through the batch endpoint, 100 per request, and 16
//!   downloads run at once. A pinned version (`rbxassetid://N&version=V`, resolve.rs asset_ref) is asked
//!   for as `assetId/N/version/V` (and `"version": V` in a batch) and cached apart, as `N-vV.<ext>`.
//! - `rbxthumb://` from the thumbnail service: its WebP rendition (what Studio draws), decoded to PNG
//!   here, else its PNG rendition. A Blocked thumbnail is the picture the service answers for it. A thumbnail
//!   is not fixed content (a user's current avatar), so a cached one is checked with the service again after
//!   [`crate::resolve::THUMBNAIL_MAX_AGE`] and downloaded again only when the service names a new picture.
//! - The cloud fonts a run reported missing.
//! - An image asset delivery refuses (private to its creator) can be read from an open Studio: with a
//!   Studio MCP bridge configured, the checkout's `node cli/studio-images.mjs store` reads the refused
//!   ids once and stores them in the cache (docs/assets.md "Images from Studio").
//!
//! Private assets are asked for with the user's Open Cloud API key ([`ApiKey`]). An account ([`Account`]: a Roblox
//! cookie, or an account broker that holds one) is off unless the user sets `ROBLOX_ASSET_DELIVERY_USE_COOKIE=1`
//! ([`COOKIE_SETTING`]); without it neither is read. The cookie is only ever placed in the Cookie header of requests to
//! `https://assetdelivery.roblox.com`, the broker's token only in the Authorization header of requests to
//! that broker, the API key only in the `x-api-key` header of requests to
//! `https://apis.roblox.com/asset-delivery-api/v1/assetId/<id>[/version/<version>]`. None of them is printed,
//! logged, cached or written anywhere, sent across a redirect or passed to a child process that downloads nothing; r-interface
//! takes the API key out of its environment at startup, so only its own render processes get it back.
//!
//! The cache is cli/assets.mjs's layout, so caches it filled stay valid: `<state dir>/assets/<id>.<ext>`
//! with a record of each download in `assets/downloaded/<name>.json`, cloud fonts listed in
//! `assets/fonts.json`, thumbnails under `thumb-<type>-<id>-<w>x<h>-webp.png`. A cache file is replaced
//! by rename, never rewritten in place: render directories hard-link cache files (story_render.rs
//! link_or_copy), and a link must keep the content it was made with.
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::resolve::{AssetRef, Sniffed, sniff};

pub const USER_AGENT: &str = "r-interface/0.1 (offline Roblox UI renderer)";
const DELIVERY_HOST: &str = "assetdelivery.roblox.com";
/// Open Cloud: the only host the API key is sent to
const OPEN_CLOUD_HOST: &str = "apis.roblox.com";
/// Open Cloud's asset delivery route, the only one the API key is sent to; the asset id follows it, and
/// `/version/<version>` for a pinned version. r-interface asks for no other representation on the public route either.
const OPEN_CLOUD_ROUTE: &str = "/asset-delivery-api/v1/assetId/";
/// The variable (and R_INTERFACE_COOKIE_ENV file entry) that holds an Open Cloud API key for private assets. Not a
/// `R_INTERFACE_*` name: those are a batch job's settings (engine/cli.rs), which the key must never travel in.
pub const API_KEY_VARIABLE: &str = "ROBLOX_ASSET_DELIVERY_API_KEY";
/// The user's explicit setting that turns the account on (exactly `1`; anything else is off): a Roblox cookie, or the
/// account broker that holds one. Read from the environment only, never an env file. r-object reads the same one. It
/// holds no secret itself.
pub const COOKIE_SETTING: &str = "ROBLOX_ASSET_DELIVERY_USE_COOKIE";
/// What a refused private asset's error says to do
const PRIVATE_HINT: &str = "; private asset: set an Open Cloud key in ROBLOX_ASSET_DELIVERY_API_KEY, or turn on a Roblox cookie with ROBLOX_ASSET_DELIVERY_USE_COOKIE=1 (it gives full access to that account)";
/// The variables that hold a credential (any case): the cookie, the broker's token and the API key
pub const CREDENTIAL_VARIABLES: [&str; 4] = ["ROBLOX_ASSET_DELIVERY_COOKIE", "ROBLOSECURITY", "ROBLOX_BROKER_TOKEN", API_KEY_VARIABLE];
/// Requests with the API key for one asset: the first, and the retries after a rate limit (HTTP 429)
const KEY_ATTEMPTS: u32 = 5;
/// The longest one rate limit holds requests with the key (Open Cloud counts requests per minute)
const KEY_WAIT_LIMIT: Duration = Duration::from_secs(60);
/// Requests for one thing while asset delivery or the CDN limits the rate: the first, and the retries
const LIMITED_ATTEMPTS: u32 = 8;
/// The longest a request waits for such a limit: one that lasts longer is its answer, without asking again
const LONGEST_WAIT: Duration = Duration::from_secs(120);
/// How long the server may take to accept, answer or send a request (30 s; a body may take longer as long as it
/// keeps arriving, up to BODY_TIMEOUT)
const TIMEOUT: Duration = Duration::from_secs(30);
const BODY_TIMEOUT: Duration = Duration::from_secs(300);
/// The largest body read (the biggest cloud font face is about 16 MB)
const BODY_LIMIT: u64 = 512 * 1024 * 1024;
/// Downloads at once: located, a download is one CDN round trip, and 40 images took 2.7 s 8 at a time,
/// 1.7 s 16 at a time
pub const CONCURRENCY: usize = 16;
/// Ids per batch location request (asset delivery's limit)
const BATCH: usize = 100;

// HTTP

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// One request as it goes out. The transport adds nothing to it and follows no redirect.
#[derive(Clone)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

/// Header names only: a request can carry the cookie, the broker token or the API key
impl std::fmt::Debug for Request {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| *name).collect();
        formatter.debug_struct("Request").field("method", &self.method).field("url", &self.url).field("headers", &names).finish()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Response {
    pub status: u16,
    /// Names in lower case
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// A request that got no answer: why, and the system's short code for it when there is one (ECONNREFUSED)
#[derive(Clone, Debug)]
pub struct TransportError {
    pub message: String,
    pub code: Option<&'static str>,
}

/// Sends one request. The network's is [`Network`]; tests answer with their own.
pub trait Transport: Send + Sync {
    fn send(&self, request: &Request) -> Result<Response, TransportError>;
}

/// HTTPS through ureq (rustls with its bundled roots), one connection pool per process
pub struct Network;

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            // Redirects are followed by Downloader::get, which drops every header across one
            .max_redirects(0)
            .http_status_as_error(false)
            // Requests go straight to the host they name, never through a proxy from the environment
            .proxy(None)
            .timeout_resolve(Some(TIMEOUT))
            .timeout_connect(Some(TIMEOUT))
            .timeout_send_request(Some(TIMEOUT))
            .timeout_send_body(Some(TIMEOUT))
            .timeout_recv_response(Some(TIMEOUT))
            .timeout_recv_body(Some(BODY_TIMEOUT))
            .build()
            .new_agent()
    })
}

impl Transport for Network {
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        let host = host_of(&request.url).to_string();
        let failed = |error: ureq::Error| {
            let code = match &error {
                ureq::Error::HostNotFound => Some("ENOTFOUND"),
                ureq::Error::Io(error) => match error.kind() {
                    std::io::ErrorKind::ConnectionRefused => Some("ECONNREFUSED"),
                    std::io::ErrorKind::ConnectionReset => Some("ECONNRESET"),
                    std::io::ErrorKind::TimedOut => Some("ETIMEDOUT"),
                    _ => None,
                },
                _ => None,
            };
            let message = match error {
                ureq::Error::Timeout(_) => format!("timeout fetching {host}"),
                error => format!("fetching {host}: {error}"),
            };
            TransportError { message, code }
        };
        let response = match request.method {
            Method::Get => {
                let mut builder = agent().get(&request.url);
                for (name, value) in &request.headers {
                    builder = builder.header(*name, value);
                }
                builder.call()
            }
            Method::Post => {
                let mut builder = agent().post(&request.url);
                for (name, value) in &request.headers {
                    builder = builder.header(*name, value);
                }
                builder.send(&request.body[..])
            }
        }
        .map_err(failed)?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| (name.as_str().to_ascii_lowercase(), String::from_utf8_lossy(value.as_bytes()).into_owned()))
            .collect();
        let mut body = response.into_body();
        let body = body.with_config().limit(BODY_LIMIT).read_to_vec().map_err(failed)?;
        Ok(Response { status, headers, body })
    }
}

/// The host of an absolute URL, for messages
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    authority.rsplit_once('@').map_or(authority, |(_, host)| host)
}

/// `location` resolved against `base` (a redirect's Location header)
fn join_url(base: &str, location: &str) -> String {
    if location.contains("://") {
        return location.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    if let Some(rest) = location.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = format!("{scheme}://{}", &rest[..end]);
    if location.starts_with('/') {
        return format!("{origin}{location}");
    }
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    let directory = path.rfind('/').map_or("/", |at| &path[..=at]);
    format!("{origin}{directory}{location}")
}

fn is_https(url: &str) -> bool {
    url.get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
}

// The account

/// How asset delivery's private assets are asked for after the API key: not at all ([`Account::Public`]), unless the user
/// set [`COOKIE_SETTING`]. Then an account broker comes before any cookie: with
/// broker credentials no cookie is read or sent, and a broker address that is refused does not fall
/// back to the cookie.
///
/// - The broker: `ROBLOX_BROKER_URL` with `ROBLOX_BROKER_TOKEN`, else the JSON file
///   `ROBLOX_BROKER_CREDENTIALS` names, else `~/.config/roblox-broker/credentials.json` (`{ "url", "token" }`).
/// - The cookie (`ROBLOX_ASSET_DELIVERY_COOKIE` or `ROBLOSECURITY`, a `.ROBLOSECURITY` value): a checkout
///   build's `.env`, then the environment, then the file `R_INTERFACE_COOKIE_ENV` names.
#[derive(Clone, PartialEq, Eq)]
pub enum Account {
    Broker { url: String, token: String },
    /// A broker is configured but its address is refused: why
    BrokerRefused(String),
    Cookie(String),
    Public,
}

/// Never the cookie or the token
impl std::fmt::Debug for Account {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Account::Broker { url, .. } => write!(formatter, "Broker({url})"),
            Account::BrokerRefused(error) => write!(formatter, "BrokerRefused({error})"),
            Account::Cookie(_) => formatter.write_str("Cookie"),
            Account::Public => formatter.write_str("Public"),
        }
    }
}

impl Account {
    /// The account `env` (a variable's value, None when unset) configures. `checkout`: the checkout a
    /// checkout build runs from, whose `.env` is read; None for a release build. Without [`COOKIE_SETTING`] it is
    /// Public, and no cookie or broker file is opened.
    pub fn load(env: &dyn Fn(&str) -> Option<String>, checkout: Option<&Path>) -> Account {
        if !cookie_setting(env) {
            return Account::Public;
        }
        match load_broker(env) {
            Some(Ok((url, token))) => Account::Broker { url, token },
            Some(Err(error)) => Account::BrokerRefused(error),
            None => load_cookie(env, checkout).map_or(Account::Public, Account::Cookie),
        }
    }

    /// "broker", "cookie", or None (public assets only, or a broker address that is refused)
    pub fn access(&self) -> Option<&'static str> {
        match self {
            Account::Broker { .. } => Some("broker"),
            Account::Cookie(_) => Some("cookie"),
            Account::BrokerRefused(_) | Account::Public => None,
        }
    }
}

/// Whether the user turned the account on ([`COOKIE_SETTING`] is `1`)
pub fn cookie_setting(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env(COOKIE_SETTING).as_deref() == Some("1")
}

/// A variable, None when unset or empty
fn nonempty(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name).filter(|value| !value.is_empty())
}

/// A value as written in an env file or variable: quotes keep everything inside them, an unquoted value
/// ends at `#`
fn env_value(raw: &str) -> Option<String> {
    let value = raw.trim();
    let value = match value.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let inner = &value[1..];
            &inner[..inner.find(quote)?]
        }
        _ => value.split('#').next().unwrap_or_default().trim(),
    };
    (!value.is_empty()).then(|| value.to_string())
}

/// A cookie value as written in an env file or variable ([`env_value`]), without a leading `.ROBLOSECURITY=`
fn cookie_value(raw: &str) -> Option<String> {
    let value = env_value(raw)?;
    let value = value.strip_prefix(".ROBLOSECURITY=").unwrap_or(&value);
    (!value.is_empty()).then(|| value.to_string())
}

/// The text of a settings file the user wrote: UTF-8, or UTF-16 with a byte order mark (what Windows PowerShell 5's `>` and
/// `Out-File` write), without the mark. As r-object reads the same files.
fn settings_text(file: &Path) -> Option<String> {
    let bytes = std::fs::read(file).ok()?;
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|pair| unit([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    Some(match bytes.as_slice() {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        text => String::from_utf8_lossy(text).into_owned(),
    })
}

/// The first value an env file sets for one of `names` (`[export] NAME=value` lines), as `parse` reads
/// it; a line it gives nothing for is skipped. A file that can't be read gives None: its path and content
/// are never repeated in a message.
fn value_from_file(file: &Path, names: &[&str], parse: fn(&str) -> Option<String>) -> Option<String> {
    let text = settings_text(file)?;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line).trim_start();
        let line = match line.strip_prefix("export") {
            Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
            _ => line,
        };
        let Some(rest) = names.iter().find_map(|name| line.strip_prefix(name)) else {
            continue;
        };
        let Some(value) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        if let Some(value) = parse(value) {
            return Some(value);
        }
    }
    None
}

/// The first cookie an env file sets: `[export] ROBLOX_ASSET_DELIVERY_COOKIE=...` or `ROBLOSECURITY=...`
fn cookie_from_file(file: &Path) -> Option<String> {
    value_from_file(file, &["ROBLOX_ASSET_DELIVERY_COOKIE", "ROBLOSECURITY"], cookie_value)
}

fn load_cookie(env: &dyn Fn(&str) -> Option<String>, checkout: Option<&Path>) -> Option<String> {
    if let Some(cookie) = checkout.and_then(|checkout| cookie_from_file(&checkout.join(".env"))) {
        return Some(cookie);
    }
    for name in ["ROBLOX_ASSET_DELIVERY_COOKIE", "ROBLOSECURITY"] {
        if let Some(cookie) = env(name).and_then(|raw| cookie_value(&raw)) {
            return Some(cookie);
        }
    }
    let candidates = [
        nonempty(env, "R_INTERFACE_COOKIE_ENV").map(PathBuf::from),
    ];
    candidates.into_iter().flatten().find_map(|file| cookie_from_file(&file))
}

/// The broker's address and token, an error for an address that is refused, or None when none is
/// configured
fn load_broker(env: &dyn Fn(&str) -> Option<String>) -> Option<Result<(String, String), String>> {
    let trimmed = |name: &str| env(name).map(|value| value.trim().to_string()).unwrap_or_default();
    let (mut url, mut token) = (trimmed("ROBLOX_BROKER_URL"), trimmed("ROBLOX_BROKER_TOKEN"));
    if url.is_empty() || token.is_empty() {
        (url, token) = (String::new(), String::new());
        let home = if cfg!(windows) { nonempty(env, "USERPROFILE") } else { nonempty(env, "HOME") };
        let file = nonempty(env, "ROBLOX_BROKER_CREDENTIALS")
            .map(PathBuf::from)
            .or_else(|| home.map(|home| PathBuf::from(home).join(".config").join("roblox-broker").join("credentials.json")));
        let saved = file.and_then(|file| settings_text(&file)).and_then(|text| serde_json::from_str::<Value>(&text).ok());
        if let Some((saved_url, saved_token)) = saved.as_ref().and_then(|saved| Some((saved["url"].as_str()?, saved["token"].as_str()?))) {
            (url, token) = (saved_url.trim().to_string(), saved_token.trim().to_string());
        }
    }
    if url.is_empty() || token.is_empty() {
        return None;
    }
    Some(broker_address(&url).map(|url| (url, token)))
}

/// The broker's base URL (origin and path, no trailing slash). The token is the whole credential, so
/// it only goes out over TLS, or in plain http to this machine (a tunnel): `127.0.0.1` or `localhost`.
fn broker_address(raw: &str) -> Result<String, String> {
    let not_url = || "the account broker's address is not a URL".to_string();
    let colon = raw.find(':').ok_or_else(not_url)?;
    let scheme = &raw[..colon];
    if !scheme.starts_with(|c: char| c.is_ascii_alphabetic()) || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return Err(not_url());
    }
    let scheme = scheme.to_ascii_lowercase();
    let special = matches!(scheme.as_str(), "http" | "https" | "ftp" | "ws" | "wss");
    let rest = &raw[colon + 1..];
    let (authority, path) = if special {
        let rest = rest.trim_start_matches(['/', '\\']);
        let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
        (&rest[..end], rest[end..].replace('\\', "/"))
    } else if let Some(rest) = rest.strip_prefix("//") {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        (&rest[..end], rest[end..].to_string())
    } else {
        ("", rest.to_string())
    };
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let (hostname, port) = match host_port.rfind(':') {
        Some(at) if !host_port[at..].contains(']') => (&host_port[..at], &host_port[at + 1..]),
        _ => (host_port, ""),
    };
    // An empty port (`host:`) is no port; a port is digits up to 65535
    let port = match port {
        "" => None,
        digits if digits.chars().all(|c| c.is_ascii_digit()) => Some(digits.parse::<u32>().ok().filter(|port| *port <= 65535).ok_or_else(not_url)?),
        _ => return Err(not_url()),
    };
    if special && hostname.is_empty() {
        return Err(not_url());
    }
    let hostname = hostname.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        _ => None,
    };
    let host = match port {
        Some(port) if Some(port) != default_port => format!("{hostname}:{port}"),
        _ => hostname.clone(),
    };
    let loopback = hostname == "127.0.0.1" || hostname == "localhost";
    if scheme != "https" && !(scheme == "http" && loopback) {
        return Err(format!("the account broker's address must be https (http only for 127.0.0.1 or localhost), not {scheme}://{host}"));
    }
    let path = path.split(['?', '#']).next().unwrap_or_default();
    Ok(format!("{scheme}://{host}{}", path.trim_end_matches('/')))
}

// The API key

/// An Open Cloud API key for asset delivery's private assets: asked with after the public route refuses
/// an asset (401 or 403), before the account, as the narrower credential. Its Debug never shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ApiKey")
    }
}

impl ApiKey {
    /// The key `env` configures: `ROBLOX_ASSET_DELIVERY_API_KEY`, else the same entry in the file
    /// `R_INTERFACE_COOKIE_ENV` names (as the cookie is written there). None when neither sets one; an error, which
    /// never holds the value, for one that can't be a key.
    pub fn load(env: &dyn Fn(&str) -> Option<String>) -> Option<Result<ApiKey, String>> {
        let from_file = || nonempty(env, "R_INTERFACE_COOKIE_ENV").and_then(|file| value_from_file(Path::new(&file), &[API_KEY_VARIABLE], env_value));
        let key = env(API_KEY_VARIABLE).and_then(|raw| env_value(&raw)).or_else(from_file)?;
        // It goes into a header as it is: printable ASCII, no spaces
        Some(match key.bytes().all(|byte| byte.is_ascii_graphic()) {
            true => Ok(ApiKey(key)),
            false => Err(format!("the Open Cloud API key ({API_KEY_VARIABLE}) is not used: it holds a space, a control character or a character outside ASCII")),
        })
    }

    /// The key itself, for the `x-api-key` header and for hiding it in reports (report.rs)
    pub(crate) fn secret(&self) -> &str {
        &self.0
    }
}

/// The API key's variable as r-interface started with it, once [`take_api_key_from_environment`] has taken it
/// out of the environment: Some(None) when it was unset
static TAKEN_API_KEY: OnceLock<Option<OsString>> = OnceLock::new();

/// Takes the API key's variable (any case) out of this process's environment and keeps its value here, so no
/// child process inherits it: not the ViewportFrame worker, git, ffmpeg or Node, nor a process the engine
/// library starts. r-interface's own render processes get it back ([`with_api_key`]), and r-object's downloads in this
/// process are handed it ([`in_process_assets`]).
///
/// # Safety
///
/// Changes the environment: call it before any other thread can read it (r-interface's `main` does).
pub unsafe fn take_api_key_from_environment() {
    let _ = TAKEN_API_KEY.set(std::env::var_os(API_KEY_VARIABLE));
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().eq_ignore_ascii_case(API_KEY_VARIABLE) {
            // SAFETY: the caller guarantees that no other thread exists yet
            unsafe { std::env::remove_var(name) };
        }
    }
}

/// `R_INTERFACE_COOKIE_ENV` as r-interface started with it, once [`drop_account_from_environment`] has taken it out:
/// the API key may be in that file
static TAKEN_COOKIE_FILE: OnceLock<Option<OsString>> = OnceLock::new();

/// Unless the user turned the account on ([`COOKIE_SETTING`]), takes every variable that gives one out of this process's
/// environment: r-object's downloads, in this process (`r-interface play`) or a child, look for a cookie and a broker
/// themselves. The broker's default file in the home folder is passed over by naming one that can't exist.
/// `allow`: the command line turned it on (`r-interface play --roblox-cookie`), for this process and its children.
///
/// # Safety
///
/// Changes the environment: call it before any other thread can read it (r-interface's `main` does).
pub unsafe fn drop_account_from_environment(allow: bool) {
    const GIVES_ONE: [&str; 6] = ["ROBLOX_ASSET_DELIVERY_COOKIE", "ROBLOSECURITY", "ROBLOX_BROKER_TOKEN", "ROBLOX_BROKER_URL", "R_INTERFACE_COOKIE_ENV", "R_OBJECT_COOKIE_ENV"];
    // SAFETY (each change below): the caller guarantees that no other thread exists yet
    if allow {
        unsafe { std::env::set_var(COOKIE_SETTING, "1") };
    }
    // Roblox Studio's own account is never read, with the setting or without it
    let keep = cookie_setting(&|name| std::env::var(name).ok());
    if !keep {
        let _ = TAKEN_COOKIE_FILE.set(std::env::var_os("R_INTERFACE_COOKIE_ENV"));
    }
    for (name, _) in std::env::vars_os() {
        let text = name.to_string_lossy();
        if text.eq_ignore_ascii_case("R_OBJECT_STUDIO_COOKIE") || (!keep && GIVES_ONE.iter().any(|gives| text.eq_ignore_ascii_case(gives))) {
            unsafe { std::env::remove_var(&name) };
        }
    }
    if !keep {
        // (a path below a file)
        let absent = std::env::current_exe().unwrap_or_default().join("no-account");
        unsafe { std::env::set_var("ROBLOX_BROKER_CREDENTIALS", absent) };
    }
}

/// The environment as the downloader reads it ([`variable_at_start`]); a value that is not Unicode counts as unset
pub(crate) fn env_variable(name: &str) -> Option<String> {
    variable_at_start(name).and_then(|value| value.into_string().ok())
}

/// The API key's variable and file as r-interface started with them, any other variable as it is now
pub(crate) fn variable_at_start(name: &str) -> Option<OsString> {
    let taken = match name {
        API_KEY_VARIABLE => TAKEN_API_KEY.get(),
        "R_INTERFACE_COOKIE_ENV" => TAKEN_COOKIE_FILE.get(),
        _ => None,
    };
    match taken {
        Some(taken) => taken.clone(),
        None => std::env::var_os(name),
    }
}

/// The API key this process's environment configures ([`ApiKey::load`])
pub(crate) fn configured_api_key() -> Option<Result<ApiKey, String>> {
    ApiKey::load(&env_variable)
}

/// Gives a child that is r-interface rendering (a batch job, a story's render) the API key's variable as this
/// process started with it; the key in a R_INTERFACE_COOKIE_ENV file the child reads itself
pub fn with_api_key(command: &mut Command) -> &mut Command {
    if TAKEN_API_KEY.get().is_some() && let Some(key) = env_variable(API_KEY_VARIABLE) {
        command.env(API_KEY_VARIABLE, key);
    }
    if TAKEN_COOKIE_FILE.get().is_some() && let Some(file) = env_variable("R_INTERFACE_COOKIE_ENV") {
        command.env("R_INTERFACE_COOKIE_ENV", file);
    }
    command
}

/// r-object's asset store for what this process draws itself (`r-interface play`'s world, the sky), with the API key
/// r-interface started with ([`configured_api_key`]). r-object looks for a key only in the environment and the files it
/// names, which r-interface has cleared by then, so the key is handed over in memory: nothing goes back into the
/// environment, and no child process gets it. Every r-object asset store of this process is made here.
pub fn in_process_assets(config: r_object_assets::AssetConfig) -> r_object_assets::Assets {
    let key = configured_api_key().and_then(Result::ok).and_then(|key| r_object_assets::ApiKey::new(key.secret()));
    r_object_assets::Assets::with_api_key(config, key)
}

/// What a rate limit waits on: the system's clock, or a test's that moves only when waited on
pub trait Clock: Send + Sync {
    /// The time since some fixed start
    fn now(&self) -> Duration;
    fn sleep(&self, duration: Duration);
    /// [`Clock::now`] as an instant, for the rate limit shared with r-object ([`r_object_assets::RateLimit`])
    fn instant(&self) -> Instant;
}

struct SystemClock(Instant);

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }

    fn instant(&self) -> Instant {
        Instant::now()
    }
}

/// The number a header value starts with: `59`, `0.5`, `1000, 1000;w=60`
fn leading_number(value: &str) -> Option<f64> {
    let value = value.trim();
    let end = value.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(value.len());
    value[..end].parse::<f64>().ok().filter(|number| number.is_finite())
}

/// How long Open Cloud asks requests with the key to wait (at most KEY_WAIT_LIMIT). After a 429: its
/// Retry-After in seconds, else its x-ratelimit-reset, else 1, 2, 4, 8 s by attempt. After any other answer:
/// x-ratelimit-reset when x-ratelimit-remaining says no request is left in the window. None: no wait.
fn rate_limit_wait(response: &Response, attempt: u32) -> Option<Duration> {
    let seconds = |name: &str| response.header(name).and_then(leading_number);
    let limit = KEY_WAIT_LIMIT.as_secs_f64();
    let wait = if response.status == 429 {
        seconds("retry-after").or_else(|| seconds("x-ratelimit-reset")).unwrap_or_else(|| f64::from(1u32 << attempt.saturating_sub(1).min(5)))
    } else if seconds("x-ratelimit-remaining")? <= 0.0 {
        seconds("x-ratelimit-reset").unwrap_or(1.0)
    } else {
        return None;
    };
    Some(Duration::from_secs_f64(wait.clamp(0.0, limit)))
}

/// A response's Retry-After, in seconds
fn retry_after(response: &Response) -> Option<Duration> {
    response.header("retry-after").and_then(leading_number).map(|seconds| Duration::from_secs_f64(seconds.min(24.0 * 3600.0)))
}

/// Whether a response is a rate limit: a 429, or a 503 that says when to come back
fn rate_limited(response: &Response) -> bool {
    response.status == 429 || (response.status == 503 && retry_after(response).is_some())
}

/// Whether refused images are read from Studio: a Studio MCP bridge is configured (R_INTERFACE_STUDIO_MCP_URL,
/// or the TCP bridge's port) and R_INTERFACE_STUDIO_IMAGES is not "0" (cli/assets.mjs studioImagesEnabled)
pub fn studio_images_enabled(env: &dyn Fn(&str) -> Option<String>) -> bool {
    let port = |name: &str| env(name).and_then(|value| value.trim().parse::<f64>().ok()).is_some_and(|port| port != 0.0);
    let bridge = nonempty(env, "R_INTERFACE_STUDIO_MCP_URL").is_some() || port("R_INTERFACE_STUDIO_MCP_PORT");
    env("R_INTERFACE_STUDIO_IMAGES").as_deref() != Some("0") && bridge
}

/// The environment variables that hold the account or the API key (any case): kept from child processes
/// that download nothing (cli/assets.mjs withoutCookie)
pub fn without_account(command: &mut Command) -> &mut Command {
    without(command, &CREDENTIAL_VARIABLES)
}

/// The ViewportFrame worker's (r-object's) environment: the user's API key for its meshes' and textures' private assets,
/// never the switch that has it read Roblox Studio's account, and a cookie or broker token only when the user turned
/// the account on here
pub fn for_viewport_worker(command: &mut Command) -> &mut Command {
    without(command, &["R_OBJECT_STUDIO_COOKIE"]);
    match cookie_setting(&env_variable) {
        true => without(command, &[API_KEY_VARIABLE]),
        false => without(command, &CREDENTIAL_VARIABLES),
    };
    if let Some(Ok(key)) = configured_api_key() {
        command.env(API_KEY_VARIABLE, key.secret());
    }
    command
}

fn without<'a>(command: &'a mut Command, names: &[&str]) -> &'a mut Command {
    for name in names {
        command.env_remove(name);
    }
    for (name, _) in std::env::vars_os() {
        let text = name.to_string_lossy();
        if names.iter().any(|secret| text.eq_ignore_ascii_case(secret)) {
            command.env_remove(&name);
        }
    }
    command
}

// The cache

/// A resolved asset: its cache file and what the bytes are; `via` the decal / texture model that named it
#[derive(Clone, Debug, PartialEq)]
pub struct Fetched {
    pub file: PathBuf,
    pub kind: &'static str,
    pub mime: &'static str,
    pub via: Option<String>,
}

impl Fetched {
    fn new(file: PathBuf, sniffed: Sniffed) -> Self {
        Self { file, kind: sniffed.kind, mime: sniffed.mime, via: None }
    }
}

/// Asset delivery serves some files gzip-wrapped without a Content-Encoding header (body starts 1f 8b)
fn unwrap(body: Vec<u8>) -> Vec<u8> {
    if body.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        if std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&body[..]), &mut out).is_ok() {
            return out;
        }
    }
    body
}

/// Writes `file` through a temporary file beside it and a rename: a reader never sees half a file, and
/// a render directory's hard link to the old file keeps the old bytes
pub(crate) fn write_atomic(file: &Path, body: &[u8]) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or_default();
    let temporary = PathBuf::from(format!("{}.{}.{millis}.{}.tmp", file.display(), std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let written = std::fs::write(&temporary, body).and_then(|_| std::fs::rename(&temporary, file));
    written.map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("writing {}: {error}", file.display())
    })
}

/// Records `body` as what r-interface downloaded (or read from Studio) under `file`'s name
fn record_download(file: &Path, body: &[u8]) -> Result<(), String> {
    let record = crate::resolve::record_file(file);
    if let Some(directory) = record.parent() {
        std::fs::create_dir_all(directory).map_err(|error| format!("creating {}: {error}", directory.display()))?;
    }
    let sha256 = crate::engine::text::digest::sha256_hex(body);
    write_atomic(&record, format!(r#"{{"sha256":"{sha256}","size":{}}}"#, body.len()).as_bytes())
}

/// Writes a cached thumbnail's record: `sha256` and `size` of its bytes as any download's, `imageUrl` the picture's URL the
/// thumbnail service named, `checked` when the service was last asked about it (Unix seconds; resolve.rs thumbnail_checked)
fn write_thumbnail_record(file: &Path, record: &Value) -> Result<(), String> {
    let path = crate::resolve::record_file(file);
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory).map_err(|error| format!("creating {}: {error}", directory.display()))?;
    }
    write_atomic(&path, record.to_string().as_bytes())
}

/// The decoded WebP as a PNG (straight RGBA, lossless), as the renderer reads it; None when it does not decode
fn webp_to_png(webp: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory_with_format(webp, image::ImageFormat::WebP).ok()?.to_rgba8();
    let mut png = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut png),
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )
    .ok()?;
    Some(png)
}

/// The thumbnail endpoints by `rbxthumb://` type (an unknown type is an Asset)
fn thumbnail_endpoint(kind: &str, id: &str, size: &str) -> String {
    let (route, ids) = match kind {
        "Avatar" => ("users/avatar", "userIds"),
        "AvatarHeadShot" => ("users/avatar-headshot", "userIds"),
        "AvatarBust" => ("users/avatar-bust", "userIds"),
        "BadgeIcon" => ("badges/icons", "badgeIds"),
        "GamePass" => ("game-passes", "gamePassIds"),
        "GroupIcon" => ("groups/icons", "groupIds"),
        "BundleThumbnail" => ("bundles/thumbnails", "bundleIds"),
        "DeveloperProduct" => ("developer-products/icons", "developerProductIds"),
        _ => ("assets", "assetIds"),
    };
    format!("https://thumbnails.roblox.com/v1/{route}?{ids}={}&size={}", query_text(id), query_text(size))
}

/// A query value: unreserved characters as they are, the rest percent-encoded
fn query_text(value: &str) -> String {
    value.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

// Studio reads

/// What the Studio read stored: the ids now cached, and why Studio could not give each other one
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StudioReads {
    pub stored: HashSet<String>,
    pub errors: HashMap<String, String>,
}

/// Who reads refused images from Studio
enum Studio {
    /// Nobody (`assets fetch --no-studio`)
    Off,
    /// The checkout's `node cli/studio-images.mjs store`, when a bridge is configured
    Node { repo: PathBuf },
    #[cfg(test)]
    Fake(Box<dyn Fn(&[String]) -> Result<StudioReads, String> + Send + Sync>),
}

// The downloader

type Shared = Arc<(Mutex<Option<Result<Fetched, String>>>, Condvar)>;

/// Downloads in flight in this process, by cache path stem: a second request for the same asset waits
/// for the first one's answer
fn in_flight() -> &'static Mutex<HashMap<PathBuf, Shared>> {
    static IN_FLIGHT: OnceLock<Mutex<HashMap<PathBuf, Shared>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(Default::default)
}

/// The download of one asset in flight: when it ends (also by a panic), the requests waiting for it get
/// its answer and the asset can be asked for again
struct Flight {
    key: PathBuf,
    shared: Shared,
    answer: Option<Result<Fetched, String>>,
}

impl Drop for Flight {
    fn drop(&mut self) {
        if let Ok(mut flights) = in_flight().lock() {
            flights.remove(&self.key);
        }
        let (answer, ready) = &*self.shared;
        if let Ok(mut answer) = answer.lock() {
            *answer = Some(self.answer.take().unwrap_or_else(|| Err("the download stopped".into())));
        }
        ready.notify_all();
    }
}

/// Where an asset delivery request goes and what it carries
struct Target {
    url: String,
    headers: Vec<(&'static str, String)>,
    broker: bool,
}

pub struct Downloader {
    assets: PathBuf,
    transport: Arc<dyn Transport>,
    account: OnceLock<Account>,
    load_account: Box<dyn Fn() -> Account + Send + Sync>,
    api_key: OnceLock<Option<Result<ApiKey, String>>>,
    load_api_key: Box<dyn Fn() -> Option<Result<ApiKey, String>> + Send + Sync>,
    /// What rate limits wait on, and when requests with the API key may go out again (on that clock) after
    /// Open Cloud said its limit was reached
    clock: Arc<dyn Clock>,
    key_resume: Mutex<Duration>,
    /// The pace of the requests without the key, the public ones and the account's alike (a limit met as one is
    /// never got around as the other): the process's, which r-object's downloads keep too
    limit: Arc<r_object_assets::RateLimit>,
    /// The pace of the downloads from where Roblox's services point (the CDN), a limit of its own: a 429 from asset delivery
    /// holds none of them
    cdn_limit: Arc<r_object_assets::RateLimit>,
    studio: Studio,
    /// How long a cached thumbnail is used before the thumbnail service is asked about it again
    thumbnail_max_age: Duration,
    /// Whether every cached thumbnail is checked with the service, whatever its age (`assets fetch --refresh`)
    refresh_thumbnails: bool,
}

impl Downloader {
    /// The downloader of `repo`'s asset cache (`<state dir>/assets`), over the network. The account and the
    /// API key are read at the first request that needs them, once.
    pub fn new(repo: &Path) -> Self {
        let checkout = (!crate::paths::is_standalone()).then(|| repo.to_path_buf());
        Self {
            assets: crate::state_dir(repo).join("assets"),
            transport: Arc::new(Network),
            account: OnceLock::new(),
            load_account: Box::new(move || Account::load(&|name| std::env::var(name).ok(), checkout.as_deref())),
            api_key: OnceLock::new(),
            load_api_key: Box::new(configured_api_key),
            clock: Arc::new(SystemClock(Instant::now())),
            key_resume: Mutex::new(Duration::ZERO),
            limit: r_object_assets::RateLimit::shared(),
            cdn_limit: r_object_assets::RateLimit::shared_cdn(),
            studio: Studio::Node { repo: repo.to_path_buf() },
            thumbnail_max_age: crate::resolve::thumbnail_max_age(),
            refresh_thumbnails: false,
        }
    }

    /// A downloader of `repo`'s asset cache that has only what anyone can: it reads no account and no API key, and asks no
    /// Studio.
    pub fn public(repo: &Path) -> Self {
        Self {
            #[cfg(test)]
            transport: tests::stand_in(repo),
            load_account: Box::new(|| Account::Public),
            load_api_key: Box::new(|| None),
            studio: Studio::Off,
            ..Self::new(repo)
        }
    }

    /// Reads refused images from Studio (when a bridge is configured), or never
    pub fn set_studio(&mut self, enabled: bool) {
        if !enabled {
            self.studio = Studio::Off;
        }
    }

    /// Checks every cached thumbnail with the thumbnail service, whatever its age (`assets fetch --refresh`)
    pub fn refresh_thumbnails(&mut self) {
        self.refresh_thumbnails = true;
    }

    pub fn account(&self) -> &Account {
        self.account.get_or_init(|| {
            let account = (self.load_account)();
            if let Some(access) = account.access() {
                let with = if access == "broker" { "an account broker, which holds a Roblox cookie," } else { "a Roblox cookie" };
                eprintln!("r-interface: using {with} for assets Roblox refused ({COOKIE_SETTING}=1); it gives full access to that account");
            }
            account
        })
    }

    /// "broker", "cookie", or None (public assets only)
    pub fn account_access(&self) -> Option<&'static str> {
        self.account().access()
    }

    fn api_key(&self) -> Option<&Result<ApiKey, String>> {
        self.api_key.get_or_init(|| (self.load_api_key)()).as_ref()
    }

    /// Whether an Open Cloud API key is asked with (before the account): None when none is configured, an
    /// error (never the value) when the one configured is not used
    pub fn api_key_state(&self) -> Option<Result<(), String>> {
        self.api_key().map(|key| key.as_ref().map(|_| ()).map_err(Clone::clone))
    }

    fn cached(&self, key: &str) -> Option<PathBuf> {
        if !self.assets.is_dir() {
            return None;
        }
        crate::resolve::cached_file(&self.assets, key)
    }

    /// Whether fetch_asset would download `asset`: nothing cached under it, or a file r-interface did not download
    fn needs_download(&self, asset: &AssetRef) -> bool {
        match self.cached(&asset.key()) {
            Some(file) => std::fs::read(&file).is_ok_and(|bytes| !crate::resolve::downloaded(&file, &bytes)),
            None => true,
        }
    }

    /// The limit a request without the API key to `url` keeps to: Roblox's services', which the account broker passes on, or
    /// the CDN's for any other host.
    fn limit_for(&self, url: &str) -> &r_object_assets::RateLimit {
        let host = host_of(url);
        let broker = matches!(self.account.get(), Some(Account::Broker { url, .. }) if host_of(url) == host);
        if broker || host.ends_with(".roblox.com") { &self.limit } else { &self.cdn_limit }
    }

    /// Sends `request` once no rate limit holds it, and again after one it meets ([`Self::limit_for`]: its Retry-After,
    /// else 1, 2, 4... 60 s and up to a quarter more), LIMITED_ATTEMPTS requests in all. A longer Retry-After holds
    /// it a minute ([`r_object_assets::PROBE_AFTER`]), then one request asks again for all of them. Meanwhile it counts as
    /// waiting, which holds r-object's download ahead back. (One with the API key goes at that key's pace:
    /// [`Self::key_get`].)
    fn send(&self, request: &Request) -> Result<Response, TransportError> {
        if request.header("x-api-key").is_some() {
            return self.transport.send(request);
        }
        let limit = self.limit_for(&request.url);
        let started = self.clock.now();
        let (mut attempt, mut waiting) = (0, None);
        loop {
            if let Some(wait) = limit.admit(self.clock.instant(), false) {
                if self.clock.now() - started + wait > LONGEST_WAIT {
                    return Ok(Response { status: 429, headers: Vec::new(), body: Vec::new() });
                }
                waiting.get_or_insert_with(|| limit.waiting());
                self.clock.sleep(wait);
                continue;
            }
            attempt += 1;
            let sent = self.clock.instant();
            let response = self.transport.send(request)?;
            let jitter = {
                use std::hash::{BuildHasher, Hasher};
                (std::hash::RandomState::new().build_hasher().finish() >> 11) as f64 / (1u64 << 53) as f64
            };
            limit.observe_status(sent, self.clock.instant(), response.status, retry_after(&response), jitter);
            if !rate_limited(&response) || attempt >= LIMITED_ATTEMPTS {
                return Ok(response);
            }
            waiting.get_or_insert_with(|| limit.waiting());
        }
    }

    /// GET `url`, following up to `redirects` redirects. A redirect never carries a header (so never the
    /// cookie, the broker's token or the API key). Plain http is only the broker on this machine (`plain_http`).
    fn get(&self, url: &str, headers: Vec<(&'static str, String)>, redirects: u32, plain_http: bool) -> Result<Response, TransportError> {
        if !is_https(url) && !plain_http {
            return Err(TransportError { message: format!("refusing a plain http request to {}", host_of(url)), code: None });
        }
        let mut all = vec![("User-Agent", USER_AGENT.to_string())];
        all.extend(headers);
        let response = self.send(&Request { method: Method::Get, url: url.to_string(), headers: all, body: Vec::new() })?;
        if (300..400).contains(&response.status) && redirects > 0 {
            if let Some(location) = response.header("location").filter(|location| !location.is_empty()) {
                return self.get(&join_url(url, location), Vec::new(), redirects - 1, false);
            }
        }
        Ok(response)
    }

    fn post(&self, target: &Target, body: &str, extra: Option<(&'static str, String)>) -> Result<Response, TransportError> {
        let mut headers = vec![("User-Agent", USER_AGENT.to_string()), ("Content-Type", "application/json".to_string())];
        headers.extend(target.headers.iter().cloned());
        headers.extend(extra);
        self.send(&Request { method: Method::Post, url: target.url.clone(), headers, body: body.as_bytes().to_vec() })
    }

    /// Without the account: asset delivery itself, bare. With it: the same route behind the broker's
    /// `/rbx/<host>` with the token (the broker adds the cookie and answers the CSRF challenge), else asset
    /// delivery with the cookie, else None. An error for a broker address that is refused.
    fn delivery_target(&self, route: &str, with_account: bool) -> Result<Option<Target>, String> {
        let url = format!("https://{DELIVERY_HOST}{route}");
        if !with_account {
            return Ok(Some(Target { url, headers: Vec::new(), broker: false }));
        }
        Ok(match self.account() {
            Account::BrokerRefused(error) => return Err(error.clone()),
            Account::Broker { url: base, token } => {
                Some(Target { url: format!("{base}/rbx/{DELIVERY_HOST}{route}"), headers: vec![("Authorization", format!("Bearer {token}"))], broker: true })
            }
            Account::Cookie(cookie) => Some(Target { url, headers: vec![("Cookie", format!(".ROBLOSECURITY={cookie}"))], broker: false }),
            Account::Public => None,
        })
    }

    /// Why the broker itself refused (an X-Broker-Error answer: signed out, token invalid, rate limited...),
    /// in its own words with the token masked, or None for Roblox's answer passed through
    fn broker_refusal(&self, response: &Response) -> Option<String> {
        let code = response.header("x-broker-error")?;
        let message = serde_json::from_slice::<Value>(&response.body).ok().and_then(|body| body["message"].as_str().filter(|message| !message.is_empty()).map(str::to_string));
        let text = message.unwrap_or_else(|| format!("{code} (HTTP {})", response.status));
        let text = match self.account() {
            Account::Broker { token, .. } if !token.is_empty() => text.replace(token.as_str(), "<token>"),
            _ => text,
        };
        Some(format!("the account broker refused: {text}"))
    }

    /// GET Open Cloud's asset delivery route for `asset` with the API key: that route only, over https, and a
    /// redirect it answers is not followed. A rate limit (429, or no request left in the window) holds every
    /// request with the key until Open Cloud says the window resets; a 429 is asked again, KEY_ATTEMPTS
    /// requests in all.
    fn key_get(&self, asset: &AssetRef, key: &ApiKey) -> Result<Response, TransportError> {
        // The URL is built here, from the id's digits and the version's number: the key reaches no other host or path
        let id = asset.id();
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(TransportError { message: format!("invalid asset id {id}"), code: None });
        }
        let url = format!("https://{OPEN_CLOUD_HOST}{OPEN_CLOUD_ROUTE}{}", asset.route());
        let mut attempt = 0;
        loop {
            let resume = *self.key_resume.lock().unwrap();
            let now = self.clock.now();
            if resume > now {
                self.clock.sleep(resume - now);
            }
            attempt += 1;
            let response = self.get(&url, vec![("x-api-key", key.secret().to_string())], 0, false)?;
            if let Some(wait) = rate_limit_wait(&response, attempt) {
                let mut resume = self.key_resume.lock().unwrap();
                *resume = (*resume).max(self.clock.now() + wait);
            }
            if response.status != 429 || attempt >= KEY_ATTEMPTS {
                return Ok(response);
            }
        }
    }

    /// Where Open Cloud's asset delivery has `asset`, asked with the API key: None when no key is configured,
    /// else the location or why there is none (never with the key in it)
    fn key_location(&self, asset: &AssetRef) -> Option<Result<String, String>> {
        let key = match self.api_key()? {
            Ok(key) => key,
            Err(reason) => return Some(Err(reason.clone())),
        };
        let response = match self.key_get(asset, key) {
            Ok(response) => response,
            Err(error) => return Some(Err(format!("Open Cloud with the API key did not answer{}", error.code.map(|code| format!(" ({code})")).unwrap_or_default()))),
        };
        let payload = serde_json::from_slice::<Value>(&response.body).unwrap_or_default();
        if response.ok() {
            let location = payload["location"].as_str().or_else(|| payload["locations"][0]["location"].as_str());
            if let Some(location) = location.filter(|location| !location.is_empty()) {
                return Some(Ok(location.to_string()));
            }
        }
        // Open Cloud's error ({code, message}) or asset delivery's ({errors: [{code, message}]}), the key masked
        let error = if payload["errors"][0].is_object() { &payload["errors"][0] } else { &payload };
        let detail: Vec<String> = ["code", "message"]
            .iter()
            .filter_map(|field| match &error[*field] {
                Value::String(text) if !text.is_empty() => Some(text.clone()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            })
            .collect();
        let status = match response.status {
            429 => format!("rate limited (HTTP 429) after {KEY_ATTEMPTS} requests"),
            status => format!("HTTP {status}"),
        };
        let text = if detail.is_empty() { status } else { format!("{status}: {}", detail.join(": ")) };
        Some(Err(format!("Open Cloud with the API key: {}", text.replace(key.secret(), "<api key>"))))
    }

    /// Where asset delivery has `asset`: the public route first; for an asset it refuses with 401 or 403 (a
    /// private one), Open Cloud's route with the API key; then with the account
    fn delivery_location(&self, asset: &AssetRef) -> Result<String, String> {
        let route = format!("/v1/assetId/{}", asset.route());
        let (mut last_status, mut last_error, mut account_tried, mut refusal) = (0i64, None::<Value>, false, None::<String>);
        let (mut key_failure, mut limited) = (None::<String>, false);
        for with_account in [false, true] {
            // The public route's rate limit says nothing about the asset, and is not got around with the account
            if limited {
                break;
            }
            // After the public route refused the asset as private (401 or 403, its status or its error's code)
            let private = last_status == 401 || last_status == 403 || last_error.as_ref().is_some_and(|error| matches!(error["code"].as_f64(), Some(code) if code == 401.0 || code == 403.0));
            if with_account && private {
                match self.key_location(asset) {
                    Some(Ok(location)) => return Ok(location),
                    Some(Err(reason)) => key_failure = Some(reason),
                    None => {}
                }
            }
            let target = match self.delivery_target(&route, with_account) {
                Ok(Some(target)) => target,
                Ok(None) => continue,
                Err(error) => {
                    refusal = Some(error);
                    break;
                }
            };
            account_tried |= with_account;
            last_error = None;
            let response = match self.get(&target.url, target.headers, 0, target.broker) {
                Ok(response) => response,
                Err(error) => {
                    last_status = -1;
                    if target.broker {
                        refusal = Some(format!("the account broker did not answer{}", error.code.map(|code| format!(" ({code})")).unwrap_or_default()));
                    }
                    continue;
                }
            };
            last_status = response.status.into();
            limited = rate_limited(&response);
            if target.broker {
                if let Some(text) = self.broker_refusal(&response) {
                    refusal = Some(text);
                    break;
                }
            }
            if let Ok(payload) = serde_json::from_slice::<Value>(&response.body) {
                if let (true, Some(location)) = (response.ok(), payload["location"].as_str()) {
                    return Ok(location.to_string());
                }
                if let Some(first) = payload["errors"].get(0).filter(|first| first.is_object()) {
                    last_error = Some(first.clone());
                }
            }
        }
        let key_note = key_failure.map(|reason| format!("; {reason}")).unwrap_or_default();
        if let Some(refusal) = refusal {
            return Err(format!("asset {asset} unavailable from asset delivery ({refusal}{key_note})"));
        }
        if let Some(error) = last_error {
            // [code, message].filter(part => part !== undefined && part !== "").join(": ")
            let detail = ["code", "message"]
                .iter()
                .filter_map(|key| match error.get(*key)? {
                    Value::String(text) if text.is_empty() => None,
                    Value::String(text) => Some(text.clone()),
                    Value::Null => Some(String::new()),
                    Value::Number(number) => Some(number.as_i64().map(|value| value.to_string()).unwrap_or_else(|| crate::glyphs::js_number_string(number.as_f64().unwrap_or(f64::NAN)))),
                    value => Some(value.to_string()),
                })
                .collect::<Vec<_>>()
                .join(": ");
            let private = matches!(error["code"].as_f64(), Some(code) if code == 401.0 || code == 403.0);
            let hint = if private && !account_tried && key_note.is_empty() { PRIVATE_HINT } else { "" };
            let detail = if detail.is_empty() { format!("HTTP {last_status}") } else { detail };
            return Err(format!("asset {asset} unavailable from asset delivery ({detail}{hint}{key_note})"));
        }
        Err(format!("asset {asset} unavailable from asset delivery (HTTP {last_status}{key_note})"))
    }

    /// Where many assets are, from asset delivery's batch endpoint: up to 100 per request, through the
    /// broker or with the cookie when there is one (so a private asset costs no second trip). Each asset
    /// through delivery_location costs a round trip (two for a private one) before its download, so a UI
    /// of many images waited on lookups. An id it does not place is left out; its download asks
    /// delivery_location, which reports why. With an API key the batch goes without the account: Open Cloud
    /// has no batch route, and the key is asked for a private asset before the account is. The locations are
    /// keyed by [`AssetRef::key`].
    fn delivery_locations(&self, assets: &[AssetRef]) -> HashMap<String, String> {
        const ROUTE: &str = "/v1/assets/batch";
        let with_account = !matches!(self.api_key(), Some(Ok(_)));
        let target = match self.delivery_target(ROUTE, with_account) {
            Ok(Some(target)) => target,
            Ok(None) => Target { url: format!("https://{DELIVERY_HOST}{ROUTE}"), headers: Vec::new(), broker: false },
            Err(_) => return HashMap::new(),
        };
        let chunks: Vec<&[AssetRef]> = assets.chunks(BATCH).collect();
        if chunks.len() == 1 {
            return self.locate(&target, chunks[0]);
        }
        let found = Mutex::new(HashMap::new());
        std::thread::scope(|scope| {
            for chunk in &chunks {
                let (target, found) = (&target, &found);
                scope.spawn(move || {
                    let located = self.locate(target, chunk);
                    found.lock().unwrap().extend(located);
                });
            }
        });
        found.into_inner().unwrap()
    }

    fn locate(&self, target: &Target, chunk: &[AssetRef]) -> HashMap<String, String> {
        let mut found = HashMap::new();
        // assetId as written: ids are digit strings, and some are past a double's integers; a pinned version
        // goes as its number
        let item = |index: usize, asset: &AssetRef| match asset.version() {
            None => format!(r#"{{"requestId":"{index}","assetId":{}}}"#, asset.id()),
            Some(version) => format!(r#"{{"requestId":"{index}","assetId":{},"version":{version}}}"#, asset.id()),
        };
        let body = format!("[{}]", chunk.iter().enumerate().map(|(index, asset)| item(index, asset)).collect::<Vec<_>>().join(","));
        let Ok(mut response) = self.post(target, &body, None) else { return found };
        // A request with the cookie is answered once with the CSRF token it must carry (the broker answers its own)
        let token = (!target.broker).then(|| response.header("x-csrf-token").filter(|token| !token.is_empty()).map(str::to_string)).flatten();
        if let (403, Some(token)) = (response.status, token) {
            match self.post(target, &body, Some(("X-CSRF-TOKEN", token))) {
                Ok(again) => response = again,
                Err(_) => return found,
            }
        }
        if response.status != 200 {
            return found;
        }
        let Ok(Value::Array(replies)) = serde_json::from_slice::<Value>(&response.body) else { return found };
        for (position, reply) in replies.iter().enumerate() {
            let index = match &reply["requestId"] {
                Value::Null => Some(position as f64),
                Value::String(text) => text.trim().parse::<f64>().ok(),
                Value::Number(number) => number.as_f64(),
                _ => None,
            };
            let asset = index.filter(|index| index.fract() == 0.0 && *index >= 0.0).and_then(|index| chunk.get(index as usize));
            if let (Some(asset), Some(location)) = (asset, reply["location"].as_str().filter(|location| !location.is_empty())) {
                found.insert(asset.key(), location.to_string());
            }
        }
        found
    }

    /// Adds `file` to the cloud-font index (`assets/fonts.json`), which nothing parses: its change tells the render
    /// service that a font arrived (serve.rs stamps it). An entry lost to another process's write comes back at its next use.
    fn record_font(&self, file: &Path) {
        let index = self.assets.join("fonts.json");
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let mut list = std::fs::read(&index).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).and_then(|list| list.as_array().cloned()).unwrap_or_default();
        if list.iter().any(|entry| entry.as_str() == Some(name.as_str())) {
            return;
        }
        list.push(Value::String(name));
        let text = serde_json::to_string_pretty(&Value::Array(list)).unwrap_or_default();
        let _ = write_atomic(&index, text.as_bytes());
    }

    /// [`Self::fetch_asset`] of a content id (resolve.rs asset_ref: `rbxassetid://N&version=V` is version V)
    /// or of other text holding an id (its digits: `--fonts` arguments, a run's missingFontAssets)
    pub fn fetch_asset_id(&self, asset_id: &str, allow_decal: bool, offline: bool, location: Option<&str>) -> Result<Fetched, String> {
        let asset = match crate::resolve::asset_ref(asset_id) {
            Some(parsed) => parsed?,
            None => {
                let id: String = asset_id.chars().filter(char::is_ascii_digit).collect();
                AssetRef::latest(&id).ok_or_else(|| format!("invalid asset id {asset_id}"))?
            }
        };
        self.fetch_asset(&asset, allow_decal, offline, location)
    }

    /// Downloads (or reads from the cache) an asset, at the version it pins or the latest: a decal / texture
    /// model resolves to the image it names when `allow_decal`. `location`: where delivery_locations found it,
    /// tried before asking asset delivery again.
    pub fn fetch_asset(&self, asset: &AssetRef, allow_decal: bool, offline: bool, location: Option<&str>) -> Result<Fetched, String> {
        let key = asset.key();
        let cached = self.cached(&key);
        let cached_bytes = match &cached {
            Some(file) => Some(std::fs::read(file).map_err(|error| error.to_string())?),
            None => None,
        };
        if let (Some(file), Some(bytes)) = (&cached, &cached_bytes) {
            if offline || crate::resolve::downloaded(file, bytes) {
                let sniffed = sniff(bytes);
                // A cached font that dropped out of the index comes back
                if sniffed.kind == "font" {
                    self.record_font(file);
                }
                if sniffed.kind == "model" && allow_decal {
                    return self.model_texture(asset, file, offline);
                }
                return Ok(Fetched::new(file.clone(), sniffed));
            }
        }
        if offline {
            return Err("offline and not cached".into());
        }
        // One download per asset version at a time: a second request waits for the first's answer
        let flight_key = self.assets.join(&key);
        let (shared, first) = {
            let mut flights = in_flight().lock().unwrap();
            match flights.get(&flight_key) {
                Some(shared) => (shared.clone(), false),
                None => {
                    let shared: Shared = Arc::new((Mutex::new(None), Condvar::new()));
                    flights.insert(flight_key.clone(), shared.clone());
                    (shared, true)
                }
            }
        };
        if !first {
            let (answer, ready) = &*shared;
            let mut answer = answer.lock().unwrap();
            while answer.is_none() {
                answer = ready.wait(answer).unwrap();
            }
            return answer.clone().unwrap();
        }
        let mut flight = Flight { key: flight_key, shared, answer: None };
        // Another thread's download of it may have ended between the cache check above and this flight (the flight is
        // gone once its answer is out): it is on disk now, and a second download would fetch it again.
        let landed = download_recheck()
            .then(|| self.cached(&key))
            .flatten()
            .and_then(|file| std::fs::read(&file).ok().filter(|bytes| crate::resolve::downloaded(&file, bytes)).map(|bytes| (file, bytes)));
        let result = match landed {
            Some((file, bytes)) => {
                let sniffed = sniff(&bytes);
                if sniffed.kind == "model" && allow_decal { self.model_texture(asset, &file, offline) } else { Ok(Fetched::new(file, sniffed)) }
            }
            None => self.download_asset(asset, allow_decal, location, cached, cached_bytes),
        };
        flight.answer = Some(result.clone());
        result
    }

    fn download_asset(&self, asset: &AssetRef, allow_decal: bool, location: Option<&str>, cached: Option<PathBuf>, cached_bytes: Option<Vec<u8>>) -> Result<Fetched, String> {
        let body = (|| -> Result<Vec<u8>, String> {
            let mut download = location.and_then(|location| self.get(location, Vec::new(), 5, false).ok());
            if !download.as_ref().is_some_and(Response::ok) {
                let location = self.delivery_location(asset)?;
                download = Some(self.get(&location, Vec::new(), 5, false).map_err(|error| error.message)?);
            }
            let download = download.unwrap();
            if !download.ok() {
                return Err(format!("asset {asset} download failed (HTTP {})", download.status));
            }
            Ok(unwrap(download.body))
        })()
        .map_err(|error| match &cached {
            Some(file) => format!(
                "{error}; the cached {} is not r-interface's download of it (no matching record in assets/downloaded) and is not used",
                file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
            ),
            None => error,
        })?;
        let sniffed = sniff(&body);
        std::fs::create_dir_all(&self.assets).map_err(|error| format!("creating {}: {error}", self.assets.display()))?;
        let file = self.assets.join(format!("{}{}", asset.key(), sniffed.ext));
        // The same bytes keep their file (and render directories' links to it); other bytes replace it
        if cached.as_ref() != Some(&file) || cached_bytes.as_deref() != Some(&body[..]) {
            write_atomic(&file, &body)?;
        }
        if let Some(old) = cached.filter(|old| *old != file) {
            let _ = std::fs::remove_file(old);
        }
        record_download(&file, &body)?;
        if sniffed.kind == "font" {
            self.record_font(&file);
        }
        if sniffed.kind == "model" && allow_decal {
            return self.model_texture(asset, &file, false);
        }
        Ok(Fetched::new(file, sniffed))
    }

    /// A decal / texture model asset (e.g. a Decal id used as an image) -> the image it references
    fn model_texture(&self, asset: &AssetRef, file: &Path, offline: bool) -> Result<Fetched, String> {
        let text = crate::resolve::model_text(&std::fs::read(file).map_err(|error| error.to_string())?).map_err(|error| format!("asset {asset}: {error}"))?;
        match crate::resolve::model_texture(&text) {
            Some(inner) if inner.id() != asset.id() => {
                let mut fetched = self.fetch_asset(&inner, false, offline, None)?;
                fetched.via = Some(asset.id().to_string());
                Ok(fetched)
            }
            _ => Err(format!("asset {asset} is a model without an image texture")),
        }
    }

    /// An `rbxthumb://` thumbnail (`query`: what follows the scheme). Measured (fixtures/image-probe-thumb.luau,
    /// tools/analysis/image_thumb.py): Studio draws the thumbnail service's WebP rendition (a 60 x 60
    /// headshot's texels: 100% identical to the decoded WebP, 36% to the PNG rendition, which is another
    /// encode); it is cached as PNG under a "-webp" key.
    ///
    /// A thumbnail is not fixed content (the service answers a user's current avatar), so a cached one is checked with
    /// the service again once it was last checked [`crate::resolve::THUMBNAIL_MAX_AGE`] ago (or at once after
    /// [`Self::refresh_thumbnails`]): the service's metadata names the picture's URL, kept in the thumbnail's record, and
    /// the picture is downloaded again only when that URL changed. A check that fails keeps the cached file and counts
    /// as a check (the service is not asked about it again before the next period). Offline the cached file is
    /// answered whatever its age.
    pub fn fetch_thumbnail(&self, query: &str, offline: bool) -> Result<Fetched, String> {
        let query = crate::resolve::ThumbnailQuery::parse(query);
        let key = query.key();
        let cached = self.cached(&key);
        let serve = |file: &Path| -> Result<Fetched, String> {
            let bytes = std::fs::read(file).map_err(|error| error.to_string())?;
            Ok(Fetched::new(file.to_path_buf(), sniff(&bytes)))
        };
        if let Some(file) = &cached {
            if offline || !(self.refresh_thumbnails || crate::resolve::thumbnail_due(file, self.thumbnail_max_age)) {
                return serve(file);
            }
        } else if offline {
            return Err("offline and not cached".into());
        }
        // One request to the service per thumbnail at a time: while one checks a cached thumbnail, another request
        // for it gets the cached file; with none cached, it waits for the first one's answer
        let flight_key = self.assets.join(&key);
        let (shared, first) = {
            let mut flights = in_flight().lock().unwrap();
            match flights.get(&flight_key) {
                Some(shared) => (shared.clone(), false),
                None => {
                    let shared: Shared = Arc::new((Mutex::new(None), Condvar::new()));
                    flights.insert(flight_key.clone(), shared.clone());
                    (shared, true)
                }
            }
        };
        if first {
            let mut flight = Flight { key: flight_key, shared, answer: None };
            let result = self.download_thumbnail(&query, &key, cached);
            flight.answer = Some(result.clone());
            return result;
        }
        if let Some(file) = &cached {
            return serve(file);
        }
        let (answer, ready) = &*shared;
        let mut answer = answer.lock().unwrap();
        while answer.is_none() {
            answer = ready.wait(answer).unwrap();
        }
        answer.clone().unwrap()
    }

    /// [`Self::fetch_thumbnail`]'s request to the thumbnail service: the WebP rendition, else the PNG one, each
    /// downloaded only when its URL is not the one `cached` was downloaded from
    fn download_thumbnail(&self, query: &crate::resolve::ThumbnailQuery, key: &str, cached: Option<PathBuf>) -> Result<Fetched, String> {
        let (kind, id) = (&query.kind, &query.id);
        let endpoint = thumbnail_endpoint(kind, id, &format!("{}x{}", query.w, query.h));
        let record: Option<Value> = cached
            .as_deref()
            .and_then(|file| std::fs::read(crate::resolve::record_file(file)).ok())
            .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
            .filter(Value::is_object);
        let known_url = record.as_ref().and_then(|record| record["imageUrl"].as_str().map(str::to_string));
        // A rendition: its URL, and its body unless that URL is the cached file's
        let rendition = |format: &str| -> Result<(String, Option<Vec<u8>>), String> {
            let meta = self.get(&format!("{endpoint}&format={format}"), Vec::new(), 5, false).map_err(|error| error.message)?;
            if !meta.ok() {
                return Err(format!("thumbnail metadata failed (HTTP {})", meta.status));
            }
            let payload: Value = serde_json::from_slice(&meta.body).map_err(|error| format!("thumbnail metadata: {error}"))?;
            let first = &payload["data"][0];
            let Some(image_url) = first["imageUrl"].as_str().filter(|url| !url.is_empty()) else {
                return Err(format!("no thumbnail for {kind} {id}"));
            };
            if cached.is_some() && known_url.as_deref() == Some(image_url) {
                return Ok((image_url.to_string(), None));
            }
            let image = self.get(image_url, Vec::new(), 5, false).map_err(|error| error.message)?;
            if !image.ok() {
                return Err(format!("thumbnail download failed (HTTP {})", image.status));
            }
            let body = unwrap(image.body);
            if sniff(&body).kind != "image" {
                return Err(format!("invalid thumbnail image for {kind} {id}"));
            }
            Ok((image_url.to_string(), Some(body)))
        };
        // Some thumbnail endpoints reject WebP; that must still reach the PNG fallback. A WebP that does not decode
        // is no answer either.
        let webp = rendition("Webp").and_then(|(url, body)| match body {
            None => Ok((url, None)),
            Some(body) if sniff(&body).ext == ".webp" => webp_to_png(&body).map(|png| (url, Some(png))).ok_or_else(|| "the WebP rendition does not decode".to_string()),
            Some(_) => Err("no WebP rendition".to_string()),
        });
        let answer = webp.or_else(|_| rendition("Png"));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
        let (url, body) = match answer {
            Ok(answer) => answer,
            Err(error) => {
                let Some(file) = cached else {
                    return Err(error);
                };
                // Kept, and counted as a check: the service is not asked about it again before the next period
                let bytes = std::fs::read(&file).map_err(|error| error.to_string())?;
                let mut record = record.unwrap_or_else(|| json!({}));
                record["sha256"] = json!(crate::engine::text::digest::sha256_hex(&bytes));
                record["size"] = json!(bytes.len());
                record["checked"] = json!(now);
                let _ = write_thumbnail_record(&file, &record);
                return Ok(Fetched::new(file, sniff(&bytes)));
            }
        };
        let (file, bytes) = match body {
            // The same picture: the cached file stays as it is
            None => {
                let file = cached.ok_or("thumbnail: no cached file")?;
                let bytes = std::fs::read(&file).map_err(|error| error.to_string())?;
                (file, bytes)
            }
            Some(body) => {
                std::fs::create_dir_all(&self.assets).map_err(|error| format!("creating {}: {error}", self.assets.display()))?;
                let file = self.assets.join(format!("{key}{}", sniff(&body).ext));
                // A new picture replaces the file by rename (render directories' links to it keep the old one); the
                // same bytes keep their file
                if !(cached.as_ref() == Some(&file) && std::fs::read(&file).is_ok_and(|old| old == body)) {
                    write_atomic(&file, &body)?;
                }
                if let Some(old) = cached.filter(|old| *old != file) {
                    let _ = std::fs::remove_file(crate::resolve::record_file(&old));
                    let _ = std::fs::remove_file(old);
                }
                (file, body)
            }
        };
        let record = json!({ "sha256": crate::engine::text::digest::sha256_hex(&bytes), "size": bytes.len(), "imageUrl": url, "checked": now });
        write_thumbnail_record(&file, &record)?;
        Ok(Fetched::new(file, sniff(&bytes)))
    }

    /// One URI that needs the network: a thumbnail or an asset id. Local URIs (`rbxasset://`, `file://`)
    /// are the resolver's (resolve.rs).
    fn resolve_uri(&self, uri: &str, offline: bool, locations: &HashMap<String, String>) -> Result<Fetched, String> {
        let trimmed = uri.trim();
        if trimmed.to_ascii_lowercase().starts_with("rbxthumb://") {
            return self.fetch_thumbnail(&trimmed["rbxthumb://".len()..], offline);
        }
        match crate::resolve::asset_ref(uri) {
            Some(Ok(asset)) if offline && self.cached(&asset.key()).is_none() => Err("offline and not cached".into()),
            Some(Ok(asset)) => self.fetch_asset(&asset, true, offline, locations.get(&asset.key()).map(String::as_str)),
            Some(Err(reason)) => Err(reason),
            None => Err(format!("unsupported content uri: {uri}")),
        }
    }

    /// Resolves many URIs, 16 at a time; the asset ids to download are located in batches first. Online,
    /// the images asset delivery refuses are then read from Studio when a bridge is configured.
    pub fn resolve_all(&self, uris: &[String], offline: bool) -> BTreeMap<String, Result<Fetched, String>> {
        let mut seen = HashSet::new();
        let queue: Vec<&String> = uris.iter().filter(|uri| seen.insert(uri.as_str())).collect();
        let ids: Vec<AssetRef> = if offline {
            Vec::new()
        } else {
            let mut seen = HashSet::new();
            queue.iter().filter_map(|uri| crate::resolve::asset_ref(uri)?.ok()).filter(|asset| seen.insert(asset.key()) && self.needs_download(asset)).collect()
        };
        let locations = if ids.len() > 1 { self.delivery_locations(&ids) } else { HashMap::new() };
        let results = Mutex::new(BTreeMap::new());
        let next = AtomicUsize::new(0);
        let work = || {
            while let Some(uri) = queue.get(next.fetch_add(1, Ordering::Relaxed)) {
                let result = self.resolve_uri(uri, offline, &locations);
                results.lock().unwrap().insert((*uri).clone(), result);
            }
        };
        if queue.len() <= 1 {
            work();
        } else {
            std::thread::scope(|scope| {
                for _ in 0..CONCURRENCY.min(queue.len()) {
                    scope.spawn(work);
                }
            });
        }
        let mut results = results.into_inner().unwrap();
        if !offline {
            self.read_refused_from_studio(&mut results);
        }
        results
    }

    /// Downloads the cloud font assets a run reported missing (diagnostics.missingFontAssets) into the asset
    /// cache, where the engine finds them on its next start. Whether any arrived: a font face, or a family's
    /// JSON (its faces are asked for on the next run). One that is unavailable keeps the run's fallback
    /// metrics and is reported as missing.
    pub fn fetch_fonts(&self, diagnostics: &Value) -> bool {
        let mut fetched = false;
        for font in diagnostics["missingFontAssets"].as_array().into_iter().flatten() {
            let id = font.as_str().map_or_else(|| font.to_string(), str::to_string);
            if let Ok(result) = self.fetch_asset_id(&id, false, false, None) {
                fetched |= result.kind == "font" || result.kind == "json";
            }
        }
        fetched
    }

    /// The assets asset delivery would not give (a private image), read from an open Studio when a bridge is
    /// configured; one Studio cannot read either keeps its error, with Studio's reason. Studio is asked for
    /// them by [`AssetRef::key`] (a pinned version as `<id>-v<version>`, cli/studio-images.mjs).
    fn read_refused_from_studio(&self, results: &mut BTreeMap<String, Result<Fetched, String>>) {
        let refused: Vec<(String, AssetRef, String)> = results
            .iter()
            .filter_map(|(uri, result)| {
                let error = result.as_ref().err().filter(|error| !error.contains("without an image texture"))?;
                Some((uri.clone(), crate::resolve::asset_ref(uri)?.ok()?, error.clone()))
            })
            .collect();
        if refused.is_empty() {
            return;
        }
        let mut ids: Vec<String> = Vec::new();
        for (_, asset, _) in &refused {
            if !ids.contains(&asset.key()) {
                ids.push(asset.key());
            }
        }
        let reads = match &self.studio {
            Studio::Off => return,
            Studio::Node { repo } => {
                if !studio_images_enabled(&|name| std::env::var(name).ok()) {
                    return;
                }
                self.studio_node(repo, &ids)
            }
            #[cfg(test)]
            Studio::Fake(read) => read(&ids),
        };
        let reads = match reads {
            Ok(reads) => reads,
            Err(reason) => StudioReads { stored: HashSet::new(), errors: ids.iter().map(|id| (id.clone(), format!("not read from Studio: {reason}"))).collect() },
        };
        for (uri, asset, error) in refused {
            let key = asset.key();
            let answer = if reads.stored.contains(&key) {
                self.fetch_asset(&asset, true, true, None).map_err(|reason| format!("{error}; read from Studio but not cached: {reason}"))
            } else if let Some(reason) = reads.errors.get(&key) {
                Err(format!("{error}; {reason}"))
            } else {
                continue;
            };
            results.insert(uri, answer);
        }
    }

    /// `node cli/studio-images.mjs store` of the checkout: reads `ids` from Studio and stores each image
    /// it gives in this cache (cli/assets.mjs storeStudioImage, recorded with "source": "studio")
    fn studio_node(&self, repo: &Path, ids: &[String]) -> Result<StudioReads, String> {
        let script = crate::paths::checkout_script(repo, "cli/studio-images.mjs")?;
        let state = self.assets.parent().unwrap_or(&self.assets);
        let mut command = Command::new(std::env::var_os("R_INTERFACE_NODE").unwrap_or_else(|| "node".into()));
        command
            .arg(&script)
            .arg("store")
            .current_dir(script.parent().and_then(Path::parent).unwrap_or(repo))
            .env("R_INTERFACE_STATE_DIR", state)
            .env_remove("R_INTERFACE_CACHE_DIR")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // It reads Studio, never Roblox: no account
        without_account(&mut command);
        crate::process::hide_console(&mut command);
        let mut child = command.spawn().map_err(|error| format!("starting node for cli/studio-images.mjs: {error}"))?;
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(ids.join("\n").as_bytes());
        }
        let output = child.wait_with_output().map_err(|error| error.to_string())?;
        let reply = serde_json::from_slice::<Value>(&output.stdout).ok().filter(|_| output.status.success());
        let Some(reply) = reply else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let last = stderr.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default().trim().to_string();
            return Err(if last.is_empty() { format!("cli/studio-images.mjs exited with {}", output.status) } else { last });
        };
        Ok(StudioReads {
            stored: reply["stored"].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(str::to_string)).collect(),
            errors: reply["errors"].as_object().into_iter().flatten().filter_map(|(id, reason)| Some((id.clone(), reason.as_str()?.to_string()))).collect(),
        })
    }
}

// The command

const USAGE: &str = "usage: r-interface assets fetch [--repo <dir>] [--offline] [--fonts] [--no-studio] [--json] [--stdin] [--refresh] <uri>...\n       r-interface assets account [--repo <dir>] [--json]";

/// `r-interface assets fetch <uri>...`: resolves content URIs as a render does (the asset cache, downloads,
/// Studio's install, local files, Studio reads), and prints each one's file or error. `--fonts`: the
/// arguments are cloud font asset ids (a run's missingFontAssets). `--stdin`: more URIs, one per line.
/// `--refresh`: every `rbxthumb://` among them is checked with the thumbnail service now, whatever its age
/// (online). `--json`: an array of `{uri, file, kind, mime}` / `{uri, error}`. Exits 1 when any failed.
///
/// `r-interface assets account`: how private assets are asked for: "api key", "broker", "cookie", "api key, then cookie"
/// (or broker) or "none". `--json`: `{"access": "broker" | "cookie" | null, "apiKey": true | false, "cookieSetting":
/// true | false}`, the last whether `ROBLOX_ASSET_DELIVERY_USE_COOKIE=1` allows an account at all. Neither the cookie, the
/// token nor the key is printed.
pub fn cli(args: &[String]) -> i32 {
    let (mut repo, mut offline, mut fonts, mut studio, mut json_output, mut stdin) = (None, false, false, true, false, false);
    let mut refresh = false;
    let mut uris = Vec::new();
    let mut words = args.iter().skip(1);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--repo" => match words.next() {
                Some(value) => repo = Some(PathBuf::from(value)),
                None => {
                    eprintln!("{USAGE}");
                    return 2;
                }
            },
            value if value.starts_with("--repo=") => repo = Some(PathBuf::from(&value["--repo=".len()..])),
            "--offline" => offline = true,
            "--fonts" => fonts = true,
            "--no-studio" => studio = false,
            "--json" => json_output = true,
            "--stdin" => stdin = true,
            "--refresh" => refresh = true,
            value if value.starts_with("--") => {
                eprintln!("r-interface assets: unknown option {value}\n{USAGE}");
                return 2;
            }
            uri => uris.push(uri.to_string()),
        }
    }
    let repo = repo.unwrap_or_else(crate::paths::default_repo);
    let mut resolver = crate::resolve::Resolver::new(&repo, offline);
    match args.first().map(String::as_str) {
        Some("account") => {
            let access = resolver.account_access();
            let api_key = matches!(resolver.downloads_mut().api_key_state(), Some(Ok(())));
            if json_output {
                println!("{}", json!({ "access": access, "apiKey": api_key, "cookieSetting": cookie_setting(&env_variable) }));
            } else {
                match (api_key, access) {
                    (true, Some(access)) => println!("api key, then {access}"),
                    (true, None) => println!("api key"),
                    (false, access) => println!("{}", access.unwrap_or("none")),
                }
            }
            0
        }
        Some("fetch") => {
            if stdin {
                let mut text = String::new();
                if std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).is_err() {
                    eprintln!("r-interface assets: reading stdin failed");
                    return 1;
                }
                uris.extend(text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string));
            }
            resolver.downloads_mut().set_studio(studio);
            if refresh {
                resolver.refresh_thumbnails();
            }
            let results: Vec<(String, Result<Fetched, String>)> = if fonts {
                let downloads = resolver.downloads_mut();
                uris.iter().map(|id| (id.clone(), downloads.fetch_asset_id(id, false, offline, None))).collect()
            } else {
                let mut resolved = resolver.resolve_all(&uris);
                let mut seen = HashSet::new();
                uris.iter()
                    .filter(|uri| seen.insert(uri.as_str()))
                    .map(|uri| {
                        let answer = resolved.remove(uri).unwrap_or_else(|| Err("unresolved".into())).and_then(|file| {
                            let head = std::fs::File::open(&file).and_then(|mut handle| {
                                let mut head = vec![0; 64];
                                let read = std::io::Read::read(&mut handle, &mut head)?;
                                head.truncate(read);
                                Ok(head)
                            });
                            head.map(|head| Fetched::new(file.clone(), sniff(&head))).map_err(|error| format!("{}: {error}", file.display()))
                        });
                        (uri.clone(), answer)
                    })
                    .collect()
            };
            let failed = results.iter().filter(|(_, result)| result.is_err()).count();
            if json_output {
                let rows: Vec<Value> = results
                    .iter()
                    .map(|(uri, result)| match result {
                        Ok(fetched) => json!({ "uri": uri, "file": fetched.file.to_string_lossy(), "kind": fetched.kind, "mime": fetched.mime }),
                        Err(error) => json!({ "uri": uri, "error": error }),
                    })
                    .collect();
                println!("{}", Value::Array(rows));
            } else {
                for (uri, result) in &results {
                    match result {
                        Ok(fetched) => println!("{uri}\t{}", fetched.file.display()),
                        Err(error) => println!("{uri}\terror: {error}"),
                    }
                }
            }
            i32::from(failed > 0)
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// Whether a download that starts looks in the cache again first ([`Downloader::fetch_asset`]): two spellings of one
/// asset version asked for at once downloaded it twice when the first finished between the second's cache check and
/// its flight. `R_INTERFACE_DOWNLOAD_RECHECK=0`: it downloads, as before.
fn download_recheck() -> bool {
    std::env::var("R_INTERFACE_DOWNLOAD_RECHECK").as_deref() != Ok("0")
}
/// Test processes started with a dummy API key as `r-interface` starts, for the tests of what gets the key
#[cfg(test)]
pub(crate) mod key_handover {
    use super::*;

    pub(crate) const DUMMY: &str = "dummy-handed-over-key-0123456789";
    const ROLE: &str = "R_INTERFACE_TEST_KEY_HANDOVER";

    /// Runs `check` in processes of their own, after r-interface's startup took the key out of the environment: the key in
    /// its variable in one, in the file `R_INTERFACE_COOKIE_ENV` names in the other. Then a child process that one starts
    /// must find the key nowhere in its environment. `test` is the calling test's full name; `check` gets an empty folder.
    pub(crate) fn started_with_a_key(test: &str, check: impl FnOnce(&Path)) {
        started(test, &["variable", "file"], check);
    }

    /// [`started_with_a_key`] with no key configured
    #[cfg(feature = "desktop")]
    pub(crate) fn started_without_a_key(test: &str, check: impl FnOnce(&Path)) {
        started(test, &["nowhere"], check);
    }

    fn started(test: &str, keys: &[&str], check: impl FnOnce(&Path)) {
        let run = |command: &mut Command, what: &str| {
            let output = command.args(["--exact", test, "--test-threads", "1"]).output().unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{what}: {stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        };
        let this = std::env::current_exe().unwrap();
        match std::env::var(ROLE).as_deref() {
            Err(_) => {
                for &from in keys {
                    let folder = crate::test_dirs::unique("r-interface-key-handover");
                    std::fs::create_dir_all(&folder).unwrap();
                    let mut command = Command::new(&this);
                    // (nothing of this machine's own credentials, nor r-object's shared store, nor a standby setting)
                    for name in CREDENTIAL_VARIABLES.into_iter().chain([COOKIE_SETTING, "R_OBJECT_COOKIE_ENV", "R_INTERFACE_COOKIE_ENV"]) {
                        command.env_remove(name);
                    }
                    for name in ["R_INTERFACE_PLAY_STANDBY", "R_INTERFACE_STANDBY_NO_REPLENISH", "R_INTERFACE_PLAY_OFFSCREEN"] {
                        command.env_remove(name);
                    }
                    command.env(ROLE, &folder).env("R_OBJECT_STATE_DIR", folder.join("state")).env("R_OBJECT_STORE", "0").env("R_OBJECT_ROBLOX_CONTENT", folder.join("content"));
                    if from == "variable" {
                        command.env(API_KEY_VARIABLE, DUMMY);
                    } else if from == "file" {
                        let file = folder.join("key.env");
                        std::fs::write(&file, format!("{API_KEY_VARIABLE}=\"{DUMMY}\"\n")).unwrap();
                        command.env("R_INTERFACE_COOKIE_ENV", file);
                    }
                    run(&mut command, from);
                    let _ = std::fs::remove_dir_all(&folder);
                }
            }
            Ok("child") => {
                assert!(std::env::var_os(API_KEY_VARIABLE).is_none() && std::env::var_os("R_INTERFACE_COOKIE_ENV").is_none(), "a child inherits the key");
                assert!(std::env::vars_os().all(|(_, value)| !value.to_string_lossy().contains(DUMMY)), "a child has the key under another name");
            }
            Ok(folder) => {
                // SAFETY: this test process runs this one test, on one thread
                unsafe {
                    take_api_key_from_environment();
                    drop_account_from_environment(false);
                }
                check(Path::new(folder));
                run(Command::new(&this).env(ROLE, "child"), "a child process");
            }
        }
    }

    /// `assets` has the key it was handed, and shows it nowhere
    #[cfg(feature = "desktop")]
    pub(crate) fn assert_handed(assets: &r_object_assets::Assets) {
        assert_eq!(assets.api_key_source().as_deref(), Some("given by the program"));
        assert!(assets.has_api_key());
        let error = assets.fetch("rbxassetid://1").unwrap_err();
        let shown = format!("{error} {error:?} {:?} {:?}", assets.config(), assets.api_key_source());
        assert!(!shown.contains(DUMMY), "{shown}");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A request as a test sees it
    #[derive(Clone, Debug)]
    pub(crate) struct Seen {
        pub method: Method,
        pub url: String,
        pub cookie: Option<String>,
        pub authorization: Option<String>,
        pub api_key: Option<String>,
        pub csrf: Option<String>,
        pub content_type: Option<String>,
        pub user_agent: Option<String>,
        pub body: String,
    }

    type Answer = Box<dyn Fn(&Seen) -> Result<Response, String> + Send + Sync>;

    /// A transport that answers from a function and remembers every request
    pub(crate) struct Fake {
        answer: Mutex<Answer>,
        seen: Mutex<Vec<Seen>>,
    }

    impl Fake {
        pub fn new(answer: impl Fn(&Seen) -> Result<Response, String> + Send + Sync + 'static) -> Arc<Fake> {
            Arc::new(Fake { answer: Mutex::new(Box::new(answer)), seen: Mutex::new(Vec::new()) })
        }
        pub fn answer(&self, answer: impl Fn(&Seen) -> Result<Response, String> + Send + Sync + 'static) {
            *self.answer.lock().unwrap() = Box::new(answer);
        }
        pub fn seen(&self) -> Vec<Seen> {
            self.seen.lock().unwrap().clone()
        }
        pub fn urls(&self) -> Vec<String> {
            self.seen().into_iter().map(|seen| seen.url).collect()
        }
        pub fn clear(&self) {
            self.seen.lock().unwrap().clear();
        }
    }

    impl Transport for Fake {
        fn send(&self, request: &Request) -> Result<Response, TransportError> {
            let header = |name: &str| request.header(name).map(str::to_string);
            let seen = Seen {
                method: request.method,
                url: request.url.clone(),
                cookie: header("Cookie"),
                authorization: header("Authorization"),
                api_key: header("x-api-key"),
                csrf: header("X-CSRF-TOKEN"),
                content_type: header("Content-Type"),
                user_agent: header("User-Agent"),
                body: String::from_utf8_lossy(&request.body).into_owned(),
            };
            self.seen.lock().unwrap().push(seen.clone());
            (self.answer.lock().unwrap())(&seen).map_err(|message| TransportError { message, code: Some("ECONNREFUSED") })
        }
    }

    pub(crate) fn ok(body: impl Into<Vec<u8>>) -> Result<Response, String> {
        Ok(Response { status: 200, headers: Vec::new(), body: body.into() })
    }

    pub(crate) fn status(status: u16, headers: &[(&str, &str)], body: impl Into<Vec<u8>>) -> Result<Response, String> {
        Ok(Response { status, headers: headers.iter().map(|(name, value)| (name.to_ascii_lowercase(), value.to_string())).collect(), body: body.into() })
    }

    /// A 1 x 1 PNG (the Node tests' image)
    pub(crate) fn png() -> Vec<u8> {
        let mut png = Vec::new();
        image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut png), &[255, 0, 0, 255], 1, 1, image::ExtendedColorType::Rgba8).unwrap();
        png
    }

    fn path(url: &str) -> &str {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        rest.find('/').map_or("/", |at| &rest[at..])
    }

    /// What [`Downloader::public`] of a repo asks in a test, instead of the network; a repo with none gets no answer
    pub(crate) static STAND_INS: Mutex<Vec<(PathBuf, Arc<Fake>)>> = Mutex::new(Vec::new());

    pub(super) fn stand_in(repo: &Path) -> Arc<dyn Transport> {
        let named = STAND_INS.lock().unwrap().iter().find(|(held, _)| held == repo).map(|(_, fake)| fake.clone());
        named.unwrap_or_else(|| Fake::new(|_| Err("no network in this test".into())))
    }

    /// A clock that moves only when waited on, and remembers each wait
    #[derive(Default)]
    pub(crate) struct TestClock {
        now: Mutex<Duration>,
        waits: Mutex<Vec<Duration>>,
    }

    impl Clock for TestClock {
        fn now(&self) -> Duration {
            *self.now.lock().unwrap()
        }

        fn sleep(&self, duration: Duration) {
            *self.now.lock().unwrap() += duration;
            self.waits.lock().unwrap().push(duration);
        }

        fn instant(&self) -> Instant {
            static START: OnceLock<Instant> = OnceLock::new();
            *START.get_or_init(Instant::now) + self.now()
        }
    }

    impl Downloader {
        /// A downloader over `assets` through `transport`, with no account (Account::Public), no API key, no
        /// Studio reads, no Roblox HTTP cache and a test clock
        pub(crate) fn for_tests(assets: &Path, transport: Arc<dyn Transport>) -> Self {
            Self {
                assets: assets.to_path_buf(),
                transport,
                account: OnceLock::new(),
                load_account: Box::new(|| Account::Public),
                api_key: OnceLock::new(),
                load_api_key: Box::new(|| None),
                clock: Arc::new(TestClock::default()),
                key_resume: Mutex::new(Duration::ZERO),
                limit: Arc::default(),
                cdn_limit: Arc::default(),
                studio: Studio::Off,
                thumbnail_max_age: crate::resolve::THUMBNAIL_MAX_AGE,
                refresh_thumbnails: false,
            }
        }

        fn with_account(self, account: Account) -> Self {
            let account_cell = OnceLock::new();
            let _ = account_cell.set(account);
            Self { account: account_cell, ..self }
        }

        fn with_key(self, key: &str) -> Self {
            let key_cell = OnceLock::new();
            let _ = key_cell.set(Some(Ok(ApiKey(key.to_string()))));
            Self { api_key: key_cell, ..self }
        }
    }

    /// A temporary folder, removed when dropped
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!("r-interface-download-{name}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        move |name: &str| map.get(name).cloned()
    }

    /// The setting that turns the account on
    const ALLOWED: (&str, &str) = (COOKIE_SETTING, "1");

    fn sha256(bytes: &[u8]) -> String {
        crate::engine::text::digest::sha256_hex(bytes)
    }

    fn record(assets: &Path, name: &str) -> Value {
        serde_json::from_slice(&std::fs::read(assets.join("downloaded").join(format!("{name}.json"))).unwrap()).unwrap()
    }

    /// Writes `text` to `file`, or removes the file
    fn set(file: &Path, text: Option<&str>) {
        match text {
            Some(text) => {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            None => {
                let _ = std::fs::remove_file(file);
            }
        }
    }

    /// Where the cookie comes from and in which order, how its files are read, that it is read once, and that only asset
    /// delivery's lookup with the account carries it
    #[test]
    fn the_cookie_comes_from_its_sources_in_order() {
        let temp = Temp::new("cookie");
        let checkout = temp.0.join("checkout").join("renderer");
        std::fs::create_dir_all(&checkout).unwrap();
        let local = checkout.join(".env");
        let override_file = temp.0.join("override.env").to_string_lossy().into_owned();
        let case = |env: &[(&str, &str)], local_text: Option<&str>, override_text: Option<&str>| -> Option<String> {
            set(&local, local_text);
            set(Path::new(&override_file), override_text);
            let env: Vec<(&str, &str)> = env.iter().copied().chain([ALLOWED]).collect();
            match Account::load(&env_of(&env), Some(&checkout)) {
                Account::Cookie(cookie) => Some(cookie),
                Account::Public => None,
                other => panic!("no broker is configured: {other:?}"),
            }
        };
        let cookie = |value: &str| Some(value.to_string());
        let env_both = [("ROBLOX_ASSET_DELIVERY_COOKIE", "dummy-inherited"), ("ROBLOSECURITY", "dummy-inherited-alias"), ("R_INTERFACE_COOKIE_ENV", override_file.as_str())];
        // The checkout's .env: comments, quotes, export, the alias and literal text
        assert_eq!(case(&[], Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-local # comment\n"), None), cookie("dummy-local"));
        assert_eq!(case(&[], Some("export ROBLOX_ASSET_DELIVERY_COOKIE=\".ROBLOSECURITY=dummy-quoted\" # comment\r\n"), None), cookie("dummy-quoted"));
        assert_eq!(case(&[], Some("ROBLOSECURITY='dummy-alias'\n"), None), cookie("dummy-alias"));
        assert_eq!(case(&[], Some("ROBLOX_ASSET_DELIVERY_COOKIE=\"dummy-$(literal)-${UNEXPANDED}\"\n"), None), cookie("dummy-$(literal)-${UNEXPANDED}"));
        // The checkout's .env comes first, then the environment, then R_INTERFACE_COOKIE_ENV's file
        assert_eq!(case(&env_both, Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-local"), Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-override")), cookie("dummy-local"));
        assert_eq!(case(&[("ROBLOSECURITY", ".ROBLOSECURITY=dummy-inherited-alias")], Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-local\r\n"), None), cookie("dummy-local"));
        assert_eq!(case(&[("ROBLOX_ASSET_DELIVERY_COOKIE", "dummy-inherited")], Some("ROBLOSECURITY='dummy-local-alias'\n"), None), cookie("dummy-local-alias"));
        assert_eq!(case(&[("R_INTERFACE_COOKIE_ENV", override_file.as_str())], Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-local"), Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-override")), cookie("dummy-local"));
        assert_eq!(case(&env_both, None, Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-override")), cookie("dummy-inherited"));
        assert_eq!(case(&[("ROBLOSECURITY", ".ROBLOSECURITY=dummy-inherited-alias")], None, None), cookie("dummy-inherited-alias"));
        // Empty, unrelated and unterminated entries are skipped
        assert_eq!(case(&[("ROBLOX_ASSET_DELIVERY_COOKIE", "dummy-inherited")], Some("ROBLOX_ASSET_DELIVERY_COOKIE=\r\nROBLOSECURITY=''\r\n"), None), cookie("dummy-inherited"));
        assert_eq!(case(&[("ROBLOX_ASSET_DELIVERY_COOKIE", "dummy-inherited")], Some("# cookie not configured\nOTHER_OPTION=dummy-unrelated\n"), None), cookie("dummy-inherited"));
        assert_eq!(case(&[("ROBLOX_ASSET_DELIVERY_COOKIE", "dummy-inherited")], Some("ROBLOX_ASSET_DELIVERY_COOKIE=\"unterminated\n"), None), cookie("dummy-inherited"));
        let alias_over_file = [("ROBLOX_ASSET_DELIVERY_COOKIE", ""), ("ROBLOSECURITY", "dummy-inherited-alias"), ("R_INTERFACE_COOKIE_ENV", override_file.as_str())];
        assert_eq!(case(&alias_over_file, None, Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-override")), cookie("dummy-inherited-alias"));
        assert_eq!(case(&[("R_INTERFACE_COOKIE_ENV", override_file.as_str())], None, Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-override")), cookie("dummy-override"));
        assert_eq!(case(&[], None, None), None);
        // A release build reads no checkout .env
        set(&local, Some("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-local"));
        assert_eq!(Account::load(&env_of(&[ALLOWED]), None), Account::Public);

        // Read once: a downloader keeps the account it read first
        let fake = Fake::new(|seen| match seen.url.as_str() {
            url if url.starts_with("https://assetdelivery.roblox.com/") && seen.cookie.is_none() => status(403, &[], ""),
            url if url.starts_with("https://assetdelivery.roblox.com/") => ok(r#"{"location":"https://cdn.example/image"}"#),
            "https://cdn.example/image" => status(302, &[("location", "https://other.example/image")], ""),
            _ => ok(png()),
        });
        let assets = temp.0.join("state").join("assets");
        let mut downloader = Downloader::for_tests(&assets, fake.clone());
        let (env_checkout, env_local) = (checkout.clone(), local.clone());
        downloader.load_account = Box::new(move || Account::load(&env_of(&[ALLOWED]), Some(&env_checkout)));
        assert_eq!(downloader.account_access(), Some("cookie"));
        std::fs::write(&env_local, "ROBLOX_ASSET_DELIVERY_COOKIE=dummy-changed").unwrap();
        let fetched = downloader.fetch_asset_id("1", true, false, None).unwrap();
        let seen = fake.seen();
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[0].cookie, None, "public delivery is attempted first");
        assert_eq!(seen[1].url, "https://assetdelivery.roblox.com/v1/assetId/1");
        assert_eq!(seen[1].cookie.as_deref(), Some(".ROBLOSECURITY=dummy-local"), "the cookie read first is kept");
        assert!(seen[2..].iter().all(|seen| seen.cookie.is_none()), "CDN and redirects must receive no cookie");
        assert!(seen.iter().all(|seen| seen.user_agent.as_deref() == Some(USER_AGENT)));
        assert_eq!(fetched.mime, "image/png");
        assert!(!format!("{fetched:?}").contains("dummy-local"), "result metadata must not contain the cookie");
        assert_eq!(std::fs::read(&fetched.file).unwrap(), png(), "only asset bytes enter the download cache");
        assert!(!format!("{:?}", downloader.account()).contains("dummy"), "the account's Debug never shows the cookie");
        // Without a cookie: the public refusal, and no second request
        fake.clear();
        let public = Downloader::for_tests(&assets, fake.clone());
        assert_eq!(public.account_access(), None);
        let refused = public.fetch_asset_id("2", true, false, None).unwrap_err();
        assert!(refused.contains("HTTP 403"), "{refused}");
        assert_eq!(fake.seen().len(), 1);
    }

    /// The account is off unless the user sets ROBLOX_ASSET_DELIVERY_USE_COOKIE=1: a cookie or a broker that happens to be
    /// configured is then not used, and a refused asset says what reads it
    #[test]
    fn the_account_is_off_without_its_setting() {
        let temp = Temp::new("cookie-setting");
        let home = temp.0.join("home");
        let saved = home.join(".config").join("roblox-broker").join("credentials.json");
        std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
        std::fs::write(&saved, r#"{ "url": "https://saved.example", "token": "dummy-saved-token" }"#).unwrap();
        std::fs::write(temp.0.join(".env"), "ROBLOSECURITY=dummy-file-cookie").unwrap();
        let home = home.to_string_lossy().into_owned();
        let configured = [("ROBLOSECURITY", "dummy-env-cookie"), ("ROBLOX_BROKER_URL", "https://env.example"), ("ROBLOX_BROKER_TOKEN", "dummy-env-token"), ("USERPROFILE", home.as_str()), ("HOME", home.as_str())];
        assert_eq!(Account::load(&env_of(&configured), Some(&temp.0)), Account::Public);
        for value in ["", "0", "true", "yes", " 1"] {
            let env: Vec<(&str, &str)> = configured.iter().copied().chain([(COOKIE_SETTING, value)]).collect();
            assert_eq!(Account::load(&env_of(&env), Some(&temp.0)), Account::Public, "{value:?}");
        }
        let env: Vec<(&str, &str)> = configured.iter().copied().chain([ALLOWED]).collect();
        assert_eq!(Account::load(&env_of(&env), Some(&temp.0)).access(), Some("broker"));
        // A private asset: one bare request, and the answer names the key and the setting
        let fake = Fake::new(|_| status(403, &[], r#"{"errors":[{"code":403,"message":"User is not authorized to access Asset."}]}"#));
        let downloader = Downloader::for_tests(&temp.0.join("assets"), fake.clone());
        let refused = downloader.fetch_asset_id("7", true, false, None).unwrap_err();
        assert!(refused.contains("ROBLOX_ASSET_DELIVERY_API_KEY") && refused.contains("ROBLOX_ASSET_DELIVERY_USE_COOKIE=1"), "{refused}");
        assert!(fake.seen().len() == 1 && fake.seen()[0].cookie.is_none());
    }

    /// An account broker replaces the cookie
    #[test]
    fn an_account_broker_replaces_the_cookie() {
        let temp = Temp::new("broker");
        let home = temp.0.join("home");
        let home_file = home.join(".config").join("roblox-broker").join("credentials.json");
        let named_file = temp.0.join("named.json");
        let home_text = home.to_string_lossy().into_owned();
        let named_text = named_file.to_string_lossy().into_owned();
        let named = r#"{ "url": "https://named.example/", "token": "dummy-named-token", "name": "ignored" }"#;
        let saved = r#"{ "url": "https://saved.example/base", "token": "dummy-saved-token" }"#;
        let account = |env: &[(&str, &str)], named_text_value: Option<&str>, saved_text: Option<&str>| {
            set(&named_file, named_text_value);
            set(&home_file, saved_text);
            let mut env: Vec<(&str, &str)> = env.to_vec();
            env.extend([("USERPROFILE", home_text.as_str()), ("HOME", home_text.as_str())]);
            env.push(ALLOWED);
            Account::load(&env_of(&env), None)
        };
        let broker = |url: &str, token: &str| Account::Broker { url: url.into(), token: token.into() };
        let from_env = [("ROBLOX_BROKER_URL", "https://env.example"), ("ROBLOX_BROKER_TOKEN", "dummy-env-token")];
        let cookie = ("ROBLOX_ASSET_DELIVERY_COOKIE", "dummy-cookie");
        // Discovery: the environment pair, then the named file, then the one under the home folder; a
        // cookie that is also configured is never used
        let credentials = ("ROBLOX_BROKER_CREDENTIALS", named_text.as_str());
        assert_eq!(account(&[from_env[0], from_env[1], cookie, credentials], Some(named), Some(saved)), broker("https://env.example", "dummy-env-token"));
        assert_eq!(account(&[cookie, credentials], Some(named), Some(saved)), broker("https://named.example", "dummy-named-token"));
        assert_eq!(account(&[cookie], Some(named), Some(saved)), broker("https://saved.example/base", "dummy-saved-token"));
        // A token without an address (or the reverse) in the environment is not a pair: the file is used
        assert_eq!(account(&[from_env[1]], None, Some(saved)), broker("https://saved.example/base", "dummy-saved-token"));
        assert_eq!(account(&[from_env[0]], None, Some(saved)), broker("https://saved.example/base", "dummy-saved-token"));
        // A named file that is absent or incomplete does not fall through to the home folder's
        for content in [None, Some("not json"), Some(r#"{ "url": "https://named.example" }"#), Some(r#"{ "token": "dummy-named-token" }"#)] {
            let found = account(&[credentials], content, Some(saved));
            assert_eq!(found.access(), None, "{content:?}");
        }
        // No broker: the cookie
        assert_eq!(account(&[cookie], None, None).access(), Some("cookie"));
        // The address: https, or http to this machine only
        assert_eq!(account(&[("ROBLOX_BROKER_URL", "http://127.0.0.1:18080/"), from_env[1]], None, None), broker("http://127.0.0.1:18080", "dummy-env-token"));
        assert_eq!(account(&[], None, Some(r#"{ "url": "http://localhost:18080", "token": "dummy-saved-token" }"#)), broker("http://localhost:18080", "dummy-saved-token"));
        assert_eq!(broker_address("HTTPS://Env.Example:443/a/b//").unwrap(), "https://env.example/a/b");
        for (url, reason) in [
            ("http://broker.example", "must be https (http only for 127.0.0.1 or localhost), not http://broker.example"),
            ("http://127.0.0.1.example", "must be https"),
            ("ftp://127.0.0.1", "must be https (http only for 127.0.0.1 or localhost), not ftp://127.0.0.1"),
            ("broker.example", "is not a URL"),
        ] {
            let refused = account(&[("ROBLOX_BROKER_URL", url), from_env[1], cookie], None, None);
            assert!(matches!(&refused, Account::BrokerRefused(error) if error.contains(reason)), "{url}: {refused:?}");
            assert_eq!(refused.access(), None);
        }

        // The requests: asset delivery refuses every bare request (the assets are private); the broker places
        // what it is asked for on the CDN unless the test gives its answer; the CDN serves the image, once
        // through a redirect
        let broker_answer: Arc<Mutex<Option<Result<Response, String>>>> = Arc::default();
        let answer = broker_answer.clone();
        let fake = Fake::new(move |seen| {
            let host = host_of(&seen.url);
            let route = path(&seen.url);
            if host == DELIVERY_HOST {
                return status(401, &[], r#"{"errors":[{"code":0,"message":"Authentication required to access Asset."}]}"#);
            }
            if host == "cdn.example" {
                let elsewhere = format!("https://other.example{route}");
                return if route.ends_with('7') { status(302, &[("location", elsewhere.as_str())], "") } else { ok(png()) };
            }
            if host == "other.example" {
                return ok(png());
            }
            if let Some(answer) = answer.lock().unwrap().clone() {
                return answer;
            }
            if seen.method == Method::Post {
                let entries: Vec<Value> = serde_json::from_str(&seen.body).unwrap();
                let replies: Vec<Value> = entries.iter().map(|entry| json!({"requestId": entry["requestId"], "location": format!("https://cdn.example/{}", entry["assetId"])})).collect();
                return ok(Value::Array(replies).to_string());
            }
            ok(json!({"location": format!("https://cdn.example/{}", route.rsplit('/').next().unwrap())}).to_string())
        });
        let assets = temp.0.join("state").join("assets");
        let through = |account: Account| Downloader::for_tests(&assets, fake.clone()).with_account(account);
        let check = |downloader: &Downloader, id: &str, base: &str, token: &str| {
            fake.clear();
            let fetched = downloader.resolve_uri(&format!("rbxassetid://{id}"), false, &HashMap::new()).unwrap();
            assert_eq!(std::fs::read(&fetched.file).unwrap(), png());
            let seen = fake.seen();
            assert_eq!(
                seen.iter().map(|seen| format!("{:?} {}", seen.method, seen.url)).collect::<Vec<_>>(),
                [
                    format!("Get https://assetdelivery.roblox.com/v1/assetId/{id}"),
                    format!("Get {base}/rbx/assetdelivery.roblox.com/v1/assetId/{id}"),
                    format!("Get https://cdn.example/{id}"),
                ]
            );
            assert_eq!(seen.iter().map(|seen| seen.authorization.clone()).collect::<Vec<_>>(), [None, Some(format!("Bearer {token}")), None], "only the broker receives the token");
            assert!(seen.iter().all(|seen| seen.cookie.is_none()), "no Cookie header in broker mode");
            assert!(!format!("{fetched:?}").contains(token));
        };
        check(&through(broker("https://env.example", "dummy-env-token")), "110", "https://env.example", "dummy-env-token");
        check(&through(broker("https://saved.example/base", "dummy-saved-token")), "120", "https://saved.example/base", "dummy-saved-token");
        check(&through(broker("http://127.0.0.1:18080", "dummy-env-token")), "130", "http://127.0.0.1:18080", "dummy-env-token");
        // No broker: the cookie
        fake.clear();
        let _ = through(Account::Cookie("dummy-cookie".into())).resolve_uri("rbxassetid://91", false, &HashMap::new());
        let seen = fake.seen();
        assert_eq!(
            seen[..2].iter().map(|seen| (seen.url.as_str(), seen.cookie.as_deref(), seen.authorization.as_deref())).collect::<Vec<_>>(),
            [("https://assetdelivery.roblox.com/v1/assetId/91", None, None), ("https://assetdelivery.roblox.com/v1/assetId/91", Some(".ROBLOSECURITY=dummy-cookie"), None)]
        );

        // The token never follows a redirect, from the CDN or from the broker itself
        let env_broker = || through(broker("https://env.example", "dummy-env-token"));
        fake.clear();
        let fetched = env_broker().resolve_uri("rbxassetid://97", false, &HashMap::new()).unwrap();
        assert_eq!(std::fs::read(fetched.file).unwrap(), png());
        assert_eq!(
            fake.seen().iter().map(|seen| (host_of(&seen.url).to_string(), seen.authorization.clone())).collect::<Vec<_>>(),
            [
                ("assetdelivery.roblox.com".to_string(), None),
                ("env.example".to_string(), Some("Bearer dummy-env-token".to_string())),
                ("cdn.example".to_string(), None),
                ("other.example".to_string(), None),
            ]
        );
        fake.clear();
        *broker_answer.lock().unwrap() = Some(status(302, &[("location", "https://other.example/stolen")], ""));
        let error = env_broker().resolve_uri("rbxassetid://98", false, &HashMap::new()).unwrap_err();
        assert!(error.contains("HTTP 302"), "{error}");
        assert!(fake.urls().iter().all(|url| host_of(url) != "other.example"), "a redirect from the broker is not followed");
        *broker_answer.lock().unwrap() = None;

        // The batch lookup: one POST to the broker with the token, no cookie, and no CSRF round of its own
        fake.clear();
        let results = env_broker().resolve_all(&["rbxassetid://201".into(), "rbxassetid://202".into()], false);
        for id in ["201", "202"] {
            assert_eq!(std::fs::read(&results[&format!("rbxassetid://{id}")].as_ref().unwrap().file).unwrap(), png());
        }
        let mut lines: Vec<String> = fake.seen().iter().map(|seen| format!("{:?} {}", seen.method, seen.url)).collect();
        lines.sort();
        assert_eq!(lines, ["Get https://cdn.example/201", "Get https://cdn.example/202", "Post https://env.example/rbx/assetdelivery.roblox.com/v1/assets/batch"]);
        let seen = fake.seen();
        let batch = seen.iter().find(|seen| seen.method == Method::Post).unwrap();
        assert_eq!(
            (batch.authorization.as_deref(), batch.cookie.as_deref(), batch.csrf.as_deref(), batch.content_type.as_deref()),
            (Some("Bearer dummy-env-token"), None, None, Some("application/json"))
        );
        assert_eq!(batch.body, r#"[{"requestId":"0","assetId":201},{"requestId":"1","assetId":202}]"#);
        assert!(seen.iter().filter(|seen| seen.method == Method::Get).all(|seen| seen.authorization.is_none() && seen.cookie.is_none()));
        fake.clear();
        *broker_answer.lock().unwrap() = Some(status(403, &[("x-csrf-token", "dummy-csrf")], ""));
        env_broker().resolve_all(&["rbxassetid://211".into(), "rbxassetid://212".into()], false);
        assert_eq!(fake.seen().iter().filter(|seen| seen.method == Method::Post).count(), 1, "the broker answers the CSRF challenge: the batch is not repeated");
        assert!(fake.seen().iter().all(|seen| seen.csrf.is_none()));
        *broker_answer.lock().unwrap() = None;

        // A refused address is never contacted, says why, and does not fall back to the cookie
        for (url, reason) in [("http://broker.example", "must be https"), ("broker.example", "is not a URL")] {
            let Account::BrokerRefused(error) = account(&[("ROBLOX_BROKER_URL", url), from_env[1], cookie], None, None) else { panic!() };
            let refused = through(Account::BrokerRefused(error));
            fake.clear();
            let failed = refused.resolve_uri("rbxassetid://301", false, &HashMap::new()).unwrap_err();
            assert!(failed.contains(reason), "{failed}");
            refused.resolve_all(&["rbxassetid://302".into(), "rbxassetid://303".into()], false);
            let urls = fake.urls();
            assert!(!urls.is_empty() && urls.iter().all(|url| url.starts_with("https://assetdelivery.roblox.com/v1/assetId/")), "only the bare lookups go out: {urls:?}");
            assert!(fake.seen().iter().all(|seen| seen.authorization.is_none() && seen.cookie.is_none()));
        }

        // The broker's own refusal reads as its message, not a bare status; Roblox's answer through it is Roblox's
        let refusal = |answer: Result<Response, String>, id: &str| {
            *broker_answer.lock().unwrap() = Some(answer);
            env_broker().resolve_uri(&format!("rbxassetid://{id}"), false, &HashMap::new()).unwrap_err()
        };
        let signed_out = refusal(status(503, &[("x-broker-error", "account_signed_out")], r#"{"error":"account_signed_out","message":"the shared account is signed out; the owner has been alerted"}"#), "401");
        assert_eq!(signed_out, "asset 401 unavailable from asset delivery (the account broker refused: the shared account is signed out; the owner has been alerted)");
        let invalid = refusal(status(401, &[("x-broker-error", "token_invalid")], r#"{"error":"token_invalid","message":"token dummy-env-token is unknown or revoked"}"#), "402");
        assert!(invalid.contains("the account broker refused: token <token> is unknown or revoked"), "{invalid}");
        assert!(!invalid.contains("dummy-env-token"), "error text never contains the token");
        let limited = refusal(status(429, &[("x-broker-error", "rate_limited"), ("retry-after", "3")], "not json"), "403");
        assert!(limited.contains("the account broker refused: rate_limited (HTTP 429)"), "{limited}");
        let roblox = refusal(status(403, &[], r#"{"errors":[{"code":403,"message":"User is not authorized to access Asset."}]}"#), "404");
        assert!(roblox.ends_with("asset 404 unavailable from asset delivery (403: User is not authorized to access Asset.)"), "{roblox}");
        let silent = refusal(Err("connect refused".into()), "405");
        assert!(silent.contains("the account broker did not answer (ECONNREFUSED)"), "{silent}");
    }

    /// The Open Cloud API key: its variable, else the R_INTERFACE_COOKIE_ENV file (written as the cookie is); one that
    /// can't be a key is refused without being repeated; a file that is absent or unreadable says nothing
    #[test]
    fn the_api_key_comes_from_its_variable_or_the_cookie_file() {
        let temp = Temp::new("api-key-sources");
        let file = temp.0.join("cookie.env");
        let file_text = file.to_string_lossy().into_owned();
        let key = |env: &[(&str, &str)], text: Option<&[u8]>| {
            match text {
                Some(text) => std::fs::write(&file, text).unwrap(),
                None => {
                    let _ = std::fs::remove_file(&file);
                }
            }
            let mut env = env.to_vec();
            env.push(("R_INTERFACE_COOKIE_ENV", file_text.as_str()));
            ApiKey::load(&env_of(&env))
        };
        let found = |value: &str| Some(Ok(ApiKey(value.to_string())));
        // The variable comes before the file; quotes and spaces around it are dropped
        assert_eq!(key(&[(API_KEY_VARIABLE, "dummy-env-key")], Some(b"ROBLOX_ASSET_DELIVERY_API_KEY=dummy-file-key\n")), found("dummy-env-key"));
        assert_eq!(key(&[(API_KEY_VARIABLE, " 'dummy-quoted-key' ")], None), found("dummy-quoted-key"));
        // The file, beside the cookie: export, quotes, comments, CRLF; an empty variable is unset
        let both = b"ROBLOX_ASSET_DELIVERY_COOKIE=dummy-cookie\r\nexport ROBLOX_ASSET_DELIVERY_API_KEY=\"dummy-file-key\" # comment\r\n";
        assert_eq!(key(&[], Some(both)), found("dummy-file-key"));
        assert_eq!(cookie_from_file(&file).as_deref(), Some("dummy-cookie"), "the cookie in the same file is read as before");
        assert_eq!(key(&[(API_KEY_VARIABLE, "")], Some(b"ROBLOX_ASSET_DELIVERY_API_KEY=dummy-file-key # comment")), found("dummy-file-key"));
        // Nothing that only looks like it: the cookie, another name, no `=`, an unterminated quote, no file,
        // a folder, bytes that are not text
        assert_eq!(key(&[], Some(b"ROBLOX_ASSET_DELIVERY_COOKIE=dummy-cookie\nROBLOSECURITY=dummy-alias\n")), None);
        assert_eq!(key(&[], Some(b"ROBLOX_ASSET_DELIVERY_API_KEY_OLD=dummy-other\nROBLOX_ASSET_DELIVERY_API_KEY dummy-no-equals\n")), None);
        assert_eq!(key(&[], Some(b"ROBLOX_ASSET_DELIVERY_API_KEY=\"dummy-unterminated\n")), None);
        assert_eq!(key(&[], Some(&[0xff, 0xfe, 0, 0x80, b'=', 0x9f])), None);
        assert_eq!(key(&[], None), None);
        let folder = temp.0.to_string_lossy().into_owned();
        assert_eq!(ApiKey::load(&env_of(&[("R_INTERFACE_COOKIE_ENV", folder.as_str())])), None);
        assert_eq!(cookie_from_file(&file), None);
        // Refused: what can't go into a header as it is; the reason never repeats the value
        for (env, text) in [
            (vec![(API_KEY_VARIABLE, "dummy key with spaces")], None),
            (vec![(API_KEY_VARIABLE, "dummy-key\u{7f}")], None),
            (vec![(API_KEY_VARIABLE, "dummy-k\u{e9}y")], None),
            (vec![], Some(&b"ROBLOX_ASSET_DELIVERY_API_KEY=\"dummy\tkey\"\n"[..])),
        ] {
            let refused = key(&env, text);
            let Some(Err(reason)) = &refused else { panic!("not refused: {refused:?}") };
            assert!(reason.contains(API_KEY_VARIABLE) && !reason.contains("dummy") && !reason.contains("key with"), "{reason}");
        }
        assert_eq!(format!("{:?}", ApiKey("dummy-debug-key".into())), "ApiKey", "its Debug never shows it");
    }

    /// The key is asked with only after the public route refuses an asset as private (401 or 403), only at
    /// Open Cloud's asset delivery route, with no redirect followed, and before the cookie
    #[test]
    fn an_api_key_is_asked_after_a_private_refusal_and_before_the_cookie() {
        const KEY: &str = "dummy-open-cloud-key";
        let temp = Temp::new("api-key");
        let assets = temp.0.join("state").join("assets");
        // Asset delivery refuses every bare request as private (403), except the 404x ids (not found), the
        // 200x ids (a 200 whose error says 401) and the 500x ids (no answer); with the cookie it places all.
        // Open Cloud places what the key asks for, except ids ending in 9 (refused, its message repeating
        // the key) and in 8 (a redirect elsewhere).
        let fake = Fake::new(|seen| {
            let route = path(&seen.url);
            let id = route.rsplit('/').next().unwrap().to_string();
            match host_of(&seen.url) {
                DELIVERY_HOST if seen.method == Method::Post => ok(r#"[{"requestId":"0","errors":[{"code":403,"message":"User is not authorized to access Asset."}]},{"requestId":"1","errors":[{"code":403,"message":"User is not authorized to access Asset."}]}]"#),
                DELIVERY_HOST if seen.cookie.is_some() => ok(json!({"location": format!("https://cdn.example/{id}-cookie")}).to_string()),
                DELIVERY_HOST if id.starts_with("404") => status(404, &[], r#"{"errors":[{"code":404,"message":"Request asset was not found"}]}"#),
                DELIVERY_HOST if id.starts_with("200") => ok(r#"{"errors":[{"code":401,"message":"Authentication required to access Asset."}]}"#),
                DELIVERY_HOST if id.starts_with("500") => Err("connect refused".into()),
                DELIVERY_HOST => status(403, &[], r#"{"errors":[{"code":403,"message":"User is not authorized to access Asset."}]}"#),
                OPEN_CLOUD_HOST if id.ends_with('9') => status(403, &[], format!(r#"{{"code":"PERMISSION_DENIED","message":"key {KEY} can't read this asset"}}"#)),
                OPEN_CLOUD_HOST if id.ends_with('8') => status(302, &[("location", format!("https://other.example/{id}").as_str())], ""),
                OPEN_CLOUD_HOST => ok(json!({"location": format!("https://cdn.example/{id}-key")}).to_string()),
                _ => ok(png()),
            }
        });
        let downloader = |cookie: bool| {
            let downloader = Downloader::for_tests(&assets, fake.clone()).with_key(KEY);
            if cookie { downloader.with_account(Account::Cookie("dummy-cookie".into())) } else { downloader }
        };
        let fetch = |cookie: bool, id: &str| {
            fake.clear();
            downloader(cookie).resolve_uri(&format!("rbxassetid://{id}"), false, &HashMap::new())
        };
        let lines = || fake.seen().iter().map(|seen| format!("{} {}{}", host_of(&seen.url), path(&seen.url), [(seen.api_key.is_some(), " +key"), (seen.cookie.is_some(), " +cookie")].iter().filter(|(on, _)| *on).map(|(_, tag)| *tag).collect::<String>())).collect::<Vec<_>>();
        let mut every = Vec::new();

        // A private asset: the public route, then Open Cloud with the key, then the CDN, which gets nothing
        let fetched = fetch(false, "101").unwrap();
        assert_eq!(lines(), ["assetdelivery.roblox.com /v1/assetId/101", "apis.roblox.com /asset-delivery-api/v1/assetId/101 +key", "cdn.example /101-key"]);
        let seen = fake.seen();
        assert_eq!(seen[1].url, "https://apis.roblox.com/asset-delivery-api/v1/assetId/101");
        assert_eq!((seen[1].api_key.as_deref(), seen[1].authorization.as_deref(), seen[1].user_agent.as_deref()), (Some(KEY), None, Some(USER_AGENT)));
        assert_eq!(std::fs::read(&fetched.file).unwrap(), png());
        every.extend(seen);
        // With a cookie too: the key comes first, and once it places the asset the cookie is never sent
        fetch(true, "102").unwrap();
        assert_eq!(lines(), ["assetdelivery.roblox.com /v1/assetId/102", "apis.roblox.com /asset-delivery-api/v1/assetId/102 +key", "cdn.example /102-key"]);
        every.extend(fake.seen());
        // Open Cloud refuses it: the cookie next
        fetch(true, "109").unwrap();
        assert_eq!(lines(), ["assetdelivery.roblox.com /v1/assetId/109", "apis.roblox.com /asset-delivery-api/v1/assetId/109 +key", "assetdelivery.roblox.com /v1/assetId/109 +cookie", "cdn.example /109-cookie"]);
        every.extend(fake.seen());
        // ...or, with no cookie, the refusal in Open Cloud's words, the key masked
        let refused = fetch(false, "119").unwrap_err();
        assert_eq!(refused, "asset 119 unavailable from asset delivery (403: User is not authorized to access Asset.; Open Cloud with the API key: HTTP 403: PERMISSION_DENIED: key <api key> can't read this asset)");
        every.extend(fake.seen());
        // A redirect from Open Cloud is not followed, with the key or without it
        fetch(true, "108").unwrap();
        assert_eq!(lines(), ["assetdelivery.roblox.com /v1/assetId/108", "apis.roblox.com /asset-delivery-api/v1/assetId/108 +key", "assetdelivery.roblox.com /v1/assetId/108 +cookie", "cdn.example /108-cookie"]);
        every.extend(fake.seen());
        let redirected = fetch(false, "118").unwrap_err();
        assert!(redirected.ends_with("; Open Cloud with the API key: HTTP 302)"), "{redirected}");
        every.extend(fake.seen());
        // A 200 from asset delivery whose error says 401 is a private refusal too
        fetch(false, "2001").unwrap();
        assert_eq!(lines()[1], "apis.roblox.com /asset-delivery-api/v1/assetId/2001 +key");
        every.extend(fake.seen());
        // Anything else is not: not found goes to the cookie as before, and no answer goes nowhere
        fetch(true, "4041").unwrap();
        assert_eq!(lines(), ["assetdelivery.roblox.com /v1/assetId/4041", "assetdelivery.roblox.com /v1/assetId/4041 +cookie", "cdn.example /4041-cookie"]);
        every.extend(fake.seen());
        let missing = fetch(false, "4042").unwrap_err();
        assert_eq!(missing, "asset 4042 unavailable from asset delivery (404: Request asset was not found)");
        assert_eq!(lines(), ["assetdelivery.roblox.com /v1/assetId/4042"]);
        assert!(fetch(false, "5001").is_err());
        assert_eq!(lines(), ["assetdelivery.roblox.com /v1/assetId/5001"]);
        // The batch lookup goes without the cookie when there is a key (Open Cloud has none), so each private
        // id is asked with the key before the cookie
        fake.clear();
        let results = downloader(true).resolve_all(&["rbxassetid://131".into(), "rbxassetid://132".into()], false);
        assert!(results.values().all(Result::is_ok), "{results:?}");
        let mut batch = lines();
        batch.sort();
        assert_eq!(
            batch,
            [
                "apis.roblox.com /asset-delivery-api/v1/assetId/131 +key",
                "apis.roblox.com /asset-delivery-api/v1/assetId/132 +key",
                "assetdelivery.roblox.com /v1/assetId/131",
                "assetdelivery.roblox.com /v1/assetId/132",
                "assetdelivery.roblox.com /v1/assets/batch",
                "cdn.example /131-key",
                "cdn.example /132-key",
            ]
        );
        every.extend(fake.seen());

        // Everywhere: the key went only to Open Cloud's route, by GET over https, alone; nothing reached the
        // redirect's host; no answer, cache file name or record holds it
        for seen in every.iter().filter(|seen| seen.api_key.is_some()) {
            let id = seen.url.strip_prefix("https://apis.roblox.com/asset-delivery-api/v1/assetId/").unwrap_or_else(|| panic!("the key went to {}", seen.url));
            assert!(!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()), "{}", seen.url);
            assert_eq!((seen.method, seen.cookie.as_deref(), seen.authorization.as_deref(), seen.api_key.as_deref()), (Method::Get, None, None, Some(KEY)));
        }
        assert!(every.iter().all(|seen| host_of(&seen.url) != "other.example" && !seen.url.contains(KEY) && !seen.body.contains(KEY)));
        assert!(!format!("{fetched:?}{results:?}{refused}{redirected}").contains(KEY));
        let mut cached = vec![assets.clone()];
        while let Some(folder) = cached.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                assert!(!entry.file_name().to_string_lossy().contains(KEY));
                if entry.path().is_dir() {
                    cached.push(entry.path());
                } else {
                    assert!(!String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()).contains(KEY));
                }
            }
        }
    }

    /// Open Cloud's rate limit: a 429 waits for its Retry-After (else the window's reset, else 1, 2, 4, 8 s)
    /// and asks again, up to 5 requests; a window with no request left holds the next request with the key
    /// until it resets; no wait is longer than a minute
    #[test]
    fn the_api_key_backs_off_when_rate_limited() {
        let temp = Temp::new("api-key-limits");
        let answers: Arc<Mutex<std::collections::VecDeque<Result<Response, String>>>> = Arc::default();
        let queue = answers.clone();
        let fake = Fake::new(move |seen| match host_of(&seen.url) {
            DELIVERY_HOST => status(403, &[], r#"{"errors":[{"code":403,"message":"User is not authorized to access Asset."}]}"#),
            OPEN_CLOUD_HOST => queue.lock().unwrap().pop_front().unwrap_or_else(|| panic!("unexpected request {}", seen.url)),
            _ => ok(png()),
        });
        let clock = Arc::new(TestClock::default());
        let mut downloader = Downloader::for_tests(&temp.0.join("assets"), fake.clone()).with_key("dummy-limited-key");
        let shared: Arc<dyn Clock> = clock.clone();
        downloader.clock = shared;
        let located = |id: &str| ok(json!({"location": format!("https://cdn.example/{id}")}).to_string());
        let key_requests = || fake.urls().iter().filter(|url| host_of(url) == OPEN_CLOUD_HOST).count();
        let waits = || std::mem::take(&mut *clock.waits.lock().unwrap());
        let fetch = |id: &str, queued: Vec<Result<Response, String>>| {
            *answers.lock().unwrap() = queued.into();
            fake.clear();
            downloader.fetch_asset_id(id, false, false, None)
        };
        let seconds = |values: &[u64]| values.iter().map(|value| Duration::from_secs(*value)).collect::<Vec<_>>();

        // A 429 with Retry-After: waited, asked again; the answer says the window is spent for 30 s more
        let spent = status(200, &[("x-ratelimit-limit", "1000, 1000;w=60"), ("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "30")], json!({"location": "https://cdn.example/601"}).to_string());
        assert!(fetch("601", vec![status(429, &[("retry-after", "2")], ""), spent]).is_ok());
        assert_eq!((key_requests(), waits()), (2, seconds(&[2])));
        // So the next request with the key waits for the reset first
        assert!(fetch("602", vec![status(200, &[("x-ratelimit-remaining", "999"), ("x-ratelimit-reset", "59")], json!({"location": "https://cdn.example/602"}).to_string())]).is_ok());
        assert_eq!((key_requests(), waits()), (1, seconds(&[30])));
        // 429s without a hint: 1, 2, 4, 8 s apart, five requests, then the asset is reported as rate limited,
        // and the next request with the key waits out the last back-off (16 s)
        let limited = fetch("603", (0..5).map(|_| status(429, &[], "")).collect()).unwrap_err();
        assert_eq!((key_requests(), waits()), (5, seconds(&[1, 2, 4, 8])));
        assert!(limited.ends_with("; Open Cloud with the API key: rate limited (HTTP 429) after 5 requests)"), "{limited}");
        assert!(fetch("604", vec![located("604")]).is_ok());
        assert_eq!(waits(), seconds(&[16]));
        // The window's reset when a 429 has no Retry-After; at most a minute however long it asks for
        assert!(fetch("605", vec![status(429, &[("x-ratelimit-reset", "7")], ""), status(429, &[("retry-after", "3600")], ""), located("605")]).is_ok());
        assert_eq!((key_requests(), waits()), (3, seconds(&[7, 60])));
        assert_eq!([leading_number("59"), leading_number(" 0.5 "), leading_number("1000, 1000;w=60"), leading_number("soon")], [Some(59.0), Some(0.5), Some(1000.0), None]);
    }

    /// A 429 on the public route pauses every request without the key, is asked again there once its Retry-After
    /// (else 1, 2, 4... s and up to a quarter) has passed, and never sends the request to the account broker
    #[test]
    fn a_rate_limit_is_waited_out_and_never_got_around_with_the_account() {
        let temp = Temp::new("shared-limits");
        let answers: Arc<Mutex<std::collections::VecDeque<Result<Response, String>>>> = Arc::default();
        let queue = answers.clone();
        let fake = Fake::new(move |seen| match host_of(&seen.url) {
            DELIVERY_HOST => queue.lock().unwrap().pop_front().unwrap_or_else(|| panic!("unexpected request {}", seen.url)),
            "cdn.example" => ok(png()),
            host => panic!("asked {host}"),
        });
        let clock = Arc::new(TestClock::default());
        let mut downloader = Downloader::for_tests(&temp.0.join("assets"), fake.clone()).with_account(Account::Broker { url: "https://broker.example".into(), token: "dummy-token".into() });
        let shared: Arc<dyn Clock> = clock.clone();
        downloader.clock = shared;
        let located = |id: &str| ok(json!({"location": format!("https://cdn.example/{id}")}).to_string());
        let waits = || std::mem::take(&mut *clock.waits.lock().unwrap());
        let fetch = |id: &str, queued: Vec<Result<Response, String>>| {
            *answers.lock().unwrap() = queued.into();
            fake.clear();
            downloader.fetch_asset_id(id, false, false, None)
        };
        // a window's download waits a minute at most, then asks again
        assert!(fetch("701", vec![status(429, &[("retry-after", "90")], ""), located("701")]).is_ok());
        assert_eq!(waits(), [r_object_assets::PROBE_AFTER]);
        assert!(fetch("702", vec![status(429, &[], ""), status(429, &[], ""), located("702")]).is_ok());
        let backed_off: Vec<f64> = waits().iter().map(Duration::as_secs_f64).collect();
        assert!(backed_off.len() == 2 && (1.0..=1.25).contains(&backed_off[0]) && (2.0..=2.5).contains(&backed_off[1]), "{backed_off:?}");
        // An hour's: one request a minute asks again, each answered with another hour, until the download has
        // waited as long as one does (then a 429 is its answer); never with the account
        let hour = || status(503, &[("retry-after", "3600")], "");
        let limited = fetch("703", vec![hour(), hour(), hour()]).unwrap_err();
        assert!(limited.contains("HTTP 429"), "{limited}");
        assert_eq!(waits(), [r_object_assets::PROBE_AFTER; 2]);
        assert!(fake.urls().len() == 3 && fake.urls().iter().all(|url| host_of(url) == DELIVERY_HOST), "{:?}", fake.urls());
        // the next asks again a minute after the last answer, and is answered
        assert!(fetch("703", vec![located("703")]).is_ok());
        assert_eq!(waits(), [r_object_assets::PROBE_AFTER]);
    }

    /// The downloads keep r-object's pace: one in the process, so a 429 that either meets holds the other, and a
    /// request of either waiting for one holds r-object's download ahead back
    #[test]
    fn a_rate_limit_is_one_for_the_process() {
        // (one r-object-assets in the build: a second, at another rev, would be another type and not compile)
        assert!(Arc::ptr_eq(&Downloader::new(Path::new(".")).limit, &r_object_assets::RateLimit::shared()));
        assert!(Arc::ptr_eq(&Downloader::new(Path::new(".")).cdn_limit, &r_object_assets::RateLimit::shared_cdn()));
        #[cfg(feature = "desktop")]
        assert!(Arc::ptr_eq(&r_object_assets::RateLimit::shared(), &r_object::r_object_assets::RateLimit::shared()));
        let temp = Temp::new("one-limit");
        let limit = Arc::new(r_object_assets::RateLimit::default());
        let answers: Arc<Mutex<std::collections::VecDeque<Result<Response, String>>>> = Arc::default();
        let (queue, seen_waiting, watched) = (answers.clone(), Arc::new(Mutex::new(Vec::new())), limit.clone());
        let waited = seen_waiting.clone();
        let fake = Fake::new(move |seen| match host_of(&seen.url) {
            DELIVERY_HOST => {
                waited.lock().unwrap().push(watched.awaited());
                queue.lock().unwrap().pop_front().unwrap_or_else(|| panic!("unexpected request {}", seen.url))
            }
            "cdn.example" => ok(png()),
            host => panic!("asked {host}"),
        });
        let clock = Arc::new(TestClock::default());
        let mut downloader = Downloader::for_tests(&temp.0.join("assets"), fake.clone());
        let shared: Arc<dyn Clock> = clock.clone();
        (downloader.clock, downloader.limit) = (shared, limit.clone());
        let located = |id: &str| ok(json!({"location": format!("https://cdn.example/{id}")}).to_string());
        let fetch = |id: &str, queued: Vec<Result<Response, String>>| {
            *answers.lock().unwrap() = queued.into();
            downloader.fetch_asset_id(id, false, false, None)
        };
        // r-object met one (its Retry-After 90 s): this download waits for it first, a minute at most (then it
        // asks again for all of them), counted as waiting
        let now = clock.instant();
        limit.observe_status(now, now, 429, Some(Duration::from_secs(90)), 0.0);
        assert!(fetch("801", vec![located("801")]).is_ok());
        assert_eq!(std::mem::take(&mut *clock.waits.lock().unwrap()), [r_object_assets::PROBE_AFTER]);
        // this one meets one and waits it out, seen by the download ahead as waiting until it is answered
        assert!(fetch("802", vec![status(429, &[("retry-after", "30")], ""), located("802")]).is_ok());
        assert_eq!(std::mem::take(&mut *clock.waits.lock().unwrap()), [Duration::from_secs(30)]);
        assert_eq!(*seen_waiting.lock().unwrap(), [true, false, true]);
        assert!(!limit.awaited());
        // an hour's: the window's download asks again after a minute and is answered; r-object's download ahead
        // waits out the hour (Client::limited)
        assert!(fetch("803", vec![status(429, &[("retry-after", "3600")], ""), located("803")]).is_ok());
        assert_eq!(std::mem::take(&mut *clock.waits.lock().unwrap()), [r_object_assets::PROBE_AFTER]);
        let now = clock.instant();
        assert!(!limit.paused(now, false) && limit.paused(now, true) && limit.paused(now + Duration::from_secs(3539), true));
        assert!(!limit.paused(now + Duration::from_secs(3540), true));
    }

    /// A limit asset delivery sets holds no download from the CDN, and one the CDN sets no lookup; the account broker's
    /// requests are asset delivery's
    #[test]
    fn asset_delivery_and_the_cdn_keep_limits_of_their_own() {
        let temp = Temp::new("two-limits");
        let fake = Fake::new(|_| ok(png()));
        let clock = Arc::new(TestClock::default());
        let mut downloader = Downloader::for_tests(&temp.0.join("assets"), fake).with_account(Account::Broker { url: "https://broker.example".into(), token: "dummy-token".into() });
        let shared: Arc<dyn Clock> = clock.clone();
        downloader.clock = shared;
        downloader.account();
        let waited = |url: &str| {
            assert!(downloader.get(url, Vec::new(), 0, false).is_ok());
            std::mem::take(&mut *clock.waits.lock().unwrap())
        };
        let hold = |limit: &r_object_assets::RateLimit| limit.observe_status(clock.instant(), clock.instant(), 429, Some(Duration::from_secs(30)), 0.0);
        let (lookup, brokered, file) = ("https://assetdelivery.roblox.com/v2/assetId/1", "https://broker.example/rbx/assetdelivery.roblox.com/v2/assetId/1", "https://cdn.example/1");
        hold(&downloader.limit);
        assert_eq!(waited(file), []);
        assert_eq!(waited(lookup), [Duration::from_secs(30)]);
        hold(&downloader.limit);
        assert_eq!(waited(brokered), [Duration::from_secs(30)]);
        hold(&downloader.cdn_limit);
        assert_eq!(waited(lookup), []);
        assert_eq!(waited(file), [Duration::from_secs(30)]);
    }

    /// A settings file as Windows PowerShell and Notepad save it (a byte order mark, UTF-16 too) is read as any other
    #[test]
    fn settings_files_with_a_byte_order_mark_are_read() {
        let temp = Temp::new("settings-marks");
        let file = temp.0.join("dummy.env");
        let utf16 = |text: &str, mark: &[u8], bytes: fn(u16) -> [u8; 2]| [mark.to_vec(), text.encode_utf16().flat_map(bytes).collect()].concat();
        let saves = |text: &str| [[b"\xef\xbb\xbf", text.as_bytes()].concat(), utf16(text, b"\xff\xfe", u16::to_le_bytes), utf16(text, b"\xfe\xff", u16::to_be_bytes)];
        for bytes in saves("ROBLOX_ASSET_DELIVERY_COOKIE=dummy-cookie\r\n") {
            std::fs::write(&file, &bytes).unwrap();
            assert_eq!(cookie_from_file(&file).as_deref(), Some("dummy-cookie"), "{:?}", &bytes[..3]);
        }
        let path = file.to_string_lossy().into_owned();
        for bytes in saves(r#"{"url": "https://broker.example", "token": "dummy-token"}"#) {
            std::fs::write(&file, &bytes).unwrap();
            let found = load_broker(&env_of(&[("ROBLOX_BROKER_CREDENTIALS", path.as_str())]));
            assert_eq!(found, Some(Ok(("https://broker.example".to_string(), "dummy-token".to_string()))), "{:?}", &bytes[..3]);
        }
    }

    /// Child processes that download nothing lose every credential; so does the ViewportFrame worker while the account is
    /// off (as in this test's environment), and it never gets the switch that reads Roblox Studio's account
    #[test]
    fn children_are_started_without_the_credentials() {
        let removed = |command: &Command| -> Vec<String> { command.get_envs().filter(|(_, value)| value.is_none()).map(|(name, _)| name.to_string_lossy().to_ascii_uppercase()).collect() };
        let mut plain = Command::new("child");
        without_account(&mut plain);
        let gone = removed(&plain);
        assert!(CREDENTIAL_VARIABLES.iter().all(|name| gone.contains(&name.to_string())), "{gone:?}");
        let mut worker = Command::new("worker");
        for_viewport_worker(&mut worker);
        let gone = removed(&worker);
        assert!(gone.contains(&"R_OBJECT_STUDIO_COOKIE".to_string()), "{gone:?}");
        if !cookie_setting(&env_variable) {
            assert!(CREDENTIAL_VARIABLES.iter().all(|name| *name == API_KEY_VARIABLE || gone.contains(&name.to_string())), "{gone:?}");
        }
    }

    /// Without the setting no variable that gives a cookie or a broker is left for r-object to find, in this process or a
    /// child, and the API key's file is still known; with it (or `play --roblox-cookie`) they stay, but never the switch
    /// for Studio's account. Run in child test processes, since it changes the environment.
    #[test]
    fn the_account_leaves_the_environment_at_startup() {
        const CHILD: &str = "R_INTERFACE_TEST_ACCOUNT_STARTUP";
        const NAMES: [&str; 5] = ["ROBLOSECURITY", "ROBLOX_ASSET_DELIVERY_COOKIE", "ROBLOX_BROKER_TOKEN", "ROBLOX_BROKER_URL", "R_OBJECT_COOKIE_ENV"];
        let Some(mode) = std::env::var_os(CHILD) else {
            for mode in ["off", "setting", "option"] {
                let mut command = Command::new(std::env::current_exe().unwrap());
                command.args(["--exact", "download::tests::the_account_leaves_the_environment_at_startup", "--test-threads", "1"]);
                command.env(CHILD, mode).env_remove(COOKIE_SETTING).env_remove("ROBLOX_BROKER_CREDENTIALS").env("R_OBJECT_STUDIO_COOKIE", "1").env("R_INTERFACE_COOKIE_ENV", "dummy.env");
                for name in NAMES {
                    command.env(name, "dummy-value");
                }
                if mode == "setting" {
                    command.env(COOKIE_SETTING, "1");
                }
                let output = command.output().unwrap();
                let stdout = String::from_utf8_lossy(&output.stdout);
                assert!(output.status.success() && stdout.contains("1 passed"), "{mode}: {stdout}\n{}", String::from_utf8_lossy(&output.stderr));
            }
            return;
        };
        // SAFETY: this test process runs this one test, on one thread
        unsafe { drop_account_from_environment(mode == "option") };
        let kept = mode != "off";
        for name in NAMES.into_iter().chain(["R_INTERFACE_COOKIE_ENV"]) {
            assert_eq!(std::env::var_os(name).is_some(), kept, "{name}");
        }
        assert_eq!(std::env::var_os("R_OBJECT_STUDIO_COOKIE"), None);
        assert_eq!(env_variable("R_INTERFACE_COOKIE_ENV").as_deref(), Some("dummy.env"), "the API key's file is still read");
        let broker = std::env::var_os("ROBLOX_BROKER_CREDENTIALS");
        assert_eq!(broker.is_some(), !kept);
        assert!(broker.is_none_or(|file| !Path::new(&file).exists()));
    }

    /// r-interface takes the key's variable out of its environment at startup, so no child inherits it; its own
    /// render processes get it back. Run in a child test process, since it changes the environment.
    #[test]
    fn the_api_key_leaves_the_environment_at_startup() {
        const CHILD: &str = "R_INTERFACE_TEST_API_KEY_STARTUP";
        if std::env::var_os(CHILD).is_none() {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "download::tests::the_api_key_leaves_the_environment_at_startup", "--test-threads", "1"])
                .env(CHILD, "1")
                .env(API_KEY_VARIABLE, "dummy-startup-key")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
            return;
        }
        // SAFETY: this test process runs this one test, on one thread
        unsafe { take_api_key_from_environment() };
        assert_eq!(std::env::var_os(API_KEY_VARIABLE), None, "a child inherits nothing");
        assert_eq!(configured_api_key(), Some(Ok(ApiKey("dummy-startup-key".into()))), "the downloader still reads it");
        let mut render = Command::new("r-interface");
        with_api_key(&mut render);
        assert_eq!(render.get_envs().map(|(name, value)| (name.to_string_lossy().into_owned(), value.map(|value| value.to_string_lossy().into_owned()))).collect::<Vec<_>>(), [(API_KEY_VARIABLE.to_string(), Some("dummy-startup-key".to_string()))]);
    }

    /// What r-interface downloads itself (the GUI's images, the world GUIs', cloud fonts) and the ViewportFrame worker have
    /// the key r-interface started with, from the variable and from the file
    #[test]
    fn the_downloader_and_the_viewport_worker_have_the_key_r_interface_started_with() {
        key_handover::started_with_a_key("download::tests::the_downloader_and_the_viewport_worker_have_the_key_r_interface_started_with", |folder| {
            // (r-object's own lookup finds none by now, which left private meshes out of the world)
            let state = |name: &str| r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(folder.join(name)) };
            assert!(!r_object_assets::Assets::new(state("own")).has_api_key(), "r-object finds a key itself");
            assert!(in_process_assets(state("handed")).has_api_key(), "r-object is handed the key");
            let downloader = Downloader::new(Path::new("."));
            let key = (downloader.load_api_key)();
            assert!(key == Some(Ok(ApiKey(key_handover::DUMMY.into()))), "the downloader's key");
            assert!(!format!("{key:?}").contains(key_handover::DUMMY));
            let mut worker = Command::new("worker");
            for_viewport_worker(&mut worker);
            assert!(worker.get_envs().any(|(name, value)| name == API_KEY_VARIABLE && value.is_some_and(|value| value == key_handover::DUMMY)), "the worker's key");
        });
    }

    /// A store made by r-object's own constructor finds no API key in this process (it left the environment at startup), so
    /// private assets would be missing from what it draws: every one is made by [`in_process_assets`]
    #[test]
    fn every_r_object_asset_store_of_this_process_is_handed_the_key() {
        let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let (mut files, mut found) = (0, Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    files += 1;
                    let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                    // (a file's tests, its last module, may make one of their own)
                    // (written in two parts, so that this line is not what it finds in this file)
                    let code = text.rsplit_once(concat!("mod ", "tests {")).map_or(text.as_str(), |(code, _)| code);
                    if code.contains("Assets::new(") {
                        found.push(path);
                    }
                }
            }
        }
        assert!(files > 100, "{files} files");
        assert!(found.is_empty(), "use download::in_process_assets: {found:?}");
    }

    /// The cache serves only what r-interface downloaded
    #[test]
    fn downloads_are_recorded_and_stand_ins_downloaded_again() {
        let temp = Temp::new("records");
        let assets = temp.0.join("state").join("assets");
        let real = png();
        let mut stand_in = real.clone();
        stand_in.extend_from_slice(b"stand-in");
        let body: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(real.clone()));
        let refuse = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (answer_body, answer_refuse) = (body.clone(), refuse.clone());
        let fake = Fake::new(move |seen| {
            assert_eq!(seen.cookie, None, "no cookie is configured");
            if seen.url.contains("/v1/assetId/") {
                return if answer_refuse.load(Ordering::Relaxed) {
                    ok(r#"{"errors":[{"code":401,"message":"Authentication required to access Asset."}]}"#)
                } else {
                    ok(r#"{"location":"https://cdn.example/hash"}"#)
                };
            }
            ok(answer_body.lock().unwrap().clone())
        });
        let downloader = Downloader::for_tests(&assets, fake.clone());
        let resolve = |id: &str, offline: bool| {
            fake.clear();
            downloader.resolve_uri(&format!("rbxassetid://{id}"), offline, &HashMap::new())
        };
        // A download is recorded, and the next resolve is a cache hit
        let first = resolve("501", false).unwrap();
        assert_eq!(std::fs::read(&first.file).unwrap(), real);
        assert_eq!(record(&assets, "501.png"), json!({"sha256": sha256(&real), "size": real.len()}));
        assert_eq!(resolve("501", false).unwrap().file, first.file);
        assert!(fake.seen().is_empty(), "a recorded download is served from the cache");

        // A stand-in another tool wrote under an asset's name is replaced by the asset, by rename: a render
        // directory's link to the stand-in keeps it
        let foreign = assets.join("502.png");
        std::fs::write(&foreign, &stand_in).unwrap();
        let render_link = temp.0.join("render-link.png");
        std::fs::hard_link(&foreign, &render_link).unwrap();
        let replaced = resolve("502", false).unwrap();
        assert_eq!(fake.seen().len(), 2, "an unrecorded cache file is downloaded again");
        assert_eq!(replaced.file, foreign);
        assert_eq!(std::fs::read(&foreign).unwrap(), real);
        assert_eq!(std::fs::read(&render_link).unwrap(), stand_in, "the stand-in was replaced, not written into");
        assert_eq!(record(&assets, "502.png")["sha256"], sha256(&real));

        // A stand-in under another extension goes when the asset arrives (it would be found first)
        std::fs::write(assets.join("504.png"), &stand_in).unwrap();
        *body.lock().unwrap() = [&[0xff, 0xd8, 0xff][..], b"jpeg"].concat();
        assert_eq!(resolve("504", false).unwrap().file, assets.join("504.jpg"));
        assert!(!assets.join("504.png").exists());
        *body.lock().unwrap() = real.clone();

        // A recorded file changed in place is downloaded again
        std::fs::write(&first.file, &stand_in).unwrap();
        assert_eq!(std::fs::read(resolve("501", false).unwrap().file).unwrap(), real);
        assert_eq!(fake.seen().len(), 2);

        // An unrecorded file holding the asset's bytes keeps its file (render directories' links stay
        // current) and gets its record
        let legacy = assets.join("505.png");
        std::fs::write(&legacy, &real).unwrap();
        let legacy_link = temp.0.join("legacy-link.png");
        std::fs::hard_link(&legacy, &legacy_link).unwrap();
        resolve("505", false).unwrap();
        std::fs::write(&legacy_link, b"through the link").unwrap();
        assert_eq!(std::fs::read(&legacy).unwrap(), b"through the link", "the same file: not replaced");
        assert_eq!(record(&assets, "505.png")["sha256"], sha256(&real));

        // A stand-in for an asset delivery refuses is not drawn online, and the refusal says why; offline the
        // cache is used as it is, without a request
        std::fs::write(assets.join("503.png"), &stand_in).unwrap();
        refuse.store(true, Ordering::Relaxed);
        let refused = resolve("503", false).unwrap_err();
        assert_eq!(
            refused,
            "asset 503 unavailable from asset delivery (401: Authentication required to access Asset.; private asset: set an Open Cloud key in ROBLOX_ASSET_DELIVERY_API_KEY, or turn on a Roblox cookie with ROBLOX_ASSET_DELIVERY_USE_COOKIE=1 (it gives full access to that account)); the cached 503.png is not r-interface's download of it (no matching record in assets/downloaded) and is not used"
        );
        let offline = resolve("503", true).unwrap();
        assert!(fake.seen().is_empty());
        assert_eq!(std::fs::read(offline.file).unwrap(), stand_in);
    }

    /// Ids to download are located in one batch request (with the cookie and the CSRF token it asks for), then
    /// downloaded from the CDN without the cookie; an id the batch does not place, or whose located download fails,
    /// is looked up alone
    #[test]
    fn many_ids_are_located_in_one_batch() {
        let temp = Temp::new("batch");
        let assets = temp.0.join("state").join("assets");
        const COOKIE: &str = "dummy-batch";
        // The batch endpoint places 11 and 12 (13 is "not found"); the per-asset route places the rest. The
        // CDN serves every file but 12's batch location (an expired link).
        let fake = Fake::new(|seen| {
            let route = path(&seen.url);
            if seen.method == Method::Post {
                assert_eq!(seen.url, "https://assetdelivery.roblox.com/v1/assets/batch");
                if seen.csrf.is_none() {
                    return status(403, &[("x-csrf-token", "dummy-token")], "");
                }
                return ok(r#"[{"requestId":"0","location":"https://cdn.example/11"},{"requestId":"1","location":"https://cdn.example/12-expired"},{"requestId":"2","errors":[{"code":404,"message":"Request asset was not found"}]}]"#);
            }
            if host_of(&seen.url) == "cdn.example" {
                return if route.ends_with("-expired") { status(403, &[], "") } else { ok(png()) };
            }
            ok(json!({"location": format!("https://cdn.example/{}-lookup", route.rsplit('/').next().unwrap())}).to_string())
        });
        let downloader = Downloader::for_tests(&assets, fake.clone()).with_account(Account::Cookie(COOKIE.into()));
        // 14 is cached already
        downloader.resolve_all(&["rbxassetid://14".into()], false);
        fake.clear();
        let uris: Vec<String> = ["11", "12", "13", "14", "11"].iter().map(|id| format!("rbxassetid://{id}")).collect();
        let results = downloader.resolve_all(&uris, false);
        let seen = fake.seen();
        let posts: Vec<&Seen> = seen.iter().filter(|seen| seen.method == Method::Post).collect();
        assert_eq!(posts.len(), 2, "one batch request, repeated once with the CSRF token");
        assert_eq!(posts.iter().map(|post| post.csrf.as_deref()).collect::<Vec<_>>(), [None, Some("dummy-token")]);
        assert!(posts.iter().all(|post| post.cookie.as_deref() == Some(".ROBLOSECURITY=dummy-batch")), "the batch request carries the cookie");
        assert_eq!(posts[0].body, r#"[{"requestId":"0","assetId":11},{"requestId":"1","assetId":12},{"requestId":"2","assetId":13}]"#);
        for id in ["11", "12", "13", "14"] {
            assert_eq!(std::fs::read(&results[&format!("rbxassetid://{id}")].as_ref().unwrap().file).unwrap(), png(), "asset {id}");
        }
        let mut gets: Vec<String> = seen.iter().filter(|seen| seen.method == Method::Get).map(|seen| format!("{}{}", host_of(&seen.url), path(&seen.url))).collect();
        gets.sort();
        assert_eq!(
            gets,
            [
                "assetdelivery.roblox.com/v1/assetId/12", // its located download failed
                "assetdelivery.roblox.com/v1/assetId/13", // the batch did not place it
                "cdn.example/11",
                "cdn.example/12-expired",
                "cdn.example/12-lookup",
                "cdn.example/13-lookup",
            ],
            "a located asset is not looked up again; the cached one is not fetched"
        );
        assert!(seen.iter().filter(|seen| host_of(&seen.url) != DELIVERY_HOST).all(|seen| seen.cookie.is_none()), "the CDN never receives the cookie");
        // Cached, or offline: no batch request
        fake.clear();
        downloader.resolve_all(&["rbxassetid://11".into(), "rbxassetid://12".into()], false);
        downloader.resolve_all(&["rbxassetid://21".into(), "rbxassetid://22".into()], true);
        assert!(fake.seen().is_empty());
        // Past 100 ids: a request per 100, ids written as digit strings (past a double's integers too)
        fake.answer(|seen| if seen.method == Method::Post { ok("[]") } else { status(404, &[], "") });
        let many: Vec<String> = (0..150).map(|index| format!("rbxassetid://{}", 90071992547409930u64 + index)).collect();
        downloader.resolve_all(&many, false);
        let bodies: Vec<String> = fake.seen().into_iter().filter(|seen| seen.method == Method::Post).map(|seen| seen.body).collect();
        assert_eq!(bodies.len(), 2);
        let counts: Vec<usize> = bodies.iter().map(|body| body.matches("assetId").count()).collect();
        assert!(counts.contains(&100) && counts.contains(&50), "{counts:?}");
        assert!(bodies.iter().any(|body| body.contains(r#""assetId":90071992547409930}"#)));
    }

    /// A pinned version (`rbxassetid://N&version=V`, how Roblox saves one) is asked for as `assetId/N/version/V`
    /// on every route and as `"version": V` in a batch, built from its two numbers alone (none of the URI's
    /// other text reaches a request), and cached apart from the latest version: `N-vV.<ext>` with its own record.
    #[test]
    fn pinned_versions_are_asked_for_by_their_numbers_and_cached_apart() {
        let temp = Temp::new("pinned");
        let assets = temp.0.join("assets");
        // Asset delivery places each version at a CDN path of its own; the CDN's PNG ends with that path
        let cdn = |id: &Value, version: &Value| format!("https://cdn.example/{id}/{}", if version.is_null() { "latest".to_string() } else { version.to_string() });
        let fake = Fake::new(move |seen| {
            let route = path(&seen.url).to_string();
            if host_of(&seen.url) == "cdn.example" {
                return ok([png(), route.into_bytes()].concat());
            }
            if seen.method == Method::Post {
                let items: Vec<Value> = serde_json::from_str(&seen.body).unwrap();
                let replies: Vec<Value> = items.iter().map(|item| json!({"requestId": item["requestId"], "location": cdn(&item["assetId"], &item["version"])})).collect();
                return ok(Value::Array(replies).to_string());
            }
            let tail = route.strip_prefix("/v1/assetId/").unwrap_or_else(|| panic!("asked {route}"));
            let (id, version) = tail.split_once("/version/").map_or((tail, Value::Null), |(id, version)| (id, json!(version.parse::<u64>().unwrap())));
            ok(json!({"location": cdn(&json!(id.parse::<u64>().unwrap()), &version)}).to_string())
        });
        let downloader = Downloader::for_tests(&assets, fake.clone());
        let fetch = |uri: &str| downloader.resolve_uri(uri, false, &HashMap::new()).unwrap();
        let tail = |file: &Path| String::from_utf8_lossy(&std::fs::read(file).unwrap()[png().len()..]).into_owned();

        let pinned = fetch("rbxassetid://88&Version=+03&next=https://example.com/../x&q=?y");
        assert_eq!(fake.urls(), ["https://assetdelivery.roblox.com/v1/assetId/88/version/3", "https://cdn.example/88/3"]);
        assert_eq!((pinned.file.clone(), tail(&pinned.file)), (assets.join("88-v3.png"), "/88/3".to_string()));
        assert_eq!(record(&assets, "88-v3.png")["size"], json!(png().len() + "/88/3".len()));
        fake.clear();
        let latest = fetch("rbxassetid://88");
        assert_eq!(fake.urls(), ["https://assetdelivery.roblox.com/v1/assetId/88", "https://cdn.example/88/latest"]);
        assert_eq!((latest.file.clone(), tail(&latest.file)), (assets.join("88.png"), "/88/latest".to_string()));
        assert_eq!(tail(&pinned.file), "/88/3", "the latest version did not replace the pinned one");
        // Cached: each spelling of a version finds its file; version 0 is the latest
        fake.clear();
        for (uri, file) in [("rbxassetid://88&version=3", "88-v3.png"), ("rbxassetid://88&version=03&x=y", "88-v3.png"), ("rbxassetid://88&version=0", "88.png"), ("http://www.roblox.com/asset/?id=88&version=3", "88-v3.png")] {
            assert_eq!(fetch(uri).file, assets.join(file), "{uri}");
        }
        assert!(fake.urls().is_empty(), "{:?}", fake.urls());

        // A batch names each version
        let uris: Vec<String> = ["rbxassetid://90&version=2", "rbxassetid://90", "rbxassetid://91&version=7", "rbxassetid://90&Version=2"].iter().map(|uri| uri.to_string()).collect();
        let results = downloader.resolve_all(&uris, false);
        let seen = fake.seen();
        let posts: Vec<&Seen> = seen.iter().filter(|seen| seen.method == Method::Post).collect();
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].body, r#"[{"requestId":"0","assetId":90,"version":2},{"requestId":"1","assetId":90},{"requestId":"2","assetId":91,"version":7}]"#);
        let mut gets: Vec<String> = seen.iter().filter(|seen| seen.method == Method::Get).map(|seen| seen.url.clone()).collect();
        gets.sort();
        assert_eq!(gets, ["https://cdn.example/90/2", "https://cdn.example/90/latest", "https://cdn.example/91/7"], "located: no lookups, one download per version");
        for (uri, file, body) in [(&uris[0], "90-v2.png", "/90/2"), (&uris[1], "90.png", "/90/latest"), (&uris[2], "91-v7.png", "/91/7"), (&uris[3], "90-v2.png", "/90/2")] {
            let fetched = results[uri].as_ref().unwrap();
            assert_eq!((fetched.file.clone(), tail(&fetched.file)), (assets.join(file), body.to_string()), "{uri}");
        }

        // Offline: the cached version only
        fake.clear();
        let offline = downloader.resolve_all(&["rbxassetid://88&version=3".into(), "rbxassetid://88&version=4".into()], true);
        assert_eq!(offline["rbxassetid://88&version=3"].as_ref().unwrap().file, assets.join("88-v3.png"));
        assert_eq!(offline["rbxassetid://88&version=4"].as_ref().unwrap_err(), "offline and not cached");
        // A spelling a client loads nothing for is asked of nobody
        let refused = downloader.resolve_all(&["rbxassetid://88?version=3".into(), "rbxassetid://88&assetversionid=3".into()], false);
        assert!(refused.values().all(Result::is_err), "{refused:?}");
        assert!(fake.urls().is_empty(), "{:?}", fake.urls());

        // A private version: Open Cloud's route with the API key, then the broker's, carry the version
        let private = Fake::new(|seen| match host_of(&seen.url) {
            "cdn.example" => ok(png()),
            DELIVERY_HOST => status(403, &[], r#"{"errors":[{"code":403,"message":"Asset is not authorized"}]}"#),
            OPEN_CLOUD_HOST => status(403, &[], r#"{"code":"PERMISSION_DENIED","message":"denied"}"#),
            _ => ok(json!({"location": "https://cdn.example/77-5"}).to_string()),
        });
        let account = Account::Broker { url: "https://broker.example".into(), token: "dummy-pinned-token".into() };
        let downloader = Downloader::for_tests(&temp.0.join("private"), private.clone()).with_key("dummy-pinned-key").with_account(account);
        let fetched = downloader.resolve_uri("rbxassetid://77&version=5", false, &HashMap::new()).unwrap();
        assert_eq!(fetched.file, temp.0.join("private").join("77-v5.png"));
        assert_eq!(
            private.urls(),
            [
                "https://assetdelivery.roblox.com/v1/assetId/77/version/5",
                "https://apis.roblox.com/asset-delivery-api/v1/assetId/77/version/5",
                "https://broker.example/rbx/assetdelivery.roblox.com/v1/assetId/77/version/5",
                "https://cdn.example/77-5",
            ]
        );
    }

    /// Offline nothing goes out; cached thumbnails,
    /// nested decals offline and duplicate requests
    #[test]
    fn offline_requests_never_reach_the_network() {
        let temp = Temp::new("offline");
        let assets = temp.0.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("123.png"), png()).unwrap();
        std::fs::write(assets.join("thumb-AvatarHeadShot-42-150x150-webp.png"), png()).unwrap();
        std::fs::write(assets.join("999.rbxmx"), "<roblox><url>rbxassetid://124</url></roblox>").unwrap();
        let fake = Fake::new(|_| panic!("NETWORK WAS ATTEMPTED"));
        let downloader = Downloader::for_tests(&assets, fake.clone()).with_account(Account::Cookie("dummy-native-assets".into()));
        let uris: Vec<String> = ["rbxassetid://123", "rbxassetid://123", "rbxthumb://type=AvatarHeadShot&id=42&w=150&h=150", "rbxassetid://999", "rbxassetid://404"].iter().map(|uri| uri.to_string()).collect();
        let results = downloader.resolve_all(&uris, true);
        assert_eq!(results.len(), 4, "duplicate image requirements are resolved once");
        assert_eq!(std::fs::read(&results["rbxassetid://123"].as_ref().unwrap().file).unwrap(), png());
        assert!(results["rbxthumb://type=AvatarHeadShot&id=42&w=150&h=150"].is_ok(), "cached thumbnails work offline");
        assert!(results["rbxassetid://999"].as_ref().unwrap_err().contains("offline"), "nested decal images preserve offline mode");
        assert!(results["rbxassetid://404"].as_ref().unwrap_err().contains("offline"));
        assert!(!format!("{results:?}").contains("dummy-native-assets"), "credentials never enter the answers");
        assert!(fake.seen().is_empty());
    }

    /// A gzip body is unwrapped, a cached font is listed in fonts.json, and a decal model resolves to its texture, also
    /// one that arrives as a Roblox archive (.rbx), and a damaged archive says why it does not
    #[test]
    fn gzip_bodies_fonts_and_decals() {
        let temp = Temp::new("gzip-fonts-decals");
        let assets = temp.0.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        fn gzip(bytes: &[u8]) -> Vec<u8> {
            let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(bytes).unwrap();
            encoder.finish().unwrap()
        }
        std::fs::write(assets.join("7.ttf"), [&[0u8, 1, 0, 0][..], b"font"].concat()).unwrap();
        std::fs::write(assets.join("fonts.json"), "[\n  \"3.ttf\"\n]").unwrap();
        let fake = Fake::new(|seen| match path(&seen.url) {
            "/v1/assetId/8" => ok(r#"{"location":"https://cdn.example/8"}"#),
            "/v1/assetId/9" => ok(r#"{"location":"https://cdn.example/9"}"#),
            "/8" => ok(gzip(b"<roblox><Content name=\"Texture\"><url>http://www.roblox.com/asset/?id=9</url></Content></roblox>")),
            "/v1/assetId/11" => ok(r#"{"location":"https://cdn.example/11"}"#),
            "/11" => ok(r_object_archive::Builder::model(b"<roblox><Content name=\"Texture\"><url>http://www.roblox.com/asset/?id=9</url></Content></roblox>".to_vec()).build().unwrap()),
            "/9" => ok(png()),
            other => panic!("unexpected request {other}"),
        });
        let downloader = Downloader::for_tests(&assets, fake.clone());
        // Offline: a cached font is indexed without a request
        let cached = downloader.fetch_asset_id("7", false, true, None).unwrap();
        assert_eq!(cached.file, assets.join("7.ttf"));
        let index: Value = serde_json::from_slice(&std::fs::read(assets.join("fonts.json")).unwrap()).unwrap();
        assert_eq!(index, json!(["3.ttf", "7.ttf"]), "added to the index");
        assert!(fake.seen().is_empty());
        // A decal model (gzip-wrapped) resolves to its image, and both are recorded
        let decal = downloader.fetch_asset_id("8", true, false, None).unwrap();
        assert_eq!((decal.file.clone(), decal.via.as_deref()), (assets.join("9.png"), Some("8")));
        assert!(std::fs::read_to_string(assets.join("8.rbxmx")).unwrap().starts_with("<roblox>"));
        assert_eq!(record(&assets, "9.png")["size"], png().len());
        assert!(assets.join("downloaded").join("8.rbxmx.json").is_file());
        // A model without a texture of its own
        std::fs::write(assets.join("10.rbxmx"), "<roblox><url>rbxassetid://10</url></roblox>").unwrap();
        assert_eq!(downloader.fetch_asset_id("10", true, true, None).unwrap_err(), "asset 10 is a model without an image texture");
        // A decal model that arrives as an archive: kept as one, and read as the model it holds
        let archived = downloader.fetch_asset_id("11", true, false, None).unwrap();
        assert_eq!((archived.file.clone(), archived.via.as_deref()), (assets.join("9.png"), Some("11")));
        assert!(r_object_archive::is_archive(&std::fs::read(assets.join("11.rbx")).unwrap()));
        let mut damaged = std::fs::read(assets.join("11.rbx")).unwrap();
        let at = damaged.windows(7).position(|window| window == b"<roblox").unwrap();
        damaged[at + 1] ^= 1;
        std::fs::write(assets.join("12.rbx"), damaged).unwrap();
        let error = downloader.fetch_asset_id("12", true, true, None).unwrap_err();
        assert!(error.starts_with("asset 12: Roblox archive: invalid .rbx container"), "{error}");
    }

    /// A font request: a font face or a family's JSON counts as arrived;
    /// what is unavailable does not, and offline nothing is asked
    #[test]
    fn missing_cloud_fonts_are_downloaded() {
        let temp = Temp::new("fonts");
        let assets = temp.0.join("assets");
        let fake = Fake::new(|seen| match path(&seen.url) {
            "/v1/assetId/12345" => ok(r#"{"location":"https://cdn.example/face"}"#),
            "/v1/assetId/678" => ok(r#"{"location":"https://cdn.example/family"}"#),
            "/face" => ok([&[0u8, 1, 0, 0][..], b"face"].concat()),
            "/family" => ok(r#"{"name":"Family","faces":[]}"#),
            _ => status(404, &[], r#"{"errors":[{"code":404,"message":"Request asset was not found"}]}"#),
        });
        let downloader = Downloader::for_tests(&assets, fake.clone());
        assert!(!downloader.fetch_fonts(&json!({ "missingFontAssets": [] })));
        assert!(!downloader.fetch_fonts(&json!({ "missingFontAssets": ["rbxassetid://5"] })), "unavailable: nothing arrived");
        assert!(downloader.fetch_fonts(&json!({ "missingFontAssets": [12345] })));
        assert!(assets.join("12345.ttf").is_file());
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(assets.join("fonts.json")).unwrap()).unwrap(), json!(["12345.ttf"]));
        assert!(downloader.fetch_fonts(&json!({ "missingFontAssets": ["rbxassetid://678"] })), "a family's JSON counts");
        assert!(assets.join("678.json").is_file());
        // The resolver's offline mode asks nothing
        fake.clear();
        let mut offline = crate::resolve::tests::resolver_with(&assets, true, fake.clone());
        assert!(!offline.fetch_fonts(&json!({ "missingFontAssets": ["rbxassetid://9"] })).unwrap());
        assert!(fake.seen().is_empty());
    }

    /// Thumbnails take the WebP rendition decoded to PNG, fall back to the PNG rendition on every failure, are cached, and
    /// a failed download leaves nothing in the cache
    #[test]
    fn thumbnails_take_webp_then_fall_back_to_png() {
        let temp = Temp::new("thumbnails");
        let assets = temp.0.join("assets");
        let pixels = [10u8, 20, 30, 0, 200, 100, 50, 255];
        let webp = webp_of(&pixels);
        // The WebP rendition, decoded to PNG with its colour under alpha 0
        let webp_body = webp.clone();
        let fake = Fake::new(move |seen| {
            if seen.url.starts_with("https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds=1&size=60x60&format=") {
                assert!(seen.url.ends_with("format=Webp"), "{}", seen.url);
                return ok(r#"{"data":[{"state":"Completed","imageUrl":"https://cdn.example/webp"}]}"#);
            }
            ok(webp_body.clone())
        });
        let downloader = Downloader::for_tests(&assets, fake.clone());
        let fetched = downloader.fetch_thumbnail("type=AvatarHeadShot&id=1&w=60&h=60", false).unwrap();
        assert_eq!(fetched.file, assets.join("thumb-AvatarHeadShot-1-60x60-webp.png"));
        assert_eq!(fetched.mime, "image/png");
        let decoded = image::open(&fetched.file).unwrap().to_rgba8();
        assert_eq!((decoded.width(), decoded.height(), decoded.as_raw().as_slice()), (2, 1, &pixels[..]));
        assert_eq!(fake.seen().len(), 2);

        // Every failure of the WebP attempt reaches the PNG rendition
        let failures: Vec<Vec<Result<Response, String>>> = vec![
            vec![status(400, &[], r#"{"errors":[{"message":"Unsupported format"}]}"#)],
            vec![Err("WebP request failed".into())],
            vec![ok(r#"{"data":[{"imageUrl":"https://cdn.example/webp"}]}"#), status(503, &[], "unavailable")],
            vec![ok("invalid metadata")],
            vec![ok(r#"{"data":[{"imageUrl":"https://cdn.example/webp"}]}"#), ok("not an image")],
            vec![ok(r#"{"data":[{"imageUrl":"https://cdn.example/webp"}]}"#), ok(b"RIFF\0\0\0\0WEBPbroken".to_vec())],
        ];
        for (index, failure) in failures.into_iter().enumerate() {
            let mut answers = failure;
            answers.push(ok(r#"{"data":[{"imageUrl":"https://cdn.example/png"}]}"#));
            answers.push(ok(png()));
            let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(answers)));
            let remaining = queue.clone();
            fake.answer(move |seen| remaining.lock().unwrap().pop_front().unwrap_or_else(|| panic!("unexpected request {}", seen.url)));
            fake.clear();
            let query = format!("type=AvatarHeadShot&id={}&w=150&h=150", index + 10);
            let fetched = downloader.fetch_thumbnail(&query, false).unwrap();
            assert_eq!((fetched.mime, std::fs::read(&fetched.file).unwrap()), ("image/png", png()), "case {index}");
            assert!(fake.urls().iter().any(|url| url.ends_with("format=Png")));
            assert!(queue.lock().unwrap().is_empty());
            let count = fake.seen().len();
            assert_eq!(downloader.fetch_thumbnail(&query, false).unwrap(), fetched);
            assert_eq!(fake.seen().len(), count, "a cached thumbnail is not downloaded again");
        }
        let entries = std::fs::read_dir(&assets).unwrap().count();
        let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(vec![Err("WebP failed".to_string()), ok(r#"{"data":[{"imageUrl":"https://cdn.example/png"}]}"#), status(503, &[], "unavailable")])));
        fake.answer(move |_| queue.lock().unwrap().pop_front().unwrap());
        let failed = downloader.fetch_thumbnail("type=AvatarHeadShot&id=99", false).unwrap_err();
        assert!(failed.contains("HTTP 503"), "{failed}");
        assert_eq!(std::fs::read_dir(&assets).unwrap().count(), entries, "failed downloads must not enter the cache");
        assert!(downloader.fetch_thumbnail("type=AvatarHeadShot&id=98", true).unwrap_err().contains("offline"));
    }

    /// A Blocked thumbnail is the picture the service names for it, fetched as any other
    #[test]
    fn a_blocked_thumbnail_is_the_services_own_picture() {
        let temp = Temp::new("blocked");
        let fake = Fake::new(|seen| if seen.url.contains("format=") { ok(r#"{"data":[{"state":"Blocked","imageUrl":"https://cdn.example/x"}]}"#) } else { ok(png()) });
        let downloader = Downloader::for_tests(&temp.0.join("assets"), fake.clone());
        for query in ["type=AvatarHeadShot&id=5&w=60&h=60", "type=GroupIcon&id=5"] {
            let fetched = downloader.fetch_thumbnail(query, false).unwrap();
            assert_eq!(std::fs::read(&fetched.file).unwrap(), png());
        }
    }

    /// Sets `file`'s modification time `seconds` back
    fn age(file: &Path, seconds: u64) {
        let file = std::fs::File::options().write(true).open(file).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(seconds)).unwrap();
    }

    /// Sets a cached thumbnail's last check `seconds` back in its record
    fn checked_ago(file: &Path, seconds: u64) {
        let path = crate::resolve::record_file(file);
        let mut record: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        record["checked"] = json!(now - seconds);
        std::fs::write(&path, record.to_string()).unwrap();
    }

    /// A lossless WebP of 2 x 1 RGBA `pixels`
    fn webp_of(pixels: &[u8; 8]) -> Vec<u8> {
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp).encode(pixels, 2, 1, image::ExtendedColorType::Rgba8).unwrap();
        webp
    }

    /// A user's headshot cached days ago (before thumbnails had records) is checked with the service again and replaced
    /// by rename (a render directory's link keeps the old picture); a fresh one is not checked; the same picture URL is not
    /// downloaded again; a check that fails keeps the cached file and is not repeated before the next period
    #[test]
    fn a_stale_thumbnail_is_checked_again_and_replaced() {
        let temp = Temp::new("stale-thumbnail");
        let assets = temp.0.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let file = assets.join("thumb-AvatarHeadShot-7-60x60-webp.png");
        std::fs::write(&file, png()).unwrap();
        age(&file, 3 * 24 * 3600);
        let linked = temp.0.join("render-link.png");
        std::fs::hard_link(&file, &linked).unwrap();
        let pixels = [10u8, 20, 30, 255, 200, 100, 50, 255];
        let webp = webp_of(&pixels);
        let fake = Fake::new(move |seen| {
            if seen.url.starts_with("https://thumbnails.roblox.com/v1/users/avatar-headshot?userIds=7&size=60x60&format=Webp") {
                return ok(r#"{"data":[{"state":"Completed","imageUrl":"https://cdn.example/avatar-v2"}]}"#);
            }
            assert_eq!(seen.url, "https://cdn.example/avatar-v2");
            ok(webp.clone())
        });
        let downloader = Downloader::for_tests(&assets, fake.clone());
        let query = "type=AvatarHeadShot&id=7&w=60&h=60";
        let fetched = downloader.fetch_thumbnail(query, false).unwrap();
        assert_eq!(fetched.file, file);
        let decoded = image::open(&file).unwrap().to_rgba8();
        assert_eq!(decoded.as_raw().as_slice(), &pixels[..], "the new picture");
        assert_eq!(std::fs::read(&linked).unwrap(), png(), "a link to the old file keeps the old picture");
        assert_eq!(fake.seen().len(), 2);
        let record = record(&assets, "thumb-AvatarHeadShot-7-60x60-webp.png");
        assert_eq!(record["imageUrl"], "https://cdn.example/avatar-v2");
        assert_eq!(record["sha256"], sha256(&std::fs::read(&file).unwrap()));
        // Fresh: not checked
        fake.clear();
        assert_eq!(downloader.fetch_thumbnail(query, false).unwrap(), fetched);
        assert!(fake.seen().is_empty(), "a fresh thumbnail is not checked");
        // Stale, the same picture: only the metadata is asked, the file is kept
        let bytes = std::fs::read(&file).unwrap();
        checked_ago(&file, 3600);
        assert_eq!(downloader.fetch_thumbnail(query, false).unwrap(), fetched);
        assert_eq!(fake.urls().len(), 1, "an unchanged picture is not downloaded again: {:?}", fake.urls());
        assert!(fake.urls()[0].contains("format=Webp"));
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        fake.clear();
        assert_eq!(downloader.fetch_thumbnail(query, false).unwrap(), fetched);
        assert!(fake.seen().is_empty(), "the check counts");
        // Stale and every check fails: the cached file is answered, and the failed check counts as one
        let failures: Vec<(&str, Answer)> = vec![
            ("network", Box::new(|_| Err("network down".into()))),
            ("HTTP error", Box::new(|_| status(500, &[], "error"))),
            ("no thumbnail", Box::new(|_| ok(r#"{"data":[{"state":"Pending","imageUrl":null}]}"#))),
            ("image download", Box::new(|seen| if seen.url.contains("format=") { ok(r#"{"data":[{"imageUrl":"https://cdn.example/avatar-v3"}]}"#) } else { status(503, &[], "unavailable") })),
            ("rate limit", Box::new(|_| status(429, &[("retry-after", "1")], ""))),
        ];
        for (name, answer) in failures {
            fake.answer(answer);
            fake.clear();
            checked_ago(&file, 3600);
            let kept = downloader.fetch_thumbnail(query, false).unwrap();
            assert_eq!((kept.file.clone(), std::fs::read(&kept.file).unwrap()), (file.clone(), bytes.clone()), "{name}");
            assert!(!fake.seen().is_empty(), "{name}: checked");
            fake.clear();
            assert_eq!(downloader.fetch_thumbnail(query, false).unwrap().file, file, "{name}");
            assert!(fake.seen().is_empty(), "{name}: a failed check is not repeated at once");
        }
        // A failed check of a file with no record yet keeps it too, and records the check
        let legacy = assets.join("thumb-AvatarHeadShot-8-60x60-webp.png");
        std::fs::write(&legacy, png()).unwrap();
        age(&legacy, 3600);
        fake.answer(|_| Err("network down".into()));
        assert_eq!(std::fs::read(downloader.fetch_thumbnail("type=AvatarHeadShot&id=8&w=60&h=60", false).unwrap().file).unwrap(), png());
        fake.clear();
        downloader.fetch_thumbnail("type=AvatarHeadShot&id=8&w=60&h=60", false).unwrap();
        assert!(fake.seen().is_empty());
    }

    /// Offline a stale thumbnail is answered as it is; an uploaded asset is never asked about again, whatever its age;
    /// the resolver draws a stale thumbnail's cached file at once and has the downloader check it; `--refresh` checks a
    /// fresh one
    #[test]
    fn only_online_thumbnails_are_checked_again() {
        let temp = Temp::new("thumbnail-ages");
        let assets = temp.0.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let thumb = assets.join("thumb-AvatarHeadShot-9-150x150-webp.png");
        std::fs::write(&thumb, png()).unwrap();
        age(&thumb, 3 * 24 * 3600);
        let asset = assets.join("55.png");
        std::fs::write(&asset, png()).unwrap();
        record_download(&asset, &png()).unwrap();
        age(&asset, 300 * 24 * 3600);
        let uri = "rbxthumb://type=AvatarHeadShot&id=9".to_string();
        let fake = Fake::new(|seen| panic!("NETWORK WAS ATTEMPTED: {}", seen.url));
        // Offline: neither is asked about
        let downloader = Downloader::for_tests(&assets, fake.clone());
        assert_eq!(downloader.fetch_thumbnail("type=AvatarHeadShot&id=9", true).unwrap().file, thumb);
        let mut offline = crate::resolve::tests::resolver_with(&assets, true, fake.clone());
        offline.refresh_thumbnails();
        let (local, left) = offline.resolve_local(std::slice::from_ref(&uri));
        assert_eq!((local[&uri].as_ref().unwrap(), left.len()), (&thumb, 0));
        assert_eq!(offline.resolve_all(&[uri.clone(), "rbxassetid://55".into()])[&uri].as_ref().unwrap(), &thumb);
        // Online: the uploaded asset is still not asked about
        assert_eq!(downloader.fetch_asset_id("55", true, false, None).unwrap().file, asset);
        let mut online = crate::resolve::tests::resolver_with(&assets, false, fake.clone());
        assert_eq!(online.resolve_all(&["rbxassetid://55".to_string()])["rbxassetid://55"].as_ref().unwrap(), &asset);
        assert!(fake.seen().is_empty());
        // Online, the stale thumbnail: its cached file now, and left for the downloader, which checks it
        let (local, left) = online.resolve_local(&[uri.clone(), "rbxassetid://55".into()]);
        assert_eq!((local[&uri].as_ref().unwrap(), left), (&thumb, vec![uri.clone()]));
        let webp = webp_of(&[1, 2, 3, 255, 4, 5, 6, 255]);
        fake.answer(move |seen| if seen.url.contains("format=") { ok(r#"{"data":[{"imageUrl":"https://cdn.example/nine"}]}"#) } else { ok(webp.clone()) });
        assert_eq!(online.resolve_all(std::slice::from_ref(&uri))[&uri].as_ref().unwrap(), &thumb);
        assert_eq!(fake.urls().len(), 2, "checked, and the picture downloaded once: {:?}", fake.urls());
        fake.clear();
        let (_, left) = online.resolve_local(std::slice::from_ref(&uri));
        assert!(left.is_empty() && fake.seen().is_empty(), "fresh now");
        // --refresh: checked whatever its age; the same picture is not downloaded again
        online.refresh_thumbnails();
        assert_eq!(online.resolve_all(std::slice::from_ref(&uri))[&uri].as_ref().unwrap(), &thumb);
        assert_eq!(fake.urls().len(), 1, "{:?}", fake.urls());
    }

    #[test]
    fn the_thumbnail_period_can_be_set() {
        let max_age = crate::resolve::max_age_from;
        assert_eq!(crate::resolve::THUMBNAIL_MAX_AGE, Duration::from_secs(1800));
        assert_eq!(max_age(None), Duration::from_secs(1800));
        assert_eq!(max_age(Some(" 60 ")), Duration::from_secs(60));
        assert_eq!(max_age(Some("0")), Duration::ZERO);
        assert_eq!(max_age(Some("0.5")), Duration::from_millis(500));
        for unusable in ["", "abc", "-5", "inf", "NaN"] {
            assert_eq!(max_age(Some(unusable)), Duration::from_secs(1800), "{unusable}");
        }
    }

    /// Refused images are read from Studio when it is enabled, a cached read is not read again, offline never reads, and an
    /// id Studio cannot read keeps its error with Studio's reason
    #[test]
    fn refused_images_are_read_from_studio() {
        let temp = Temp::new("studio");
        let assets = temp.0.join("state").join("assets");
        let fake = Fake::new(|_| ok(r#"{"errors":[{"code":401,"message":"Authentication required to access Asset."}]}"#));
        let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
        let (seen_calls, store) = (calls.clone(), assets.clone());
        let mut downloader = Downloader::for_tests(&assets, fake.clone());
        downloader.studio = Studio::Fake(Box::new(move |ids| {
            seen_calls.lock().unwrap().push(ids.to_vec());
            let mut reads = StudioReads::default();
            for id in ids {
                if id == "33" {
                    reads.errors.insert(id.clone(), "Studio (Test Place) could not read it: no permission to load asset".into());
                } else {
                    // What storeStudioImage writes: the PNG and its record with "source": "studio"
                    std::fs::create_dir_all(store.join("downloaded")).unwrap();
                    let file = store.join(format!("{id}.png"));
                    std::fs::write(&file, png()).unwrap();
                    std::fs::write(crate::resolve::record_file(&file), json!({"sha256": sha256(&png()), "size": png().len(), "source": "studio"}).to_string()).unwrap();
                    reads.stored.insert(id.clone());
                }
            }
            Ok(reads)
        }));
        let uris: Vec<String> = ["31", "32", "33", "31"].iter().map(|id| format!("rbxassetid://{id}")).collect();
        let results = downloader.resolve_all(&uris, false);
        assert_eq!(*calls.lock().unwrap(), [vec!["31".to_string(), "32".into(), "33".into()]], "the refused ids in one read");
        for id in ["31", "32"] {
            assert_eq!(results[&format!("rbxassetid://{id}")].as_ref().unwrap().file, assets.join(format!("{id}.png")));
        }
        let error = results["rbxassetid://33"].as_ref().unwrap_err();
        assert!(error.contains("Authentication required") && error.ends_with("; Studio (Test Place) could not read it: no permission to load asset"), "{error}");
        // Read once: cached afterwards; offline never asks Studio
        calls.lock().unwrap().clear();
        let cached = downloader.resolve_all(&["rbxassetid://31".into(), "rbxassetid://32".into()], false);
        assert!(cached.values().all(Result::is_ok));
        downloader.resolve_all(&["rbxassetid://34".into()], true);
        assert!(calls.lock().unwrap().is_empty(), "a cached Studio read and an offline render ask Studio nothing");
        // A model without a texture is not Studio's to read; a failed read keeps every error, with its reason
        downloader.studio = Studio::Fake(Box::new(|_| Err("cli/studio-images.mjs exited with 1".into())));
        let failed = downloader.resolve_all(&["rbxassetid://35".into()], false);
        assert!(failed["rbxassetid://35"].as_ref().unwrap_err().ends_with("; not read from Studio: cli/studio-images.mjs exited with 1"));
        // When it is enabled: a bridge, unless R_INTERFACE_STUDIO_IMAGES=0
        assert!(!studio_images_enabled(&env_of(&[])));
        assert!(studio_images_enabled(&env_of(&[("R_INTERFACE_STUDIO_MCP_URL", "http://127.0.0.1:58741")])));
        assert!(!studio_images_enabled(&env_of(&[("R_INTERFACE_STUDIO_MCP_URL", "http://127.0.0.1:58741"), ("R_INTERFACE_STUDIO_IMAGES", "0")])));
        assert!(studio_images_enabled(&env_of(&[("R_INTERFACE_STUDIO_MCP_PORT", "44755")])));
        assert!(!studio_images_enabled(&env_of(&[("R_INTERFACE_STUDIO_MCP_PORT", "0")])));
    }

    #[test]
    fn redirects_resolve_and_plain_http_is_refused() {
        assert_eq!(join_url("https://a.example/x/y?q", "/z"), "https://a.example/z");
        assert_eq!(join_url("https://a.example/x/y?q", "z"), "https://a.example/x/z");
        assert_eq!(join_url("https://a.example/x", "//b.example/c"), "https://b.example/c");
        assert_eq!(join_url("https://a.example/x", "https://c.example/"), "https://c.example/");
        let temp = Temp::new("redirects");
        let fake = Fake::new(|seen| match seen.url.as_str() {
            "https://cdn.example/1" => status(301, &[("location", "http://cdn.example/1")], ""),
            _ => ok(png()),
        });
        let downloader = Downloader::for_tests(&temp.0, fake.clone());
        let error = downloader.get("https://cdn.example/1", vec![("Cookie", "x".into())], 5, false).unwrap_err();
        assert!(error.message.contains("plain http"), "{}", error.message);
        assert_eq!(fake.urls(), ["https://cdn.example/1"]);
        assert!(downloader.get("http://cdn.example/2", Vec::new(), 5, false).is_err());
        assert_eq!(fake.urls().len(), 1, "a plain http URL is never requested");
    }

    /// One download per asset at a time: concurrent requests for the same id share it
    #[test]
    fn concurrent_requests_share_one_download() {
        let temp = Temp::new("in-flight");
        let assets = temp.0.join("assets");
        let fake = Fake::new(|seen| {
            if seen.url.contains("/v1/assetId/") {
                std::thread::sleep(Duration::from_millis(100));
                return ok(r#"{"location":"https://cdn.example/1"}"#);
            }
            ok(png())
        });
        let downloader = Downloader::for_tests(&assets, fake.clone());
        let uris: Vec<String> = vec!["rbxassetid://61".into(), "http://www.roblox.com/asset/?id=61".into(), "61".into()];
        let results = downloader.resolve_all(&uris, false);
        assert!(results.values().all(Result::is_ok));
        assert_eq!(fake.urls().iter().filter(|url| url.contains("/v1/assetId/61")).count(), 1);
    }
}
