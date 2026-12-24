//! Cloud files: design files kept in a private GitHub repository, one folder per brand, and
//! worked on together live.
//!
//! - Opening a file nobody has open makes this app its *host*: it claims the file's live branch on
//!   GitHub, hosts it as a live session and opens a Cloudflare quick tunnel to that session, whose
//!   address goes in the branch's note. The host quick-saves to GitHub every 10 seconds while the
//!   file changes (a sign of life every 30 when it doesn't), saves a version on `main` every
//!   10 minutes and when the file is closed or the app quits (the app waits for that upload).
//! - Opening a file someone is hosting joins their session through the tunnel: every change shows
//!   on both sides at once. Only the host uploads.
//! - When the host leaves (or its note goes 90 seconds without a sign of life), the next app to
//!   notice takes the file over and hosts it; the others join it again.
//!
//! - With the team's file storage in the team code, a file's images go to a Backblaze B2 bucket
//!   (once each, named by their content) and GitHub keeps the rest (see [`store`]): files of any
//!   size, and nothing sent twice.
//!
//! The settings (repository, token, storage key: `cloud.json` beside the agents' settings) never
//! leave this computer except to GitHub and the storage.

pub mod b2;
pub mod github;
pub mod lock;
pub mod store;
pub mod tunnel;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use base64::Engine as _;
use lumen_engine::cmd::file::FileSnapshot;
use serde_json::{Value, json};

use crate::FigApp;
use crate::i18n::{tr, trf};
use github::{GitHub, Note};
use store::Store;

/// A quick save this long after a change (the person asked for 10 seconds or less).
const QUICK_SECS: f64 = 10.0;
/// A sign of life this often when nothing changed.
const BEAT_SECS: f64 = 30.0;
/// A version on `main` this often while the file changes.
const VERSION_SECS: f64 = 600.0;
/// A note older than this (no sign of life) means its host is gone.
pub const STALE_SECS: i64 = 90;
/// GitHub allows about 500 writes an hour: stay under it.
const HOURLY_WRITES: usize = 450;
/// The file list (brands, files) is fetched again this often.
const LIST_SECS: f64 = 300.0;
/// How long quitting waits for the last uploads at most.
const QUIT_WAIT_SECS: f64 = 45.0;

/// Where the cloud files are and who is working (`cloud.json`).
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Config {
    /// `owner/name` of the GitHub repository.
    pub repo: String,
    /// A fine-grained token with Contents: Read and write on that repository.
    pub token: String,
    /// The team's file storage (files and images, see `store`); without it files go to GitHub
    /// whole.
    pub storage: Option<b2::Storage>,
    /// Tells this install from another (two copies of the app on one computer, say).
    pub install: String,
    /// The person said their name (asked once, on the first run).
    pub named: bool,
    /// The fingerprint of the locked team code (`LUMEN2-…`) this token was unlocked from. A
    /// different locked code beside the app (new token, new password) asks for the password again.
    pub lock: String,
}

impl Config {
    pub fn ready(&self) -> bool {
        !self.repo.trim().is_empty() && !self.token.trim().is_empty()
    }
}

/// The team's repository, filled in for anyone setting up.
pub const DEFAULT_REPO: &str = "Kawaii-Inosuke/lumen-files";
const CODE_PREFIX: &str = "LUMEN1-";

/// The settings window's fields as typed.
#[derive(Clone, Default)]
pub struct Draft {
    pub code: String,
    pub name: String,
}

/// What a team code holds: the repository, its token and the file storage, if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamCode {
    pub repo: String,
    pub token: String,
    pub storage: Option<b2::Storage>,
}

impl TeamCode {
    /// Put it in the settings.
    pub fn apply(self, c: &mut Config) {
        c.repo = self.repo;
        c.token = self.token;
        c.storage = self.storage;
    }
}

/// A team code: the repository, a token and the file storage in one line to paste
/// (`LUMEN1-…`). Whoever has it can open the team's files, so it is passed on privately, like a
/// password (public downloads carry it locked with the team password).
pub fn team_code(c: &Config) -> String {
    let mut v = json!({"r": c.repo, "t": c.token});
    if let Some(s) = c.storage.as_ref().filter(|s| s.ready()) {
        v["s"] = serde_json::to_value(s).unwrap_or(Value::Null);
    }
    let json = serde_json::to_vec(&v).unwrap_or_default();
    format!("{CODE_PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json))
}

/// What a team code holds.
pub fn read_team_code(code: &str) -> Result<TeamCode, String> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let body = code.strip_prefix(CODE_PREFIX).ok_or_else(|| tr("That isn't a Lumen team code (it starts with LUMEN1-)").to_string())?;
    let bad = || tr("The team code is cut short or mistyped: copy it again").to_string();
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(body).map_err(|_| bad())?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    let storage = match v.get("s") {
        None | Some(Value::Null) => None,
        Some(s) => Some(serde_json::from_value::<b2::Storage>(s.clone()).ok().filter(b2::Storage::ready).ok_or_else(bad)?),
    };
    match (v["r"].as_str(), v["t"].as_str()) {
        (Some(r), Some(t)) if !r.is_empty() && !t.is_empty() => Ok(TeamCode { repo: r.to_string(), token: t.to_string(), storage }),
        _ => Err(bad()),
    }
}

/// How the cloud file list stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Listing {
    #[default]
    Never,
    Loading,
    Ok,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    /// This app keeps the file: it uploads and others join it.
    Host,
    /// This app is in the host's live session.
    Guest,
}

/// A cloud file open in a tab.
pub struct OpenFile {
    /// The tab's document (0 while a joined tab hasn't opened yet).
    pub uid: u64,
    /// `Brand/Name.lumen`.
    pub path: String,
    key: String,
    pub role: Role,
    /// The live session (hosting or joined).
    session: Option<u64>,
    /// Who hosts it (guests).
    pub host: String,
    host_install: String,
    /// The last quick save's blob on the live branch (hosts).
    blob: String,
    /// The document revision last uploaded, and versioned.
    uploaded_rev: u64,
    versioned_rev: u64,
    /// When the next sign of life and the next version are due.
    next_beat: f64,
    next_version: f64,
    /// An upload of this file is under way, since when.
    busy: bool,
    busy_since: f64,
    /// No upload before this: after a save that took a while (a big file on a slow line), as
    /// long again, so the line isn't busy all the time.
    pace_until: f64,
    /// Why the last save to the cloud failed (shown on the canvas until a save gets through).
    save_error: Option<String>,
    tunnel: Option<tunnel::Tunnel>,
    tunnel_starting: bool,
    /// The join address in the note ("" until the tunnel is up).
    url: String,
    /// The live session's own address (ws://127.0.0.1:port/?file=…&token=…).
    local_url: String,
    /// The note must go out with the next quick save (a new address).
    note_changed: bool,
    /// A joined tab was in sync once (so a failure later means its host left).
    synced: bool,
    /// Since when a joined tab's connection has been in trouble.
    trouble_since: Option<f64>,
    /// The host's live head when this guest last looked (a host still saving is alive), and when
    /// to look again.
    seen_head: Option<String>,
    look_at: f64,
}

