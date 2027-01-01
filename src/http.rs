//! A tiny client on top of WinHTTP, the HTTP stack built into Windows.
//!
//! Updates and Meta use HTTPS. The Ollama client has a separate fixed loopback destination.
//! WinHTTP gives
//! us, for free: the system's TLS (kept up to date by Windows Update), the system/PAC
//! proxy configuration that corporate networks rely on, and the certificate store.
//!
//! Deliberately small and blocking: callers run it on a background thread.
//!
//! * External requests are HTTPS only, including every redirect hop (redirects are followed by hand so the
//!   rule can be enforced and so request headers aimed at one host, such as
//!   `If-None-Match` for the GitHub API, are not replayed to a CDN host).
//! * Timeouts: 15 s to resolve/connect, 60 s without data while receiving.
//! * Explicit Treogram user agent (GitHub rejects requests without one).

use std::ffi::c_void;
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR};

/// How long to wait for DNS and for the TCP/TLS connection.
const CONNECT_TIMEOUT_MS: i32 = 15_000;
/// How long to wait for the request to be sent.
const SEND_TIMEOUT_MS: i32 = 30_000;
/// How long a response may stall (no bytes at all) before we give up.
const RECEIVE_TIMEOUT_MS: i32 = 60_000;
/// GitHub asset downloads redirect once (github.com → *.githubusercontent.com); allow a few.
const MAX_REDIRECTS: usize = 5;
/// `WINHTTP_OPTION_REDIRECT_POLICY_NEVER`: we follow redirects ourselves (see module docs).
const REDIRECT_POLICY_NEVER: u32 = 0;
/// WinHTTP error codes that mean "the network is not reachable" rather than "the server
/// misbehaved": name not resolved, cannot connect, connection aborted/reset.
const OFFLINE_ERRORS: [u32; 4] = [
    ERROR_WINHTTP_NAME_NOT_RESOLVED,
    ERROR_WINHTTP_CANNOT_CONNECT,
    ERROR_WINHTTP_CONNECTION_ERROR,
    12031, // ERROR_WINHTTP_CONNECTION_RESET (not in every SDK header)
];

/// Why a request failed. The updater shows different, calmer UI for `Offline`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// DNS failed or the server could not be reached: most likely no internet.
    Offline,
    /// The server stopped answering.
    Timeout,
    /// The server answered with a non-success status (only returned by [`download`];
    /// [`get`] hands every status back to the caller).
    Status(u16, Vec<(String, String)>),
    /// Anything else (TLS failure, bad URL, disk full, too large, ...).
    Other(String),
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HttpError::Offline => write!(f, "no internet connection"),
            HttpError::Timeout => write!(f, "the server took too long to answer"),
            HttpError::Status(code, _) => write!(f, "the server answered with HTTP {code}"),
            HttpError::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for HttpError {}

/// A complete (buffered) response.
#[derive(Debug, Clone, Default)]
pub struct Response {
    pub status: u16,
    /// Every response header, names lower-cased. Use [`Response::header`] to look one up.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// Case-insensitive header lookup (`etag`, `x-ratelimit-remaining`, `retry-after`, ...).
    pub fn header(&self, name: &str) -> Option<&str> {
        header_in(&self.headers, name)
    }
}

/// Case-insensitive lookup in a lower-cased header list.
pub fn header_in<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// GET `url` and buffer a successful response's body (at most `limit` bytes).
///
/// Every HTTP status, including 304/403/429/5xx, comes back as `Ok` so the caller can
/// read rate-limit and caching headers; only transport problems are `Err`.
pub fn get(url: &str, headers: &[(&str, &str)], limit: usize) -> Result<Response, HttpError> {
    buffered(Request::send(url, headers)?, limit)
}

/// Never follow a redirect with a bearer token, even back to the same host.
pub fn instagram(path: &str, token: &str) -> Result<Response, HttpError> {
    let url = Url { host: "graph.instagram.com".into(), port: 443, path: path.into() };
    let auth = format!("Bearer {token}");
    buffered(Request::send_once(&url, &[("Authorization", &auth)], None, false)?, 512 * 1024)
}

/// No user-supplied destination, redirects, system proxy or credentials.
pub fn ollama(body: Option<&[u8]>) -> Result<Response, HttpError> {
    loopback_request(11434, body)
}

