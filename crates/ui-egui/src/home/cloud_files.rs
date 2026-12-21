//! The home screen's Cloud files page (the brand folders of the team's GitHub repository), the new
//! cloud file dialog and the cloud settings window ([`crate::cloud`] does the work).

use egui::{Context, Id, Ui};

use super::{FileRow, action_card, heading, listed, subheading};
use crate::FigApp;
use crate::cloud::{self, Listing, NewFile, Role};
use crate::dialogs::window;
use crate::i18n::{tr, trf};
use crate::icons::Icon;
use crate::theme::{Tokens, regular};
use crate::widgets;

/// The Cloud files page.
pub(super) fn page(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, t, tr("Cloud files"));
    let ctx = ui.ctx().clone();
    if !cloud::config(app).ready() {
        note(ui, t, tr("Keep the team's files in a private GitHub repository, a folder for each brand. Everyone sees the same files, and when two people open one, each sees the other's changes as they happen."));
        ui.add_space(12.0);
        if widgets::button(ui, tr("Set up cloud files…"), true, true).clicked() {
            open_settings(app);
        }
        return;
    }
    if app.ui.cloud.listing == Listing::Never {
        cloud::refresh(app, &ctx);
    }
    let (mut new, mut refresh) = (false, false);
    ui.horizontal_wrapped(|ui| {
        new = action_card(ui, t, Icon::PenNib, tr("New cloud file"), tr("Choose the brand, then name it"));
        refresh = action_card(ui, t, Icon::Rotate, tr("Refresh"), tr("See files others made"));
    });
    if new {
        app.ui.cloud.new_file = Some(NewFile::default());
    }
    if refresh {
        cloud::refresh(app, &ctx);
    }
    match app.ui.cloud.listing.clone() {
        Listing::Loading => {
            ui.add_space(16.0);
            note(ui, t, tr("Loading the files…"));
        }
        Listing::Failed(why) => {
            ui.add_space(16.0);
            widgets::label(ui, &trf("The files couldn't be loaded: {why}", &[("why", &why)]), t.danger);
            ui.add_space(8.0);
            if widgets::button(ui, tr("Cloud settings…"), false, true).clicked() {
                open_settings(app);
            }
        }
        _ => {}
    }
    for path in app.ui.cloud.opening.clone() {
        ui.add_space(8.0);
        note(ui, t, &trf("Opening {name}…", &[("name", &cloud::display_name(&path))]));
    }
    let files = app.ui.cloud.files.clone();
    let mut brands = app.ui.cloud.brands.clone();
    for f in &files {
        let b = cloud::brand_of(f).to_string();
        if !brands.contains(&b) {
            brands.push(b);
        }
    }
    if brands.is_empty() && app.ui.cloud.listing == Listing::Ok {
        ui.add_space(16.0);
        note(ui, t, tr("No files yet: make the first one with New cloud file."));
    }
    let mut chosen = None;
    for brand in &brands {
        subheading(ui, t, brand);
        let mine: Vec<&String> = files.iter().filter(|f| cloud::brand_of(f) == brand).collect();
        if mine.is_empty() {
            note(ui, t, tr("No files yet"));
        }
        for path in mine {
            let name = cloud::display_name(path);
            let detail = match app.ui.cloud.open.iter().find(|f| &f.path == path) {
                Some(f) if f.role == Role::Host => tr("Open here").to_string(),
                Some(f) => trf("Open here, with {name}", &[("name", &f.host)]),
                None => String::new(),
            };
            let row = FileRow { mark: Some((Icon::PenNib, t.icon_secondary)), name: &name, ink: t.text, detail: &detail, detail_size: 11.0, detail_ink: t.text_secondary };
            if listed(ui, t, Id::unique(("cloud-file", path.as_str())), 36.0, &row) {
                chosen = Some(path.clone());
            }
        }
    }
    if let Some(path) = chosen {
        cloud::open(app, &path, &ctx);
    }
}

fn note(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).font(regular(12.0)).color(t.text_secondary)).wrap());
}

