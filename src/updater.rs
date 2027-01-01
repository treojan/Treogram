//! Automatic updates from GitHub Releases (`treojan/Treogram`).
//!
//! The flow, and why each step exists:
//!
//! 1. **Check** — list the repo's releases through the GitHub API. The answer is cached
//!    with its ETag so repeat checks are `304 Not Modified`, which GitHub does not count
//!    against the 60-requests-per-hour limit for unauthenticated clients. Rate limits and
//!    offline PCs are reported calmly (`rateLimited` / `offline`) instead of as errors.
//! 2. **Verify** — every release carries `update-manifest.json` and a raw Ed25519
//!    signature of its exact bytes. The public key is compiled into this binary, so even
//!    someone who takes over the GitHub repo (or the CDN, or the network) cannot ship an
//!    update without the private key, which never touches the repo. The manifest pins the
//!    exe's SHA-256 and size; the exe is downloaded, hashed, checked to be a PE image and
//!    run once with `--treogram-self-test` before it is accepted.
//! 3. **Stage** — the verified exe waits in `%LOCALAPPDATA%\Treogram\updates\staged\`.
//! 4. **Install** — Windows lets a running exe be *renamed* (not overwritten), so
//!    `Treogram.exe` becomes `Treogram.exe.old` and the staged copy takes its place. On
//!    any failure the rename is undone, so the app is never left without an exe.
//! 5. **Health & rollback** — `pending.json` counts launches of the new version until
//!    the hub calls [`mark_healthy`]. A version that dies before that on three launches
//!    in a row is rolled back automatically and never offered again. The user can also
//!    roll back by hand while `Treogram.exe.old` exists.
//!
//! Nothing here ever downloads from a branch or runs anything that is not a signed,
//! hash-checked release asset.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ed25519_dalek::{Signature, VerifyingKey};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::http::{self, HttpError};

pub const REPO: &str = "treojan/Treogram";

/// The release list (newest first). 20 is plenty to find the newest stable and beta.
const RELEASES_URL: &str = "https://api.github.com/repos/treojan/Treogram/releases?per_page=20";
/// Release assets must live under this prefix; anything else in the API answer is ignored.
const DOWNLOAD_PREFIX: &str = "https://github.com/treojan/Treogram/releases/download/";
const EXE_ASSET: &str = "treogram-x64.exe";
const MANIFEST_ASSET: &str = "update-manifest.json";
const SIG_ASSET: &str = "update-manifest.json.sig";

/// Ed25519 public key of the release signing key (raw 32 bytes). The private half lives
/// in `%USERPROFILE%\.treogram-signing\release-key.pem` and the `TREOGRAM_SIGNING_KEY`
/// GitHub secret, never in this repository. See docs/RELEASING.md.
const PUBLIC_KEY: [u8; 32] = hex32("6a3edf433bd8554ac1541aec6213317a4e0440332992dbdb84636357a9a73865");

/// Automatic checks happen at most this often; manual checks always go through.
const AUTO_CHECK_INTERVAL_MS: u64 = 6 * 60 * 60 * 1000;
/// Sanity bounds for the exe size declared in the manifest.
const MIN_EXE_SIZE: u64 = 1024;
const MAX_EXE_SIZE: u64 = 200 * 1024 * 1024;
const RELEASES_LIMIT: usize = 4 * 1024 * 1024;
const MANIFEST_LIMIT: usize = 64 * 1024;
const SIG_LIMIT: usize = 1024;
/// Progress callbacks are throttled to about five per second.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
const SELF_TEST_TIMEOUT: Duration = Duration::from_secs(15);
/// A new version may fail to reach [`mark_healthy`] this many times before it is rolled back.
const MAX_LAUNCH_ATTEMPTS: u32 = 2;
/// How long a relaunched copy waits for the process that started it to exit.
const PARENT_WAIT_MS: u32 = 20_000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Treogram";

/// Internal command line flags. `--updated` / `--rolled-back` are left for the hub to
/// notice (e.g. to show a toast); the others are consumed here.
const SELF_TEST_ARG: &str = "--treogram-self-test";
const WAIT_ARG: &str = "--treogram-wait=";
pub const UPDATED_ARG: &str = "--updated";
pub const ROLLED_BACK_ARG: &str = "--rolled-back";

// Files in the updates folder.
const CACHE_FILE: &str = "releases.json";
const STATE_FILE: &str = "state.json";
const STAGED_FILE: &str = "staged.json";
const PENDING_FILE: &str = "pending.json";
const PREVIOUS_FILE: &str = "previous.json";
const BAD_FILE: &str = "bad-versions.json";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// What the UI shows. `state` is one of
/// idle | checking | upToDate | available | downloading | ready | error | offline | rateLimited | disabled.
///
/// Serialized in camelCase (`lastCheck`, `canRollback`) to match the settings page's
/// `update` object in docs/v2-spec.md.
#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: String,
    /// Newest version found ("" if none).
    pub version: String,
    /// Release notes (markdown) of that version.
    pub notes: String,
    /// RFC 3339 publish time of that version.
    pub published: String,
    /// html_url of the release.
    pub url: String,
    /// 0..1 while downloading.
    pub progress: f64,
    pub error: String,
    /// Unix ms of the last successful contact with GitHub.
    pub last_check: u64,
    pub can_rollback: bool,
    /// The version a rollback would restore.
    pub previous: String,
}

// ───────────────────────────── command line & startup ─────────────────────────────

/// Call first thing in `main()`. Handles `--treogram-self-test`, which the updater runs
/// on a freshly downloaded exe to prove it starts on this PC: print a line and exit 0
/// without opening any window. Returns true if the process must exit now.
pub fn handle_cli() -> bool {
    if std::env::args_os().skip(1).any(|a| a == SELF_TEST_ARG) {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{}", self_test_line(current_version()));
        let _ = out.flush();
        return true;
    }
    false
}

fn self_test_line(version: &str) -> String {
    format!("treogram-self-test ok {version}")
}

pub enum Startup {
    Continue,
    Exit,
}

/// Call with the single-instance lock held, before any window is created. It:
/// * counts launches of a just-installed version and rolls back one that keeps dying
///   before [`mark_healthy`];
/// * installs an update that was downloaded and verified earlier.
///
/// Returns `Exit` when it started another copy of Treogram; `main` must then return.
pub fn on_startup(auto_update: bool, channel: &str, skipped: &str) -> Startup {
    let Ok(exe) = std::env::current_exe() else { return Startup::Continue };
    if is_dev_build(&exe) {
        return Startup::Continue;
    }
    let store = Store::default_location();
    let current = running_version();

    if let Some(mut pending) = store.read_json::<Pending>(PENDING_FILE)
        && path_matches(Path::new(&pending.exe), &exe)
    {
        if Version::parse(&pending.to).as_ref() == Some(&current) {
            pending.attempts += 1;
            if pending.attempts > MAX_LAUNCH_ATTEMPTS {
                // It kept crashing before the UI came up: go back to what worked.
                match rollback_files(&store, &exe, &pending.from, &pending.to) {
                    Ok(()) => {
                        if relaunch(&exe, ROLLED_BACK_ARG).is_ok() {
                            return Startup::Exit;
                        }
                        // The old version is back on disk; the next start uses it.
                    }
                    Err(_) => store.remove(PENDING_FILE),
                }
            } else {
                let _ = store.write_json(PENDING_FILE, &pending);
            }
        } else {
            // Something else (the installer, a manual copy) changed the exe since.
            store.remove(PENDING_FILE);
        }
    }

    cleanup_leftovers(&store, &exe);

    if auto_update && let Ok(Some(_)) = install_staged(&store, channel, skipped, true) {
        return Startup::Exit;
    }
    Startup::Continue
}

/// The hub calls this ~30 s after start once the UI is up: the running version works,
/// so it no longer counts as "pending". `Treogram.exe.old` stays for manual rollback.
pub fn mark_healthy() {
    let Ok(exe) = std::env::current_exe() else { return };
    let store = Store::default_location();
    if let Some(p) = store.read_json::<Pending>(PENDING_FILE)
        && Version::parse(&p.to).as_ref() == Some(&running_version())
        && path_matches(Path::new(&p.exe), &exe)
    {
        if store.write_json(PREVIOUS_FILE, &Previous { version: p.from, path: sibling(&exe, ".old").display().to_string() }).is_ok() {
            store.remove(PENDING_FILE);
        }
    }
}

// ───────────────────────────── the Updater ─────────────────────────────

/// Background update checker/downloader. Cheap to clone (an `Arc` inside).
#[derive(Clone)]
pub struct Updater {
    inner: Arc<Inner>,
}

struct Inner {
    status: Mutex<Status>,
    /// Set while a check, download, install or rollback runs; they never overlap.
    busy: AtomicBool,
    on_status: Box<dyn Fn(Status) + Send + Sync>,
    /// Release notes by version, from the last release list we saw.
    notes: Mutex<HashMap<String, String>>,
    last_request: Mutex<Option<(String, String, bool)>>,
    store: Store,
}

