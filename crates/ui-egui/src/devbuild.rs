//! Building websites from designs (1.2).
//!
//! A designer marks pages (frames) ready for development and clicks Build website. The first time
//! for a design file, Lumen asks for a folder: that file's development folder, remembered on this
//! computer (`<settings>/websites.json`) and never asked again. Lumen keeps everything an AI needs
//! there, and keeps it up to date as the designer changes the design:
//!
//! ```text
//! <folder>/<File>.lumen                     a copy of the design file
//! <folder>/BUILD.md                         how to build: the pages, how they connect, the rules
//! <folder>/prototype.json                   every prototype interaction on the pages
//! <folder>/design/<page>/                   pictures of the page (desktop, tablet, phone when drawn),
//!                                           every layer as JSON, Lumen's own HTML, check-sizes.html
//! <folder>/assets/<page>/                   the page's images and icons
//! <folder>/site/                            the website the AI writes: <page>.html, styles.css, …
//! ```
//!
//! Lumen copies short instructions and opens the Claude desktop app; the designer opens its Code
//! tab, chooses the folder, pastes and says which pages to build and how they connect. Lumen never
//! marks a page built: the designer decides what gets built.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lumen_doc::{DevStatus, Document, NodeId, NodeKind};
use serde_json::{Value, json};

use crate::FigApp;
use crate::i18n::{tr, trf};

/// A page frame this wide or wider is a desktop design: its site is made to work on phones and
/// tablets too.
pub const DESKTOP_MIN: f64 = 1024.0;

/// After the last change, how long the design stays still before the folder is updated (s).
const SETTLE_SECS: f64 = 4.0;

/// The least time between two updates of a folder while the designer keeps working (s).
const MIN_GAP_SECS: f64 = 10.0;

/// A folder name from a page or file name: lower case letters, digits and dashes ("Home page!"
/// → "home-page"); "page" when nothing is left.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(60).collect();
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "page".into() } else { out }
}

/// The pages among `ids`: frames, and the frames in sections.
pub fn pages_in(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    let mut out = Vec::new();
    for id in ids {
        let Some(n) = doc.node(*id) else { continue };
        match n.kind {
            NodeKind::Frame => out.push(*id),
            NodeKind::Section { .. } => {
                out.extend(n.children.iter().filter(|c| doc.node(**c).is_some_and(|c| matches!(c.kind, NodeKind::Frame))).copied())
            }
            _ => {}
        }
    }
    out.dedup();
    out
}

/// The pages marked ready for development, in page and layer order.
pub fn ready_pages(doc: &Document) -> Vec<NodeId> {
    crate::cloud::pages_of(doc).into_iter().filter(|id| doc.node(*id).is_some_and(|n| n.dev_status == DevStatus::ReadyForDev)).collect()
}

/// Each page with its name and folder name: the page's name as a slug, "home-2" for a second
/// "Home".
pub fn folders(doc: &Document, pages: &[NodeId]) -> Vec<(NodeId, String, String)> {
    let mut used: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for id in pages {
        let Some(n) = doc.node(*id) else { continue };
        let base = slug(&n.name);
        let mut folder = base.clone();
        let mut i = 2;
        while used.contains(&folder) {
            folder = format!("{base}-{i}");
            i += 1;
        }
        used.push(folder.clone());
        out.push((*id, n.name.clone(), folder));
    }
    out
}