/// What came of taking a file over.
enum Taken {
    /// This app hosts it now (the quick save's blob).
    Mine(String),
    /// Someone else hosts it (the host is still there, or another guest was first): join again.
    Rejoin,
    /// The host's note is still fresh and hasn't changed: look again soon (its head).
    Wait(String),
}

/// The new cloud file dialog.
#[derive(Default)]
pub struct NewFile {
    pub brand: String,
    /// "New brand…" was chosen in the brand list: the brand is typed.
    pub new_brand: bool,
    pub name: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Cloud {
    config: Option<Config>,
    /// The locked team code beside the app, while it waits for the team password.
    locked: Option<String>,
    worker: Option<(Sender<Job>, Receiver<Reply>, Sender<Reply>)>,
    /// `Brand/Name.lumen` on `main`, and the brand folders.
    pub files: Vec<String>,
    pub brands: Vec<String>,
    pub listing: Listing,
    /// When the list last arrived (it is fetched again every few minutes, for others' new brands
    /// and files).
    listed_at: f64,
    /// Files being opened (path), with when to ask again (waiting for a host's tunnel).
    pub opening: Vec<String>,
    retries: Vec<(String, f64, u32)>,
    pub open: Vec<OpenFile>,
    /// The settings window, and what checking the settings said.
    pub settings: bool,
    pub check: Option<Result<(), String>>,
    pub checking: bool,
    /// The settings window's fields as typed: repository, token, name.
    pub draft: Option<Draft>,
    pending_check: Option<Receiver<Result<(), String>>>,
    /// The window to wake when a reply arrives.
    ctx: Option<egui::Context>,
    pub new_file: Option<NewFile>,
    /// Quitting waits for the last uploads until then; `quit_ready`: they are done.
    pub quitting: Option<f64>,
    pub quit_ready: bool,
    /// Quitting was asked for by `app.quit` (no questions about other files after the uploads).
    pub quit_without_asking: bool,
    /// When this app wrote to GitHub in the last hour.
    writes: VecDeque<f64>,
    /// Files picked on the Cloud files page (Ctrl+click), for marking several at once.
    pub picked: Vec<String>,
    /// Files to mark ready for development once their tab is open here.
    mark_ready: Vec<String>,
    /// The Build website window, while open.
    pub build: Option<crate::devbuild::Dialog>,
    /// Each open file's development folder: when it was last brought up to date (by tab uid),
    /// and the tabs already looked at for one.
    pub dev_sync: std::collections::HashMap<u64, crate::devbuild::Synced>,
    pub dev_sync_checked: std::collections::HashSet<u64>,
}

enum Job {
    List,
    Open { path: String },
    Create { path: String, snapshot: FileSnapshot, uid: u64 },
    Quick { uid: u64, key: String, path: String, note: Note, snapshot: FileSnapshot, blob: String, rev: u64 },
    Version { uid: u64, key: String, path: String, note: Note, snapshot: FileSnapshot, rev: u64, end: bool },
    Takeover { uid: u64, key: String, path: String, snapshot: FileSnapshot, host_install: String, seen_head: Option<String> },
}

enum Reply {
    Listed(Result<(Vec<String>, Vec<String>), String>),
    /// This app hosts `path` now: open `bytes` and host them.
    Opened { path: String, bytes: Vec<u8>, blob: String, from_quick_save: bool },
    /// Someone hosts `path`: join them.
    Join { path: String, url: String, host: String, install: String },
    /// Someone hosts `path` but their tunnel isn't up yet: ask again soon.
    Wait { path: String },
    Created { uid: u64, asked: String, path: String, result: Result<String, String> },
    /// `Ok(None)`: someone else has the file now.
    Quick { uid: u64, rev: u64, result: Result<Option<String>, String> },
    Version { uid: u64, rev: u64, end: bool, result: Result<String, String> },
    Takeover { uid: u64, result: Result<Taken, String> },
    Tunnel { uid: u64, result: Result<tunnel::Tunnel, String> },
    Failed { path: String, error: String },
}

/// `cloud.json` beside `agents.json`.
fn config_path(app: &FigApp) -> Option<PathBuf> {
    app.services.agent_config_path().and_then(|p| p.parent().map(|d| d.join("cloud.json")))
}

impl Cloud {
    pub fn config(&mut self, app_path: Option<PathBuf>) -> &Config {
        if self.config.is_none() {
            let mut c: Config = app_path.and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            // The team's code that comes with the app (`team.key` beside it) needs no setup.
            match bundled_team_code() {
                Some(Bundled::Open(code)) => code.apply(&mut c),
                // Locked with the team password: the token unlocked before stays while the
                // locked code is the same one; otherwise the password is asked for.
                Some(Bundled::Locked(text)) => {
                    if c.lock != lock::fingerprint(&text) {
                        c.token.clear();
                        self.locked = Some(text);
                    }
                }
                None => {}
            }
            if c.install.is_empty() {
                c.install = new_install_id();
            }
            self.config = Some(c);
        }
        self.config.get_or_insert_with(Config::default)
    }

    fn writes_last_hour(&mut self, now: f64) -> usize {
        while self.writes.front().is_some_and(|t| now - t > 3600.0) {
            self.writes.pop_front();
        }
        self.writes.len()
    }

    fn wrote(&mut self, now: f64, n: usize) {
        for _ in 0..n {
            self.writes.push_back(now);
        }
    }

    /// The cloud file open in tab `uid`.
    pub fn file_of(&self, uid: u64) -> Option<&OpenFile> {
        self.open.iter().find(|f| f.uid == uid && uid != 0)
    }
}

/// What `team.key` beside the app holds.
enum Bundled {
    /// A plain team code.
    Open(TeamCode),
    /// A team code locked with the team password (`LUMEN2-…`), as public downloads carry it.
    Locked(String),
}

/// `team.key` beside the app, read fresh each run (a new one replaces the old token, or asks
/// for the new password, without anyone doing anything else).
fn bundled_team_code() -> Option<Bundled> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let text = std::fs::read_to_string(dir.join("team.key")).ok()?;
    let text = text.trim().trim_start_matches('\u{feff}').to_string();
    if lock::is_locked(&text) {
        return Some(Bundled::Locked(text));
    }
    read_team_code(&text).ok().map(Bundled::Open)
}

/// The locked team code waiting for the team password, if any.
pub fn locked(app: &mut FigApp) -> Option<String> {
    let _ = config(app);
    app.ui.cloud.locked.clone()
}

/// The locked team code no longer waits (a plain team code was typed in the settings).
pub fn clear_locked(app: &mut FigApp) {
    app.ui.cloud.locked = None;
}

/// Unlock the team code with the team password and keep it (with the person's name, if given).
pub fn unlock(app: &mut FigApp, password: &str) -> Result<(), String> {
    let Some(text) = locked(app) else { return Ok(()) };
    let code = lock::unlock(&text, password.trim()).map_err(|e| match e {
        lock::Unlock::WrongPassword => tr("That password isn't right").to_string(),
        lock::Unlock::Damaged => tr("The team code that came with Lumen is damaged. Ask for a fresh download.").to_string(),
    })?;
    let team = read_team_code(&code)?;
    let mut c = config(app);
    team.apply(&mut c);
    c.lock = lock::fingerprint(&text);
    save_config(app, c)?;
    app.ui.cloud.locked = None;
    Ok(())
}