/// Clears the busy flag when dropped, whatever path the work took.
struct Busy(Arc<Inner>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::SeqCst);
    }
}

/// Why a check or download stopped.
enum Fail {
    Offline,
    RateLimited(u64),
    Incompatible(String),
    Error(String),
}

impl Fail {
    fn from_http(e: HttpError, what: &str) -> Fail {
        match e {
            HttpError::Offline => Fail::Offline,
            HttpError::Timeout => Fail::Error(format!("{what}: GitHub took too long to answer. Try again later.")),
            HttpError::Status(code, headers) => Fail::from_status(code, &headers, what),
            HttpError::Other(msg) => Fail::Error(format!("{what}: {msg}.")),
        }
    }

    fn from_status(code: u16, headers: &[(String, String)], what: &str) -> Fail {
        if let Some(until) = rate_limit_until(code, headers, now_secs()) {
            Fail::RateLimited(until)
        } else {
            Fail::Error(format!("{what}: GitHub answered with HTTP {code}."))
        }
    }
}

impl From<String> for Fail {
    fn from(msg: String) -> Fail {
        Fail::Error(msg)
    }
}

impl Updater {
    /// `on_status` is called (from a background thread) on every status change.
    pub fn new(channel: &str, skipped: &str, on_status: impl Fn(Status) + Send + Sync + 'static) -> Self {
        let store = Store::default_location();
        let mut status = Status { state: "idle".into(), ..Status::default() };
        let saved = store.read_json::<CheckState>(STATE_FILE).unwrap_or_default();
        status.last_check = saved.last_check;
        if saved.rate_limited_until > now_secs() {
            status.state = "rateLimited".into();
            status.error = rate_limit_message(saved.rate_limited_until);
        }
        if let Some(staged) = valid_staged(&store, channel, skipped) {
            status.state = "ready".into();
            status.version = staged.version;
            status.notes = staged.notes;
            status.published = staged.published;
            status.url = staged.url;
            status.progress = 1.0;
        }
        fill_rollback(&store, &mut status);
        Updater {
            inner: Arc::new(Inner {
                status: Mutex::new(status),
                busy: AtomicBool::new(false),
                on_status: Box::new(on_status),
                notes: Mutex::new(HashMap::new()),
                last_request: Mutex::new(None),
                store,
            }),
        }
    }

    pub fn status(&self) -> Status {
        self.inner.status.lock().unwrap().clone()
    }

    /// Checks for an update on a background thread (never blocks). `channel` is
    /// "stable" or "beta"; `skipped` is a version the user chose to skip ("" for none).
    /// With `auto_download` a found update is downloaded and verified right away (state
    /// `ready`); without it the state stops at `available` — call again with
    /// `auto_download: true, manual: true` when the user clicks "Download".
    /// Non-`manual` checks are skipped if the last one was under 6 hours ago (the cached
    /// release list is still evaluated, without network). Ignored while another check,
    /// download or install is running.
    pub fn check(&self, channel: &str, skipped: &str, auto_download: bool, manual: bool) {
        let Some(busy) = self.inner.try_busy() else { return };
        let (channel, skipped) = (channel.to_string(), skipped.to_string());
        let _ = std::thread::Builder::new().name("treogram-updater".into()).spawn(move || {
            let inner = busy.0.clone();
            inner.run_check(&channel, &skipped, auto_download, manual);
            drop(busy);
        });
    }

    /// Installs the downloaded update and starts it. On `Ok` the caller must exit
    /// promptly (the new process waits up to 20 s for this one to go away).
    pub fn install_now(&self, channel: &str, skipped: &str) -> Result<(), String> {
        let Some(_busy) = self.inner.try_busy() else {
            return Err("An update check or download is still running. Try again in a moment.".into());
        };
        match install_staged(&self.inner.store, channel, skipped, true) {
            Ok(Some(_)) => Ok(()),
            Ok(None) => {
                self.inner.refresh_after_install_failure(channel, skipped);
                Err("No downloaded update is ready to install.".into())
            }
            Err(e) => {
                self.inner.set(|s| {
                    s.state = "error".into();
                    s.error = e.clone();
                });
                Err(e)
            }
        }
    }

    /// For "install when I quit": swaps the binaries without starting anything.
    /// Returns true if an update was installed (it runs on the next start).
    pub fn install_on_exit(&self, channel: &str, skipped: &str) -> bool {
        let Some(_busy) = self.inner.try_busy() else { return false };
        matches!(install_staged(&self.inner.store, channel, skipped, false), Ok(Some(_)))
    }

    /// Restores the previous version and starts it. On `Ok` the caller must exit.
    /// The version rolled back from is not offered again (newer releases still are).
    pub fn rollback(&self) -> Result<(), String> {
        let Some(_busy) = self.inner.try_busy() else {
            return Err("An update check or download is still running. Try again in a moment.".into());
        };
        let result = (|| {
            let store = &self.inner.store;
            let exe = std::env::current_exe().map_err(|e| format!("Couldn't find Treogram's own exe: {e}"))?;
            refuse_dev_build(&exe)?;
            let prev = store
                .read_json::<Previous>(PREVIOUS_FILE)
                .filter(|p| previous_matches(p, &exe))
                .ok_or("There is no previous version to go back to.")?;
            rollback_files(store, &exe, &prev.version, current_version())?;
            relaunch(&exe, ROLLED_BACK_ARG).map_err(|e| {
                format!("Treogram {} was restored but couldn't be started ({e}). Start Treogram again.", prev.version)
            })
        })();
        if let Err(e) = &result {
            self.inner.set(|s| {
                s.state = "error".into();
                s.error = e.clone();
            });
        }
        result
    }

    /// Release notes (markdown) for `version`, from the last release list seen.
    pub fn notes_for(&self, version: &str) -> Option<String> {
        let key = Version::parse(version)?.to_string();
        if self.inner.notes.lock().unwrap().is_empty()
            && let Some(cache) = self.inner.store.read_json::<ReleaseCache>(CACHE_FILE)
            && let Ok(releases) = serde_json::from_str::<Vec<GhRelease>>(&cache.body)
        {
            self.inner.remember_notes(&releases);
        }
        self.inner.notes.lock().unwrap().get(&key).cloned()
    }
}

impl Inner {
    fn try_busy(self: &Arc<Self>) -> Option<Busy> {
        (!self.busy.swap(true, Ordering::SeqCst)).then(|| Busy(self.clone()))
    }

    /// Changes the status and tells the UI (outside the lock, so the callback may call
    /// [`Updater::status`]).
    fn set(&self, change: impl FnOnce(&mut Status)) {
        let snapshot = {
            let mut s = self.status.lock().unwrap();
            change(&mut s);
            s.clone()
        };
        (self.on_status)(snapshot);
    }

    fn fail(&self, fail: Fail) {
        self.set(|s| {
            s.progress = 0.0;
            match fail {
                Fail::Offline => {
                    s.state = "offline".into();
                    s.error.clear();
                }
                Fail::RateLimited(until) => {
                    s.state = "rateLimited".into();
                    s.error = rate_limit_message(until);
                }
                Fail::Error(msg) | Fail::Incompatible(msg) => {
                    s.state = "error".into();
                    s.error = msg;
                }
            }
        });
    }

    /// A check couldn't reach GitHub. If an update is already downloaded and verified,
    /// keep offering it ("ready") rather than replacing that with the failure.
    fn check_failed(&self, fail: Fail, channel: &str, skipped: &str) {
        if let Fail::RateLimited(until) = fail {
            let mut saved = self.store.read_json::<CheckState>(STATE_FILE).unwrap_or_default();
            if saved.rate_limited_until != until {
                saved.rate_limited_until = until;
                let _ = self.store.write_json(STATE_FILE, &saved);
            }
        }
        let Some(staged) = valid_staged(&self.store, channel, skipped) else { return self.fail(fail) };
        self.set(|s| {
            s.state = "ready".into();
            s.version = staged.version;
            s.notes = staged.notes;
            s.published = staged.published;
            s.url = staged.url;
            s.progress = 1.0;
            s.error.clear();
        });
    }

    fn refresh_after_install_failure(&self, channel: &str, skipped: &str) {
        let staged = valid_staged(&self.store, channel, skipped);
        self.set(|s| {
            if staged.is_none() && s.state == "ready" {
                s.state = "idle".into();
            }
            fill_rollback(&self.store, s);
        });
    }

    fn remember_notes(&self, releases: &[GhRelease]) {
        let mut notes = self.notes.lock().unwrap();
        notes.clear();
        for r in releases {
            if let Some(v) = Version::parse(&r.tag_name) {
                notes.insert(v.to_string(), r.body.clone().unwrap_or_default());
            }
        }
    }