fn loopback_request(port: u16, body: Option<&[u8]>) -> Result<Response, HttpError> {
    let path = if body.is_some() { "/api/chat" } else { "/api/tags" };
    let url = Url { host: "127.0.0.1".into(), port, path: path.into() };
    buffered(Request::send_once(&url, &[("Content-Type", "application/json")], body, true)?, 1024 * 1024)
}

fn buffered(req: Request, limit: usize) -> Result<Response, HttpError> {
    let mut body = Vec::new();
    if (200..300).contains(&req.status) {
        req.read_body(|chunk| {
            if body.len() + chunk.len() > limit {
                return Err(HttpError::Other(format!("response larger than {limit} bytes")));
            }
            body.extend_from_slice(chunk);
            Ok(())
        })?;
    }
    Ok(Response { status: req.status, headers: req.headers, body })
}

/// Download `url` to `dest`, streaming to `<dest>.part` and renaming it into place only
/// once complete, so `dest` never exists half-written. At most `limit` bytes are
/// accepted. `on_progress(done, total)` is called after every chunk (`total` comes from
/// Content-Length when the server sends it). Returns the number of bytes written.
///
/// Non-2xx statuses are `Err(HttpError::Status)`. On any error the `.part` file is removed.
pub fn download(
    url: &str,
    headers: &[(&str, &str)],
    dest: &Path,
    limit: u64,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, HttpError> {
    let part = part_path(dest);
    let result = (|| {
        let req = Request::send(url, headers)?;
        if !(200..300).contains(&req.status) {
            return Err(HttpError::Status(req.status, req.headers));
        }
        let total = header_in(&req.headers, "content-length").and_then(|v| v.trim().parse::<u64>().ok());
        if total.is_some_and(|t| t > limit) {
            return Err(HttpError::Other(format!("download larger than {limit} bytes")));
        }
        let file = std::fs::File::create(&part).map_err(|e| io_error("create", &part, e))?;
        let mut out = std::io::BufWriter::with_capacity(256 * 1024, file);
        let mut done = 0u64;
        req.read_body(|chunk| {
            done += chunk.len() as u64;
            if done > limit {
                return Err(HttpError::Other(format!("download larger than {limit} bytes")));
            }
            out.write_all(chunk).map_err(|e| io_error("write", &part, e))?;
            on_progress(done, total);
            Ok(())
        })?;
        if total.is_some_and(|t| t != done) {
            return Err(HttpError::Other(format!("download ended early ({done} of {} bytes)", total.unwrap_or(0))));
        }
        let file = out.into_inner().map_err(|e| io_error("write", &part, e.into_error()))?;
        file.sync_all().map_err(|e| io_error("flush", &part, e))?;
        drop(file);
        // std::fs::rename replaces an existing destination on Windows (MOVEFILE_REPLACE_EXISTING).
        std::fs::rename(&part, dest).map_err(|e| io_error("rename", dest, e))?;
        Ok(done)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// `<dest>.part`, next to the destination so the final rename never crosses volumes.
fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

fn io_error(what: &str, path: &Path, e: std::io::Error) -> HttpError {
    HttpError::Other(format!("could not {what} {}: {e}", path.display()))
}

// ───────────────────────────── URL handling ─────────────────────────────

/// The parts of an `https://` URL that WinHTTP wants separately.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Url {
    host: String,
    port: u16,
    /// Path plus query, always starting with `/`. The fragment is dropped.
    path: String,
}

impl Url {
    /// Parses an absolute URL. Anything that is not `https://` is refused: the updater
    /// must never fetch release data over plain HTTP.
    fn parse(url: &str) -> Result<Url, HttpError> {
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.get(..8).filter(|p| p.eq_ignore_ascii_case("https://")).map(|_| &url[8..]))
            .ok_or_else(|| HttpError::Other(format!("refusing non-HTTPS URL: {url}")))?;
        let (authority, path) = match rest.find(['/', '?', '#']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let path = path.split('#').next().unwrap_or("/");
        let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        if authority.contains('@') {
            return Err(HttpError::Other("URLs with credentials are not supported".into()));
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
                let port = p.parse::<u16>().map_err(|_| HttpError::Other(format!("bad port in URL: {url}")))?;
                (h, port)
            }
            _ => (authority, INTERNET_DEFAULT_HTTPS_PORT),
        };
        if host.is_empty() || path.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(HttpError::Other(format!("bad URL: {url}")));
        }
        Ok(Url { host: host.to_string(), port, path })
    }

    /// Resolves a `Location` header against this URL (absolute or root-relative).
    fn join(&self, location: &str) -> Result<Url, HttpError> {
        let location = location.trim();
        if location.starts_with("//") {
            Url::parse(&format!("https:{location}"))
        } else if location.starts_with('/') {
            Url::parse(&format!("https://{}:{}{location}", self.host, self.port))
        } else {
            Url::parse(location)
        }
    }
}

// ───────────────────────────── WinHTTP plumbing ─────────────────────────────

/// Owns a WinHTTP handle (session, connection or request) and closes it on drop.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// Turns the thread's last WinHTTP error into an [`HttpError`].
fn last_error(context: &str) -> HttpError {
    map_error(&windows::core::Error::from_thread(), context)
}

fn map_error(e: &windows::core::Error, context: &str) -> HttpError {
    // WinHTTP errors arrive as HRESULT_FROM_WIN32(code) = 0x8007xxxx.
    let hr = e.code().0 as u32;
    let code = if hr & 0xFFFF_0000 == 0x8007_0000 { hr & 0xFFFF } else { hr };
    if OFFLINE_ERRORS.contains(&code) {
        HttpError::Offline
    } else if code == ERROR_WINHTTP_TIMEOUT {
        HttpError::Timeout
    } else if code == ERROR_WINHTTP_SECURE_FAILURE {
        HttpError::Other(format!("{context}: secure connection failed (TLS/certificate error)"))
    } else {
        HttpError::Other(format!("{context}: {} (WinHTTP {code})", e.message()))
    }
}

/// A sent request whose status and headers have been received; the body is still unread.
struct Request {
    // Field order matters: handles are dropped request → connection → session.
    request: Handle,
    _connection: Handle,
    _session: Handle,
    status: u16,
    headers: Vec<(String, String)>,
}

impl Request {
    /// Sends a GET, following up to [`MAX_REDIRECTS`] HTTPS redirects. Caller headers
    /// are only sent to the original host.
    fn send(url: &str, headers: &[(&str, &str)]) -> Result<Request, HttpError> {
        let first = Url::parse(url)?;
        let mut target = first.clone();
        for _ in 0..=MAX_REDIRECTS {
            let same_host = target.host.eq_ignore_ascii_case(&first.host);
            let req = Request::send_once(&target, if same_host { headers } else { &[] }, None, false)?;
            if matches!(req.status, 301 | 302 | 303 | 307 | 308) {
                let location = header_in(&req.headers, "location")
                    .ok_or_else(|| HttpError::Other(format!("redirect without a Location from {}", target.host)))?;
                target = target.join(location)?;
                continue;
            }
            return Ok(req);
        }
        Err(HttpError::Other("too many redirects".into()))
    }

    fn send_once(url: &Url, headers: &[(&str, &str)], body: Option<&[u8]>, local: bool) -> Result<Request, HttpError> {
        if local && url.host != "127.0.0.1" {
            return Err(HttpError::Other("invalid local endpoint".into()));
        }
        let session = open_session(local, url.host == "graph.instagram.com")?;
        unsafe {
            let connection = Handle(WinHttpConnect(session.0, &HSTRING::from(url.host.as_str()), url.port, 0));
            if connection.0.is_null() {
                return Err(last_error("connect"));
            }
            let request = Handle(WinHttpOpenRequest(
                connection.0,
                &HSTRING::from(if body.is_some() { "POST" } else { "GET" }),
                &HSTRING::from(url.path.as_str()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                if local { WINHTTP_OPEN_REQUEST_FLAGS(0) } else { WINHTTP_FLAG_SECURE },
            ));
            if request.0.is_null() {
                return Err(last_error("open request"));
            }
            let policy = REDIRECT_POLICY_NEVER.to_ne_bytes();
            WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy))
                .map_err(|e| map_error(&e, "set redirect policy"))?;

            let mut extra = String::new();
            for (name, value) in headers {
                // Header injection guard: names/values come from our own code, but be strict.
                if name.contains([':', '\r', '\n']) || value.contains(['\r', '\n']) {
                    return Err(HttpError::Other(format!("invalid header {name}")));
                }
                extra.push_str(&format!("{name}: {value}\r\n"));
            }
            let extra: Vec<u16> = extra.encode_utf16().collect();
            let len = body.map_or(0, |b| b.len() as u32);
            WinHttpSendRequest(request.0, (!extra.is_empty()).then_some(&extra[..]), body.map(|b| b.as_ptr().cast()), len, len, 0)
                .map_err(|e| map_error(&e, "send request"))?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|e| map_error(&e, "receive response"))?;

            let status = query_status(&request)?;
            let headers = query_headers(&request);
            Ok(Request { request, _connection: connection, _session: session, status, headers })
        }
    }

    /// Streams the body to `sink` in chunks until the server is done.
    fn read_body(&self, mut sink: impl FnMut(&[u8]) -> Result<(), HttpError>) -> Result<(), HttpError> {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            unsafe {
                WinHttpReadData(self.request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read)
                    .map_err(|e| map_error(&e, "read response"))?;
            }
            if read == 0 {
                return Ok(());
            }
            sink(&buf[..read as usize])?;
        }
    }
}