fn new_install_id() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:016x}", (t as u64) ^ ((std::process::id() as u64) << 32))
}

/// The settings as saved, loaded the first time.
pub fn config(app: &mut FigApp) -> Config {
    let path = config_path(app);
    app.ui.cloud.config(path).clone()
}

/// Save the settings (readable only by this account where the system allows).
pub fn save_config(app: &mut FigApp, c: Config) -> Result<(), String> {
    let path = config_path(app).ok_or("this app keeps no settings here")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(&c).map_err(|e| e.to_string())?;
    lumen_agent::config::write_private(&path, &bytes)?;
    app.ui.cloud.config = Some(c);
    // A new repository or token: start the worker over with it.
    app.ui.cloud.worker = None;
    app.ui.cloud.listing = Listing::Never;
    Ok(())
}

fn who(app: &FigApp) -> String {
    let n = app.session.prefs.user_name.trim();
    if n.is_empty() { tr("Someone").to_string() } else { n.to_string() }
}

/// Keep the whole file `bytes` of the cloud file `path` on this computer too, in
/// `<settings>/local-copies/<brand>/<name>.lumen` (one copy, replaced on each save). Written to a
/// temporary file first, so a copy is never half written; a failure only goes to the log.
fn keep_copy(me: &Me, path: &str, bytes: &[u8]) {
    let Some(dir) = &me.copies else { return };
    let safe = |s: &str| s.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' }).collect::<String>();
    let folder = dir.join(safe(brand_of(path)));
    let file = folder.join(format!("{}{}", safe(&display_name(path)), github::FILE_EXT));
    let tmp = folder.join(".saving.tmp");
    let r = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&tmp, bytes)).and_then(|_| std::fs::rename(&tmp, &file));
    if let Err(e) = r {
        log::warn!("local copy of {path}: {e}");
    }
}

/// Send `job` to the worker (started with the current settings when needed).
fn send(app: &mut FigApp, job: Job) {
    let c = config(app);
    let Some(ctx) = app.ui.cloud.ctx.clone() else { return };
    if app.ui.cloud.worker.is_none() {
        let (jobs_tx, jobs_rx) = channel::<Job>();
        let (reply_tx, reply_rx) = channel::<Reply>();
        let gh = GitHub::new(&c.repo, &c.token);
        let store = Store::new(c.storage.as_ref(), config_path(app).and_then(|p| p.parent().map(|d| d.join("cloud-images"))));
        let copies = config_path(app).and_then(|p| p.parent().map(|d| d.join("local-copies")));
        let me = Me { install: c.install.clone(), name: who(app), copies };
        let tx = reply_tx.clone();
        let ctx2 = ctx;
        let spawned = std::thread::Builder::new().name("lumen-cloud".into()).stack_size(lumen_render::RENDER_STACK).spawn(move || {
            for job in jobs_rx {
                let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&gh, &store, &me, job)))
                    .unwrap_or_else(|_| Reply::Failed { path: String::new(), error: "the cloud worker stopped unexpectedly".into() });
                if tx.send(reply).is_err() {
                    break;
                }
                ctx2.request_repaint();
            }
        });
        if spawned.is_err() {
            app.toast(tr("The cloud files couldn't start"));
            return;
        }
        app.ui.cloud.worker = Some((jobs_tx, reply_rx, reply_tx));
    }
    if let Some((tx, ..)) = &app.ui.cloud.worker {
        let _ = tx.send(job);
    }
}

struct Me {
    install: String,
    name: String,
    /// `<settings>/local-copies`: every cloud file is also kept here, whole, as last saved.
    copies: Option<PathBuf>,
}

/// The worker's side of each job (blocking calls to GitHub and the file storage). Every save
/// goes through [`Store::pack`]: the file's parts to the storage, a pointer to GitHub.
fn work(gh: &GitHub, store: &Store, me: &Me, job: Job) -> Reply {
    match job {
        Job::List => Reply::Listed(gh.list()),
        Job::Open { path } => open_job(gh, store, me, path),
        Job::Create { path: asked, snapshot, uid } => {
            let mut path = asked.clone();
            let result = (|| {
                let (files, brands) = gh.list()?;
                // One folder per brand whatever the capitals: "aptiva" goes into "APTIVA".
                if let Some(b) = brands.iter().find(|b| b.eq_ignore_ascii_case(brand_of(&asked))) {
                    path = format!("{b}/{}", &asked[brand_of(&asked).len() + 1..]);
                }
                if files.iter().any(|f| f.eq_ignore_ascii_case(&path)) {
                    return Err(format!("{} is there already: open it, or pick another name", display_name(&path)));
                }
                let bytes = store.pack(snapshot.encode().map_err(|e| e.to_string())?)?;
                gh.commit_version(&path, &bytes, &format!("New file: {path}"))?;
                let note = Note { path: path.clone(), host: me.name.clone(), install: me.install.clone(), url: String::new() };
                gh.claim(&github::key_of(&path), &note, &bytes, None)?.ok_or_else(|| "someone opened it at the same moment; open it from the list".to_string())
            })();
            Reply::Created { uid, asked, path, result }
        }
        Job::Quick { uid, key, path, note, snapshot, blob, rev } => {
            let result = snapshot
                .encode()
                .map_err(|e| e.to_string())
                .inspect(|full| keep_copy(me, &path, full))
                .and_then(|full| store.pack(full))
                .and_then(|bytes| gh.quick_save(&key, &note, &bytes, &blob));
            Reply::Quick { uid, rev, result }
        }
        Job::Version { uid, key, path, note, snapshot, rev, end } => {
            let result = (|| {
                let full = snapshot.encode().map_err(|e| e.to_string())?;
                keep_copy(me, &path, &full);
                let bytes = store.pack(full)?;
                gh.commit_version(&path, &bytes, &format!("{}: saved by {}", display_name(&path), me.name))?;
                if end {
                    gh.end_live(&key)?;
                    Ok(String::new())
                } else {
                    gh.restart_live(&key, &note, &bytes)
                }
            })();
            Reply::Version { uid, rev, end, result }
        }
        Job::Takeover { uid, key, path, snapshot, host_install, seen_head } => {
            let result = (|| {
                let note = Note { path: path.clone(), host: me.name.clone(), install: me.install.clone(), url: String::new() };
                let claim = |after: Option<&str>| -> Result<Taken, String> {
                    let bytes = store.pack(snapshot.encode().map_err(|e| e.to_string())?)?;
                    Ok(gh.claim(&key, &note, &bytes, after)?.map_or(Taken::Rejoin, Taken::Mine))
                };
                match gh.live(&key)? {
                    // The host closed the file (after saving it).
                    None => claim(None),
                    Some(l) if l.note.install == me.install => claim(Some(&l.head)),
                    // Another guest was first.
                    Some(l) if l.note.install != host_install => {
                        let _ = l;
                        Ok(Taken::Rejoin)
                    }
                    Some(l) => {
                        let stale = gh.now()? - l.committed >= STALE_SECS;
                        if stale {
                            // The host is gone: replace its note (only if nobody else did).
                            claim(Some(&l.head))
                        } else if seen_head.is_some_and(|h| h != l.head) {
                            // Still saving: the host is there, only this connection broke.
                            Ok(Taken::Rejoin)
                        } else {
                            Ok(Taken::Wait(l.head))
                        }
                    }
                }
            })();
            Reply::Takeover { uid, result }
        }
    }
}