    fn run_check(&self, channel: &str, skipped: &str, auto_download: bool, manual: bool) {
        let mut saved = self.store.read_json::<CheckState>(STATE_FILE).unwrap_or_default();
        if saved.rate_limited_until > now_secs() {
            return self.check_failed(Fail::RateLimited(saved.rate_limited_until), channel, skipped);
        }
        let now = now_ms();
        let throttled = !manual && saved.last_check != 0 && saved.last_check <= now && now - saved.last_check < AUTO_CHECK_INTERVAL_MS;

        let request = (channel.to_string(), skipped.to_string(), auto_download);
        {
            let mut last = self.last_request.lock().unwrap();
            if throttled && last.as_ref() == Some(&request) {
                return;
            }
            *last = Some(request);
        }
        let body = if throttled {
            // Too soon to ask GitHub again, but the cached list still tells us whether
            // something newer exists (e.g. after a restart, or a changed channel), and
            // lets an interrupted download resume once per session.
            match self.store.read_json::<ReleaseCache>(CACHE_FILE) {
                Some(cache) => cache.body,
                None => return,
            }
        } else {
            self.set(|s| {
                s.state = "checking".into();
                s.error.clear();
            });
            match self.fetch_releases(&mut saved) {
                Ok(body) => body,
                Err(f) => return self.check_failed(f, channel, skipped),
            }
        };

        let releases: Vec<GhRelease> = match serde_json::from_str(&body) {
            Ok(r) => r,
            Err(_) => return self.fail(Fail::Error("GitHub sent a release list Treogram couldn't read.".into())),
        };
        self.remember_notes(&releases);
        let bad = bad_versions(&self.store);
        let candidates = release_candidates(&releases, &running_version(), channel, skipped, &bad);
        let staged = valid_staged(&self.store, channel, skipped);

        if candidates.is_empty() {
            if self.store.file(STAGED_FILE).exists() {
                discard_staged(&self.store); // skipped, marked bad, or channel changed
            }
            return self.set(|s| {
                *s = Status { state: "upToDate".into(), last_check: saved.last_check, ..Status::default() };
                fill_rollback(&self.store, s);
            });
        }

        let mut incompatible = None;
        for c in candidates {
            let show = |s: &mut Status, state: &str, progress: f64| {
                s.state = state.into();
                s.version = c.version.to_string();
                s.notes = c.notes.clone();
                s.published = c.published.clone();
                s.url = c.url.clone();
                s.progress = progress;
                s.error.clear();
                s.last_check = saved.last_check;
            };
            if staged.as_ref().is_some_and(|st| Version::parse(&st.version).as_ref() == Some(&c.version)) {
                return self.set(|s| show(s, "ready", 1.0));
            }
            self.set(|s| show(s, "available", 0.0));
            if !auto_download {
                return;
            }
            match self.download_and_stage(&c) {
                Ok(()) => return self.set(|s| show(s, "ready", 1.0)),
                Err(Fail::Incompatible(why)) => { incompatible.get_or_insert(why); }
                Err(f) => return self.check_failed(f, channel, skipped),
            }
        }
        if let Some(why) = incompatible {
            self.fail(Fail::Incompatible(why));
        }
    }

    /// GET the release list, using and refreshing the ETag cache.
    fn fetch_releases(&self, saved: &mut CheckState) -> Result<String, Fail> {
        let cache = self.store.read_json::<ReleaseCache>(CACHE_FILE).filter(|c| !c.etag.is_empty());
        let mut headers = vec![("Accept", "application/vnd.github+json"), ("X-GitHub-Api-Version", "2022-11-28")];
        if let Some(c) = &cache {
            headers.push(("If-None-Match", c.etag.as_str()));
        }
        let resp = http::get(RELEASES_URL, &headers, RELEASES_LIMIT)
            .map_err(|e| Fail::from_http(e, "Couldn't check for updates"))?;
        let body = match resp.status {
            304 => cache.map(|c| c.body).ok_or_else(|| Fail::Error("GitHub's answer didn't match the local cache.".into()))?,
            200 => {
                let etag = resp.header("etag").unwrap_or_default().to_string();
                let body = String::from_utf8(resp.body)
                    .map_err(|_| Fail::Error("GitHub sent a release list Treogram couldn't read.".into()))?;
                let _ = self.store.write_json(CACHE_FILE, &ReleaseCache { etag, body: body.clone() });
                body
            }
            404 => return Err(Fail::Error(format!("Couldn't check for updates: GitHub doesn't know the {REPO} repository (HTTP 404)."))),
            status => return Err(Fail::from_status(status, &resp.headers, "Couldn't check for updates")),
        };
        saved.last_check = now_ms();
        saved.rate_limited_until = 0;
        let _ = self.store.write_json(STATE_FILE, saved);
        Ok(body)
    }

    /// Manifest → signature → exe → hash → PE → self-test → staged. Every failure
    /// removes what was downloaded.
    fn download_and_stage(&self, c: &Candidate) -> Result<(), Fail> {
        let manifest_bytes = fetch_asset(&c.manifest_url, MANIFEST_ASSET, MANIFEST_LIMIT)?;
        let sig = fetch_asset(&c.sig_url, SIG_ASSET, SIG_LIMIT)?;
        let manifest = verify_manifest(&manifest_bytes, &sig, &PUBLIC_KEY)?;
        check_manifest(&manifest, &c.version, None)?;
        if let Some(build) = windows_build() {
            check_windows_build(&manifest, &c.version, build).map_err(Fail::Incompatible)?;
        }

        let dir = self.store.download_dir();
        let _ = std::fs::remove_dir_all(&dir); // leftovers from an interrupted download
        std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        let file = dir.join(format!("treogram-{}.exe", c.version));

        self.set(|s| {
            s.state = "downloading".into();
            s.progress = 0.0;
        });
        let mut last = Instant::now();
        let size = manifest.size;
        let result = http::download(&c.exe_url, &[("Accept", "application/octet-stream")], &file, size, |done, _| {
            if last.elapsed() >= PROGRESS_EVERY {
                last = Instant::now();
                self.set(|s| s.progress = (done as f64 / size as f64).clamp(0.0, 1.0));
            }
        });
        let verified = result
            .map_err(|e| Fail::from_http(e, &format!("Couldn't download Treogram {}", c.version)))
            .and_then(|_| {
                self.set(|s| s.progress = 1.0);
                verify_file(&file, manifest.size, &manifest.sha256)?;
                if !is_pe_x64(&file) {
                    return Err(Fail::Error("The downloaded update is not a Windows program; it was deleted.".into()));
                }
                self_test(&file, &c.version.to_string())?;
                Ok(())
            });
        if let Err(f) = verified {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(f);
        }

        // Accepted: move it into staged\ (same volume, so a rename).
        let staged_dir = self.store.staged_dir();
        let previous = self.store.read_json::<Staged>(STAGED_FILE).and_then(|st| Version::parse(&st.version));
        let target = self.store.staged_exe(&c.version);
        let moved = std::fs::create_dir_all(&staged_dir).and_then(|_| std::fs::rename(&file, &target));
        let _ = std::fs::remove_dir_all(&dir);
        moved.map_err(|e| format!("Couldn't keep the downloaded update in {}: {e}", staged_dir.display()))?;
        let staged = Staged {
            version: c.version.to_string(),
            prerelease: c.prerelease,
            manifest: manifest_bytes,
            signature: sig,
            notes: c.notes.clone(),
            published: c.published.clone(),
            url: c.url.clone(),
        };
        if let Err(e) = self.store.write_json(STAGED_FILE, &staged) {
            let _ = std::fs::remove_file(&target);
            return Err(Fail::Error(e));
        }
        if let Some(previous) = previous.filter(|previous| previous != &c.version) {
            let _ = std::fs::remove_file(self.store.staged_exe(&previous));
        }
        Ok(())
    }
}

/// Small release asset (manifest, signature) into memory.
fn fetch_asset(url: &str, name: &str, limit: usize) -> Result<Vec<u8>, Fail> {
    let what = format!("Couldn't download {name}");
    let resp = http::get(url, &[("Accept", "application/octet-stream")], limit).map_err(|e| Fail::from_http(e, &what))?;
    if resp.status != 200 {
        return Err(Fail::from_status(resp.status, &resp.headers, &what));
    }
    Ok(resp.body)
}

// ───────────────────────────── versions ─────────────────────────────