/// A fresh WinHTTP session with our User-Agent, the system proxy and our timeouts.
/// (A session per request keeps this code simple; the updater makes a handful of
/// requests a day, so connection reuse would buy nothing.)
fn open_session(local: bool, meta: bool) -> Result<Handle, HttpError> {
    let product = if local || meta { "Treogram" } else { "Treogram-Updater" };
    let agent = HSTRING::from(format!("{product}/{}", env!("CARGO_PKG_VERSION")));
    unsafe {
        // AUTOMATIC_PROXY (Windows 8.1+) honours WPAD/PAC scripts and the user's proxy
        // settings; DEFAULT_PROXY (the `netsh winhttp` setting) is the fallback.
        let access = if local { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY };
        let mut session = Handle(WinHttpOpen(&agent, access, PCWSTR::null(), PCWSTR::null(), 0));
        if !local && session.0.is_null() {
            session = Handle(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        }
        if session.0.is_null() {
            return Err(last_error("start WinHTTP"));
        }
        WinHttpSetTimeouts(session.0, CONNECT_TIMEOUT_MS, CONNECT_TIMEOUT_MS, SEND_TIMEOUT_MS, RECEIVE_TIMEOUT_MS)
            .map_err(|e| map_error(&e, "set timeouts"))?;
        if local {
            return Ok(session);
        }
        // Ask for TLS 1.2 + 1.3; Windows builds whose WinHTTP has no TLS 1.3 refuse that
        // combination, so fall back to 1.2 alone (GitHub requires at least 1.2).
        let both = (WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3).to_ne_bytes();
        if WinHttpSetOption(Some(session.0), WINHTTP_OPTION_SECURE_PROTOCOLS, Some(&both)).is_err() {
            let tls12 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2.to_ne_bytes();
            let _ = WinHttpSetOption(Some(session.0), WINHTTP_OPTION_SECURE_PROTOCOLS, Some(&tls12));
        }
        Ok(session)
    }
}

fn query_status(request: &Handle) -> Result<u16, HttpError> {
    let mut status = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|e| map_error(&e, "read status"))?;
    }
    Ok(status as u16)
}

