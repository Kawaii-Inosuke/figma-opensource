//! Lumen's own updates, from the public Releases of the app's GitHub repository.
//!
//! A release build knows its version from the tag it was built from (`LUMEN_RELEASE`, set by the
//! build workflow); builds without one ("dev") never check. On start and every few hours it reads
//! the latest release. When that is newer it asks: Update now, or Later (asked again at the next
//! start). Update now downloads this system's file, then closes Lumen the usual way, so open cloud
//! files upload first, and a small waiter finishes once this process has gone:
//! - Windows: the waiter runs the new `Lumen-Setup.exe` silently into this same folder (shortcuts,
//!   Settings > Apps and the locked `team.key` come with it), then starts Lumen.
//! - Mac: the new `Lumen.app` from the zip is swapped in (the running one is renamed out of the
//!   way, which the system allows) and started.
//! - Linux AppImage: the new AppImage file replaces this one and is started. A copy unpacked from
//!   the older tar.gz swaps its program file the same way.
//!
//! On Linux an AppImage also adds itself to the app menu ([`register_app_menu`]).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use egui::{Context, RichText};

use crate::FigApp;
use crate::dialogs::window;
use crate::i18n::{tr, trf};
use crate::theme::{Tokens, regular};
use crate::widgets;

/// The repository whose Releases hold the builds (public: read without a sign-in).
const REPO: &str = "Kawaii-Inosuke/figma-opensource";
/// How often a running Lumen looks again.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// This build's version, from the tag; `None` for a build made without one.
pub fn version() -> Option<&'static str> {
    option_env!("LUMEN_RELEASE").filter(|v| !v.trim().is_empty())
}

/// The release asset for this system.
fn asset_name() -> Option<&'static str> {
    if cfg!(windows) {
        Some("Lumen-Setup.exe")
    } else if cfg!(target_os = "macos") {
        Some("Lumen-mac.zip")
    } else if cfg!(target_os = "linux") {
        Some(if appimage().is_some() { "Lumen-x86_64.AppImage" } else { "Lumen-linux.tar.gz" })
    } else {
        None
    }
}

/// The AppImage file this Lumen runs from (its runtime sets `APPIMAGE`), on Linux.
fn appimage() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

#[derive(Clone, Debug)]
struct Release {
    version: String,
    url: String,
    size: u64,
}

enum Phase {
    Idle,
    /// A newer release, waiting for the user's answer.
    Offer(Release),
    Downloading { release: Release, done: Arc<AtomicU64>, result: Receiver<Result<(), String>> },
    Failed(String),
}

struct State {
    started: bool,
    next_check: Option<Instant>,
    checking: Option<Receiver<Result<Option<Release>, String>>>,
    phase: Phase,
    /// "Later" was chosen: no more asking in this run.
    later: bool,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State { started: false, next_check: None, checking: None, phase: Phase::Idle, later: false }))
}