/// A semantic version (`1.2.3`, `v1.2.3-beta.4`; build metadata after `+` is ignored).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    /// Pre-release identifiers; empty for a release.
    pre: Vec<Ident>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Ident {
    // Declared first so numeric identifiers sort before alphanumeric ones (semver §11.4.3).
    Num(u64),
    Text(String),
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let valid_identifier = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let s = if let Some((core, metadata)) = s.split_once('+') {
            if !metadata.split('.').all(valid_identifier) {
                return None;
            }
            core
        } else {
            s
        };
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let number = |p: &str| -> Option<u64> {
            let ok = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0'));
            if ok { p.parse().ok() } else { None }
        };
        let mut parts = core.split('.');
        let major = number(parts.next()?)?;
        let minor = number(parts.next()?)?;
        let patch = number(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => p
                .split('.')
                .map(|id| {
                    if !valid_identifier(id) {
                        None
                    } else if id.bytes().all(|b| b.is_ascii_digit()) {
                        number(id).map(Ident::Num)
                    } else {
                        Some(Ident::Text(id.to_string()))
                    }
                })
                .collect::<Option<Vec<_>>>()?,
        };
        Some(Version { major, minor, patch, pre })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Equal,
                (true, false) => Greater, // 1.0.0 > 1.0.0-beta.1
                (false, true) => Less,
                // Identifier by identifier; a shorter list that is a prefix sorts first.
                (false, false) => self.pre.cmp(&other.pre),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (i, id) in self.pre.iter().enumerate() {
            f.write_str(if i == 0 { "-" } else { "." })?;
            match id {
                Ident::Num(n) => write!(f, "{n}")?,
                Ident::Text(t) => f.write_str(t)?,
            }
        }
        Ok(())
    }
}

fn running_version() -> Version {
    Version::parse(current_version()).expect("CARGO_PKG_VERSION is a semantic version")
}

// ───────────────────────────── release selection ─────────────────────────────

/// The fields we use from GitHub's release objects.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct GhRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    published_at: Option<String>,
    html_url: String,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// A release we would update to.
#[derive(Debug, Clone)]
struct Candidate {
    version: Version,
    prerelease: bool,
    notes: String,
    published: String,
    url: String,
    exe_url: String,
    manifest_url: String,
    sig_url: String,
}

/// Returns eligible releases newest first so a Windows-incompatible release can be skipped.
fn release_candidates(releases: &[GhRelease], current: &Version, channel: &str, skipped: &str, bad: &[String]) -> Vec<Candidate> {
    let skipped = Version::parse(skipped);
    let bad: Vec<Version> = bad.iter().filter_map(|b| Version::parse(b)).collect();
    let asset = |r: &GhRelease, name: &str| {
        let expected = format!("{DOWNLOAD_PREFIX}{}/{name}", r.tag_name);
        r.assets
            .iter()
            .find(|a| a.name == name && a.browser_download_url == expected)
            .map(|a| a.browser_download_url.clone())
    };
    let mut candidates = releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = Version::parse(&r.tag_name)?;
            if channel != "beta" && (r.prerelease || version.is_prerelease()) {
                return None;
            }
            if version <= *current || skipped.as_ref() == Some(&version) || bad.contains(&version) {
                return None;
            }
            Some(Candidate {
                exe_url: asset(r, EXE_ASSET)?,
                manifest_url: asset(r, MANIFEST_ASSET)?,
                sig_url: asset(r, SIG_ASSET)?,
                notes: r.body.clone().unwrap_or_default(),
                published: r.published_at.clone().unwrap_or_default(),
                url: r.html_url.clone(),
                version,
                prerelease: r.prerelease,
            })
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| b.version.cmp(&a.version));
    candidates
}

// ───────────────────────────── verification ─────────────────────────────

/// `update-manifest.json`, signed by the release workflow.
#[derive(Deserialize, Debug, Clone)]
struct Manifest {
    version: String,
    exe: String,
    sha256: String,
    size: u64,
    min_windows_build: u32,
    #[serde(default)]
    #[allow(dead_code)] // informational; kept so the struct documents the format
    published: String,
}

/// Checks the Ed25519 signature over the *exact* manifest bytes, then parses them.
/// `sig` is normally the raw 64 bytes `openssl pkeyutl -sign -rawin` writes; base64 or
/// hex text is accepted too, in case a release is ever signed by other tooling.
fn verify_manifest(manifest: &[u8], sig: &[u8], public_key: &[u8; 32]) -> Result<Manifest, String> {
    let sig = decode_signature(sig).ok_or("The update's signature file is malformed.")?;
    let key = VerifyingKey::from_bytes(public_key).map_err(|_| "The built-in update key is invalid.")?;
    key.verify_strict(manifest, &Signature::from_bytes(&sig))
        .map_err(|_| "The update's signature doesn't match. It was not installed.".to_string())?;
    serde_json::from_slice(manifest).map_err(|e| format!("The update manifest couldn't be read: {e}"))
}

fn decode_signature(sig: &[u8]) -> Option<[u8; 64]> {
    if sig.len() == 64 {
        return sig.try_into().ok();
    }
    let text = std::str::from_utf8(sig).ok()?.trim();
    let bytes = if text.len() == 128 {
        from_hex(text)?
    } else {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(text).ok()?
    };
    bytes.try_into().ok()
}

/// The signed manifest must describe this release and suit this PC.
fn check_manifest(m: &Manifest, release: &Version, windows_build: Option<u32>) -> Result<(), String> {
    if Version::parse(&m.version).as_ref() != Some(release) {
        return Err(format!("The update manifest is for version {}, not {release}.", m.version));
    }
    if m.exe != EXE_ASSET {
        return Err(format!("The update manifest names an unexpected file ({}).", m.exe));
    }
    if m.sha256.len() != 64 || from_hex(&m.sha256).is_none() {
        return Err("The update manifest has an invalid checksum.".into());
    }
    if !(MIN_EXE_SIZE..=MAX_EXE_SIZE).contains(&m.size) {
        return Err(format!("The update manifest has an implausible size ({} bytes).", m.size));
    }
    if let Some(build) = windows_build {
        check_windows_build(m, release, build)?;
    }
    Ok(())
}

fn check_windows_build(m: &Manifest, release: &Version, build: u32) -> Result<(), String> {
    if m.min_windows_build > build {
        return Err(format!(
            "Treogram {release} needs Windows build {} or newer; this PC has build {build}.",
            m.min_windows_build
        ));
    }
    Ok(())
}

/// Size and SHA-256 of a file on disk must match what the manifest promised.
fn verify_file(path: &Path, size: u64, sha256: &str) -> Result<(), String> {
    let len = std::fs::metadata(path).map(|m| m.len()).map_err(|e| format!("Couldn't read the download: {e}"))?;
    if len != size {
        return Err(format!("The download has the wrong size ({len} bytes, expected {size}). It was deleted."));
    }
    let actual = sha256_file(path).map_err(|e| format!("Couldn't read the download: {e}"))?;
    if !actual.eq_ignore_ascii_case(sha256) {
        return Err("The download's checksum doesn't match the signed manifest. It was deleted.".into());
    }
    Ok(())
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(to_hex(&hasher.finalize()))
}

/// An x64 PE image: "MZ" header pointing at a "PE\0\0" header for machine AMD64.
fn is_pe_x64(path: &Path) -> bool {
    let mut head = Vec::with_capacity(4096);
    if std::fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head)).is_err() {
        return false;
    }
    is_pe_x64_bytes(&head)
}

fn is_pe_x64_bytes(head: &[u8]) -> bool {
    if head.len() < 0x40 || &head[..2] != b"MZ" {
        return false;
    }
    let pe = u32::from_le_bytes([head[0x3C], head[0x3D], head[0x3E], head[0x3F]]) as usize;
    head.len() >= pe + 6 && &head[pe..pe + 4] == b"PE\0\0" && u16::from_le_bytes([head[pe + 4], head[pe + 5]]) == 0x8664
}

/// Runs the new exe with `--treogram-self-test` (no window) and requires it to exit 0
/// within 15 s and report the version it claims to be.
fn self_test(exe: &Path, version: &str) -> Result<(), String> {
    let fail = |why: String| format!("The downloaded update didn't pass its self-test ({why}). It was deleted.");
    let mut child = Command::new(exe)
        .arg(SELF_TEST_ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| fail(format!("couldn't start it: {e}")))?;
    let deadline = Instant::now() + SELF_TEST_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(fail("it didn't finish in 15 seconds".into()));
            }
            Err(e) => return Err(fail(e.to_string())),
        }
    };
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    if !status.success() {
        return Err(fail(format!("exit code {}", status.code().unwrap_or(-1))));
    }
    if out.trim() != self_test_line(version) {
        return Err(fail(format!("it reported {:?}", out.trim())));
    }
    Ok(())
}

/// The CurrentBuild of this Windows (e.g. 26200), if readable.
fn windows_build() -> Option<u32> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .ok()?;
    key.get_value::<String, _>("CurrentBuild").ok()?.trim().parse().ok()
}

// ───────────────────────────── rate limits ─────────────────────────────