/// Open `path`: join its host, or become its host.
fn open_job(gh: &GitHub, store: &Store, me: &Me, path: String) -> Reply {
    let key = github::key_of(&path);
    let p = path.clone();
    let attempt = move || -> Result<Reply, String> {
        let path = p;
        for _ in 0..3 {
            let live = gh.live(&key)?;
            let now = gh.now()?;
            if let Some(l) = &live {
                let fresh = now - l.committed < STALE_SECS;
                if fresh && l.note.install != me.install {
                    if l.note.url.is_empty() {
                        return Ok(Reply::Wait { path });
                    }
                    return Ok(Reply::Join { path, url: l.note.url.clone(), host: l.note.host.clone(), install: l.note.install.clone() });
                }
            }
            // Nobody is on it (or its host is gone): the newest copy is the last quick save, if any.
            // `raw` is what GitHub holds (a pointer to the storage, or a whole file), `bytes` the file.
            let from_live = live.as_ref().and_then(|_| gh.read_live_file(&key).ok()).and_then(|raw| store.unpack(raw.clone()).ok().map(|b| (raw, b)));
            let ((raw, bytes), from_quick_save) = match from_live {
                Some(both) => (both, true),
                None => {
                    let raw = gh.read_main(&path)?;
                    ((raw.clone(), store.unpack(raw)?), false)
                }
            };
            let note = Note { path: path.clone(), host: me.name.clone(), install: me.install.clone(), url: String::new() };
            // The live branch starts from the same copy: a pointer is claimed as it is (nothing sent
            // again).
            if let Some(blob) = gh.claim(&key, &note, &raw, live.as_ref().map(|l| l.head.as_str()))? {
                return Ok(Reply::Opened { path, bytes, blob, from_quick_save });
            }
            // Someone claimed it a moment ago: look again.
        }
        Ok(Reply::Wait { path })
    };
    attempt().unwrap_or_else(|error| Reply::Failed { path, error })
}

/// What the cloud files stand at (`cloud.status`): set up or not, the list, and each open file.
pub fn status(app: &mut FigApp) -> Value {
    let ready = config(app).ready();
    let c = &app.ui.cloud;
    let listing = match &c.listing {
        Listing::Never => json!("never"),
        Listing::Loading => json!("loading"),
        Listing::Ok => json!("ok"),
        Listing::Failed(e) => json!({"failed": e}),
    };
    let open: Vec<Value> = c
        .open
        .iter()
        .map(|f| {
            json!({
                "path": f.path,
                "tab": (f.uid & CLOSED == 0 && f.uid != 0).then_some(f.uid),
                "role": if f.role == Role::Host { "host" } else { "guest" },
                "host": f.host,
                "joinable": !f.url.is_empty(),
                "uploading": f.busy,
                "unsentChanges": app.session.docs.iter().find(|d| d.uid == f.uid).is_some_and(|d| d.revision != f.uploaded_rev),
            })
        })
        .collect();
    json!({"ready": ready, "listing": listing, "files": c.files, "brands": c.brands, "opening": c.opening, "open": open, "writesLastHour": c.writes.len()})
}

/// `Brand/Name.lumen` → `Name`.
pub fn display_name(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(github::FILE_EXT).unwrap_or(file).to_string()
}

/// `Brand/Name.lumen` → `Brand`.
pub fn brand_of(path: &str) -> &str {
    path.split('/').next().unwrap_or("")
}

/// A brand or file name made safe for a folder or file name ("" when nothing is left).
pub fn clean_name(s: &str) -> String {
    let s: String = s.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()).collect();
    s.trim().trim_matches('.').trim().chars().take(80).collect()
}

/// Ask GitHub for the file list again.
pub fn refresh(app: &mut FigApp, ctx: &egui::Context) {
    app.ui.cloud.ctx.get_or_insert_with(|| ctx.clone());
    if !config(app).ready() || app.ui.cloud.listing == Listing::Loading {
        return;
    }
    app.ui.cloud.listing = Listing::Loading;
    send(app, Job::List);
}

/// Check the settings in the settings window.
pub fn check(app: &mut FigApp, c: Config, ctx: &egui::Context) {
    app.ui.cloud.checking = true;
    app.ui.cloud.check = None;
    // Checked with a worker of its own settings, so a wrong token doesn't stick.
    let (tx, rx) = channel();
    let ctx2 = ctx.clone();
    std::thread::spawn(move || {
        let result = GitHub::new(&c.repo, &c.token).check().and_then(|()| match c.storage.as_ref().filter(|s| s.ready()) {
            Some(s) => b2::B2::new(s).check(),
            None => Ok(()),
        });
        let _ = tx.send(result);
        ctx2.request_repaint();
    });
    app.ui.cloud.pending_check = Some(rx);
}

/// Open the cloud file `path` (joining whoever has it open).
pub fn open(app: &mut FigApp, path: &str, ctx: &egui::Context) {
    app.ui.cloud.ctx.get_or_insert_with(|| ctx.clone());
    if let Some(f) = app.ui.cloud.open.iter().find(|f| f.path == path && f.uid != 0) {
        let uid = f.uid;
        if let Some(i) = app.session.docs.iter().position(|d| d.uid == uid) {
            app.run("doc.switch", json!({"index": i}));
            app.ui.home = false;
        }
        return;
    }
    if app.ui.cloud.opening.iter().any(|p| p == path) {
        return;
    }
    app.ui.cloud.opening.push(path.to_string());
    send(app, Job::Open { path: path.to_string() });
}

/// Mark every page of the files at `paths` ready for development: each opens (or comes to the
/// front, when open already), and its pages are marked once it is here; saving does the rest.
pub fn mark_ready(app: &mut FigApp, paths: &[String], ctx: &egui::Context) {
    for path in paths {
        if !app.ui.cloud.mark_ready.contains(path) {
            app.ui.cloud.mark_ready.push(path.clone());
        }
        open(app, path, ctx);
    }
    marks(app);
}

/// The pages of a file: frames on a page or in a section (each is one page of the site).
pub fn pages_of(doc: &lumen_doc::Document) -> Vec<lumen_doc::NodeId> {
    doc.nodes()
        .filter(|n| matches!(n.kind, lumen_doc::NodeKind::Frame) && lumen_engine::devinspect::has_status(doc, n.id))
        .map(|n| n.id)
        .collect()
}

