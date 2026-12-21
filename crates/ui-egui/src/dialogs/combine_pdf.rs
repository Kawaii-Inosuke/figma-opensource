//! "Combine into one PDF": the selected frames as the pages of one PDF. The dialog previews the pages
//! in order; drag a page to move it, × leaves it out. The file is named here and saved into the
//! folder picked here (the browser downloads it instead). Runs `file.exportFramesPdf {ids, path}`.

use std::path::PathBuf;

use egui::{Align2, Color32, Context, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use frameforge_doc::{Document, ExportSetting, NodeId};
use serde_json::{Value, json};

use super::{FigApp, Tokens, regular, tr, trf, trn, window};

/// The open dialog: the pages in order, the file name (without .pdf) and the folder.
#[derive(Clone, Debug)]
pub struct CombinePdf {
    pub ids: Vec<NodeId>,
    pub name: String,
    pub dir: Option<PathBuf>,
    /// The page being dragged (its index in `ids`).
    drag: Option<usize>,
}

const COLS: usize = 4;
const CELL: egui::Vec2 = vec2(150.0, 210.0);
const GAP: f32 = 12.0;

/// Open the dialog for `ids` (the selection, in reading order), named after the file.
pub(crate) fn open(app: &mut FigApp, ids: &[NodeId]) {
    let Ok(doc) = app.session.doc() else { return };
    let ids = reading_order(doc, ids);
    if ids.is_empty() {
        return;
    }
    let dir = app.ui.combine_pdf_dir.clone().or_else(default_dir);
    app.ui.combine_pdf = Some(CombinePdf { ids, name: doc.name.clone(), dir, drag: None });
}

/// The layers top to bottom, then left to right (rows of frames read like text).
fn reading_order(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    let mut v: Vec<(NodeId, f32, f32)> =
        ids.iter().filter_map(|i| doc.world_bounds(*i).map(|b| (*i, b.y0 as f32, b.x0 as f32))).collect();
    // Same row when their tops are within half a frame of each other.
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut rows: Vec<Vec<(NodeId, f32, f32)>> = Vec::new();
    for it in v {
        match rows.last_mut() {
            Some(r) if (it.1 - r[0].1).abs() < 200.0 => r.push(it),
            _ => rows.push(vec![it]),
        }
    }
    rows.into_iter().flat_map(|mut r| {
        r.sort_by(|a, b| a.2.total_cmp(&b.2));
        r.into_iter().map(|x| x.0)
    }).collect()
}

fn default_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)?;
    let docs = home.join("Documents");
    Some(if docs.is_dir() { docs } else { home })
}