/// Called every logic tick: tidies up after an update, and checks when one is due.
pub fn tick(_app: &mut FigApp, ctx: &Context) {
    let Some(current) = version() else { return };
    let Ok(mut s) = state().lock() else { return };
    if !s.started {
        s.started = true;
        // Windows: the last update's installer didn't finish (its exit code, written by the waiter):
        // say so once, instead of offering the same update again as if nothing happened.
        if cfg!(windows)
            && let Some(dir) = target().ok().and_then(|t| t.parent().map(Path::to_path_buf))
            && let Ok(code) = std::fs::read_to_string(update_result(&dir))
        {
            let _ = std::fs::remove_file(update_result(&dir));
            if code.trim() != "0" {
                log::warn!("update: the installer ended with {} (log: {})", code.trim(), update_log(&dir).display());
                s.phase = Phase::Failed(tr("Lumen's files couldn't be replaced").to_string());
            }
        }
        std::thread::spawn(|| {
            remove_leftovers();
            register_app_menu();
        });
        s.next_check = Some(Instant::now() + Duration::from_secs(5));
    }
    if let Some(rx) = &s.checking
        && let Ok(found) = rx.try_recv()
    {
        s.checking = None;
        match found {
            Ok(Some(r)) if is_newer(&r.version, current) && !s.later && matches!(s.phase, Phase::Idle) => s.phase = Phase::Offer(r),
            Ok(_) => {}
            Err(e) => log::info!("update check: {e}"),
        }
    }
    let due = s.next_check.is_some_and(|t| Instant::now() >= t);
    if due && s.checking.is_none() && matches!(s.phase, Phase::Idle) && !s.later {
        s.next_check = Some(Instant::now() + CHECK_EVERY);
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("lumen-update-check".into())
            .spawn(move || {
                let _ = tx.send(latest());
                ctx.request_repaint();
            })
            .ok();
        s.checking = Some(rx);
    }
    if let Phase::Downloading { .. } = s.phase {
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

/// The update window, when there is something to say.
pub fn window_ui(app: &mut FigApp, ctx: &Context) {
    if version().is_none() {
        return;
    }
    let Ok(mut s) = state().lock() else { return };
    let t = Tokens::get(ctx);
    let mut next: Option<Phase> = None;
    let mut close_app = false;
    match &s.phase {
        Phase::Idle => return,
        Phase::Offer(r) => {
            let r = r.clone();
            let mut later = false;
            let mut now = false;
            window(tr("Update Lumen"), ctx).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new(trf("Lumen {new} is ready. You have {old}.", &[("new", &r.version), ("old", &version().unwrap_or_default())])).font(regular(12.5)).color(t.text));
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Updating closes Lumen, after your cloud files finish uploading, and opens the new version.")).font(regular(11.5)).color(t.text_secondary));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    now = widgets::button(ui, tr("Update now"), true, true).clicked();
                    later = widgets::button(ui, tr("Later"), false, true).clicked();
                });
            });
            if later {
                s.later = true;
                next = Some(Phase::Idle);
            } else if now {
                next = Some(start_download(r, ctx));
            }
        }
        Phase::Downloading { release, done, result } => {
            let got = done.load(Ordering::Relaxed);
            match result.try_recv() {
                Ok(Ok(())) => close_app = true,
                Ok(Err(e)) => next = Some(Phase::Failed(e)),
                Err(_) => {
                    window(tr("Update Lumen"), ctx).show(ctx, |ui| {
                        ui.set_width(340.0);
                        let line = if release.size > 0 {
                            trf("Downloading Lumen {new}… {pct}%", &[("new", &release.version), ("pct", &(got * 100 / release.size.max(1)).min(100).to_string())])
                        } else {
                            trf("Downloading Lumen {new}…", &[("new", &release.version)])
                        };
                        ui.label(RichText::new(line).font(regular(12.5)).color(t.text));
                        ui.add_space(8.0);
                        ui.add(egui::ProgressBar::new(if release.size > 0 { got as f32 / release.size as f32 } else { 0.0 }));
                    });
                }
            }
        }
        Phase::Failed(e) => {
            let e = e.clone();
            let mut ok = false;
            window(tr("Update Lumen"), ctx).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new(trf("The update didn't work: {why}", &[("why", &e)])).font(regular(12.5)).color(t.text));
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Lumen carries on as it is. You can get the new version from the Releases page.")).font(regular(11.5)).color(t.text_secondary));
                ui.add_space(12.0);
                ok = widgets::button(ui, tr("OK"), true, true).clicked();
            });
            if ok {
                s.later = true;
                next = Some(Phase::Idle);
            }
        }
    }
    if let Some(p) = next {
        s.phase = p;
    }
    if close_app {
        s.phase = Phase::Idle;
        s.later = true;
        drop(s);
        // The usual close: unsaved local files are asked about, cloud files upload first.
        let _ = app;
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }
}

fn start_download(r: Release, ctx: &Context) -> Phase {
    let done = Arc::new(AtomicU64::new(0));
    let (tx, rx) = channel();
    let (d, ctx, rel) = (done.clone(), ctx.clone(), r.clone());
    std::thread::Builder::new()
        .name("lumen-update".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| install(&rel, &d))).unwrap_or_else(|_| Err("something went wrong while updating".into()));
            let _ = tx.send(result);
            ctx.request_repaint();
        })
        .ok();
    Phase::Downloading { release: r, done, result: rx }
}

fn agent(timeout: u64) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(timeout))).http_status_as_error(false).build().new_agent()
}