/// Mark the pages of each file waiting to be marked whose tab is here (brought to the front for it).
fn marks(app: &mut FigApp) {
    for path in app.ui.cloud.mark_ready.clone() {
        let Some(uid) = app.ui.cloud.open.iter().find(|f| f.path == path && f.uid != 0 && f.uid & CLOSED == 0).map(|f| f.uid) else { continue };
        let Some(index) = app.session.docs.iter().position(|d| d.uid == uid) else { continue };
        if app.session.ds().ok().map(|d| d.uid) != Some(uid) {
            app.run("doc.switch", json!({"index": index}));
        }
        if app.session.ds().ok().map(|d| d.uid) != Some(uid) {
            continue;
        }
        app.ui.cloud.mark_ready.retain(|p| *p != path);
        let ids = app.session.doc().map(pages_of).unwrap_or_default();
        let name = display_name(&path);
        match ids.len() {
            0 => app.toast(trf("{name} has no pages yet: draw a frame for each page, then mark it", &[("name", &name)])),
            n => {
                app.set_props(&ids, json!({"devStatus": "readyForDev"}));
                let msg = if n == 1 { trf("{name}: its page is marked ready for development", &[("name", &name)]) } else { trf("{name}: {n} pages marked ready for development", &[("name", &name), ("n", &n.to_string())]) };
                app.toast(msg);
            }
        }
    }
}

/// Open the new cloud file dialog (brand and name) when cloud files are set up: true when asked.
pub fn ask_new_file(app: &mut FigApp) -> bool {
    if !config(app).ready() {
        return false;
    }
    if app.ui.cloud.new_file.is_none() {
        app.ui.cloud.new_file = Some(NewFile::default());
    }
    // The newest brands for the list.
    if let Some(ctx) = app.ui.cloud.ctx.clone() {
        refresh(app, &ctx);
    }
    true
}

/// Make a new cloud file `brand/name` from a blank file.
pub fn create(app: &mut FigApp, brand: &str, name: &str, ctx: &egui::Context) -> Result<(), String> {
    app.ui.cloud.ctx.get_or_insert_with(|| ctx.clone());
    let (brand, name) = (clean_name(brand), clean_name(name));
    if brand.is_empty() {
        return Err(tr("Choose or type the brand").into());
    }
    if name.is_empty() {
        return Err(tr("Type the file's name").into());
    }
    // The brand's own spelling when it exists already ("aptiva" → "APTIVA").
    let brand = app.ui.cloud.brands.iter().find(|b| b.eq_ignore_ascii_case(&brand)).cloned().unwrap_or(brand);
    let path = format!("{brand}/{name}{}", github::FILE_EXT);
    if app.ui.cloud.files.iter().any(|f| f.eq_ignore_ascii_case(&path)) {
        return Err(trf("{name} is there already: open it, or pick another name", &[("name", &name)]));
    }
    app.run("file.new", json!({"name": name})).ok_or_else(|| tr("A new file couldn't be made").to_string())?;
    let ds = app.session.ds().map_err(|e| e.to_string())?;
    let (uid, snapshot) = (ds.uid, FileSnapshot::of(ds));
    app.ui.home = false;
    app.ui.cloud.opening.push(path.clone());
    send(app, Job::Create { path, snapshot, uid });
    Ok(())
}

/// Each frame (logic only): replies, uploads when due, tunnels, hosts that left, quitting.
pub fn tick(app: &mut FigApp, ctx: &egui::Context) {
    app.ui.cloud.ctx.get_or_insert_with(|| ctx.clone());
    // Nothing to do without cloud files (the settings are read once, then kept).
    if !config(app).ready() && app.ui.cloud.open.is_empty() && app.ui.cloud.pending_check.is_none() {
        return;
    }
    let now = app.now_secs();
    if let Some(rx) = &app.ui.cloud.pending_check {
        if let Ok(r) = rx.try_recv() {
            app.ui.cloud.check = Some(r);
            app.ui.cloud.checking = false;
            app.ui.cloud.pending_check = None;
        } else {
            crate::clock::repaint_in(ctx, 0.2);
        }
    }
    replies(app, ctx, now);
    // Others' new brands and files show up by themselves.
    if app.ui.cloud.listing != Listing::Loading && config(app).ready() {
        let due = app.ui.cloud.listed_at + LIST_SECS;
        if now >= due {
            refresh(app, ctx);
        } else {
            crate::clock::repaint_in(ctx, due - now);
        }
    }
    retries(app, ctx, now);
    marks(app);
    files(app, ctx, now);
    quitting(app, ctx, now);
}

