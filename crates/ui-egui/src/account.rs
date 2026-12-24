//! The badge with your initials at the top right of the window (left of the bell), on the Home
//! screen and in every file: it opens your name (the one others see when you work together and
//! comments are signed with), About Lumen with its version, and Preferences.

use egui::{Align2, Color32, Rect, Sense, Ui, Vec2};

use crate::FigApp;
use crate::i18n::{tr, trf};
use crate::theme::{ACCENT, Tokens, semibold};
use crate::widgets;

/// The menu's width: room for the name field.
const WIDTH: f32 = 240.0;

/// The badge, its centre at `center`; returns its rect.
pub fn badge(app: &mut FigApp, ui: &mut Ui, t: &Tokens, center: egui::Pos2, size: f32) -> Rect {
    let r = Rect::from_center_size(center, Vec2::splat(size));
    let name = lumen_engine::live::display_name(&app.session.prefs);
    let tip = if name.is_empty() { tr("Your name and About Lumen").to_owned() } else { trf("{name}: your name and About Lumen", &[("name", &name)]) };
    let resp = ui.interact(r, ui.scope_id().with("account"), Sense::click()).on_hover_text(tip.as_str());
    if resp.hovered() {
        ui.painter().rect_filled(r, egui::CornerRadius::same(5), t.hover);
    }
    let dot = size * 0.34;
    ui.painter().circle_filled(r.center(), dot, ACCENT);
    let letters = if name.is_empty() { "?".to_string() } else { lumen_engine::live::initials(&name) };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, letters, semibold(if name.chars().count() > 1 { 10.0 } else { 11.0 }), Color32::WHITE);
    crate::a11y::button(&resp, &tip);
    let mut action = None;
    crate::right::menu_popup(&resp)
        .width(WIDTH)
        // Typing in the name field must not close it.
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.add_space(4.0);
            widgets::label(ui, tr("Your name"), t.text_secondary);
            crate::live::name_field(app, ui, egui::Id::unique("account-name"), WIDTH - 16.0);
            widgets::label(ui, tr("Others see it when you work on a file together."), t.text_secondary);
            ui.add_space(4.0);
            ui.separator();
            let about = trf("About {name}", &[("name", &crate::app_info::NAME)]);
            #[cfg(not(target_arch = "wasm32"))]
            let version = crate::lumen_update::version().unwrap_or("");
            #[cfg(target_arch = "wasm32")]
            let version = "";
            if crate::right::menu_item(ui, &about, version) {
                action = Some("help.about");
                ui.close();
            }
            if crate::right::menu_item(ui, tr("Preferences"), crate::shortcuts::shortcut("app.preferences").unwrap_or("")) {
                action = Some("app.preferences");
                ui.close();
            }
        });
    if let Some(cmd) = action {
        crate::menus::invoke(app, cmd);
    }
    r
}