/// When a 403/429 is GitHub's rate limit, the unix time (seconds) we may ask again.
/// `retry-after` (secondary limits) wins; otherwise `x-ratelimit-remaining: 0` with
/// `x-ratelimit-reset`. A bare 429 means one minute. Capped at a day in case of nonsense.
fn rate_limit_until(status: u16, headers: &[(String, String)], now: u64) -> Option<u64> {
    if status != 403 && status != 429 {
        return None;
    }
    let header = |name: &str| http::header_in(headers, name).map(str::trim);
    let until = if let Some(secs) = header("retry-after").and_then(|v| v.parse::<u64>().ok()) {
        now.saturating_add(secs.max(1))
    } else if header("x-ratelimit-remaining") == Some("0") {
        header("x-ratelimit-reset").and_then(|v| v.parse::<u64>().ok()).unwrap_or(now + 3600).max(now + 1)
    } else if status == 429 {
        now + 60
    } else {
        return None;
    };
    Some(until.min(now + 24 * 3600))
}

fn rate_limit_message(until: u64) -> String {
    let minutes = until.saturating_sub(now_secs()).div_ceil(60).max(1);
    let when = if minutes == 1 { "a minute".to_string() } else { format!("{minutes} minutes") };
    format!("GitHub's limit for update checks was reached. Treogram can check again in about {when}.")
}

// ───────────────────────────── install / rollback ─────────────────────────────

/// Swaps the staged update in for the running exe. `Ok(None)` when nothing valid is
/// staged; `Ok(Some(version))` when installed (and started, if `relaunch`).
fn install_staged(store: &Store, channel: &str, skipped: &str, relaunch_after: bool) -> Result<Option<Version>, String> {
    let Some((staged, version)) = eligible_staged(store, channel, skipped) else { return Ok(None) };
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't find Treogram's own exe: {e}"))?;
    refuse_dev_build(&exe)?;
    let file = store.staged_exe(&version);
    let manifest = match staged.verified_manifest(&version).and_then(|m| {
        verify_file(&file, m.size, &m.sha256)?;
        Ok(m)
    }) {
        Ok(manifest) => manifest,
        Err(e) => {
            discard_staged(store);
            return Err(format!("The downloaded update could not be verified again and was removed. {e}"));
        }
    };

    // Save recovery information before moving either executable.
    let from = current_version().to_string();
    store.write_json(
        PENDING_FILE,
        &Pending { from: from.clone(), to: version.to_string(), attempts: 0, exe: exe.display().to_string() },
    )?;
    if let Err(e) = swap_in(&exe, &file, manifest.size, &manifest.sha256) {
        store.remove(PENDING_FILE);
        return Err(e);
    }
    let _ = store.write_json(PREVIOUS_FILE, &Previous { version: from, path: sibling(&exe, ".old").display().to_string() });
    set_registry_version(&exe, &version.to_string());
    discard_staged(store);

    if relaunch_after {
        relaunch(&exe, UPDATED_ARG).map_err(|e| {
            format!("Treogram {version} was installed but couldn't be started ({e}). Start Treogram again to use it.")
        })?;
    }
    Ok(Some(version))
}

/// Prepare the verified copy on the installation volume before moving the running exe.
fn swap_in(exe: &Path, new_exe: &Path, size: u64, sha256: &str) -> Result<(), String> {
    let prepared = sibling(exe, ".new");
    let _ = std::fs::remove_file(&prepared);
    let ready = (|| {
        let mut source = std::fs::File::open(new_exe)?;
        let mut dest = std::fs::File::create_new(&prepared)?;
        std::io::copy(&mut source, &mut dest)?;
        dest.sync_all()
    })()
    .map_err(|e| format!("Couldn't prepare the update ({e}); nothing was changed."))
    .and_then(|()| verify_file(&prepared, size, sha256));
    let result = ready.and_then(|()| replace_executable(exe, &prepared));
    if result.is_err() {
        let _ = std::fs::remove_file(&prepared);
    }
    result
}

fn replace_executable(exe: &Path, prepared: &Path) -> Result<(), String> {
    let old = sibling(exe, ".old");
    if old.exists() {
        std::fs::remove_file(&old).map_err(|e| format!("Couldn't remove {} ({e}). Is the folder read-only?", old.display()))?;
    }
    std::fs::rename(exe, &old).map_err(|e| format!("Couldn't replace {} ({e}). Is the folder read-only?", exe.display()))?;
    if let Err(e) = std::fs::rename(prepared, exe) {
        return Err(match std::fs::rename(&old, exe) {
            Ok(()) => format!("Couldn't write the new version ({e}); nothing was changed."),
            Err(e2) => format!(
                "Couldn't move the new version into place ({e}) or restore the old one ({e2}). \
                 Rename {} back to {} or reinstall Treogram.",
                old.display(),
                exe.display()
            ),
        });
    }
    Ok(())
}

/// `exe` → `exe.bad`, `exe.old` → `exe`; records `bad_version` so it is never offered
/// again and points the uninstall entry back at `to_version`.
fn rollback_files(store: &Store, exe: &Path, to_version: &str, bad_version: &str) -> Result<(), String> {
    swap_back(exe)?;
    add_bad_version(store, bad_version);
    store.remove(PENDING_FILE);
    store.remove(PREVIOUS_FILE);
    discard_staged(store);
    set_registry_version(exe, to_version);
    Ok(())
}

fn swap_back(exe: &Path) -> Result<(), String> {
    let old = sibling(exe, ".old");
    let bad = sibling(exe, ".bad");
    if !old.is_file() {
        return Err("The previous version is no longer on disk.".into());
    }
    if bad.exists() {
        std::fs::remove_file(&bad).map_err(|e| format!("Couldn't remove {} ({e}).", bad.display()))?;
    }
    std::fs::rename(exe, &bad).map_err(|e| format!("Couldn't move {} aside ({e}). Is the folder read-only?", exe.display()))?;
    if let Err(e) = std::fs::rename(&old, exe) {
        let _ = std::fs::rename(&bad, exe);
        return Err(format!("Couldn't restore the previous version ({e}); nothing was changed."));
    }
    Ok(())
}

/// Starts `exe` again with the same user arguments plus `flag`, and tells it to wait
/// for this process to exit first (so single-instance checks don't see us).
fn relaunch(exe: &Path, flag: &str) -> std::io::Result<()> {
    let args: Vec<OsString> = std::env::args_os().skip(1).filter(|a| !is_internal_arg(a)).collect();
    Command::new(exe)
        .args(args)
        .arg(flag)
        .arg(format!("{WAIT_ARG}{}", std::process::id()))
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .spawn()
        .map(|_| ())
}

fn is_internal_arg(a: &std::ffi::OsStr) -> bool {
    let a = a.to_string_lossy();
    a == UPDATED_ARG || a == ROLLED_BACK_ARG || a == SELF_TEST_ARG || a.starts_with(WAIT_ARG)
}

/// Blocks (up to 20 s) until the process named by `--treogram-wait=<pid>` has exited.
pub fn wait_for_previous_process() {
    let pid = std::env::args_os().skip(1).find_map(|a| a.to_str()?.strip_prefix(WAIT_ARG)?.parse::<u32>().ok());
    let Some(pid) = pid else { return };
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, PARENT_WAIT_MS);
            let _ = CloseHandle(handle);
        }
    }
}

/// Clears temporary files left by an interrupted download or install.
fn cleanup_leftovers(store: &Store, exe: &Path) {
    let _ = std::fs::remove_file(sibling(exe, ".bad"));
    let _ = std::fs::remove_file(sibling(exe, ".new"));
    let _ = std::fs::remove_dir_all(store.download_dir());
}

/// `C:\...\Treogram.exe` + ".old" → `C:\...\Treogram.exe.old`.
fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    exe.with_file_name(name)
}

/// A `cargo build` output (`...\target\debug|release|dist\`). Such builds never replace
/// themselves: an update would silently swap a developer's binary for a release.
fn is_dev_build(exe: &Path) -> bool {
    let parts: Vec<String> = exe.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    parts.windows(2).any(|w| w[0] == "target" && matches!(w[1].as_str(), "debug" | "release" | "dist"))
}

fn refuse_dev_build(exe: &Path) -> Result<(), String> {
    if is_dev_build(exe) {
        return Err(format!(
            "This is a development build ({}); updates are only installed into an installed copy of Treogram.",
            exe.display()
        ));
    }
    Ok(())
}

/// Keeps "Apps & features" showing the right version, but only for the copy the
/// installer registered (not a portable or dev copy elsewhere).
fn set_registry_version(exe: &Path, version: &str) {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(UNINSTALL_KEY, KEY_READ | KEY_SET_VALUE) else {
        return;
    };
    let location: String = key.get_value("InstallLocation").unwrap_or_default();
    if let Some(dir) = exe.parent()
        && path_matches(Path::new(&location), dir)
    {
        let _ = key.set_value("DisplayVersion", &version);
    }
}

fn path_matches(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
    };
    !a.as_os_str().is_empty() && norm(a) == norm(b)
}

// ───────────────────────────── persisted state ─────────────────────────────

/// `%LOCALAPPDATA%\Treogram\updates` (shared by all profiles).
#[derive(Clone)]
struct Store {
    dir: PathBuf,
}

