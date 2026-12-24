//! Layers copied in one Lumen and pasted in another (another window, or after Lumen restarted)
//! paste exactly: text stays text, auto layout, components, styles and variables come along.
//!
//! Copy puts them in the clipboard's HTML, beside the SVG or text other apps read: the copied
//! file as a `.lumen` archive (every layer, style and variable, but only the images the copied
//! layers and the file's components use) between [`OWN_OPEN`] and [`OWN_CLOSE`], and which layers
//! were copied between [`ROOTS_OPEN`] and [`ROOTS_CLOSE`]. Paste reads them back into the engine
//! clipboard as a copy from another file, so it pastes as a paste between two open files does.

use std::sync::Arc;

use super::clipboard::{copied, paste};
use super::{BTreeSet, Document, EngineError, NodeId, NodeKind, Result, Session, Value, bad, string};

/// The markers around the copied file (base64 of a `.lumen` archive).
pub const OWN_OPEN: &str = "(lumen)";
const OWN_CLOSE: &str = "(/lumen)";
/// The markers around the copied layers' ids and which copy this is.
const ROOTS_OPEN: &str = "(lumenroots)";
const ROOTS_CLOSE: &str = "(/lumenroots)";
/// A copy bigger than this keeps to the SVG and text: the clipboard would carry too much.
const MAX_OWN_BYTES: usize = 96 * 1024 * 1024;

/// This copy's tag, so the Lumen that made it can tell its own copy (still in its engine
/// clipboard, exact) from one another Lumen made.
pub fn own_tag(generation: u64) -> String {
    format!("{}-{generation}", std::process::id())
}

/// The HTML for the system clipboard that carries the engine clipboard's copied layers to another
/// Lumen, with `tag` ([`own_tag`]). `None` when nothing is copied or the copy is too big.
pub fn own_clipboard_html(s: &Session, tag: &str) -> Option<String> {
    use base64::Engine as _;
    let clip = &s.clipboard;
    let source = clip.source.as_ref()?;
    if clip.nodes.is_empty() {
        return None;
    }
    let mut doc: Document = (**source).clone();
    // Only the images the copied layers and the file's components (which instances draw) use.
    let mut keep: BTreeSet<String> = clip.images.keys().cloned().collect();
    let mains: Vec<NodeId> = doc
        .ids()
        .filter(|i| doc.node(*i).is_some_and(|n| matches!(n.kind, NodeKind::Component { .. } | NodeKind::ComponentSet { .. })))
        .collect();
    for m in mains {
        for i in doc.subtree(m) {
            if let Some(n) = doc.node(i) {
                for p in n.fills.iter().chain(n.strokes.iter()) {
                    if let lumen_color::PaintKind::Image(img) = &p.kind {
                        keep.insert(img.image.clone());
                    }
                }
            }
        }
    }
    let images = std::mem::take(&mut doc.images);
    doc.images = images
        .into_iter()
        .filter(|(k, _)| keep.contains(k))
        .map(|(k, v)| {
            let v = v.materialize().unwrap_or(v);
            (k, v)
        })
        .collect();
    let bytes = lumen_format::save_bytes(&doc, None).ok()?;
    if bytes.len() > MAX_OWN_BYTES {
        return None;
    }
    let roots: Vec<String> = clip.nodes.iter().map(|(r, _)| r.0.to_string()).collect();
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!(
        "<meta charset=\"utf-8\"><span data-lumen=\"{ROOTS_OPEN}{tag};{}{ROOTS_CLOSE}\"></span><span data-lumen-file=\"{OWN_OPEN}{b64}{OWN_CLOSE}\"></span>",
        roots.join(",")
    ))
}

/// The tag of the Lumen copy in `html` ([`own_tag`]), or `None` when it holds none.
pub fn own_clipboard_tag(html: &str) -> Option<&str> {
    let (tag, _) = roots_span(html)?;
    Some(tag)
}

fn roots_span(html: &str) -> Option<(&str, &str)> {
    let start = html.find(ROOTS_OPEN)? + ROOTS_OPEN.len();
    let len = html.get(start..)?.find(ROOTS_CLOSE)?;
    let span = html.get(start..start + len)?;
    if span.len() > 1024 * 1024 || !html.contains(OWN_OPEN) {
        return None;
    }
    span.split_once(';')
}

/// Paste layers another Lumen copied, from the clipboard's `html`: `{html, parent?, x?, y?}`.
pub(super) fn paste_own_layers(s: &mut Session, p: &Value) -> Result<Value> {
    use base64::Engine as _;
    const CMD: &str = "edit.pasteLumenLayers";
    let html = string(p, "html").ok_or_else(|| bad(CMD, "pass `html`"))?;
    let (_, ids) = roots_span(&html).ok_or_else(|| bad(CMD, "the HTML holds no layers copied in Lumen"))?;
    let roots: Vec<NodeId> = ids.split(',').filter_map(|x| x.trim().parse::<u64>().ok()).map(NodeId).collect();
    let start = html.find(OWN_OPEN).map(|i| i + OWN_OPEN.len()).ok_or_else(|| bad(CMD, "no copied file"))?;
    let len = html.get(start..).and_then(|r| r.find(OWN_CLOSE)).ok_or_else(|| bad(CMD, "no copied file"))?;
    if len > MAX_OWN_BYTES.div_ceil(3) * 4 + 16 {
        return Err(bad(CMD, "the copy is too big"));
    }
    let b64: String = html[start..start + len].chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| bad(CMD, "the copied file is unreadable"))?;
    let (doc, _) = lumen_format::load_bytes(&bytes).map_err(|e| bad(CMD, &format!("the copied file is unreadable: {e}")))?;
    let roots: Vec<NodeId> = roots.into_iter().filter(|r| doc.node(*r).is_some_and(|n| !n.is_page())).collect();
    if roots.is_empty() {
        return Err(EngineError::Disabled(CMD.into(), "the copied layers came in empty".into()));
    }
    let doc = Arc::new(doc);
    let (nodes, images, bounds) = copied(&doc, &roots);
    let clip = &mut s.clipboard;
    clip.nodes = nodes;
    clip.images = images;
    clip.bounds = bounds;
    // No open file has this id: the paste treats it as a copy from another file of this app, whose
    // styles, variables and components come along.
    clip.source_doc = u64::MAX;
    clip.source = Some(doc);
    clip.source_path = None;
    clip.copied_components = BTreeSet::new();
    clip.layers_generation = clip.layers_generation.wrapping_add(1);
    let mut q = p.clone();
    if let Some(o) = q.as_object_mut() {
        o.remove("html");
    }
    paste(s, &q)
}