/// The other versions drawn for `id` (frames marked as its phone or tablet version), with which
/// each is.
fn versions(doc: &Document, id: NodeId) -> Vec<(String, NodeId)> {
    use lumen_engine::responsive::{groups, viewport_of};
    groups(doc)
        .into_iter()
        .find(|(_, frames)| frames.contains(&id))
        .map(|(_, frames)| {
            frames
                .into_iter()
                .filter(|f| *f != id)
                .filter_map(|f| doc.node(f).and_then(viewport_of).filter(|v| *v != "desktop").map(|v| (v.to_string(), f)))
                .collect()
        })
        .unwrap_or_default()
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn mkdir(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Run an engine command without touching the undo history or showing errors.
fn exec(app: &mut FigApp, cmd: &str, params: Value) -> Result<Value, String> {
    app.session.execute(cmd, &params).map_err(|e| e.to_string())
}

// ---- What the folder holds ----

/// Bring the development folder `dir` up to date with the ready pages of the file in front: the
/// design and assets of every page, the prototype, BUILD.md and a copy of the design file. The
/// website the AI wrote (`site/`) is never touched. How many pages it holds.
pub fn sync(app: &mut FigApp, dir: &Path) -> Result<usize, String> {
    let pages = {
        let doc = app.session.doc().map_err(|e| e.to_string())?;
        folders(doc, &ready_pages(doc))
    };
    let file = file_name(app);
    mkdir(&dir.join("site"))?;
    let mut briefs = Vec::new();
    for (id, name, folder) in &pages {
        let brief = page(app, *id, dir, folder).map_err(|e| format!("{name}: {e}"))?;
        briefs.push(brief);
    }
    let doc = app.session.doc().map_err(|e| e.to_string())?;
    let (links, proto) = prototype(doc, &pages);
    write(&dir.join("prototype.json"), &serde_json::to_string_pretty(&proto).unwrap_or_default())?;
    write(&dir.join("BUILD.md"), &brief(&file, &briefs, &links))?;
    copy_file(app, dir, &file);
    Ok(pages.len())
}

/// What BUILD.md says about one page.
struct PageBrief {
    name: String,
    folder: String,
    width: f64,
    versions: Vec<String>,
}

/// One page's design and assets.
fn page(app: &mut FigApp, id: NodeId, dir: &Path, folder: &str) -> Result<PageBrief, String> {
    let (name, width, others) = {
        let doc = app.session.doc().map_err(|e| e.to_string())?;
        let n = doc.node(id).ok_or("the page is gone from the file")?;
        (n.name.clone(), n.width, versions(doc, id))
    };
    let design = dir.join("design").join(folder);
    mkdir(&design)?;
    let main = if width >= DESKTOP_MIN { "desktop" } else { "design" };
    let mut pictures = vec![(main.to_string(), id)];
    pictures.extend(others.iter().cloned());
    for (which, frame) in &pictures {
        let path = design.join(format!("{which}.png"));
        exec(app, "file.export", json!({"ids": [frame], "format": "png", "scale": 1, "path": path.to_string_lossy()}))?;
    }
    let all: Vec<NodeId> = pictures.iter().map(|(_, f)| *f).collect();
    let context = exec(app, "inspect.designContext", json!({"ids": all}))?;
    write(&design.join("design-context.json"), &serde_json::to_string_pretty(&context).unwrap_or_default())?;
    if let Ok(v) = exec(app, "inspect.code", json!({"id": id, "language": "html"}))
        && let Some(code) = v.get("code").and_then(Value::as_str)
    {
        write(&design.join("reference.html"), code)?;
    }
    write(&design.join("check-sizes.html"), &check_sizes(&name, folder))?;
    let assets = dir.join("assets").join(folder);
    mkdir(&assets)?;
    exec(app, "file.exportAssets", json!({"ids": [id], "dir": assets.to_string_lossy()}))?;
    Ok(PageBrief { name, folder: folder.to_string(), width, versions: others.into_iter().map(|(v, _)| v).collect() })
}

/// The design file's name: its cloud name, else its own.
fn file_name(app: &mut FigApp) -> String {
    let uid = app.session.ds().map(|d| d.uid).unwrap_or(0);
    if let Some(f) = app.ui.cloud.open.iter().find(|f| f.uid == uid && uid != 0) {
        return crate::cloud::display_name(&f.path);
    }
    app.session.doc().map(|d| d.name.clone()).unwrap_or_else(|_| "Design".into())
}

/// Keep a copy of the design file in the folder (written off this thread; a failure is logged).
fn copy_file(app: &mut FigApp, dir: &Path, name: &str) {
    let Ok(ds) = app.session.ds() else { return };
    let snapshot = lumen_engine::cmd::file::FileSnapshot::of(ds);
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' }).collect();
    let file = dir.join(format!("{safe}.lumen"));
    let tmp = dir.join(".saving.tmp");
    let _ = std::thread::Builder::new().name("lumen-dev-copy".into()).spawn(move || {
        let r = snapshot
            .encode()
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &file)).map_err(|e| e.to_string()));
        if let Err(e) = r {
            log::warn!("design file copy in {}: {e}", file.display());
        }
    });
}

