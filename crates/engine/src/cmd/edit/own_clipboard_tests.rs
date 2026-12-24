//! Layers copied in one Lumen paste exactly in another (another window, or after a restart):
//! text stays text and auto layout stays, not the SVG other apps get.

use serde_json::{Value, json};

use crate::{Session, params};
use lumen_doc::{NodeId, NodeKind};

fn ex(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"))
}

fn id(v: &Value) -> NodeId {
    params::id_of(&v["id"]).unwrap()
}

#[test]
fn a_copy_pastes_in_another_lumen_with_its_text_and_auto_layout() {
    let mut a = Session::new();
    let card = id(&ex(&mut a, "frame.create", json!({"x": 40, "y": 40, "width": 300, "height": 200})));
    ex(&mut a, "node.set", json!({"id": card, "props": {"name": "Card", "layout": "vertical", "padding": 24, "gap": 12, "sizingV": "hug"}}));
    ex(&mut a, "text.create", json!({"text": "Up from 44.7% a year earlier.", "x": 0, "y": 0, "parent": card}));
    ex(&mut a, "edit.copy", json!({"ids": [card]}));
    let tag = super::own_tag(a.clipboard.layers_generation);
    let html = super::own_clipboard_html(&a, &tag).expect("the copy carries Lumen layers");
    assert_eq!(super::own_clipboard_tag(&html), Some(tag.as_str()));

    // Another Lumen: nothing in its engine clipboard, only the system clipboard's HTML.
    let mut b = Session::new();
    let r = ex(&mut b, "edit.pasteLumenLayers", json!({"html": html, "x": 0, "y": 0}));
    let pasted = params::id_of(&r["ids"][0]).expect("a pasted layer");
    let doc = b.doc().unwrap();
    let frame = doc.node(pasted).unwrap();
    assert_eq!(frame.name, "Card");
    assert!(frame.layout.is_some(), "auto layout stays");
    let child = doc.node(frame.children[0]).unwrap();
    match &child.kind {
        NodeKind::Text(t) => assert_eq!(t.characters, "Up from 44.7% a year earlier."),
        other => panic!("text became {other:?}"),
    }
}

#[test]
fn html_without_a_lumen_copy_is_not_read_as_one() {
    assert_eq!(super::own_clipboard_tag("<b>hello</b>"), None);
    let mut b = Session::new();
    assert!(b.execute("edit.pasteLumenLayers", &json!({"html": "<b>hello</b>"})).is_err());
}