/// The latest release, with this system's download.
fn latest() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut resp = agent(30)
        .get(&url)
        .header("User-Agent", "Lumen")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub answered {}", resp.status()));
    }
    let v: serde_json::Value = resp.body_mut().read_json().map_err(|e| e.to_string())?;
    let Some(want) = asset_name() else { return Ok(None) };
    let tag = v["tag_name"].as_str().unwrap_or_default();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let asset = v["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(want)));
    Ok(asset.map(|a| Release {
        version,
        url: a["browser_download_url"].as_str().unwrap_or_default().to_string(),
        size: a["size"].as_u64().unwrap_or(0),
    }))
}

/// "1.10.0" is newer than "1.9"; anything that isn't numbers is never newer.
fn is_newer(new: &str, old: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u64>> {
        v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.parse().ok()).collect()
    }
    match (parts(new), parts(old)) {
        (Some(mut a), Some(mut b)) => {
            let n = a.len().max(b.len());
            a.resize(n, 0);
            b.resize(n, 0);
            a > b
        }
        _ => false,
    }
}

/// Where the swap happens: the program file on Windows and Linux (the AppImage file itself when
/// Lumen runs from one), the Lumen.app bundle on a Mac.
fn target() -> Result<PathBuf, String> {
    if let Some(image) = appimage() {
        return Ok(image);
    }
    let exe = std::env::current_exe().map_err(|e| format!("Lumen's own file wasn't found: {e}"))?;
    let exe = exe.canonicalize().unwrap_or(exe);
    // Windows writes a canonical path in its long form (`\\?\D:\…`, `\\?\UNC\server\…`): the
    // installer refuses a folder with `?` in it, so it gets the usual form (Lumen 1.1 to 1.3 sent the
    // long form, and their updates never installed).
    let exe = plain_path(exe);
    if cfg!(target_os = "macos") {
        // …/Lumen.app/Contents/MacOS/Lumen
        exe.parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .filter(|b| b.extension().is_some_and(|e| e == "app"))
            .map(Path::to_path_buf)
            .ok_or_else(|| "Lumen isn't running from Lumen.app".to_string())
    } else {
        Ok(exe)
    }
}

/// `path` without Windows' long-path prefix: `\\?\D:\x` → `D:\x`, `\\?\UNC\s\x` → `\\s\x`.
fn plain_path(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path
    }
}

fn old_of(target: &Path) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    target.with_file_name(format!(".{name}.old"))
}