pub(super) fn dialog(app: &mut FigApp, ctx: &Context) {
    let Some(mut st) = app.ui.combine_pdf.take() else { return };
    let Ok(ds) = app.session.ds() else { return };
    let doc = ds.doc.clone();
    let revision = ds.revision;
    st.ids.retain(|i| doc.node(*i).is_some());
    let t = Tokens::get(ctx);
    let downloads = app.services.downloads();
    let mut open = true;
    let (mut export, mut cancel, mut pick) = (false, false, false);
    let title = tr("Combine into one PDF");
    window(title, ctx).open(&mut open).show(ctx, |ui| {
        let width = COLS as f32 * CELL.x + (COLS as f32 - 1.0) * GAP;
        ui.set_width(width);
        ui.label(egui::RichText::new(trn("{n} pages. Drag a page to change the order.", st.ids.len(), &[])).font(regular(12.0)).color(t.text_secondary));
        ui.add_space(8.0);
        // The pages, in a scroll area when there are many.
        egui::ScrollArea::vertical().max_height(CELL.y * 2.0 + GAP + 4.0).show(ui, |ui| {
            let rows = st.ids.len().div_ceil(COLS).max(1);
            let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (CELL.y + GAP)), Sense::hover());
            let cell = |i: usize| {
                let (c, r) = (i % COLS, i / COLS);
                Rect::from_min_size(area.min + vec2(c as f32 * (CELL.x + GAP), r as f32 * (CELL.y + GAP)), CELL)
            };
            let pointer = ui.input(|i| i.pointer.interact_pos());
            // Where a dropped page would go: before the nearest page when the pointer is on its left
            // half, after it on its right half.
            let target = |p: egui::Pos2, n: usize| -> usize {
                let Some(i) = (0..n).min_by(|a, b| cell(*a).distance_sq_to_pos(p).total_cmp(&cell(*b).distance_sq_to_pos(p))) else { return 0 };
                if p.x < cell(i).center().x { i } else { i + 1 }
            };
            let mut remove = None;
            for (i, id) in st.ids.clone().into_iter().enumerate() {
                let r = cell(i);
                let resp = ui.interact(r, Id::unique(("combine_pdf_page", id.0)), Sense::click_and_drag());
                if resp.drag_started() {
                    st.drag = Some(i);
                }
                let dragged = st.drag == Some(i);
                let p = ui.painter();
                let thumb_box = Rect::from_min_size(r.min, vec2(CELL.x, CELL.y - 24.0));
                p.rect_filled(thumb_box, CornerRadius::same(6), t.hover);
                if let Some(tex) = thumbnail(ui.ctx(), &doc, id, revision) {
                    let [tw, th] = tex.size().map(|v| v.max(1) as f32);
                    let k = ((thumb_box.width() - 12.0) / tw).min((thumb_box.height() - 12.0) / th);
                    let img = Rect::from_center_size(thumb_box.center(), vec2(tw * k, th * k));
                    let tint = if dragged { Color32::from_white_alpha(90) } else { Color32::WHITE };
                    p.image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
                }
                let border = if resp.hovered() && st.drag.is_none() { t.accent } else { t.border };
                p.rect_stroke(thumb_box, CornerRadius::same(6), Stroke::new(1.0, border), StrokeKind::Inside);
                let name = doc.node(id).map_or("", |n| n.name.as_str());
                let label = crate::widgets::elide(ui, &format!("{}  {name}", i + 1), CELL.x - 4.0);
                ui.painter().text(pos2(r.min.x + 2.0, r.max.y - 12.0), Align2::LEFT_CENTER, label, regular(11.0), t.text);
                // × to leave the page out.
                if resp.hovered() && st.drag.is_none() && st.ids.len() > 1 {
                    let x = Rect::from_center_size(thumb_box.right_top() + vec2(-14.0, 14.0), vec2(20.0, 20.0));
                    let xr = ui.interact(x, Id::unique(("combine_pdf_x", id.0)), Sense::click()).on_hover_text(tr("Leave this page out"));
                    ui.painter().circle_filled(x.center(), 10.0, t.panel);
                    ui.painter().text(x.center(), Align2::CENTER_CENTER, "×", regular(14.0), t.text);
                    if xr.clicked() {
                        remove = Some(i);
                    }
                }
            }
            if let Some(i) = remove {
                st.ids.remove(i);
            }
            // While dragging: the page follows the pointer and a line marks where it will land.
            if let (Some(from), Some(p)) = (st.drag, pointer) {
                let to = target(p, st.ids.len());
                // At the end of a row the line goes after the page before it, not before the next row.
                let mark = if to > 0 && (to == st.ids.len() || to % COLS == 0) {
                    cell(to - 1).right_top() + vec2(GAP / 2.0, 0.0)
                } else {
                    cell(to).left_top() - vec2(GAP / 2.0, 0.0)
                };
                ui.painter().line_segment([mark, mark + vec2(0.0, CELL.y - 24.0)], Stroke::new(3.0, t.accent));
                let ghost = Rect::from_center_size(p, vec2(CELL.x * 0.6, (CELL.y - 24.0) * 0.6));
                if let Some(tex) = thumbnail(ui.ctx(), &doc, st.ids[from], revision) {
                    ui.painter().image(tex.id(), ghost, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_white_alpha(200));
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if ui.input(|i| i.pointer.any_released()) {
                    let id = st.ids.remove(from);
                    let to = if to > from { to - 1 } else { to };
                    st.ids.insert(to.min(st.ids.len()), id);
                    st.drag = None;
                }
            } else if ui.input(|i| i.pointer.any_released()) {
                st.drag = None;
            }
        });
        ui.add_space(12.0);
        // File name and folder.
        let label_w = 70.0;
        ui.horizontal(|ui| {
            ui.add_sized(vec2(label_w, 24.0), egui::Label::new(egui::RichText::new(tr("File name")).font(regular(12.0)).color(t.text_secondary)));
            let w = ui.available_width() - 40.0;
            if let Some(n) = crate::widgets::text_field(ui, Id::unique("combine_pdf_name"), &st.name, w, tr("File name")) {
                let n = n.trim().trim_end_matches(".pdf").trim().to_string();
                if !n.is_empty() {
                    st.name = n;
                }
            }
            ui.label(egui::RichText::new(".pdf").font(regular(12.0)).color(t.text_secondary));
        });
        if !downloads {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(label_w, 24.0), egui::Label::new(egui::RichText::new(tr("Save in")).font(regular(12.0)).color(t.text_secondary)));
                let shown = st.dir.as_ref().map_or_else(|| tr("Choose a folder").to_string(), |d| d.to_string_lossy().into_owned());
                let w = ui.available_width() - 90.0;
                let shown_e = crate::widgets::elide(ui, &shown, w);
                ui.add_sized(vec2(w, 24.0), egui::Label::new(egui::RichText::new(shown_e).font(regular(12.0)).color(t.text)).truncate())
                    .on_hover_text(&shown);
                if crate::widgets::button(ui, tr("Change…"), false, true).clicked() {
                    pick = true;
                }
            });
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let ready = !st.ids.is_empty() && (downloads || st.dir.is_some());
            if crate::widgets::button(ui, &trn("Export {n} pages", st.ids.len(), &[]), true, ready).clicked() && ready {
                export = true;
            }
            if crate::widgets::button(ui, tr("Cancel"), false, true).clicked() {
                cancel = true;
            }
        });
    });
    if pick {
        app.ui.combine_pdf = Some(st);
        app.pick_folder(tr("Save the PDF in"), |app, dir| {
            app.ui.combine_pdf_dir = Some(dir.clone());
            if let Some(s) = app.ui.combine_pdf.as_mut() {
                s.dir = Some(dir);
            }
        });
        return;
    }
    if export {
        let file = format!("{}.pdf", st.name);
        let mut params = json!({"ids": st.ids});
        if let (Some(m), Value::Object(print)) = (params.as_object_mut(), crate::export_panel::print_params(&app.ui.pdf_print)) {
            m.extend(print);
        }
        if downloads {
            if let Some(r) = app.run("file.exportFramesPdf", params)
                && app.download(&file, &r)
            {
                app.toast(trf("Exported {name}", &[("name", &file)]));
            }
        } else if let Some(dir) = st.dir.clone() {
            let path = dir.join(&file);
            params["path"] = json!(path.to_string_lossy());
            if app.run("file.exportFramesPdf", params).is_some() {
                app.ui.combine_pdf_dir = Some(dir);
                app.toast(trf("Exported {name}", &[("name", &file)]));
            }
        }
        return;
    }
    if open && !cancel {
        app.ui.combine_pdf = Some(st);
    }
}

/// A page's preview, rendered again when the document changes.
fn thumbnail(ctx: &Context, doc: &Document, id: NodeId, revision: u64) -> Option<egui::TextureHandle> {
    let key = Id::unique(("combine_pdf_thumb", id.0));
    if let Some((rev, tex)) = ctx.data(|d| d.get_temp::<(u64, Option<egui::TextureHandle>)>(key))
        && rev == revision
    {
        return tex;
    }
    let tex = crate::assets_panel::thumbnail_for_setting(ctx, doc, id, &ExportSetting::default(), 2.0 * CELL.y * ctx.pixels_per_point());
    ctx.data_mut(|d| d.insert_temp(key, (revision, tex.clone())));
    tex
}