pub(crate) fn open_settings(app: &mut FigApp) {
    let c = cloud::config(app);
    let code = if c.ready() { cloud::team_code(&c) } else { String::new() };
    app.ui.cloud.draft = Some(cloud::Draft { code, name: app.session.prefs.user_name.clone(), ..Default::default() });
    app.ui.cloud.check = None;
    app.ui.cloud.settings = true;
}

/// The windows: cloud settings, the first run's name question and a new cloud file.
pub(crate) fn windows(app: &mut FigApp, ctx: &Context) {
    settings(app, ctx);
    ask_name(app, ctx);
    new_file(app, ctx);
}

/// The first run with cloud files: only the person's name (others see it when working together).
fn ask_name(app: &mut FigApp, ctx: &Context) {
    let c = cloud::config(app);
    if !c.ready() || c.named || app.ui.cloud.settings {
        return;
    }
    let t = Tokens::get(ctx);
    let id = egui::Id::unique("cloud-first-name");
    let mut name: String = ctx.data(|d| d.get_temp(id)).unwrap_or_else(|| app.session.prefs.user_name.clone());
    let mut done = false;
    window(tr("Welcome to Lumen"), ctx).show(ctx, |ui| {
        ui.set_width(340.0);
        note(ui, &t, tr("What's your name? Others see it when you work on a file together."));
        ui.add_space(10.0);
        if let Some(v) = widgets::text_field_named(ui, egui::Id::unique("cloud-first-name-field"), &name, 340.0, tr("Your name")) {
            name = v;
            done = ui.input(|i| i.key_pressed(egui::Key::Enter));
        }
        ui.add_space(12.0);
        done |= widgets::button(ui, tr("Continue"), true, !name.trim().is_empty()).clicked();
    });
    ctx.data_mut(|d| d.insert_temp(id, name.clone()));
    if done && !name.trim().is_empty() {
        app.session.prefs.user_name = name.trim().to_string();
        app.save_prefs();
        let mut c = cloud::config(app);
        c.named = true;
        if let Err(e) = cloud::save_config(app, c) {
            app.show_error(trf("Your name wasn't saved: {why}", &[("why", &e)]));
        }
    }
}

fn settings(app: &mut FigApp, ctx: &Context) {
    if !app.ui.cloud.settings {
        return;
    }
    let Some(mut d) = app.ui.cloud.draft.clone() else {
        open_settings(app);
        return;
    };
    let t = Tokens::get(ctx);
    let ready = cloud::config(app).ready();
    let mut open = true;
    let (mut check, mut save, mut copy) = (false, false, false);
    window(tr("Cloud files"), ctx).open(&mut open).show(ctx, |ui| {
        ui.set_width(400.0);
        widgets::label(ui, tr("Team code"), t.text_secondary);
        if let Some(v) = widgets::secret_field_named(ui, egui::Id::unique("cloud-code"), &d.code, 400.0, tr("Team code")) {
            d.code = v;
        }
        ui.add_space(8.0);
        widgets::label(ui, tr("Your name (others see it when you work on a file together)"), t.text_secondary);
        if let Some(v) = widgets::text_field_named(ui, egui::Id::unique("cloud-name"), &d.name, 400.0, tr("Your name")) {
            d.name = v;
        }
        ui.add_space(10.0);
        match &app.ui.cloud.check {
            _ if app.ui.cloud.checking => widgets::label(ui, tr("Checking…"), t.text_secondary),
            Some(Ok(())) => widgets::label(ui, tr("✓ The team code works"), t.text),
            Some(Err(e)) => {
                ui.add(egui::Label::new(egui::RichText::new(e).font(regular(11.0)).color(t.danger)).wrap());
            }
            None => {}
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            check = widgets::button(ui, tr("Check"), false, !app.ui.cloud.checking).clicked();
            save = widgets::button(ui, tr("Save"), true, true).clicked();
            if ready {
                copy = widgets::button(ui, tr("Copy team code"), false, true).clicked();
            }
        });
        if ready {
            ui.add_space(6.0);
            note(ui, &t, tr("The team code opens all the team's files: send it only to your team."));
        }
    });
    app.ui.cloud.draft = Some(d.clone());
    let parsed = cloud::read_team_code(&d.code);
    if copy {
        let code = cloud::team_code(&cloud::config(app));
        ctx.copy_text(code);
        app.toast(tr("Team code copied"));
    }
    if check {
        match &parsed {
            Ok((repo, token)) => cloud::check(app, cloud::Config { repo: repo.clone(), token: token.clone(), ..Default::default() }, ctx),
            Err(e) => app.ui.cloud.check = Some(Err(e.clone())),
        }
    }
    if save {
        match parsed {
            Ok((repo, token)) => {
                let mut c = cloud::config(app);
                c.repo = repo;
                c.token = token;
                c.named = true;
                if d.name.trim() != app.session.prefs.user_name {
                    app.session.prefs.user_name = d.name.trim().to_string();
                    app.save_prefs();
                }
                match cloud::save_config(app, c) {
                    Ok(()) => {
                        app.ui.cloud.settings = false;
                        app.ui.cloud.draft = None;
                        cloud::refresh(app, ctx);
                    }
                    Err(e) => app.show_error(trf("The cloud settings weren't saved: {why}", &[("why", &e)])),
                }
            }
            Err(e) => app.ui.cloud.check = Some(Err(e)),
        }
    }
    if !open {
        app.ui.cloud.settings = false;
        app.ui.cloud.draft = None;
    }
}