impl Store {
    fn default_location() -> Store {
        Store { dir: dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Treogram").join("updates") }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn staged_dir(&self) -> PathBuf {
        self.dir.join("staged")
    }

    fn staged_exe(&self, version: &Version) -> PathBuf {
        self.staged_dir().join(format!("treogram-{version}.exe"))
    }

    fn download_dir(&self) -> PathBuf {
        self.dir.join("download")
    }

    fn read_json<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        serde_json::from_slice(&std::fs::read(self.file(name)).ok()?).ok()
    }

    /// Writes via a temp file + rename, so a crash never leaves half a JSON file.
    fn write_json<T: Serialize>(&self, name: &str, value: &T) -> Result<(), String> {
        let path = self.file(name);
        let tmp = self.file(&format!("{name}.tmp"));
        let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.dir)
            .and_then(|_| std::fs::write(&tmp, bytes))
            .and_then(|_| std::fs::rename(&tmp, &path))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("Couldn't save {}: {e}", path.display())
            })
    }

    fn remove(&self, name: &str) {
        let _ = std::fs::remove_file(self.file(name));
    }
}

/// `state.json`: when we last reached GitHub, and when we may again after a rate limit.
#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
struct CheckState {
    /// Unix ms.
    last_check: u64,
    /// Unix seconds; 0 when not limited.
    rate_limited_until: u64,
}

/// `releases.json`: the last release list and its ETag (for `If-None-Match`).
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct ReleaseCache {
    etag: String,
    body: String,
}

/// `staged.json`: a downloaded, verified update waiting to be installed.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
struct Staged {
    version: String,
    prerelease: bool,
    manifest: Vec<u8>,
    signature: Vec<u8>,
    notes: String,
    published: String,
    url: String,
}

impl Staged {
    fn verified_manifest(&self, version: &Version) -> Result<Manifest, String> {
        if self.manifest.len() > MANIFEST_LIMIT || self.signature.len() > SIG_LIMIT {
            return Err("The cached update manifest or signature is too large.".into());
        }
        let manifest = verify_manifest(&self.manifest, &self.signature, &PUBLIC_KEY)?;
        check_manifest(&manifest, version, windows_build())?;
        Ok(manifest)
    }
}

/// `pending.json`: an installed update that hasn't proven itself yet.
#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
struct Pending {
    from: String,
    to: String,
    attempts: u32,
    exe: String,
}

/// `previous.json`: what a manual rollback would restore.
#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
struct Previous {
    version: String,
    path: String,
}

fn previous_matches(previous: &Previous, exe: &Path) -> bool {
    let backup = sibling(exe, ".old");
    Version::parse(&previous.version).is_some_and(|v| v != running_version())
        && backup.is_file()
        && path_matches(Path::new(&previous.path), &backup)
}

fn eligible_staged(store: &Store, channel: &str, skipped: &str) -> Option<(Staged, Version)> {
    let staged = store.read_json::<Staged>(STAGED_FILE)?;
    let version = Version::parse(&staged.version)?;
    let bad = bad_versions(store);
    let ok = version > running_version()
        && (channel == "beta" || !(staged.prerelease || version.is_prerelease()))
        && Version::parse(skipped).as_ref() != Some(&version)
        && !bad.iter().any(|b| Version::parse(b).as_ref() == Some(&version))
        && store.staged_exe(&version).is_file();
    ok.then_some((staged, version))
}

fn valid_staged(store: &Store, channel: &str, skipped: &str) -> Option<Staged> {
    let (staged, version) = eligible_staged(store, channel, skipped)?;
    staged.verified_manifest(&version).ok()?;
    Some(staged)
}

fn discard_staged(store: &Store) {
    store.remove(STAGED_FILE);
    let _ = std::fs::remove_dir_all(store.staged_dir());
}

fn bad_versions(store: &Store) -> Vec<String> {
    store.read_json::<Vec<String>>(BAD_FILE).unwrap_or_default()
}

fn add_bad_version(store: &Store, version: &str) {
    let mut bad = bad_versions(store);
    if !bad.iter().any(|b| b == version) {
        bad.push(version.to_string());
        let _ = store.write_json(BAD_FILE, &bad);
    }
}

fn fill_rollback(store: &Store, status: &mut Status) {
    let previous = std::env::current_exe().ok().and_then(|exe| {
        let prev = store.read_json::<Previous>(PREVIOUS_FILE)?;
        (previous_matches(&prev, &exe) && !is_dev_build(&exe)).then_some(prev.version)
    });
    status.can_rollback = previous.is_some();
    status.previous = previous.unwrap_or_default();
}

// ───────────────────────────── small helpers ─────────────────────────────

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn now_secs() -> u64 {
    now_ms() / 1000
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Compile-time hex decoding for the embedded public key (a typo fails the build).
const fn hex32(s: &str) -> [u8; 32] {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => panic!("invalid hex digit"),
        }
    }
    let b = s.as_bytes();
    assert!(b.len() == 64, "expected 64 hex digits");
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (nibble(b[2 * i]) << 4) | nibble(b[2 * i + 1]);
        i += 1;
    }
    out
}