fn replies(app: &mut FigApp, ctx: &egui::Context, now: f64) {
    loop {
        let Some(reply) = app.ui.cloud.worker.as_ref().and_then(|(_, rx, _)| rx.try_recv().ok()) else { break };
        match reply {
            Reply::Listed(Ok((files, brands))) => {
                app.ui.cloud.files = files;
                app.ui.cloud.brands = brands;
                app.ui.cloud.listing = Listing::Ok;
                app.ui.cloud.listed_at = now;
            }
            Reply::Listed(Err(e)) => {
                app.ui.cloud.listing = Listing::Failed(e);
                app.ui.cloud.listed_at = now;
            }
            Reply::Opened { path, bytes, blob, from_quick_save } => {
                app.ui.cloud.wrote(now, 4);
                app.ui.cloud.opening.retain(|p| *p != path);
                let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
                let name = format!("{}{}", display_name(&path), github::FILE_EXT);
                if app.run("file.open", json!({"data": data, "name": name})).is_none() {
                    continue;
                }
                let Ok(ds) = app.session.ds() else { continue };
                let uid = ds.uid;
                mark_saved(app, uid);
                app.ui.home = false;
                let rev = revision(app, uid);
                let key = github::key_of(&path);
                app.ui.cloud.open.push(host_file(uid, path, key, blob, rev, now));
                start_hosting(app, uid, ctx);
                if from_quick_save {
                    app.toast(tr("Opened from its last quick save (the last person's app closed before saving a version)"));
                }
            }
            Reply::Created { uid, asked, path, result } => {
                app.ui.cloud.opening.retain(|p| *p != asked);
                match result {
                    Ok(blob) => {
                        app.ui.cloud.wrote(now, 8);
                        mark_saved(app, uid);
                        let rev = revision(app, uid);
                        let key = github::key_of(&path);
                        app.ui.cloud.files.push(path.clone());
                        app.ui.cloud.files.sort_by_key(|p| p.to_lowercase());
                        let brand = brand_of(&path).to_string();
                        if !app.ui.cloud.brands.contains(&brand) {
                            app.ui.cloud.brands.push(brand);
                        }
                        app.ui.cloud.open.push(host_file(uid, path, key, blob, rev, now));
                        start_hosting(app, uid, ctx);
                    }
                    Err(e) => app.show_error(trf("The cloud file wasn't made: {why}. It stays open here as an unsaved file.", &[("why", &e)])),
                }
            }
            Reply::Join { path, url, host, install } => {
                app.ui.cloud.opening.retain(|p| *p != path);
                match app.run("collab.join", json!({"link": url})) {
                    Some(v) => {
                        let session = v.get("session").and_then(Value::as_u64);
                        let key = github::key_of(&path);
                        app.toast(trf("Joining {name}, who has it open…", &[("name", &host)]));
                        app.ui.cloud.open.push(OpenFile {
                            uid: 0,
                            path,
                            key,
                            role: Role::Guest,
                            session,
                            host,
                            host_install: install,
                            blob: String::new(),
                            uploaded_rev: 0,
                            versioned_rev: 0,
                            next_beat: now + BEAT_SECS,
                            next_version: now + VERSION_SECS,
                            busy: false,
                            busy_since: 0.0,
                            pace_until: 0.0,
                            save_error: None,
                            tunnel: None,
                            tunnel_starting: false,
                            url: String::new(),
                            local_url: String::new(),
                            note_changed: false,
                            synced: false,
                            trouble_since: None,
                            seen_head: None,
                            look_at: 0.0,
                        });
                        app.ui.home = false;
                    }
                    None => app.ui.cloud.retries.push((path, now + 5.0, 1)),
                }
            }
            Reply::Wait { path } => {
                let tries = app.ui.cloud.retries.iter().find(|r| r.0 == path).map_or(0, |r| r.2);
                app.ui.cloud.retries.retain(|r| r.0 != path);
                if tries > 40 {
                    app.ui.cloud.opening.retain(|p| *p != path);
                    app.show_error(trf("{name} couldn't be opened: the person who has it open can't be reached. Try again in a minute.", &[("name", &display_name(&path))]));
                } else {
                    app.ui.cloud.retries.push((path, now + 3.0, tries + 1));
                }
            }
            Reply::Quick { uid, rev, result } => {
                app.ui.cloud.wrote(now, 1);
                let Some(f) = app.ui.cloud.open.iter_mut().find(|f| f.uid == uid) else { continue };
                f.busy = false;
                f.pace_until = now + (now - f.busy_since - QUICK_SECS).max(0.0);
                match result {
                    Ok(Some(blob)) => {
                        f.blob = blob;
                        f.save_error = None;
                        f.uploaded_rev = f.uploaded_rev.max(rev);
                        if revision(app, uid) == rev {
                            mark_saved(app, uid);
                        }
                    }
                    Ok(None) => lost(app, uid),
                    Err(e) => {
                        f.next_beat = now + 30.0;
                        f.save_error = Some(e);
                    }
                }
            }
            Reply::Version { uid, rev, end, result } => {
                app.ui.cloud.wrote(now, 8);
                let Some(f) = app.ui.cloud.open.iter_mut().find(|f| f.uid == uid) else { continue };
                f.busy = false;
                f.pace_until = now + (now - f.busy_since - QUICK_SECS).max(0.0);
                match result {
                    Ok(blob) if end => {
                        let _ = blob;
                        app.ui.cloud.open.retain(|f| f.uid != uid);
                    }
                    Ok(blob) => {
                        f.blob = blob;
                        f.save_error = None;
                        f.versioned_rev = rev;
                        f.uploaded_rev = f.uploaded_rev.max(rev);
                        f.next_version = now + VERSION_SECS;
                    }
                    Err(e) => {
                        f.next_version = now + 60.0;
                        if end {
                            // The tab is gone: say so where it can't be missed.
                            app.ui.cloud.open.retain(|f| f.uid != uid);
                            app.show_error(trf("A version wasn't saved to the cloud: {why}", &[("why", &e)]));
                        } else {
                            // The banner on the canvas says it until a save gets through.
                            f.save_error = Some(e);
                        }
                    }
                }
            }
            Reply::Takeover { uid, result } => {
                app.ui.cloud.wrote(now, 4);
                let Some(f) = app.ui.cloud.open.iter_mut().find(|f| f.uid == uid) else { continue };
                f.busy = false;
                match result {
                    Ok(Taken::Wait(head)) => {
                        f.seen_head = Some(head);
                        f.look_at = now + 10.0;
                    }
                    Ok(Taken::Mine(blob)) => {
                        let session = f.session.take();
                        f.role = Role::Host;
                        f.blob = blob;
                        f.next_beat = now + BEAT_SECS;
                        f.next_version = now + VERSION_SECS;
                        let host = std::mem::take(&mut f.host);
                        if let Some(s) = session {
                            app.run("collab.leave", json!({"session": s}));
                        }
                        app.toast(trf("{name} left: you keep the file now", &[("name", &host)]));
                        start_hosting(app, uid, ctx);
                    }
                    Ok(Taken::Rejoin) => {
                        // Someone else has it: drop this copy and join them.
                        let path = f.path.clone();
                        let session = f.session.take();
                        app.ui.cloud.open.retain(|f| f.uid != uid);
                        if let Some(s) = session {
                            app.run("collab.leave", json!({"session": s}));
                        }
                        close_tab(app, uid);
                        open(app, &path, ctx);
                    }
                    Err(e) => {
                        f.look_at = now + 15.0;
                        app.toast(trf("The file couldn't be taken over yet: {why}", &[("why", &e)]));
                    }
                }
            }
            Reply::Tunnel { uid, result } => {
                let Some(f) = app.ui.cloud.open.iter_mut().find(|f| f.uid == uid) else { continue };
                f.tunnel_starting = false;
                match result {
                    Ok(t) => f.tunnel = Some(t),
                    Err(e) => app.toast(trf("Others can't join this file right now: {why}", &[("why", &e)])),
                }
            }
            Reply::Failed { path, error } => {
                app.ui.cloud.opening.retain(|p| *p != path);
                app.show_error(trf("{name} couldn't be opened: {why}", &[("name", &display_name(&path)), ("why", &error)]));
            }
        }
    }
}

fn host_file(uid: u64, path: String, key: String, blob: String, rev: u64, now: f64) -> OpenFile {
    OpenFile {
        uid,
        path,
        key,
        role: Role::Host,
        session: None,
        host: String::new(),
        host_install: String::new(),
        blob,
        uploaded_rev: rev,
        versioned_rev: rev,
        next_beat: now + BEAT_SECS,
        next_version: now + VERSION_SECS,
        busy: false,
        busy_since: 0.0,
        pace_until: 0.0,
        save_error: None,
        tunnel: None,
        tunnel_starting: false,
        url: String::new(),
        local_url: String::new(),
        note_changed: false,
        synced: true,
        trouble_since: None,
        seen_head: None,
        look_at: 0.0,
    }
}

fn revision(app: &FigApp, uid: u64) -> u64 {
    app.session.docs.iter().find(|d| d.uid == uid).map_or(0, |d| d.revision)
}

/// The file is in the cloud as it is: no "unsaved changes" for it.
fn mark_saved(app: &mut FigApp, uid: u64) {
    if let Some(ds) = app.session.docs.iter_mut().find(|d| d.uid == uid) {
        if ds.is_dirty() {
            ds.mark_saved();
        }
    }
}

fn close_tab(app: &mut FigApp, uid: u64) {
    if let Some(i) = app.session.docs.iter().position(|d| d.uid == uid) {
        app.run("file.close", json!({"index": i, "force": true}));
    }
}