fn new_file(app: &mut FigApp, ctx: &Context) {
    let Some(mut st) = app.ui.cloud.new_file.take() else { return };
    let t = Tokens::get(ctx);
    let brands = app.ui.cloud.brands.clone();
    let mut open = true;
    let (mut create, mut cancel) = (false, false);
    window(tr("New cloud file"), ctx).open(&mut open).show(ctx, |ui| {
        ui.set_width(360.0);
        widgets::label(ui, tr("Which brand is it for?"), t.text_secondary);
        ui.add_space(4.0);
        // Every brand in the team's files (others' too), then a new one.
        let new_label = tr("＋ New brand…");
        let shown = if st.new_brand || brands.is_empty() {
            new_label.to_string()
        } else if st.brand.is_empty() {
            tr("Choose a brand").to_string()
        } else {
            st.brand.clone()
        };
        egui::ComboBox::from_id_salt("cloud-new-brand-list").selected_text(shown).width(360.0).show_ui(ui, |ui| {
            for b in &brands {
                if ui.selectable_label(!st.new_brand && st.brand == *b, b).clicked() {
                    st.brand = b.clone();
                    st.new_brand = false;
                }
            }
            if !brands.is_empty() {
                ui.separator();
            }
            if ui.selectable_label(st.new_brand, new_label).clicked() {
                st.new_brand = true;
                st.brand.clear();
            }
        });
        if app.ui.cloud.listing == Listing::Loading {
            ui.add_space(2.0);
            widgets::label(ui, tr("Looking for brands others added…"), t.text_tertiary);
        }
        if st.new_brand || brands.is_empty() {
            ui.add_space(6.0);
            if let Some(v) = widgets::text_field_named(ui, Id::unique("cloud-new-brand"), &st.brand, 360.0, tr("New brand's name")) {
                st.brand = v;
            }
        }
        ui.add_space(10.0);
        widgets::label(ui, tr("File name"), t.text_secondary);
        if let Some(v) = widgets::text_field_named(ui, Id::unique("cloud-new-name"), &st.name, 360.0, tr("File name")) {
            st.name = v;
        }
        if let Some(e) = &st.error {
            ui.add_space(6.0);
            widgets::label(ui, e, t.danger);
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            create = widgets::button(ui, tr("Create"), true, true).clicked();
            cancel = widgets::button(ui, tr("Cancel"), false, true).clicked();
        });
    });
    if create {
        match cloud::create(app, &st.brand, &st.name, ctx) {
            Ok(()) => return,
            Err(e) => st.error = Some(e),
        }
    }
    if open && !cancel {
        app.ui.cloud.new_file = Some(st);
    }
}