/// Download, unpack, swap, and arrange the restart.
fn install(r: &Release, done: &AtomicU64) -> Result<(), String> {
    let target = target()?;
    let dir = target.parent().ok_or("Lumen's folder wasn't found")?.to_path_buf();
    let work = dir.join(".lumen-update");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("Lumen can't write in its folder ({e}). Ask for the new version to be installed by hand."))?;

    // Download
    let archive = work.join(asset_name().unwrap_or("update"));
    let resp = agent(1800).get(&r.url).header("User-Agent", "Lumen").call().map_err(|e| format!("the download didn't start: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("the download answered {}", resp.status()));
    }
    let mut reader = resp.into_body().into_reader();
    let mut file = std::fs::File::create(&archive).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = std::io::Read::read(&mut reader, &mut buf).map_err(|e| format!("the download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut file, &buf[..n]).map_err(|e| e.to_string())?;
        done.fetch_add(n as u64, Ordering::Relaxed);
    }
    drop(file);
    if r.size > 0 && std::fs::metadata(&archive).map(|m| m.len()).unwrap_or(0) != r.size {
        return Err("the download arrived incomplete".into());
    }

    // Windows: the installer does the rest once Lumen has closed, into this same folder.
    if cfg!(windows) {
        return install_after_exit(&archive, &dir, &target, &r.version);
    }

    // AppImage: the new file takes this one's place.
    if appimage().is_some() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&archive, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
        let old = old_of(&target);
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&target, &old).map_err(|e| format!("Lumen couldn't move itself aside ({e})"))?;
        if let Err(e) = std::fs::rename(&archive, &target) {
            let _ = std::fs::rename(&old, &target);
            return Err(format!("the new version couldn't be put in place ({e})"));
        }
        let _ = std::fs::remove_dir_all(&work);
        return relaunch_after_exit(&target);
    }

    // Unpack
    let out = work.join("new");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    unpack(&archive, &out)?;

    // The new program inside what was unpacked
    let fresh = if cfg!(target_os = "macos") {
        out.join("Lumen.app")
    } else if cfg!(windows) {
        out.join("lumen.exe")
    } else {
        out.join("Lumen").join("lumen")
    };
    if !fresh.exists() {
        return Err("the download didn't hold Lumen".into());
    }
    // The team code: a release brings the current locked one (a new password reaches everyone
    // this way); a download without one keeps the code already here.
    if cfg!(target_os = "macos") {
        let (old_code, new_code) = (target.join("Contents/MacOS/team.key"), fresh.join("Contents/MacOS/team.key"));
        if !new_code.is_file() && old_code.is_file() {
            let _ = std::fs::copy(&old_code, &new_code);
        }
    } else {
        let new_code = fresh.with_file_name("team.key");
        if new_code.is_file() {
            std::fs::copy(&new_code, dir.join("team.key")).map_err(|e| format!("the new team code couldn't be saved ({e})"))?;
        }
    }

    // Swap: the running one moves aside, the new one takes its place.
    let old = old_of(&target);
    if old.is_dir() {
        let _ = std::fs::remove_dir_all(&old);
    } else {
        let _ = std::fs::remove_file(&old);
    }
    std::fs::rename(&target, &old).map_err(|e| format!("Lumen couldn't move itself aside ({e})"))?;
    if let Err(e) = std::fs::rename(&fresh, &target) {
        let _ = std::fs::rename(&old, &target);
        return Err(format!("the new version couldn't be put in place ({e})"));
    }
    #[cfg(unix)]
    if !cfg!(target_os = "macos") {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
    }
    let _ = std::fs::remove_dir_all(&work);

    relaunch_after_exit(&target)
}

fn unpack(archive: &Path, out: &Path) -> Result<(), String> {
    let status = if cfg!(target_os = "macos") {
        Command::new("ditto").arg("-x").arg("-k").arg(archive).arg(out).status()
    } else if cfg!(windows) {
        // Windows' own tar (bsdtar) reads zip files.
        let tar = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join("tar.exe")).unwrap_or_else(|| PathBuf::from("tar.exe"));
        hidden(Command::new(tar).arg("-xf").arg(archive).arg("-C").arg(out)).status()
    } else {
        Command::new("tar").arg("-xzf").arg(archive).arg("-C").arg(out).status()
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("the download couldn't be unpacked ({s})")),
        Err(e) => Err(format!("the download couldn't be unpacked ({e})")),
    }
}

/// Windows: the installer's log and its exit code, beside the program (kept at the next start).
fn update_log(dir: &Path) -> PathBuf {
    dir.join(".lumen-update.log")
}

fn update_result(dir: &Path) -> PathBuf {
    dir.join(".lumen-update-result.txt")
}

/// Windows: a small waiter that, once this process has ended, runs the new installer silently into
/// `dir` (the folder Lumen runs from, whether it was installed or unzipped there), then starts
/// Lumen. Meanwhile a small window says Lumen is updating to `version` and opens again by itself, so
/// the closed window doesn't look like a crash. It first waits until nothing runs from `dir` (the
/// tunnel helper is closed if it outlived Lumen; the update folder, which holds the installer, is
/// left out), and tries the installer up to three times. Its exit code goes in [`update_result`],
/// so the next start says when the update didn't finish; the old Lumen is then still in place.
fn install_after_exit(setup: &Path, dir: &Path, exe: &Path, version: &str) -> Result<(), String> {
    powershell(&waiter_script(std::process::id(), setup, dir, exe, version))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("the installer couldn't be started ({e})"))
}