/// Someone else has this file now (this app's signs of life stopped for a while: asleep, offline).
fn lost(app: &mut FigApp, uid: u64) {
    let Some(f) = app.ui.cloud.open.iter().find(|f| f.uid == uid) else { return };
    let name = display_name(&f.path);
    if let Some(s) = f.session {
        app.run("collab.leave", json!({"session": s}));
    }
    app.ui.cloud.open.retain(|f| f.uid != uid);
    if let Some(ds) = app.session.docs.iter_mut().find(|d| d.uid == uid) {
        ds.doc_mut().name = format!("{name} (my copy)");
    }
    app.show_error(trf(
        "Someone else has {name} open now (this computer was away too long). Your version stays open as \"{name} (my copy)\": copy anything you need into the cloud file.",
        &[("name", &name)],
    ));
}

/// Host tab `uid` as a live session and open a tunnel to it.
fn start_hosting(app: &mut FigApp, uid: u64, ctx: &egui::Context) {
    let Some(i) = app.session.docs.iter().position(|d| d.uid == uid) else { return };
    if app.session.active != i {
        app.run("doc.switch", json!({"index": i}));
    }
    let Some(v) = app.run("collab.host", json!({})) else { return };
    let session = v.get("session").and_then(Value::as_u64);
    let address = v.get("address").and_then(Value::as_str).unwrap_or_default().to_string();
    let url = v.get("url").and_then(Value::as_str).unwrap_or_default().to_string();
    let port = address.rsplit(':').next().and_then(|p| p.parse::<u16>().ok());
    let Some(f) = app.ui.cloud.open.iter_mut().find(|f| f.uid == uid) else { return };
    f.session = session;
    f.url = String::new();
    f.local_url = url;
    let Some(port) = port else { return };
    f.tunnel_starting = true;
    let Some((.., reply_tx)) = &app.ui.cloud.worker else { return };
    let tx = reply_tx.clone();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("lumen-tunnel-start".into())
        .spawn(move || {
            let _ = tx.send(Reply::Tunnel { uid, result: tunnel::Tunnel::open(port) });
            ctx.request_repaint();
        })
        .ok();
}

/// Files waiting for a host's tunnel: ask again.
fn retries(app: &mut FigApp, ctx: &egui::Context, now: f64) {
    let due: Vec<String> = app.ui.cloud.retries.iter().filter(|r| r.1 <= now).map(|r| r.0.clone()).collect();
    for path in due {
        if let Some(r) = app.ui.cloud.retries.iter_mut().find(|r| r.0 == path) {
            r.1 = f64::INFINITY;
        }
        send(app, Job::Open { path });
    }
    if let Some(next) = app.ui.cloud.retries.iter().map(|r| r.1).filter(|t| t.is_finite()).reduce(f64::min) {
        crate::clock::repaint_in(ctx, (next - now).max(0.1));
    }
}

/// Each open cloud file: its tunnel's address, uploads when due, a host that left.
fn files(app: &mut FigApp, ctx: &egui::Context, now: f64) {
    let me = config(app);
    let name = who(app);
    let used = app.ui.cloud.writes_last_hour(now);
    // Fewer quick saves as the hour's writes run low.
    let quick = if used > HOURLY_WRITES * 9 / 10 {
        60.0
    } else if used > HOURLY_WRITES * 2 / 3 {
        30.0
    } else {
        QUICK_SECS
    };
    let mut next_wake = f64::INFINITY;
    for n in 0..app.ui.cloud.open.len() {
        let Some(f) = app.ui.cloud.open.get_mut(n) else { break };
        // A joined tab opens once the session is in sync.
        if f.role == Role::Guest {
            let live = f.session.and_then(|s| app.session.live.get(s));
            if f.uid == 0 {
                if let Some(doc) = live.filter(|l| l.syncing()).and_then(|l| l.doc_uid) {
                    f.uid = doc;
                    f.synced = true;
                }
            }
            use lumen_engine::live::Status;
            let trouble = match live.map(|l| &l.status) {
                None | Some(Status::Failed { .. }) => true,
                Some(Status::Reconnecting { .. }) => *f.trouble_since.get_or_insert(now) + 20.0 < now,
                _ => {
                    f.trouble_since = None;
                    false
                }
            };
            if trouble && !f.busy && now >= f.look_at {
                if f.synced && f.uid != 0 {
                    // The host left (or this connection broke): take the file over, or join
                    // whoever has it.
                    let Some(ds) = app.session.docs.iter().find(|d| d.uid == f.uid) else { continue };
                    let job = Job::Takeover {
                        uid: f.uid,
                        key: f.key.clone(),
                        path: f.path.clone(),
                        snapshot: FileSnapshot::of(ds),
                        host_install: f.host_install.clone(),
                        seen_head: f.seen_head.clone(),
                    };
                    f.busy = true;
                    send(app, job);
                } else {
                    // Never got in: ask GitHub again in a moment.
                    let path = f.path.clone();
                    app.ui.cloud.open.remove(n);
                    app.ui.cloud.retries.push((path.clone(), now + 5.0, 1));
                    app.ui.cloud.opening.push(path);
                    break;
                }
            } else if !trouble && f.uid != 0 {
                // Edits travel to the host, which keeps the file: nothing unsaved here.
                let joined = app.ui.cloud.open[n].uid;
                mark_saved(app, joined);
            }
            continue;
        }
        // Host.
        if f.uid == 0 || f.uid & CLOSED != 0 || f.busy {
            continue;
        }
        // A big file's last save took long: the next waits as long (closing still saves at once).
        if now < f.pace_until {
            next_wake = next_wake.min(f.pace_until);
            continue;
        }
        if let Some(t) = &mut f.tunnel {
            if f.url.is_empty() {
                if let Some(addr) = t.address() {
                    let local = f.local_url.clone();
                    if let Some(q) = local.find("/?") {
                        f.url = format!("wss://{}{}", addr.trim_start_matches("https://"), &local[q..]);
                        f.note_changed = true;
                    }
                }
            }
            if let Some(why) = t.failed() {
                f.tunnel = None;
                f.url.clear();
                app.toast(trf("Others can't join this file right now: {why}", &[("why", &why)]));
                continue;
            }
        }
        let Some(ds) = app.session.docs.iter().find(|d| d.uid == f.uid) else {
            // Its tab closed without a last save (forced): the live branch keeps the last quick
            // save, and whoever opens the file next starts from it.
            app.ui.cloud.open.remove(n);
            break;
        };
        let rev = ds.revision;
        let note = Note { path: f.path.clone(), host: name.clone(), install: me.install.clone(), url: f.url.clone() };
        if rev != f.versioned_rev && now >= f.next_version {
            let job = Job::Version { uid: f.uid, key: f.key.clone(), path: f.path.clone(), note, snapshot: FileSnapshot::of(ds), rev, end: false };
            f.busy = true;
            f.busy_since = now;
            f.note_changed = false;
            f.next_beat = now + quick;
            send(app, job);
            continue;
        }
        let changed = rev != f.uploaded_rev;
        let due = f.note_changed || (changed && now >= f.next_beat - (BEAT_SECS - quick)) || now >= f.next_beat;
        if due {
            let job = Job::Quick { uid: f.uid, key: f.key.clone(), path: f.path.clone(), note, snapshot: FileSnapshot::of(ds), blob: f.blob.clone(), rev };
            f.busy = true;
            f.busy_since = now;
            f.note_changed = false;
            f.next_beat = now + BEAT_SECS;
            send(app, job);
            continue;
        }
        next_wake = next_wake.min(if changed { f.next_beat - (BEAT_SECS - quick) } else { f.next_beat });
        if f.tunnel_starting || (f.tunnel.is_some() && f.url.is_empty()) {
            next_wake = next_wake.min(now + 0.5);
        }
    }
    if next_wake.is_finite() {
        crate::clock::repaint_in(ctx, (next_wake - now).max(0.1));
    }
    if app.ui.cloud.open.iter().any(|f| f.role == Role::Guest) {
        crate::clock::repaint_in(ctx, 1.0);
    }
}