/// All response headers as (lower-case name, value). Empty on failure: headers are a
/// convenience here, the status code is what matters.
fn query_headers(request: &Handle) -> Vec<(String, String)> {
    unsafe {
        // First call with no buffer just reports the size needed (in bytes).
        let mut size = 0u32;
        let _ = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_RAW_HEADERS_CRLF,
            PCWSTR::null(),
            None,
            &mut size,
            std::ptr::null_mut(),
        );
        if size == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_RAW_HEADERS_CRLF,
            PCWSTR::null(),
            Some(buf.as_mut_ptr().cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .is_err()
        {
            return Vec::new();
        }
        buf.truncate(size as usize / 2);
        parse_headers(&String::from_utf16_lossy(&buf))
    }
}

/// Parses a raw header block ("HTTP/1.1 200 OK\r\nName: value\r\n...").
fn parse_headers(raw: &str) -> Vec<(String, String)> {
    raw.lines()
        .skip(1) // status line
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ollama_loopback_sends_json_and_does_not_follow_redirects() {
        use std::io::{BufRead, BufReader, Read};
        use std::net::TcpListener;
        use std::time::Duration;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let payload = br#"{"model":"fixture","stream":false}"#;
        let peer = std::thread::spawn(move || {
            for method in ["GET /api/tags", "POST /api/chat"] {
                let (mut stream, _) = server.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&stream);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
                }
                assert!(headers.starts_with(method));
                assert!(!headers.to_lowercase().contains("authorization:"));
                if method.starts_with("POST") {
                    let mut body = vec![0; payload.len()];
                    reader.read_exact(&mut body).unwrap();
                    assert_eq!(&body[..], payload);
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
                } else {
                    stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                }
            }
        });
        assert_eq!(loopback_request(port, None).unwrap().status, 302);
        assert_eq!(loopback_request(port, Some(payload)).unwrap().body, b"{}");
        peer.join().unwrap();
    }

    #[test]
    fn parses_https_urls() {
        let u = Url::parse("https://api.github.com/repos/treojan/Treogram/releases?per_page=20").unwrap();
        assert_eq!(u.host, "api.github.com");
        assert_eq!(u.port, 443);
        assert_eq!(u.path, "/repos/treojan/Treogram/releases?per_page=20");
        let u = Url::parse("https://example.com:8443").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("example.com", 8443, "/"));
        let u = Url::parse("https://example.com/a#frag").unwrap();
        assert_eq!(u.path, "/a");
    }

    #[test]
    fn refuses_plain_http_and_junk() {
        assert!(Url::parse("http://example.com/").is_err());
        assert!(Url::parse("ftp://example.com/").is_err());
        assert!(Url::parse("https://user:pw@example.com/").is_err());
        assert!(Url::parse("https:///nohost").is_err());
        assert!(Url::parse("https://example.com/a b").is_err());
    }

    #[test]
    fn joins_redirects() {
        let base = Url::parse("https://github.com/treojan/Treogram/releases/download/v1.0.0/a.exe").unwrap();
        let abs = base.join("https://objects.githubusercontent.com/x?sig=1").unwrap();
        assert_eq!(abs.host, "objects.githubusercontent.com");
        assert_eq!(abs.path, "/x?sig=1");
        let rel = base.join("/other").unwrap();
        assert_eq!((rel.host.as_str(), rel.path.as_str()), ("github.com", "/other"));
        assert!(base.join("http://evil.example/").is_err(), "HTTPS → HTTP downgrade must be refused");
    }

    #[test]
    fn header_lookup_is_case_insensitive() {
        let h = parse_headers("HTTP/1.1 403 Forbidden\r\nX-RateLimit-Remaining: 0\r\nETag: W/\"abc\"\r\nRetry-After: 60\r\n\r\n");
        let r = Response { status: 403, headers: h, body: vec![] };
        assert_eq!(r.header("x-ratelimit-remaining"), Some("0"));
        assert_eq!(r.header("ETAG"), Some("W/\"abc\""));
        assert_eq!(r.header("retry-after"), Some("60"));
        assert_eq!(r.header("missing"), None);
    }

    // Live tests: `cargo test -p treogram -- --ignored` (need the internet).

    #[test]
    #[ignore = "needs the internet"]
    fn live_github_api() {
        let r = get(
            "https://api.github.com/repos/treojan/Treogram/releases?per_page=1",
            &[("Accept", "application/vnd.github+json"), ("X-GitHub-Api-Version", "2022-11-28")],
            1 << 20,
        )
        .unwrap();
        assert!(matches!(r.status, 200 | 403 | 404 | 429), "status {}", r.status);
        assert!(r.header("X-RateLimit-Limit").is_some(), "headers: {:?}", r.headers);
    }

    #[test]
    #[ignore = "needs the internet"]
    fn live_download_follows_github_redirect() {
        // A tiny, long-lived release asset of another project; github.com redirects it to
        // a *.githubusercontent.com host, like Treogram's own assets.
        let url = "https://github.com/BurntSushi/ripgrep/releases/download/14.1.0/ripgrep-14.1.0-x86_64-pc-windows-msvc.zip.sha256";
        let dest = std::env::temp_dir().join(format!("treogram-http-test-{}.txt", std::process::id()));
        let mut calls = 0;
        let n = download(url, &[], &dest, 1 << 20, |_, _| calls += 1).unwrap();
        let text = std::fs::read_to_string(&dest).unwrap();
        let _ = std::fs::remove_file(&dest);
        assert!(n > 64 && calls > 0 && text.contains("ripgrep"), "{n} {text}");
        assert!(!part_path(&dest).exists());
        let small = download(url, &[], &dest, 10, |_, _| {});
        assert!(matches!(small, Err(HttpError::Other(_))) && !dest.exists() && !part_path(&dest).exists());
    }

    #[test]
    #[ignore = "needs a DNS server"]
    fn unknown_host_is_offline() {
        assert_eq!(get("https://treogram-does-not-exist.invalid/", &[], 1024).unwrap_err(), HttpError::Offline);
    }

    #[test]
    fn part_file_sits_next_to_destination() {
        assert_eq!(part_path(Path::new(r"C:\x\treogram.exe")), PathBuf::from(r"C:\x\treogram.exe.part"));
    }
}