/// The waiter's PowerShell script (see [`install_after_exit`]), waiting for process `pid`.
fn waiter_script(pid: u32, setup: &Path, dir: &Path, exe: &Path, version: &str) -> String {
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let quote = |s: &str| s.replace('\'', "''");
    let prefix = format!("{}\\", dir.to_string_lossy().trim_end_matches('\\'));
    let work = format!("{prefix}.lumen-update\\");
    let line1 = trf("Updating Lumen to {version}…", &[("version", &version)]);
    let line2 = tr("It opens again by itself in a moment.");
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
         $f = $null; \
         try {{ \
           Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
           [Windows.Forms.Application]::EnableVisualStyles(); \
           $f = New-Object Windows.Forms.Form; $f.Text = 'Lumen'; $f.StartPosition = 'CenterScreen'; \
           $f.FormBorderStyle = 'FixedDialog'; $f.ControlBox = $false; $f.TopMost = $true; \
           $f.AutoScaleMode = 'Font'; $f.ClientSize = New-Object Drawing.Size(380, 110); \
           $l = New-Object Windows.Forms.Label; $l.Dock = 'Fill'; $l.TextAlign = 'MiddleCenter'; \
           $l.Font = New-Object Drawing.Font('Segoe UI', 10); \
           $l.Text = '{line1}' + [Environment]::NewLine + '{line2}'; $f.Controls.Add($l); \
           $f.Show(); [Windows.Forms.Application]::DoEvents() \
         }} catch {{ $f = $null }}; \
         function Pump($ms) {{ $end = (Get-Date).AddMilliseconds($ms); \
           do {{ if ($f) {{ [Windows.Forms.Application]::DoEvents() }}; Start-Sleep -Milliseconds 100 }} while ((Get-Date) -lt $end) }}; \
         for ($i = 0; $i -lt 60; $i++) {{ \
           $p = @(Get-Process | Where-Object {{ $_.Path -and $_.Path.StartsWith('{prefix}', [StringComparison]::OrdinalIgnoreCase) \
             -and -not $_.Path.StartsWith('{work}', [StringComparison]::OrdinalIgnoreCase) }}); \
           if ($p.Count -eq 0) {{ break }}; \
           $p | Where-Object {{ $_.ProcessName -eq 'cloudflared' }} | Stop-Process -Force -ErrorAction SilentlyContinue; \
           Pump 1000 }}; \
         $code = -1; \
         for ($t = 0; $t -lt 3; $t++) {{ \
           $s = Start-Process -FilePath '{setup}' -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/DIR=\"{dir}\"','/LOG=\"{log}\"' -PassThru; \
           $null = $s.Handle; while (-not $s.HasExited) {{ Pump 200 }}; \
           $code = $s.ExitCode; if ($code -eq 0) {{ break }}; Pump 5000 }}; \
         Set-Content -LiteralPath '{result}' -Value $code; \
         if ($f) {{ $f.Close() }}; \
         Start-Process -FilePath '{exe}'",
        line1 = quote(&line1),
        line2 = quote(line2),
        prefix = quote(&prefix),
        work = quote(&work),
        setup = q(setup),
        dir = q(dir),
        log = q(&update_log(dir)),
        result = q(&update_result(dir)),
        exe = q(exe),
    );
    script
}

/// Linux AppImage: add Lumen to the app menu (with its icon), pointing at this AppImage file.
/// Named after the window's app id (`local.lumen`), so the taskbar matches the window to it.
/// Rewritten when the file has moved; nothing happens outside an AppImage.
fn register_app_menu() {
    let Some(image) = appimage() else { return };
    let Some(data) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))) else {
        return;
    };
    // The icon ships inside the AppImage, at the top of its unpacked folder.
    if let Some(appdir) = std::env::var_os("APPDIR").map(PathBuf::from) {
        let icon = data.join("icons/hicolor/256x256/apps/local.lumen.png");
        if !icon.is_file()
            && let Some(parent) = icon.parent()
            && std::fs::create_dir_all(parent).is_ok()
        {
            let _ = std::fs::copy(appdir.join("local.lumen.png"), &icon);
        }
    }
    // Desktop entry quoting: the path in double quotes, with ", `, $ and \ escaped.
    let path = image.to_string_lossy().replace('\\', "\\\\\\\\").replace('"', "\\\\\"").replace('`', "\\\\`").replace('$', "\\\\$");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Lumen\nComment=Design app\nExec=\"{path}\" %F\nIcon=local.lumen\nTerminal=false\nCategories=Graphics;2DGraphics;VectorGraphics;\nStartupWMClass=local.lumen\n"
    );
    let file = data.join("applications/local.lumen.desktop");
    if std::fs::read_to_string(&file).is_ok_and(|old| old == entry) {
        return;
    }
    if let Some(parent) = file.parent()
        && std::fs::create_dir_all(parent).is_ok()
    {
        let _ = std::fs::write(&file, entry);
    }
}