/// An upload taking longer than this shows on the canvas (a big file on a slow line).
const SLOW_SAVE_SECS: f64 = 8.0;

/// A strip on the canvas of a cloud file this app keeps while its saves don't get through (or a
/// long upload goes on): the toast said it once and was gone. Its height (0 when not shown).
pub fn save_banner(app: &mut FigApp, ctx: &egui::Context, canvas: egui::Rect) -> f32 {
    use egui::{Rect, vec2};
    const H: f32 = 28.0;
    let Some(uid) = app.session.docs.get(app.session.active).map(|d| d.uid) else { return 0.0 };
    let now = app.now_secs();
    let Some(f) = app.ui.cloud.open.iter().find(|f| f.uid == uid && f.role == Role::Host) else { return 0.0 };
    let (text, bad) = match &f.save_error {
        Some(why) => (trf("Not saved to the cloud: {why}. Your work is safe in this tab; Lumen keeps trying.", &[("why", why)]), true),
        None if f.busy && now - f.busy_since > SLOW_SAVE_SECS => (tr("Saving to the cloud… (a big file can take a few minutes; keep working)").to_string(), false),
        None => return 0.0,
    };
    if f.busy {
        crate::clock::repaint_in(ctx, 1.0);
    }
    let t = crate::theme::Tokens::get(ctx);
    let fill = if bad { t.danger } else { t.panel };
    let ink = if bad { crate::live::text_on(t.danger) } else { t.text };
    let strip = Rect::from_min_size(canvas.min, vec2(canvas.width(), H));
    egui::Area::new(egui::Id::unique("cloud_save_banner")).order(egui::Order::Foreground).fixed_pos(strip.min).show(ctx, |ui| {
        ui.set_min_size(strip.size());
        ui.set_max_size(strip.size());
        ui.painter().rect_filled(strip, egui::CornerRadius::ZERO, fill);
        let inner = strip.shrink2(vec2(12.0, 0.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(text).font(crate::theme::regular(11.0)).color(ink)).truncate());
        });
    });
    H
}

/// Set on the `uid` of a file whose tab closed while its last upload goes on.
const CLOSED: u64 = 1 << 63;

/// A cloud file's tab is closing: save a version and end its live branch (hosts), or leave the
/// session (guests). Its tab can then close as a saved file.
pub fn tab_closing(app: &mut FigApp, uid: u64) {
    let Some(n) = app.ui.cloud.open.iter().position(|f| f.uid == uid) else { return };
    match app.ui.cloud.open[n].role {
        Role::Guest => {
            if let Some(s) = app.ui.cloud.open[n].session {
                app.run("collab.leave", json!({"session": s}));
            }
            app.ui.cloud.open.remove(n);
        }
        Role::Host => {
            let Some(ds) = app.session.docs.iter().find(|d| d.uid == uid) else { return };
            let (snapshot, rev) = (FileSnapshot::of(ds), ds.revision);
            let f = &mut app.ui.cloud.open[n];
            f.tunnel = None;
            f.busy = true;
            f.uid = uid | CLOSED;
            let job = Job::Version { uid: f.uid, key: f.key.clone(), path: f.path.clone(), note: Note::default(), snapshot, rev, end: true };
            send(app, job);
        }
    }
    mark_saved(app, uid);
}

/// The app is closing: start the last uploads. True when closing must wait for them.
pub fn hold_quit(app: &mut FigApp, ctx: &egui::Context) -> bool {
    if app.ui.cloud.quit_ready || app.ui.cloud.open.is_empty() {
        return false;
    }
    if app.ui.cloud.quitting.is_none() {
        let now = app.now_secs();
        app.ui.cloud.quitting = Some(now + QUIT_WAIT_SECS);
        let uids: Vec<u64> = app.ui.cloud.open.iter().filter(|f| f.uid != 0 && f.uid & CLOSED == 0).map(|f| f.uid).collect();
        for uid in uids {
            tab_closing(app, uid);
        }
        crate::clock::repaint_in(ctx, 0.1);
    }
    true
}

/// Close the app once the last uploads are done (or have taken too long).
fn quitting(app: &mut FigApp, ctx: &egui::Context, now: f64) {
    let Some(deadline) = app.ui.cloud.quitting else { return };
    let busy = app.ui.cloud.open.iter().any(|f| f.busy);
    if busy && now < deadline {
        crate::clock::repaint_in(ctx, 0.1);
        return;
    }
    app.ui.cloud.quitting = None;
    app.ui.cloud.quit_ready = true;
    app.ui.cloud.open.clear();
    if app.ui.cloud.quit_without_asking {
        app.ui.quit = true;
    }
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
}

#[cfg(test)]
mod tests {
    use lumen_engine::Session;
    use serde_json::json;

    use crate::present_tests::id;

    #[test]
    fn every_saved_cloud_file_is_kept_on_this_computer() {
        let dir = std::env::temp_dir().join(format!("lumen-copies-{}", std::process::id()));
        let me = super::Me { install: String::new(), name: String::new(), copies: Some(dir.clone()) };
        super::keep_copy(&me, "Test Brand/aptiva test.lumen", b"one");
        super::keep_copy(&me, "Test Brand/aptiva test.lumen", b"two");
        let file = dir.join("Test Brand").join("aptiva test.lumen");
        assert_eq!(std::fs::read(&file).unwrap(), b"two", "one copy, replaced on each save");
        assert!(!dir.join("Test Brand").join(".saving.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pages_are_frames_on_the_board() {
        // Frames on a page or in a section are pages; a frame inside a frame and the section itself
        // are not.
        let mut s = Session::new();
        let home = id(&s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 1440, "height": 900, "name": "Home"})).unwrap());
        id(&s.execute("frame.create", &json!({"x": 10, "y": 10, "width": 100, "height": 60, "parent": home})).unwrap());
        let about = id(&s.execute("frame.create", &json!({"x": 2000, "y": 0, "width": 1440, "height": 900, "name": "About"})).unwrap());
        let section = id(&s.execute("object.wrapInSection", &json!({"ids": [about]})).unwrap());
        let pages = super::pages_of(s.doc().unwrap());
        assert_eq!(pages.len(), 2, "{pages:?}");
        assert!(pages.contains(&home) && pages.contains(&about) && !pages.contains(&section));
    }
}