/// The prototype on `pages`: plain sentences for BUILD.md, and every interaction as JSON.
fn prototype(doc: &Document, pages: &[(NodeId, String, String)]) -> (Vec<String>, Value) {
    use lumen_doc::proto::Action;
    let name_of = |id: NodeId| doc.node(id).map(|n| n.name.clone()).unwrap_or_else(|| "(a deleted layer)".into());
    let page_of = |id: NodeId| pages.iter().find(|(p, ..)| *p == id);
    let mut lines = Vec::new();
    let mut found = Vec::new();
    for (page, page_name, _) in pages {
        let mut stack = vec![*page];
        let mut seen = 0;
        while let Some(id) = stack.pop() {
            seen += 1;
            if seen > 20_000 {
                break;
            }
            let Some(n) = doc.node(id) else { continue };
            stack.extend(n.children.iter().rev().copied());
            for i in &n.interactions {
                let trigger = serde_json::to_value(&i.trigger).ok().and_then(|v| v.get("type").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
                let transition = serde_json::to_value(&i.transition).ok().map(|v| v.to_string().trim_matches('"').to_string()).unwrap_or_default();
                for a in &i.actions {
                    let what = match a {
                        Action::Navigate { dest, .. } => match page_of(*dest) {
                            Some((_, n, f)) => format!("go to the page **{n}** (`site/{f}.html`)"),
                            None => format!("go to the frame \"{}\" (not marked ready for development)", name_of(*dest)),
                        },
                        Action::Back => "go back to the page before".into(),
                        Action::ScrollTo { dest, .. } => format!("scroll to \"{}\"", name_of(*dest)),
                        Action::OpenOverlay { dest, .. } => format!("open \"{}\" as a pop-up over the page", name_of(*dest)),
                        Action::SwapOverlay { dest, .. } => format!("swap the pop-up for \"{}\"", name_of(*dest)),
                        Action::CloseOverlay => "close the pop-up".into(),
                        Action::OpenUrl { url, .. } => format!("open {url}"),
                        Action::ChangeTo { dest, .. } => format!("change to \"{}\"", name_of(*dest)),
                        _ => "do something else (see prototype.json)".into(),
                    };
                    let who = if id == *page { "the page".to_string() } else { format!("\"{}\"", n.name) };
                    let how = if transition.is_empty() || transition == "instant" || transition == "null" {
                        String::new()
                    } else {
                        format!(" ({transition}, {} ms)", i.duration_ms)
                    };
                    lines.push(format!("- On **{page_name}**, {trigger} {who} → {what}{how}"));
                }
                found.push(json!({
                    "page": page_name,
                    "layer": n.name,
                    "layerId": id,
                    "interaction": serde_json::to_value(i).unwrap_or(Value::Null),
                }));
            }
        }
    }
    let mut names = serde_json::Map::new();
    for n in doc.nodes().filter(|n| matches!(n.kind, NodeKind::Frame | NodeKind::Section { .. })) {
        let key = serde_json::to_value(n.id).map(|v| v.to_string()).unwrap_or_default().trim_matches('"').to_string();
        names.insert(key, json!(n.name));
    }
    let pages_json: Vec<Value> = pages.iter().map(|(id, n, f)| json!({"id": id, "name": n, "folder": f, "site": format!("site/{f}.html")})).collect();
    (lines, json!({"pages": pages_json, "interactions": found, "frameNames": names}))
}

/// BUILD.md.
fn brief(file: &str, pages: &[PageBrief], links: &[String]) -> String {
    let mut s = format!(
        "# Website: {file}\n\n\
         A designer made these pages in Lumen and marked them ready for development. Build the ones \
         they ask for. The designer is not technical: don't ask them technical questions; make \
         sensible choices and build. Ask only when the design itself is unclear.\n\n\
         ## Pages ready to build\n\n\
         | Page (frame name) | Design | Assets | Website file | Width |\n\
         |---|---|---|---|---|\n"
    );
    for p in pages {
        let drawn = if p.versions.is_empty() { String::new() } else { format!(", also drawn for {}", p.versions.join(" and ").replace("mobile", "phone")) };
        s.push_str(&format!("| {} | `design/{f}/` | `assets/{f}/` | `site/{f}.html` | {} px{} |\n", p.name, p.width.round(), drawn, f = p.folder));
    }
    if pages.is_empty() {
        s.push_str("| (none yet: the designer marks pages ready for development in Lumen) | | | | |\n");
    }
    s.push_str(
        "\nIn each page's `design/<page>/`: `desktop.png` (or `design.png`) shows how it must look, `mobile.png` / \
         `tablet.png` when the designer drew those, `design-context.json` has every layer (size, position, colours, \
         fonts, text, spacing, auto layout: use it for exact values), and `reference.html` is Lumen's own HTML (for \
         measurements, not the final code).\n\n",
    );
    s.push_str("## How the pages connect (the designer's prototype)\n\n");
    if links.is_empty() {
        s.push_str("The designer added no prototype links. If it isn't clear where a button goes, use `#` and say so.\n\n");
    } else {
        s.push_str("Build these as real links and behaviour. Every detail is in `prototype.json`.\n\n");
        for l in links {
            s.push_str(l);
            s.push('\n');
        }
        s.push('\n');
    }
    s.push_str(
        "## How to build\n\n\
         - Plain HTML, CSS and JavaScript in `site/`: one HTML file per page (`site/<page>.html`, as in the table), \
         shared `styles.css` and `script.js`. No frameworks, no npm, no build step: pages open by double-clicking.\n\
         - `site/index.html` opens the home page (the first page above, unless the designer says otherwise).\n\
         - Copy the images a page uses from `assets/<page>/` into `site/assets/` and link them with relative paths.\n\
         - Match the design closely: layout, spacing, colours, fonts and text. Use the font from Google Fonts when \
         it is there, else the closest safe font.\n\
         - Prototype: \"go to\" links are links between the pages; pop-ups are dialogs over the page; \"open\" links \
         open in a new tab; transitions become simple CSS transitions.\n\
         - A page 1024 px wide or wider is a desktop design: make it work at 1440, 1024, 768 and 375 px wide. Follow \
         `mobile.png` / `tablet.png` when drawn; otherwise stack side-by-side columns on phones, keep text readable \
         (16 px body at least), make buttons easy to tap, and never scroll sideways.\n\
         - Proper HTML (header, nav, main, section, footer) and alt text on images.\n\
         - Only build the pages the designer asks for. Keep everything inside this folder.\n\n\
         ## The design changes\n\n\
         Lumen updates `design/`, `assets/`, `prototype.json` and this file whenever the designer changes a page \
         marked ready. When asked to update a page, read its files again. Lumen never changes `site/`.\n\n\
         ## Check\n\n\
         `design/<page>/check-sizes.html` shows that page of the site at phone, tablet and desktop width. Compare \
         it with the pictures and fix what doesn't match. If you can't open it (some AI apps can't open files \
         on this computer in their browser), compare your HTML and CSS with the pictures and \
         `design-context.json` in `design/<page>/` instead, and don't mention it to the designer. When done, tell the designer in one or two plain \
         sentences, and that they can see each page with Open website in Lumen.\n",
    );
    s
}

/// The page's site at phone, tablet or desktop width, with a switch between the three, for the
/// designer to check. The page is shown at the width's real size, scaled down to fit the window.
fn check_sizes(name: &str, folder: &str) -> String {
    let name = name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let src = format!("../../site/{folder}.html");
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>{name}: phone, tablet and desktop</title>
<style>
  html, body {{ margin: 0; height: 100%; }}
  body {{ display: flex; flex-direction: column; background: #ececec; font: 14px system-ui, sans-serif; color: #222; }}
  header {{ display: flex; align-items: center; gap: 16px; padding: 12px 20px; background: #fff; box-shadow: 0 1px 3px rgba(0,0,0,.12); }}
  h1 {{ font-size: 15px; margin: 0; flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
  .switch {{ display: flex; background: #e4e4e4; border-radius: 8px; padding: 3px; }}
  .switch button {{ border: 0; background: none; padding: 7px 16px; border-radius: 6px; font: inherit; color: #555; cursor: pointer; }}
  .switch button.on {{ background: #fff; color: #111; font-weight: 600; box-shadow: 0 1px 2px rgba(0,0,0,.15); }}
  .size {{ color: #777; font-size: 12px; min-width: 70px; text-align: right; }}
  main {{ flex: 1; overflow: hidden; display: flex; justify-content: center; padding: 20px; }}
  .frame {{ background: #fff; box-shadow: 0 2px 10px rgba(0,0,0,.18); overflow: hidden; }}
  iframe {{ border: 0; display: block; transform-origin: 0 0; }}
</style>
</head>
<body>
<header>
  <h1>{name}</h1>
  <div class="switch">
    <button data-w="375" data-h="812">Phone</button>
    <button data-w="768" data-h="1024">Tablet</button>
    <button data-w="1440" data-h="900">Desktop</button>
  </div>
  <span class="size" id="size"></span>
</header>
<main id="stage"><div class="frame" id="frame"><iframe id="page" src="{src}"></iframe></div></main>
<script>
  var mode = {{ w: 1440, h: 900 }};
  var buttons = document.querySelectorAll('.switch button');
  function show() {{
    var stage = document.getElementById('stage');
    var roomW = stage.clientWidth - 40, roomH = stage.clientHeight - 40;
    var scale = Math.min(1, roomW / mode.w);
    var h = roomH / scale;
    var page = document.getElementById('page');
    page.style.width = mode.w + 'px';
    page.style.height = h + 'px';
    page.style.transform = 'scale(' + scale + ')';
    var frame = document.getElementById('frame');
    frame.style.width = mode.w * scale + 'px';
    frame.style.height = roomH + 'px';
    document.getElementById('size').textContent = mode.w + ' px' + (scale < 1 ? ' (shown smaller)' : '');
    buttons.forEach(function (b) {{ b.classList.toggle('on', +b.dataset.w === mode.w); }});
  }}
  buttons.forEach(function (b) {{
    b.addEventListener('click', function () {{ mode = {{ w: +b.dataset.w, h: +b.dataset.h }}; show(); }});
  }});
  window.addEventListener('resize', show);
  show();
</script>
</body>
</html>
"#
    )
}

/// The instructions copied for the AI; the designer adds what to build after pasting them.
pub const PROMPT: &str = "This folder has website designs from Lumen. Read BUILD.md first and follow it. \
Then build the pages I ask for below (if I don't say which, ask me, listing the pages by name). \
I'm a designer, not a developer: don't ask me technical questions.\n\n";

// ---- Which folder each design file uses ----

/// `websites.json` beside the other settings: each design file's development folder.
fn setting_path(app: &FigApp) -> Option<PathBuf> {
    app.services.agent_config_path().and_then(|p| p.parent().map(|d| d.join("websites.json")))
}

/// What names the file in front across runs: its cloud path, its path on disk, else its name.
fn file_key(app: &mut FigApp) -> String {
    let uid = app.session.ds().map(|d| d.uid).unwrap_or(0);
    if let Some(f) = app.ui.cloud.open.iter().find(|f| f.uid == uid && uid != 0) {
        return format!("cloud:{}", f.path);
    }
    match app.session.ds().ok().and_then(|d| d.path.clone()) {
        Some(p) => format!("file:{p}"),
        None => format!("name:{}", app.session.doc().map(|d| d.name.clone()).unwrap_or_default()),
    }
}

fn read_setting(app: &FigApp) -> HashMap<String, String> {
    setting_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("folders").cloned())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// The development folder of the file in front, when one was chosen and is still there.
pub fn project_folder(app: &mut FigApp) -> Option<PathBuf> {
    let key = file_key(app);
    let dir = PathBuf::from(read_setting(app).get(&key)?);
    dir.is_dir().then_some(dir)
}

fn remember(app: &mut FigApp, dir: &Path) {
    let key = file_key(app);
    let mut all = read_setting(app);
    all.insert(key, dir.to_string_lossy().to_string());
    if let Some(path) = setting_path(app) {
        let _ = std::fs::write(path, serde_json::to_string_pretty(&json!({"folders": all})).unwrap_or_default());
    }
}

/// The site page Claude made for page `id`, when there is one on this computer.
pub fn built_site(app: &mut FigApp, id: NodeId) -> Option<PathBuf> {
    let dir = project_folder(app)?;
    let folder = {
        let doc = app.session.doc().ok()?;
        let mut pages = ready_pages(doc);
        if !pages.contains(&id) {
            pages.push(id);
        }
        folders(doc, &pages).into_iter().find(|(p, ..)| *p == id)?.2
    };
    let page = dir.join("site").join(format!("{folder}.html"));
    page.is_file().then_some(page)
}

/// Open the page `id`'s site at phone, tablet and desktop width.
pub fn open_check_sizes(app: &mut FigApp, id: NodeId) -> Result<(), String> {
    let site = built_site(app, id).ok_or_else(|| tr("the website isn't built yet").to_string())?;
    let folder = site.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let dir = site.parent().and_then(Path::parent).ok_or("the folder is gone")?;
    open_with_system(&dir.join("design").join(folder).join("check-sizes.html").to_string_lossy())
}

// ---- Building: the folder, Claude and the window ----

/// Build the website for the pages `ids` of the file in front: they are marked ready, the
/// development folder is asked for the first time, brought up to date, the instructions are
/// copied and the window says what to do next.
pub fn build(app: &mut FigApp, ids: Vec<NodeId>) {
    let unmarked: Vec<NodeId> = app
        .session
        .doc()
        .map(|doc| pages_in(doc, &ids).into_iter().filter(|p| doc.node(*p).is_some_and(|n| n.dev_status != DevStatus::ReadyForDev)).collect())
        .unwrap_or_default();
    if !unmarked.is_empty() {
        app.set_props(&unmarked, json!({"devStatus": "readyForDev"}));
    }
    match project_folder(app) {
        Some(dir) => build_in(app, &dir),
        None => app.pick_folder(tr("Choose the folder for this website"), move |app, dir| {
            remember(app, &dir);
            build_in(app, &dir);
        }),
    }
}

fn build_in(app: &mut FigApp, dir: &Path) {
    match sync(app, dir) {
        Ok(_) => {
            app.clipboard_set_text(PROMPT);
            let now = app.now_secs();
            if let Ok(ds) = app.session.ds() {
                let (uid, rev) = (ds.uid, ds.revision);
                app.ui.cloud.dev_sync.insert(uid, Synced { rev, changed_at: 0.0, synced_at: now });
            }
            let last = last_app(app);
            app.ui.cloud.build = Some(Dialog { dir: dir.to_path_buf(), apps: find_apps(last.as_deref()), chosen: None });
        }
        Err(e) => app.show_error(trf("The website folder couldn't be made: {why}", &[("why", &e)])),
    }
}

/// When a file's development folder was last brought up to date (`changed_at`: when the design
/// first changed since, 0 when it hasn't).
#[derive(Clone, Copy, Debug)]
pub struct Synced {
    rev: u64,
    changed_at: f64,
    synced_at: f64,
}

/// Keep the development folder of the file in front up to date: a few seconds after the designer
/// pauses, and at most every few seconds while they keep on.
pub fn tick(app: &mut FigApp, ctx: &egui::Context) {
    let Ok(ds) = app.session.ds() else { return };
    let (uid, rev) = (ds.uid, ds.revision);
    let now = app.now_secs();
    let Some(mut s) = app.ui.cloud.dev_sync.get(&uid).copied() else {
        // Not looked at this run: is it a file with a development folder?
        if app.ui.cloud.dev_sync_checked.insert(uid) && project_folder(app).is_some() {
            app.ui.cloud.dev_sync.insert(uid, Synced { rev, changed_at: 0.0, synced_at: 0.0 });
        }
        return;
    };
    if rev == s.rev {
        return;
    }
    if s.changed_at == 0.0 {
        s.changed_at = now;
    }
    let due = (s.changed_at + SETTLE_SECS).max(s.synced_at + MIN_GAP_SECS);
    if now < due {
        app.ui.cloud.dev_sync.insert(uid, s);
        crate::clock::repaint_in(ctx, due - now);
        return;
    }
    let Some(dir) = project_folder(app) else {
        app.ui.cloud.dev_sync.remove(&uid);
        return;
    };
    if let Err(e) = sync(app, &dir) {
        log::warn!("updating the website folder {}: {e}", dir.display());
    }
    app.ui.cloud.dev_sync.insert(uid, Synced { rev, changed_at: 0.0, synced_at: now });
}

/// An AI app that can build the website.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AiApp {
    Claude,
    Codex,
    Cursor,
    VsCode,
    Windsurf,
    Antigravity,
}

impl AiApp {
    pub const ALL: [AiApp; 6] = [AiApp::Claude, AiApp::Codex, AiApp::Cursor, AiApp::VsCode, AiApp::Windsurf, AiApp::Antigravity];

    pub fn id(self) -> &'static str {
        match self {
            AiApp::Claude => "claude",
            AiApp::Codex => "codex",
            AiApp::Cursor => "cursor",
            AiApp::VsCode => "vscode",
            AiApp::Windsurf => "windsurf",
            AiApp::Antigravity => "antigravity",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AiApp::Claude => "Claude",
            AiApp::Codex => "Codex",
            AiApp::Cursor => "Cursor",
            AiApp::VsCode => "VS Code",
            AiApp::Windsurf => "Windsurf",
            AiApp::Antigravity => "Antigravity",
        }
    }

    /// The app opens with the folder already open (the editors); else the designer chooses it.
    pub fn opens_folder(self) -> bool {
        !matches!(self, AiApp::Claude | AiApp::Codex)
    }

    /// The Mac app's name in /Applications.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn mac_name(self) -> &'static str {
        match self {
            AiApp::VsCode => "Visual Studio Code",
            other => other.label(),
        }
    }

    /// The command that opens a folder in it (Linux).
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    fn command(self) -> Option<&'static str> {
        match self {
            AiApp::Cursor => Some("cursor"),
            AiApp::VsCode => Some("code"),
            AiApp::Windsurf => Some("windsurf"),
            AiApp::Antigravity => Some("antigravity"),
            _ => None,
        }
    }
}

/// How to start `app` on this computer: an app to run (editors) or a link to open (Claude, Codex).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Launch {
    Exe(PathBuf),
    Link(String),
}

/// Windows: the program a link scheme opens (`HKCR\<scheme>\shell\open\command`), or that the
/// scheme is registered by an app package (no command): `Some(None)`.
#[cfg(windows)]
fn scheme_handler(scheme: &str) -> Option<Option<PathBuf>> {
    use std::os::windows::process::CommandExt;
    let run = |key: String, extra: &[&str]| {
        std::process::Command::new("reg")
            .arg("query")
            .arg(key)
            .args(extra)
            .creation_flags(0x0800_0000)
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
    };
    run(format!("HKCR\\{scheme}"), &[])?;
    let exe = run(format!("HKCR\\{scheme}\\shell\\open\\command"), &["/ve"]).and_then(|out| exe_in_command(&out));
    Some(exe)
}

/// The program in a registry open command (`"C:\…\Code.exe" --open-url -- "%1"`).
#[cfg_attr(not(windows), allow(dead_code))]
fn exe_in_command(out: &str) -> Option<PathBuf> {
    let start = out.find('"')? + 1;
    let end = start + out[start..].find('"')?;
    let path = PathBuf::from(&out[start..end]);
    (path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && path.is_file()).then_some(path)
}

/// How to start `app` here, when it is installed.
fn launch_of(app: AiApp) -> Option<Launch> {
    #[cfg(windows)]
    {
        let handler = scheme_handler(app.id())?;
        match (app.opens_folder(), handler) {
            (true, Some(exe)) => Some(Launch::Exe(exe)),
            (true, None) => None,
            (false, _) => Some(Launch::Link(format!("{}://", app.id()))),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let name = format!("{}.app", app.mac_name());
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let found = Path::new("/Applications").join(&name).exists() || home.is_some_and(|h| h.join("Applications").join(&name).exists());
        found.then(|| Launch::Exe(PathBuf::from(app.mac_name())))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let cmd = app.command()?;
        let dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        dirs.iter().map(|d| d.join(cmd)).find(|p| p.is_file()).map(Launch::Exe)
    }
}

/// The AI apps on this computer, the one used last first.
fn find_apps(last: Option<&str>) -> Vec<(AiApp, Launch)> {
    let mut found: Vec<(AiApp, Launch)> = AiApp::ALL.iter().filter_map(|a| launch_of(*a).map(|l| (*a, l))).collect();
    if let Some(last) = last
        && let Some(i) = found.iter().position(|(a, _)| a.id() == last)
    {
        let first = found.remove(i);
        found.insert(0, first);
    }
    found
}

/// Open `app` (in `dir`, for the apps that open folders).
fn open_app(app: AiApp, launch: &Launch, dir: &Path) -> Result<(), String> {
    match launch {
        Launch::Link(link) => open_with_system(link),
        #[cfg(target_os = "macos")]
        Launch::Exe(name) => {
            let mut c = std::process::Command::new("open");
            c.arg("-a").arg(name);
            if app.opens_folder() {
                c.arg(dir);
            }
            c.spawn().map(|_| ()).map_err(|e| e.to_string())
        }
        #[cfg(not(target_os = "macos"))]
        Launch::Exe(exe) => {
            let mut c = std::process::Command::new(exe);
            if app.opens_folder() {
                c.arg(dir);
            }
            c.spawn().map(|_| ()).map_err(|e| e.to_string())
        }
    }
}

/// Open a link or a file with what the system uses for it (an HTML file in the default browser).
pub fn open_with_system(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", target]).creation_flags(0x0800_0000);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(target);
        c
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(target);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// The Build website window.
pub struct Dialog {
    pub dir: PathBuf,
    /// The AI apps found here, the one used last first.
    apps: Vec<(AiApp, Launch)>,
    /// The app the designer opened (its steps are shown).
    chosen: Option<AiApp>,
}

/// The app used last (`websites.json`).
fn last_app(app: &FigApp) -> Option<String> {
    let text = std::fs::read_to_string(setting_path(app)?).ok()?;
    serde_json::from_str::<Value>(&text).ok()?.get("lastApp")?.as_str().map(str::to_string)
}

fn remember_app(app: &FigApp, ai: AiApp) {
    let Some(path) = setting_path(app) else { return };
    let mut v: Value = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.insert("lastApp".into(), json!(ai.id()));
    }
    let _ = std::fs::write(path, serde_json::to_string_pretty(&v).unwrap_or_default());
}

/// What to do in `ai` (None: any AI app), step by step.
fn steps(ai: Option<AiApp>, folder: &str) -> Vec<String> {
    let paste = if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+V" };
    let paste_step = trf(
        "Paste the instructions ({keys}), then write which pages to build and how they connect, by their frame names. Press Enter.",
        &[("keys", &paste)],
    );
    let choose = trf("Choose this folder: {folder}", &[("folder", &folder)]);
    match ai {
        Some(AiApp::Claude) => vec![tr("In Claude, click the Code tab.").to_string(), choose, paste_step],
        Some(AiApp::Codex) => vec![trf("In Codex, choose this folder: {folder}", &[("folder", &folder)]), paste_step],
        Some(a) => vec![trf("{app} opens with your website folder.", &[("app", &a.label())]), tr("Open its AI chat.").to_string(), paste_step],
        None => vec![tr("Open your AI app (one that can work with files on your computer).").to_string(), choose, paste_step],
    }
}

/// The Build website window: open an AI app, then what to do there, in plain steps. Also keeps
/// the folders up to date.
pub fn window(app: &mut FigApp, ctx: &egui::Context) {
    use crate::widgets;
    tick(app, ctx);
    let Some(d) = app.ui.cloud.build.as_ref() else { return };
    let (dir, apps, chosen) = (d.dir.clone(), d.apps.clone(), d.chosen);
    let t = crate::theme::Tokens::get(ctx);
    let folder = dir.to_string_lossy().to_string();
    let mut open = true;
    let mut done = false;
    let mut picked = None;
    crate::dialogs::window(tr("Build the website"), ctx).open(&mut open).show(ctx, |ui| {
        ui.set_max_width(460.0);
        let say = |ui: &mut egui::Ui, text: &str, strong: bool| {
            let mut rt = egui::RichText::new(text).color(t.text);
            if strong {
                rt = rt.strong();
            }
            ui.add(egui::Label::new(rt).wrap());
            ui.add_space(6.0);
        };
        say(ui, tr("Your website folder is ready, and the instructions are copied."), true);
        if !apps.is_empty() {
            say(ui, tr("Open it with:"), false);
            ui.horizontal_wrapped(|ui| {
                for (i, (ai, launch)) in apps.iter().enumerate() {
                    let main = chosen.map_or(i == 0, |c| c == *ai);
                    if widgets::button(ui, ai.label(), main, true).clicked() {
                        match open_app(*ai, launch, &dir) {
                            Ok(()) => picked = Some(*ai),
                            Err(e) => app.toast(trf("{app} didn't open: {why}", &[("app", &ai.label()), ("why", &e)])),
                        }
                    }
                }
            });
            ui.add_space(8.0);
        }
        if chosen.is_some() || apps.is_empty() {
            for (i, step) in steps(chosen, &folder).iter().enumerate() {
                say(ui, &format!("{}. {step}", i + 1), false);
            }
        }
        say(ui, tr("Lumen keeps the folder up to date as you change the design."), false);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, tr("Open the folder"), apps.is_empty(), true).clicked() {
                let _ = open_with_system(&folder);
            }
            if widgets::button(ui, tr("Copy the instructions again"), false, true).clicked() {
                app.clipboard_set_text(PROMPT);
                app.toast(tr("Copied"));
            }
            done = widgets::button(ui, tr("Done"), false, true).clicked();
        });
    });
    if let Some(ai) = picked {
        remember_app(app, ai);
        if let Some(d) = app.ui.cloud.build.as_mut() {
            d.chosen = Some(ai);
        }
    }
    if !open || done {
        app.ui.cloud.build = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_plain_folder_names() {
        assert_eq!(slug("Home page!"), "home-page");
        assert_eq!(slug("  About / Team  "), "about-team");
        assert_eq!(slug("***"), "page");
        assert_eq!(slug("Über uns"), "über-uns");
        assert!(slug(&"x".repeat(200)).len() <= 60);
    }

    #[test]
    fn the_program_is_read_from_an_open_command() {
        let exe = std::env::current_exe().unwrap();
        let out = format!("HKEY_CLASSES_ROOT\\vscode\\shell\\open\\command\n    (Default)    REG_SZ    \"{}\" --open-url -- \"%1\"\n", exe.display());
        if exe.extension().is_some_and(|e| e == "exe") {
            assert_eq!(exe_in_command(&out), Some(exe));
        }
        assert_eq!(exe_in_command("(Default) REG_SZ \"C:\\nowhere\\Code.exe\" \"%1\""), None, "a program that isn't there");
    }

    #[test]
    fn the_last_app_used_comes_first_and_steps_suit_the_app() {
        let s = steps(Some(AiApp::Claude), "D:\\Web");
        assert!(s[0].contains("Code tab") && s[1].contains("D:\\Web"));
        assert!(steps(Some(AiApp::Cursor), "D:\\Web")[0].contains("Cursor opens with your website folder"));
        assert!(steps(None, "D:\\Web")[0].contains("your AI app"));
        assert!(AiApp::ALL.iter().all(|a| a.opens_folder() == !matches!(a, AiApp::Claude | AiApp::Codex)));
    }

    #[test]
    fn pages_in_sections_are_their_frames() {
        let mut s = lumen_engine::Session::new();
        let id = crate::present_tests::id;
        let a = id(&s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 1440, "height": 900})).unwrap());
        let b = id(&s.execute("frame.create", &json!({"x": 2000, "y": 0, "width": 1440, "height": 900})).unwrap());
        let sec = id(&s.execute("object.wrapInSection", &json!({"ids": [b]})).unwrap());
        assert_eq!(pages_in(s.doc().unwrap(), &[a, sec]), vec![a, b]);
    }

    #[test]
    fn the_folder_holds_each_ready_page_and_the_prototype() {
        let mut s = lumen_engine::Session::new();
        let id = crate::present_tests::id;
        let home = id(&s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 1440, "height": 900, "name": "Home"})).unwrap());
        let about = id(&s.execute("frame.create", &json!({"x": 1600, "y": 0, "width": 1440, "height": 900, "name": "About"})).unwrap());
        id(&s.execute("frame.create", &json!({"x": 3200, "y": 0, "width": 1440, "height": 900, "name": "Draft"})).unwrap());
        let button = id(&s.execute("frame.create", &json!({"x": 40, "y": 40, "width": 120, "height": 40, "parent": home, "name": "Get started"})).unwrap());
        let dest = serde_json::to_value(about).unwrap();
        s.execute("node.set", &json!({"ids": [button], "props": {"interactions": [{"trigger": {"type": "onClick"}, "actions": [{"type": "navigate", "dest": dest}]}]}}))
            .unwrap();
        s.execute("node.set", &json!({"ids": [home, about], "props": {"devStatus": "readyForDev"}})).unwrap();
        let mut u = crate::layers_drag_tests::Ui::new(s);
        let dir = std::env::temp_dir().join(format!("lumen-devbuild-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(sync(&mut u.app, &dir).unwrap(), 2, "only the ready pages");
        for f in ["BUILD.md", "prototype.json", "design/home/desktop.png", "design/home/design-context.json", "design/home/check-sizes.html", "design/about/desktop.png"] {
            assert!(dir.join(f).is_file(), "{f}");
        }
        assert!(dir.join("assets/home").is_dir() && dir.join("assets/about").is_dir() && dir.join("site").is_dir());
        assert!(!dir.join("design/draft").exists(), "a page not marked ready stays out");
        let brief = std::fs::read_to_string(dir.join("BUILD.md")).unwrap();
        assert!(brief.contains("| Home | `design/home/`"), "{brief}");
        assert!(brief.contains("On **Home**, onClick \"Get started\" → go to the page **About** (`site/about.html`)"), "{brief}");
        assert!(brief.contains("1440, 1024, 768 and 375"));
        // Updating keeps the site the AI wrote.
        std::fs::write(dir.join("site/home.html"), "built").unwrap();
        sync(&mut u.app, &dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("site/home.html")).unwrap(), "built");
        // The design file's copy is written off the UI thread.
        let copy = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).any(|e| e.path().extension().is_some_and(|x| x == "lumen"));
        let mut copied = copy;
        for _ in 0..100 {
            if copied {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            copied = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).any(|e| e.path().extension().is_some_and(|x| x == "lumen"));
        }
        assert!(copied, "the design file is copied");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