/// A small waiter that starts the new version once this process has ended.
fn relaunch_after_exit(target: &Path) -> Result<(), String> {
    let pid = std::process::id();
    let p = target.to_string_lossy().into_owned();
    let spawned = if cfg!(windows) {
        let script = format!("Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Process -FilePath '{}'", p.replace('\'', "''"));
        powershell(&script).spawn()
    } else {
        let start = if cfg!(target_os = "macos") { format!("open -n '{}'", p.replace('\'', "'\\''")) } else { format!("'{}' &", p.replace('\'', "'\\''")) };
        Command::new("sh").arg("-c").arg(format!("while kill -0 {pid} 2>/dev/null; do sleep 1; done; {start}")).spawn()
    };
    spawned.map(|_| ()).map_err(|e| format!("the new version is in place but couldn't be started; open Lumen again ({e})"))
}

/// PowerShell running `script`, with no window. The script goes in encoded (UTF-16LE, base64), so
/// quotes and spaces in paths reach it exactly as written.
fn powershell(script: &str) -> Command {
    use base64::Engine as _;
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand", &encoded]);
    hidden(&mut cmd);
    cmd
}

#[allow(unused_mut)]
fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// After an update: the old program and the unpack folder go.
fn remove_leftovers() {
    let Ok(target) = target() else { return };
    // On Windows the old program may still be closing; try for a little while.
    for _ in 0..20 {
        let old = old_of(&target);
        let gone = if old.is_dir() { std::fs::remove_dir_all(&old).is_ok() } else { std::fs::remove_file(&old).is_ok() || !old.exists() };
        if gone {
            break;
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    if let Some(dir) = target.parent() {
        let _ = std::fs::remove_dir_all(dir.join(".lumen-update"));
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn the_installer_gets_the_usual_form_of_a_folder() {
        use std::path::PathBuf;
        assert_eq!(super::plain_path(PathBuf::from(r"\\?\D:\Apps\Lumen\lumen.exe")), PathBuf::from(r"D:\Apps\Lumen\lumen.exe"));
        assert_eq!(super::plain_path(PathBuf::from(r"\\?\UNC\server\share\lumen.exe")), PathBuf::from(r"\\server\share\lumen.exe"));
        assert_eq!(super::plain_path(PathBuf::from("/Applications/Lumen.app")), PathBuf::from("/Applications/Lumen.app"));
    }

    /// The waiter as Lumen runs it, with stand-ins: a short process for Lumen, an "installer" that
    /// fails (so all three tries and the result file are exercised) and a harmless program to
    /// reopen. It shows the updating window for a moment. Run by hand on Windows:
    /// `cargo test --release -p lumen-ui-egui --lib -- --ignored the_waiter_runs`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn the_waiter_runs_the_installer_and_writes_its_result() {
        use std::path::PathBuf;
        let dir = std::env::temp_dir().join(format!("lumen waiter test {}", std::process::id()));
        std::fs::create_dir_all(dir.join(".lumen-update")).unwrap();
        let stand_in = std::process::Command::new("ping").args(["-n", "2", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let whoami = PathBuf::from(r"C:\Windows\System32\whoami.exe");
        let script = super::waiter_script(stand_in.id(), &whoami, &dir, &whoami, "9.9");
        let started = std::time::Instant::now();
        let status = super::powershell(&script).status().unwrap();
        assert!(status.success(), "the script ran");
        let result = std::fs::read_to_string(super::update_result(&dir)).unwrap();
        assert_ne!(result.trim(), "0", "the failing installer's code is kept");
        // Three tries, five seconds apart, and no minute spent waiting on the folder.
        assert!(started.elapsed().as_secs() < 40, "took {:?}", started.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.1", "1.0"));
        assert!(is_newer("1.10.0", "1.9"));
        assert!(is_newer("v2.0", "1.9.9"));
        assert!(!is_newer("1.0", "1.0.0"));
        assert!(!is_newer("1.0", "1.1"));
        assert!(!is_newer("dev", "1.0"));
    }
}