// ───────────────────────────── tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("{s} should parse"))
    }

    /// A scratch folder for one test, removed first so reruns start clean.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("treogram-updater-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // ── versions

    #[test]
    fn parses_tags() {
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("v0.3.0-beta.2").to_string(), "0.3.0-beta.2");
        assert_eq!(v("1.0.0+build.7").to_string(), "1.0.0");
        assert!(v("1.0.0-rc.1").is_prerelease());
        assert!(!v("1.0.0").is_prerelease());
        for bad in ["", "v", "1", "1.2", "1.2.3.4", "01.2.3", "1.2.x", "1.2.3-", "1.2.3-beta..1", "1.2.3-bé", "latest"] {
            assert!(Version::parse(bad).is_none(), "{bad:?} must not parse");
        }
        assert!(Version::parse(current_version()).is_some(), "Cargo version must be semver");
    }

    #[test]
    fn orders_like_semver() {
        // The example chain from semver.org §11, plus numeric-vs-lexical cases.
        let sorted = [
            "0.9.9", "1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2", "1.0.0-beta.11",
            "1.0.0-rc.1", "1.0.0", "1.0.1", "1.2.0", "1.10.0", "2.0.0-beta.1", "2.0.0",
        ];
        for pair in sorted.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        assert!(v("1.0.0-beta.10") > v("1.0.0-beta.9"), "numeric identifiers compare as numbers");
        assert_eq!(v("v1.0.0").cmp(&v("1.0.0")), std::cmp::Ordering::Equal);
    }

    // ── release selection

    const FEED: &str = r#"[
      {"tag_name":"v0.5.0","draft":true,"prerelease":false,"body":"draft","html_url":"https://github.com/treojan/Treogram/releases/tag/v0.5.0",
       "assets":[{"name":"treogram-x64.exe","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.5.0/treogram-x64.exe"},
                 {"name":"update-manifest.json","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.5.0/update-manifest.json"},
                 {"name":"update-manifest.json.sig","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.5.0/update-manifest.json.sig"}]},
      {"tag_name":"v0.4.0-beta.2","draft":false,"prerelease":true,"body":"beta notes","published_at":"2026-12-05T10:00:00Z","html_url":"https://github.com/treojan/Treogram/releases/tag/v0.4.0-beta.2",
       "assets":[{"name":"treogram-x64.exe","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.4.0-beta.2/treogram-x64.exe"},
                 {"name":"update-manifest.json","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.4.0-beta.2/update-manifest.json"},
                 {"name":"update-manifest.json.sig","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.4.0-beta.2/update-manifest.json.sig"}]},
      {"tag_name":"v0.3.1","draft":false,"prerelease":false,"body":"no signature","html_url":"https://github.com/treojan/Treogram/releases/tag/v0.3.1",
       "assets":[{"name":"treogram-x64.exe","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.3.1/treogram-x64.exe"},
                 {"name":"update-manifest.json","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.3.1/update-manifest.json"}]},
      {"tag_name":"v0.3.0","draft":false,"prerelease":false,"body":"stable notes","published_at":"2026-12-01T10:00:00Z","html_url":"https://github.com/treojan/Treogram/releases/tag/v0.3.0",
       "assets":[{"name":"Treogram-Setup.exe","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.3.0/Treogram-Setup.exe"},
                 {"name":"treogram-x64.exe","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.3.0/treogram-x64.exe"},
                 {"name":"update-manifest.json","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.3.0/update-manifest.json"},
                 {"name":"update-manifest.json.sig","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.3.0/update-manifest.json.sig"}]},
      {"tag_name":"v0.2.5","draft":false,"prerelease":false,"body":"elsewhere","html_url":"https://github.com/treojan/Treogram/releases/tag/v0.2.5",
       "assets":[{"name":"treogram-x64.exe","browser_download_url":"https://evil.example/treogram-x64.exe"},
                 {"name":"update-manifest.json","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.2.5/update-manifest.json"},
                 {"name":"update-manifest.json.sig","browser_download_url":"https://github.com/treojan/Treogram/releases/download/v0.2.5/update-manifest.json.sig"}]},
      {"tag_name":"nightly","draft":false,"prerelease":true,"assets":[]},
      {"tag_name":"v0.1.0","draft":false,"prerelease":false,"body":"old","assets":[]}
    ]"#;

    fn pick(current: &str, channel: &str, skipped: &str, bad: &[&str]) -> Option<String> {
        let releases: Vec<GhRelease> = serde_json::from_str(FEED).unwrap();
        let bad: Vec<String> = bad.iter().map(|s| s.to_string()).collect();
        release_candidates(&releases, &v(current), channel, skipped, &bad).first().map(|c| c.version.to_string())
    }

    #[test]
    fn stable_channel_ignores_prereleases_drafts_and_incomplete_releases() {
        assert_eq!(pick("0.2.0", "stable", "", &[]).as_deref(), Some("0.3.0"));
        let releases: Vec<GhRelease> = serde_json::from_str(FEED).unwrap();
        let candidates = release_candidates(&releases, &v("0.2.0"), "stable", "", &[]);
        let c = &candidates[0];
        assert_eq!(c.notes, "stable notes");
        assert_eq!(c.published, "2026-12-01T10:00:00Z");
        assert!(c.exe_url.ends_with("/v0.3.0/treogram-x64.exe"));
        assert!(c.sig_url.ends_with("/v0.3.0/update-manifest.json.sig"));
    }

    #[test]
    fn beta_channel_takes_prereleases() {
        assert_eq!(pick("0.2.0", "beta", "", &[]).as_deref(), Some("0.4.0-beta.2"));
        assert_eq!(pick("0.4.0-beta.1", "beta", "", &[]).as_deref(), Some("0.4.0-beta.2"));
        assert_eq!(pick("0.4.0-beta.2", "beta", "", &[]), None);
    }

    #[test]
    fn skipped_bad_and_current_versions_are_not_offered() {
        assert_eq!(pick("0.2.0", "stable", "0.3.0", &[]), None, "0.3.1 lacks a signature, 0.2.5 points elsewhere");
        assert_eq!(pick("0.2.0", "stable", "v0.3.0", &[]), None, "skip matches with or without v");
        assert_eq!(pick("0.2.0", "stable", "", &["0.3.0"]), None);
        assert_eq!(pick("0.2.0", "beta", "", &["0.4.0-beta.2"]).as_deref(), Some("0.3.0"));
        assert_eq!(pick("0.3.0", "stable", "", &[]), None);
        assert_eq!(pick("9.0.0", "beta", "", &[]), None);
    }

    /// An updater whose files live in a temp folder; records every state it reports.
    fn offline_inner(name: &str) -> (Arc<Inner>, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let inner = Arc::new(Inner {
            status: Mutex::new(Status { state: "idle".into(), ..Status::default() }),
            busy: AtomicBool::new(false),
            on_status: Box::new(move |s: Status| log.lock().unwrap().push(s.state)),
            notes: Mutex::new(HashMap::new()),
            last_request: Mutex::new(None),
            store: Store { dir: temp_dir(name) },
        });
        (inner, seen)
    }

    #[test]
    fn throttled_automatic_check_uses_the_cache_without_network() {
        let (inner, seen) = offline_inner("throttle");
        let store = &inner.store;
        let next_major = running_version().major + 1;
        let stable = format!("{next_major}.3.0");
        let beta = format!("{next_major}.4.0-beta.2");
        let feed = FEED.replace("0.3.0", &stable).replace("0.4.0-beta.2", &beta);
        store.write_json(STATE_FILE, &CheckState { last_check: now_ms(), rate_limited_until: 0 }).unwrap();
        store.write_json(CACHE_FILE, &ReleaseCache { etag: "\"abc\"".into(), body: feed }).unwrap();

        inner.run_check("stable", "", false, false);
        let st = inner.status.lock().unwrap().clone();
        assert_eq!((st.state.as_str(), st.version.as_str(), st.notes.as_str()), ("available", stable.as_str(), "stable notes"));
        assert_eq!(*seen.lock().unwrap(), vec!["available"], "no 'checking': GitHub was not contacted");
        assert_eq!(Updater { inner: inner.clone() }.notes_for(&beta).as_deref(), Some("beta notes"));

        inner.run_check("stable", "", false, false);
        assert_eq!(seen.lock().unwrap().len(), 1, "a second throttled check in the same session does nothing");

        inner.run_check("beta", "", false, false);
        assert_eq!(inner.status.lock().unwrap().version, beta, "a channel change reapplies the cached releases");
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn rate_limit_is_respected_before_any_request() {
        let (inner, seen) = offline_inner("ratelimit");
        let until = now_secs() + 600;
        inner.store.write_json(STATE_FILE, &CheckState { last_check: 0, rate_limited_until: until }).unwrap();
        inner.run_check("stable", "", true, true); // even a manual check waits
        let st = inner.status.lock().unwrap().clone();
        assert_eq!(st.state, "rateLimited");
        assert!(st.error.contains("10 minutes"), "{}", st.error);
        assert_eq!(*seen.lock().unwrap(), vec!["rateLimited"]);
        let _ = std::fs::remove_dir_all(&inner.store.dir);
    }

    // ── signatures

    fn manifest_json(version: &str, size: u64) -> Vec<u8> {
        format!(
            r#"{{"version":"{version}","exe":"treogram-x64.exe","sha256":"{}","size":{size},"min_windows_build":17763,"published":"2026-12-01T00:00:00Z"}}"#,
            "ab".repeat(32)
        )
        .into_bytes()
    }

    fn test_key() -> SigningKey {
        SigningKey::from_bytes(&[42u8; 32])
    }

    #[test]
    fn embedded_public_key_is_valid() {
        assert!(VerifyingKey::from_bytes(&PUBLIC_KEY).is_ok());
    }

    #[test]
    fn staged_update_obeys_channel_and_requires_authentic_manifest() {
        let store = Store { dir: temp_dir("stage-policy") };
        let version = format!("{}.0.0-beta.1", running_version().major + 1);
        std::fs::create_dir_all(store.staged_dir()).unwrap();
        std::fs::write(store.staged_exe(&v(&version)), b"test executable").unwrap();
        let manifest = manifest_json(&version, 4096);
        let signature = test_key().sign(&manifest).to_bytes().to_vec();
        store.write_json(STAGED_FILE, &Staged {
            version: version.clone(), manifest, signature, ..Staged::default()
        }).unwrap();
        assert!(eligible_staged(&store, "stable", "").is_none());
        assert!(eligible_staged(&store, "beta", &version).is_none());
        assert!(eligible_staged(&store, "beta", "").is_some());
        assert!(valid_staged(&store, "beta", "").is_none(), "another key cannot authorize a staged update");
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn valid_signature_verifies() {
        let key = test_key();
        let public = key.verifying_key().to_bytes();
        let manifest = manifest_json("0.3.0", 5_000_000);
        // Raw 64 bytes, exactly what `openssl pkeyutl -sign -rawin` writes.
        let sig = key.sign(&manifest).to_bytes();
        let m = verify_manifest(&manifest, &sig, &public).expect("good signature");
        assert_eq!(m.version, "0.3.0");
        assert_eq!(m.size, 5_000_000);
        assert!(check_manifest(&m, &v("v0.3.0"), Some(26200)).is_ok());
        // Text encodings of the same signature are accepted too.
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(sig);
        assert!(verify_manifest(&manifest, format!("{b64}\n").as_bytes(), &public).is_ok());
        assert!(verify_manifest(&manifest, to_hex(&sig).as_bytes(), &public).is_ok());
    }

    #[test]
    fn openssl_signature_verifies() {
        // Produced with: openssl genpkey -algorithm ed25519 -out k.pem;
        // openssl pkeyutl -sign -rawin -inkey k.pem -in m.json -out m.sig (a throwaway key).
        let manifest = br#"{"version":"0.3.0","exe":"treogram-x64.exe","sha256":"2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881","size":4096,"min_windows_build":17763,"published":"2026-12-01T00:00:00Z"}"#;
        let public = hex32("42efb990e85040295d55221ac94f5fe1272a589ae0157ae76e90c27f83dc931b");
        let sig = from_hex(
            "31e528f8d75e9a2fd11803066c7ea8d296b0966779d275ae521d0ecd715abb77efdf0d4867115a9e0543051af2de01ef18e46f2a26ee0f5e2593cc2e8ccb250a",
        )
        .unwrap();
        let m = verify_manifest(manifest, &sig, &public).expect("openssl signature");
        assert_eq!(m.size, 4096);
    }

    #[test]
    fn tampered_or_foreign_manifests_are_rejected() {
        let key = test_key();
        let public = key.verifying_key().to_bytes();
        let manifest = manifest_json("0.3.0", 5_000_000);
        let sig = key.sign(&manifest).to_bytes();

        let tampered = manifest_json("0.3.0", 5_000_001);
        assert!(verify_manifest(&tampered, &sig, &public).is_err(), "changed bytes");
        let mut spaced = manifest.clone();
        spaced.push(b' ');
        assert!(verify_manifest(&spaced, &sig, &public).is_err(), "even whitespace counts");
        let mut flipped = sig;
        flipped[10] ^= 1;
        assert!(verify_manifest(&manifest, &flipped, &public).is_err(), "changed signature");
        assert!(verify_manifest(&manifest, &sig[..63], &public).is_err(), "truncated signature");
        assert!(verify_manifest(&manifest, &sig, &PUBLIC_KEY).is_err(), "signed by another key");
    }

    #[test]
    fn manifest_contents_are_checked() {
        let parse = |json: &[u8]| serde_json::from_slice::<Manifest>(json).unwrap();
        let ok = parse(&manifest_json("0.3.0", 5_000_000));
        assert!(check_manifest(&ok, &v("0.3.1"), None).is_err(), "version must match the tag");
        assert!(check_manifest(&parse(&manifest_json("0.3.0", 10)), &v("0.3.0"), None).is_err(), "too small");
        assert!(check_manifest(&parse(&manifest_json("0.3.0", 300 << 20)), &v("0.3.0"), None).is_err(), "too big");
        assert!(check_manifest(&ok, &v("0.3.0"), Some(17000)).is_err(), "Windows too old");
        assert!(check_manifest(&ok, &v("0.3.0"), Some(17763)).is_ok());
        let mut other = ok.clone();
        other.exe = "other.exe".into();
        assert!(check_manifest(&other, &v("0.3.0"), None).is_err());
        let mut short = ok.clone();
        short.sha256 = "abc".into();
        assert!(check_manifest(&short, &v("0.3.0"), None).is_err());
    }

    // ── files

    #[test]
    fn sha256_mismatch_is_rejected() {
        let dir = temp_dir("sha");
        let file = dir.join("treogram-0.3.0.exe");
        std::fs::write(&file, b"hello").unwrap();
        let good = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert_eq!(sha256_file(&file).unwrap(), good);
        assert!(verify_file(&file, 5, good).is_ok());
        assert!(verify_file(&file, 5, &good.to_uppercase()).is_ok());
        assert!(verify_file(&file, 5, &"0".repeat(64)).is_err(), "wrong hash");
        assert!(verify_file(&file, 6, good).is_err(), "wrong size");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recognises_x64_pe_images() {
        let mut pe = vec![0u8; 0x100];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        assert!(is_pe_x64_bytes(&pe));
        let mut arm = pe.clone();
        arm[0x84..0x86].copy_from_slice(&0xAA64u16.to_le_bytes());
        assert!(!is_pe_x64_bytes(&arm));
        assert!(!is_pe_x64_bytes(b"<html>not an exe</html>"));
        let mut lying = pe.clone();
        lying[0x3C] = 0xF0; // points past the end
        assert!(!is_pe_x64_bytes(&lying));
        // The test binary itself is a real x64 PE.
        #[cfg(target_arch = "x86_64")]
        assert!(is_pe_x64(&std::env::current_exe().unwrap()));
    }

    #[test]
    fn swap_and_rollback_keep_an_exe_in_place() {
        let dir = temp_dir("swap");
        let exe = dir.join("Treogram.exe");
        let new = dir.join("new.exe");
        std::fs::write(&exe, b"old version").unwrap();
        std::fs::write(&new, b"new version").unwrap();
        let sha = sha256_file(&new).unwrap();

        swap_in(&exe, &new, 11, &sha).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new version");
        assert_eq!(std::fs::read(sibling(&exe, ".old")).unwrap(), b"old version");

        // A failed preparation leaves both the current version and the rollback copy intact.
        let err = swap_in(&exe, &dir.join("missing.exe"), 11, &sha).unwrap_err();
        assert!(err.contains("nothing was changed"), "{err}");
        assert_eq!(std::fs::read(&exe).unwrap(), b"new version");
        assert!(swap_in(&exe, &new, 11, &"0".repeat(64)).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"new version");
        assert_eq!(std::fs::read(sibling(&exe, ".old")).unwrap(), b"old version");
        assert!(!sibling(&exe, ".new").exists());

        swap_back(&exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"old version");
        assert_eq!(std::fs::read(sibling(&exe, ".bad")).unwrap(), b"new version");
        assert!(swap_back(&exe).is_err(), "nothing left to roll back to");
        assert_eq!(std::fs::read(&exe).unwrap(), b"old version");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_round_trips_and_tracks_bad_versions() {
        let store = Store { dir: temp_dir("store") };
        assert!(store.read_json::<Pending>(PENDING_FILE).is_none());
        store.write_json(PENDING_FILE, &Pending { from: "0.2.0".into(), to: "0.3.0".into(), attempts: 1, exe: "Treogram.exe".into() }).unwrap();
        let p = store.read_json::<Pending>(PENDING_FILE).unwrap();
        assert_eq!((p.to.as_str(), p.attempts), ("0.3.0", 1));
        add_bad_version(&store, "0.3.0");
        add_bad_version(&store, "0.3.0");
        assert_eq!(bad_versions(&store), vec!["0.3.0".to_string()]);
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    /// Checks a folder made by tools/sign-release.ps1 (or downloaded from a release)
    /// exactly as the updater would: signature, manifest, size + SHA-256, PE, self-test.
    /// `TREOGRAM_RELEASE_DIR=dist\release cargo test -p treogram verify_release_dir -- --ignored`
    /// (`TREOGRAM_RELEASE_PUBKEY=<hex>` swaps in a throwaway key for testing the tooling).
    #[test]
    #[ignore = "set TREOGRAM_RELEASE_DIR to a folder of release assets"]
    fn verify_release_dir() {
        let dir = PathBuf::from(std::env::var("TREOGRAM_RELEASE_DIR").expect("set TREOGRAM_RELEASE_DIR"));
        let key = match std::env::var("TREOGRAM_RELEASE_PUBKEY") {
            Ok(hex) => <[u8; 32]>::try_from(from_hex(hex.trim()).expect("hex")).expect("32 bytes"),
            Err(_) => PUBLIC_KEY,
        };
        let manifest = std::fs::read(dir.join(MANIFEST_ASSET)).unwrap();
        let sig = std::fs::read(dir.join(SIG_ASSET)).unwrap();
        let m = verify_manifest(&manifest, &sig, &key).unwrap();
        check_manifest(&m, &v(&m.version), windows_build()).unwrap();
        let exe = dir.join(EXE_ASSET);
        verify_file(&exe, m.size, &m.sha256).unwrap();
        assert!(is_pe_x64(&exe), "not an x64 PE");
        self_test(&exe, &m.version).unwrap();
    }

    // ── misc

    #[test]
    fn rate_limit_headers() {
        let h = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let now = 1_000_000;
        // Primary limit: remaining 0 → wait for the reset time.
        let primary = h(&[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "1001800")]);
        assert_eq!(rate_limit_until(403, &primary, now), Some(1_001_800));
        // Secondary limit: retry-after wins.
        let secondary = h(&[("retry-after", "120"), ("x-ratelimit-remaining", "12")]);
        assert_eq!(rate_limit_until(403, &secondary, now), Some(now + 120));
        assert_eq!(rate_limit_until(429, &h(&[]), now), Some(now + 60));
        // A 403 that is not a rate limit (e.g. blocked) is a plain error.
        assert_eq!(rate_limit_until(403, &h(&[("x-ratelimit-remaining", "59")]), now), None);
        assert_eq!(rate_limit_until(200, &primary, now), None);
        // A reset time in the past still waits a moment; absurd values are capped at a day.
        assert_eq!(rate_limit_until(403, &h(&[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "5")]), now), Some(now + 1));
        assert_eq!(rate_limit_until(429, &h(&[("retry-after", "99999999")]), now), Some(now + 86_400));
    }

    #[test]
    fn internal_args_are_not_passed_on() {
        use std::ffi::OsStr;
        assert!(is_internal_arg(OsStr::new("--updated")));
        assert!(is_internal_arg(OsStr::new("--treogram-wait=1234")));
        assert!(is_internal_arg(OsStr::new("--treogram-self-test")));
        assert!(!is_internal_arg(OsStr::new("--minimized")));
    }

    #[test]
    fn dev_builds_are_recognised() {
        assert!(is_dev_build(Path::new(r"D:\Treogram\target\debug\treogram.exe")));
        assert!(is_dev_build(Path::new(r"D:\Treogram\target\dist\treogram.exe")));
        assert!(!is_dev_build(Path::new(r"C:\Users\x\AppData\Local\Programs\Treogram\Treogram.exe")));
        assert!(sibling(Path::new(r"C:\T\Treogram.exe"), ".old").ends_with("Treogram.exe.old"));
    }
}
