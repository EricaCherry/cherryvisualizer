//! Desktop controls. The scene lives in the remaining rect, never under a panel.
use super::{
    Action, GROUPS, ParamKind, Tab, UiData, UiState, fmt_time, settings_from, style, track::Profile,
};
use egui_macroquad::egui::*;
use std::f32::consts::TAU;

const BASE: Color32 = Color32::from_rgb(16, 17, 25);
const PANEL: Color32 = Color32::from_rgb(21, 22, 32);
const LINE: Color32 = Color32::from_rgb(43, 45, 61);
const FG: Color32 = Color32::from_rgb(243, 244, 250);
const MUTED: Color32 = Color32::from_rgb(164, 169, 191);
const ROSE: Color32 = Color32::from_rgb(255, 88, 126);
const ICE: Color32 = Color32::from_rgb(99, 222, 253);

fn skin(ctx: &Context) {
    let mut v = Visuals::dark();
    v.panel_fill = BASE;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(11, 12, 20);
    v.override_text_color = Some(FG);

    v.selection.stroke = Stroke::new(1., ROSE);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., LINE);
    for (style, color) in [
        (&mut v.widgets.inactive, LINE),
        (&mut v.widgets.hovered, Color32::from_rgb(63, 65, 86)),
        (&mut v.widgets.active, ROSE),
    ] {
        style.bg_fill = color;
        style.weak_bg_fill = color;
        style.bg_stroke = Stroke::NONE;
        style.corner_radius = 7.into();
    }
    v.slider_trailing_fill = true;
    v.selection.bg_fill = Color32::from_rgb(148, 48, 79);
    ctx.set_visuals(v);
}

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(10.);
    ui.label(
        RichText::new(text)
            .size(11.)
            .extra_letter_spacing(1.4)
            .color(MUTED),
    );
    ui.add_space(5.);
}

fn button(ui: &mut Ui, label: &str, w: f32, primary: bool) -> Response {
    let txt = RichText::new(label)
        .size(14.)
        .color(if primary { BASE } else { FG })
        .strong();
    let mut b = Button::new(txt).corner_radius(8).min_size(vec2(w, 33.));
    if primary {
        b = b.fill(ROSE);
    }
    ui.add(b).on_hover_cursor(CursorIcon::PointingHand)
}

fn logo(p: &Painter, c: Pos2) {
    let stem = c + vec2(1., -12.);
    for (v, color) in [
        (vec2(-6., 5.), ROSE),
        (vec2(7., 4.), Color32::from_rgb(245, 44, 99)),
    ] {
        p.line_segment([c + v, stem], Stroke::new(2.1, FG));
        p.circle_filled(c + v, 7.3, color);
        p.circle_filled(c + v - vec2(2.2, 2.4), 1.55, FG);
    }
    p.line_segment([stem, stem + vec2(8., 2.)], Stroke::new(3., ROSE));
}

fn icon(ui: &mut Ui, tip: &str, draw: impl FnOnce(&Painter, Pos2, Color32)) -> Response {
    let (r, a) = ui.allocate_exact_size(vec2(32., 32.), Sense::click());
    if a.hovered() || a.has_focus() {
        ui.painter().rect_filled(r, 7, LINE);
    }
    draw(
        ui.painter(),
        r.center(),
        if a.hovered() { FG } else { MUTED },
    );
    a.on_hover_text(tip)
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn header(ui: &mut Ui, d: &UiData, s: &mut UiState, a: &mut Vec<Action>) {
    let w = ui.available_width();
    ui.horizontal_centered(|ui| {
        if icon(ui, "Toggle sidebar", |p, c, col| {
            let pen = Stroke::new(1.6, col);
            p.rect_stroke(
                Rect::from_center_size(c, vec2(18., 15.)),
                3,
                pen,
                StrokeKind::Middle,
            );
            p.line_segment([c + vec2(-3., -7.), c + vec2(-3., 7.)], pen);
        })
        .clicked()
        {
            s.sidebar = !s.sidebar;
        }
        if w > 460. {
            let (r, resp) = ui.allocate_exact_size(vec2(32., 34.), Sense::click());
            logo(ui.painter(), r.center());
            if resp.clicked() {
                a.push(Action::ShowAbout);
            }
            ui.label(RichText::new("Cherry").size(23.).strong());
            if w > 760. {
                ui.label(RichText::new("Visualizer").color(MUTED).size(19.));
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon(ui, "Fullscreen   F", |p, c, col| {
                for (x, y) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
                    let o = c + vec2(8. * x, 7. * y);
                    p.add(Shape::line(
                        vec![o - vec2(5. * x, 0.), o, o - vec2(0., 5. * y)],
                        Stroke::new(1.8, col),
                    ));
                }
            })
            .clicked()
            {
                a.push(Action::ToggleFullscreen);
            }
            if w > 550. {
                ui.menu_button("•••", |m| {
                    if m.button("About & shortcuts").clicked() {
                        a.push(Action::ShowAbout);
                        m.close_menu();
                    }
                    if m.button("Quit Cherry").clicked() {
                        a.push(Action::Quit);
                        m.close_menu();
                    }
                });
            }
            if button(
                ui,
                if d.exporting {
                    "Rendering…"
                } else {
                    "Export"
                },
                78.,
                false,
            )
            .clicked()
            {
                s.sidebar = true;
                s.tab = Tab::Export;
            }
            if w > 390. && button(ui, "Library", 75., false).clicked() {
                s.sidebar = true;
                s.tab = Tab::Library;
            }
            if button(ui, "+  Open audio", 114., true)
                .on_hover_text("Ctrl + O  •  or drop a file anywhere")
                .clicked()
            {
                a.push(Action::OpenFile);
            }
        });
    });
}

// Each small glyph describes the geometry of its scene.
fn glyph(p: &Painter, r: Rect, name: &str) {
    p.rect_filled(r, 5, Color32::from_rgb(8, 10, 24));
    let c = r.center();
    let dot = |x, y, r, col| {
        p.circle_filled(c + vec2(x, y), r, col);
    };
    let line = |x, y, u, v, w, col| {
        p.line_segment([c + vec2(x, y), c + vec2(u, v)], Stroke::new(w, col));
    };
    let angle = |i: i32| i as f32 * 2.39996;
    match name {
        "Breakout" => {
            for i in 0..10 {
                let x = (i % 5) as f32 * 7. - 16.;
                let y = (i / 5) as f32 * 4. - 8.;
                line(x, y, x + 4., y, 2.5, if i < 5 { ROSE } else { ICE });
            }
            dot(5., 3., 2., FG);
            line(-8., 8., 4., 8., 1.5, ICE);
        }
        "Beat Surfer" | "Rail Shooter" => {
            for i in -2..=2 {
                let x = i as f32;
                line(x * 1.3, -3., x * 9., 11., 1., ICE);
            }
            if name == "Beat Surfer" {
                dot(0., -6., 4., ROSE);
                line(6., 2., 6., -6., 4., ROSE);
            } else {
                p.add(Shape::convex_polygon(
                    vec![
                        c + vec2(-12., 6.),
                        c + vec2(0., -5.),
                        c + vec2(12., 6.),
                        c + vec2(0., 3.),
                    ],
                    ROSE,
                    Stroke::NONE,
                ));
            }
        }
        "Spectrum" | "Mirrored Bars" | "Spectrogram" => {
            for i in 0..11 {
                let x = i as f32 * 3.2 - 16.;
                let h = 2. + (angle(i) * 1.6).sin().abs() * 14.;
                let y = if name == "Mirrored Bars" { h * 0.5 } else { 8. };
                line(x, y, x, y - h, 2.1, if i < 4 { ROSE } else { ICE });
                if name == "Spectrogram" {
                    line(x, -10., x, -7., 2., ROSE);
                }
            }
        }
        "VU Meters" => {
            for x in [-9., 9.] {
                p.circle_stroke(c + vec2(x, 0.), 7., Stroke::new(1.4, ICE));
                line(x, 3., x + 3., -4., 1.8, ROSE);
            }
        }
        "Vinyl" | "Tunnel" => {
            for i in 1..=4 {
                p.circle_stroke(c, 2.7 * i as f32, Stroke::new(1., ICE.gamma_multiply(0.7)));
            }
            dot(0., 0., 3., ROSE);
            if name == "Vinyl" {
                line(14., -7., 6., 5., 1.6, FG);
            }
        }
        "Oscilloscope" | "Clouds" | "Terrain" => {
            for j in 0..3 {
                let pts = (0..33)
                    .map(|i| {
                        let x = i as f32 - 16.;
                        let y = (x * 0.5 + j as f32).sin() * 6. * (1. - x.abs() / 17.);
                        c + vec2(x, y + 3. * j as f32 - 3.)
                    })
                    .collect();
                p.add(Shape::line(
                    pts,
                    Stroke::new(1.3, if j == 1 { ROSE } else { ICE }),
                ));
            }
        }
        "Galaxy" => {
            for j in 0..3 {
                for i in 0..24 {
                    let f = i as f32 / 23.;
                    let a = f * 4.5 + j as f32 * TAU / 3.;
                    let x = a.cos() * f * 17.;
                    dot(
                        x,
                        a.sin() * f * 7. - x * 0.22,
                        1.,
                        if f < 0.55 { ROSE } else { ICE },
                    );
                }
            }
            dot(0., 0., 2.2, FG);
        }
        "Lava Lamp" | "Blob" | "Glow Pills" => {
            for (x, y, r) in [(-9., 4., 4.), (2., -3., 6.), (10., 0., 4.)] {
                dot(x, y, r, if x < 0. { ICE } else { ROSE });
                dot(x - 1., y - 1., 1.2, FG);
            }
        }
        "Jellyfish" => {
            dot(0., -3., 7., ICE);
            for i in -2..=2 {
                let x = i as f32 * 3.;
                line(x, 0., x + 2., 9., 1.4, ROSE);
            }
        }
        "Starfield" => {
            for i in 0..15 {
                let a = angle(i);
                let x = 16. * a.cos();
                let y = 10. * a.sin();
                line(x, y, x * 0.62, y * 0.62, 1., ICE);
            }
        }
        "Phase Scope" => {
            for i in 0..28 {
                let a = i as f32 * TAU / 28.;
                dot(a.cos() * 14., (2. * a).sin() * 8., 1.4, ICE);
            }
        }
        "Wave Ring" | "Ring of Fire" | "Polar Spectrum" => {
            for i in 0..28 {
                let t = i as f32 * TAU / 28.;
                let (x, y) = t.sin_cos();
                let f = 8. + (t * 5.).cos() * 2.;
                line(
                    5. * x,
                    5. * y,
                    f * x,
                    f * y,
                    1.2,
                    if i < 12 { ROSE } else { ICE },
                );
            }
        }
        _ => {
            for i in 0..29 {
                let a = angle(i);
                let r = (i as f32 / 28.).sqrt();
                dot(
                    a.cos() * r * 16.,
                    a.sin() * r * if name == "Galaxy" { 6. } else { 10. },
                    if i % 6 == 0 { 2. } else { 0.95 },
                    if i % 3 == 0 { ROSE } else { ICE },
                );
            }
        }
    }
}

fn modes(ui: &mut Ui, d: &UiData, a: &mut Vec<Action>) {
    for (kind, title) in GROUPS {
        caption(ui, &title.to_uppercase());
        for (i, &(name, about, _)) in d.modes.iter().enumerate().filter(|(_, m)| m.2 == kind) {
            let selected = d.sel == i;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::click());
            if ui.is_rect_visible(r) {
                let p = ui.painter();
                if selected || resp.hovered() || resp.has_focus() {
                    p.rect_filled(
                        r,
                        7,
                        if selected {
                            Color32::from_rgb(59, 30, 48)
                        } else {
                            LINE
                        },
                    );
                }
                glyph(
                    p,
                    Rect::from_center_size(r.left_center() + vec2(30., 0.), vec2(44., 28.)),
                    name,
                );
                p.text(
                    r.left_center() + vec2(64., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(15.),
                    if selected { ROSE } else { FG },
                );
                if selected {
                    p.circle_filled(r.right_center() - vec2(14., 0.), 3., ROSE);
                }
            }
            let last = ui.id().with("previous_mode");
            if selected && ui.data(|data| data.get_temp::<usize>(last)) != Some(i) {
                if !ui.is_rect_visible(r) {
                    resp.scroll_to_me(Some(Align::Center));
                }
                ui.data_mut(|data| data.insert_temp(last, i));
            }
            if resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(about)
                .clicked()
            {
                a.push(Action::SelectMode(i));
            }
        }
    }
}

fn palette(ui: &mut Ui, d: &UiData, a: &mut Vec<Action>) {
    ComboBox::from_id_salt("theme")
        .width(142.)
        .selected_text(d.themes[d.theme])
        .show_ui(ui, |ui| {
            for (i, &name) in d.themes.iter().enumerate() {
                if ui.selectable_label(i == d.theme, name).clicked() {
                    a.push(Action::SetTheme(i));
                }
            }
        });
}

fn details(ui: &mut Ui, s: &mut UiState, d: &UiData, a: &mut Vec<Action>) {
    ui.add_space(6.);
    let width = ui.available_width();
    match s.tab {
        Tab::Modes => modes(ui, d, a),
        Tab::Settings => {
            caption(ui, "COLOR THEME");
            palette(ui, d, a);
            if d.theme + 1 == d.themes.len() {
                for (i, name) in ["Background", "Body", "Accent", "Highlight"]
                    .iter()
                    .enumerate()
                {
                    ui.horizontal(|ui| {
                        if ui
                            .color_edit_button_srgb(&mut s.custom_anchors[i])
                            .changed()
                        {
                            a.push(Action::SetCustom(s.custom_anchors));
                        }
                        ui.label(*name);
                    });
                }
            }
            caption(ui, &d.modes[d.sel].0.to_uppercase());
            ui.label(RichText::new(d.modes[d.sel].1).color(MUTED).size(13.));
            ui.add_space(9.);
            for p in &d.params {
                let mut x = p.value;
                if p.min == 0. && p.max == 1. && matches!(p.kind, ParamKind::Int) {
                    let mut on = x >= 0.5;
                    if ui.checkbox(&mut on, p.name).changed() {
                        a.push(Action::SetParam(p.name, on as u8 as f32));
                    }
                } else {
                    ui.label(p.name);
                    ui.spacing_mut().slider_width = width - 62.;
                    let mut slider = Slider::new(&mut x, p.min..=p.max);
                    if matches!(p.kind, ParamKind::Int) {
                        slider = slider.integer();
                    }
                    if ui.add(slider).changed() {
                        a.push(Action::SetParam(p.name, x));
                    }
                }
                ui.add_space(6.);
            }
            if button(ui, "Restart from beginning", width, false).clicked() {
                a.push(Action::RestartMode);
            }
        }
        Tab::Library => {
            caption(ui, "CURRENT TRACK");
            ui.label(&d.track_name);
            ui.add_space(8.);
            if button(ui, "Open audio…", width, true).clicked() {
                a.push(Action::OpenFile);
            }
            ui.add_space(8.);
            ui.weak("Drop an MP3, WAV, FLAC, OGG or M4A anywhere in the window.");
            caption(ui, "RECENT FILES");
            if d.recent.is_empty() {
                ui.weak("Tracks you open will appear here.");
            }
            for path in &d.recent {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if ui
                    .add_sized([width, 35.], Button::new(name.as_ref()).truncate())
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    a.push(Action::OpenPath(path.clone()));
                }
            }
        }
        Tab::Export => {
            caption(ui, "VIDEO EXPORT");
            ui.heading(d.modes[d.sel].0);
            ui.label(&d.track_name);
            ui.weak(format!("{}   •   MP4   •   16:9", fmt_time(d.dur)));
            ui.add_enabled_ui(!d.exporting && !d.loading, |ui| {
                caption(ui, "RESOLUTION");
                ui.horizontal(|ui| {
                    for h in [720, 1080, 1440] {
                        ui.selectable_value(&mut s.export_res, h, format!("{h}p"));
                    }
                });
                caption(ui, "FRAME RATE");
                ui.horizontal(|ui| {
                    for fps in [30, 60] {
                        ui.selectable_value(&mut s.export_fps, fps, format!("{fps} fps"));
                    }
                });
                ui.add_space(16.);
                if button(ui, "Export MP4…", width, true).clicked() {
                    a.push(Action::StartExport(settings_from(
                        s.export_res,
                        s.export_fps,
                    )));
                }
            });
            ui.add_space(10.);
            ui.label(&d.export_status);
            ui.weak("Renders the full track with audio. Playback pauses during export. Requires ffmpeg on PATH.");
        }
    }
}

fn transport(ui: &mut Ui, s: &mut UiState, d: &UiData, a: &mut Vec<Action>, profile: &Profile) {
    let wide = ui.available_width() > 720.;
    let volume = ui.available_width() > 520.;
    ui.horizontal_centered(|ui| {
        if wide {
            let (r, resp) = ui.allocate_exact_size(vec2(204., 50.), Sense::click());
            let p = ui.painter();
            let c = r.left_center() + vec2(21., 0.);
            p.rect_filled(Rect::from_center_size(c, vec2(42., 42.)), 8, LINE);
            for i in 0..7 {
                let h = [3., 6., 10., 5., 8., 6., 2.][i];
                let o = c + vec2(4. * i as f32 - 12., 0.);
                p.line_segment(
                    [o - vec2(0., h), o + vec2(0., h)],
                    Stroke::new(2., if i < 3 { ROSE } else { ICE }),
                );
            }
            let p = p.with_clip_rect(r);
            p.text(
                c + vec2(32., -9.),
                Align2::LEFT_CENTER,
                &d.track_name,
                FontId::proportional(15.),
                FG,
            );
            let sub = if !d.audio_available {
                "No output device"
            } else if d.paused {
                "Paused"
            } else {
                "Playing"
            };
            p.text(
                c + vec2(32., 10.),
                Align2::LEFT_CENTER,
                sub,
                FontId::proportional(12.),
                MUTED,
            );
            if resp.on_hover_text(&d.track_name).clicked() {
                s.tab = Tab::Library;
                s.sidebar = true;
            }
        }
        if icon(ui, "Restart   R", |p, c, col| {
            p.line_segment(
                [c + vec2(-7., -7.), c + vec2(-7., 7.)],
                Stroke::new(2.2, col),
            );
            p.add(Shape::convex_polygon(
                vec![c + vec2(-5., 0.), c + vec2(6., -7.), c + vec2(6., 7.)],
                col,
                Stroke::NONE,
            ));
        })
        .clicked()
        {
            a.push(Action::RestartMode);
        }
        let (r, resp) = ui.allocate_exact_size(vec2(46., 46.), Sense::click());
        let c = r.center();
        ui.painter()
            .circle_filled(c, 22., if resp.hovered() { FG } else { ROSE });
        if d.paused {
            ui.painter().add(Shape::convex_polygon(
                vec![c + vec2(-5., -9.), c + vec2(9., 0.), c + vec2(-5., 9.)],
                BASE,
                Stroke::NONE,
            ));
        } else {
            for x in [-4., 4.] {
                ui.painter().rect_filled(
                    Rect::from_center_size(c + vec2(x, 0.), vec2(4., 16.)),
                    1,
                    BASE,
                );
            }
        }
        if resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Play / pause   Space")
            .clicked()
        {
            a.push(Action::TogglePause);
        }
        ui.add_space(6.);
        ui.monospace(fmt_time(d.pos));
        let width = (ui.available_width() - if volume { 222. } else { 50. }).max(20.);
        let (r, resp) = ui.allocate_exact_size(vec2(width, 45.), Sense::click_and_drag());
        let pos = d.pos / d.dur.max(0.001);
        let bars = (width / 3.).max(1.) as usize;
        for i in 0..bars {
            let len = profile.rms.len();
            let start = i * len / bars;
            let end = ((i + 1) * len / bars).max(start + 1).min(len);
            let window = &profile.rms[start..end];
            let amp = window.iter().sum::<f32>() / window.len().max(1) as f32 / profile.max_rms;
            let f = (i as f32 + 0.5) / bars as f32;
            let center = pos2(r.left() + f * r.width(), r.center().y);
            let rise = vec2(0., (amp.powf(0.72) * 19.).max(1.));
            ui.painter().line_segment(
                [center - rise, center + rise],
                Stroke::new(
                    1.9,
                    if f <= pos {
                        ROSE
                    } else {
                        Color32::from_rgb(82, 87, 112)
                    },
                ),
            );
        }
        let marker = pos2(r.left() + pos * r.width(), r.center().y);
        ui.painter().line_segment(
            [marker - vec2(0., 20.), marker + vec2(0., 20.)],
            Stroke::new(2., FG),
        );
        if let Some(pt) = resp.hover_pos().or_else(|| resp.interact_pointer_pos()) {
            let seek = ((pt.x - r.left()) / r.width()).clamp(0., 1.) * d.dur;
            if resp.clicked() || resp.drag_stopped() {
                a.push(Action::Seek(seek));
            }
            ui.painter().vline(pt.x, r.y_range(), Stroke::new(1., ICE));
            resp.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(fmt_time(seek));
        }
        ui.monospace(fmt_time(d.dur));
        if volume {
            ui.add_space(9.);
            if icon(ui, "Mute / restore volume", |p, c, col| {
                p.add(Shape::convex_polygon(
                    vec![
                        c + vec2(-9., -3.),
                        c + vec2(-1., -8.),
                        c + vec2(-1., 8.),
                        c + vec2(-9., 3.),
                    ],
                    col,
                    Stroke::NONE,
                ));
                if d.volume > 0. {
                    for x in [3., 7.] {
                        p.add(Shape::line(
                            vec![
                                c + vec2(x, -x * 0.75),
                                c + vec2(x + 1., 0.),
                                c + vec2(x, x * 0.75),
                            ],
                            Stroke::new(1.5, col),
                        ));
                    }
                } else {
                    p.line_segment(
                        [c + vec2(3., -4.), c + vec2(10., 4.)],
                        Stroke::new(1.6, col),
                    );
                }
            })
            .clicked()
            {
                if d.volume > 0. {
                    s.muted_volume = d.volume;
                    a.push(Action::SetVolume(0.));
                } else {
                    a.push(Action::SetVolume(s.muted_volume));
                }
            }
            let mut v = d.volume;
            ui.spacing_mut().slider_width = 98.;
            if ui
                .add(Slider::new(&mut v, 0.0..=1.).show_value(false))
                .on_hover_text(format!("{:.0}%", d.volume * 100.))
                .changed()
            {
                a.push(Action::SetVolume(v));
            }
        }
    });
}

pub fn build(
    ctx: &Context,
    d: &UiData,
    s: &mut UiState,
    a: &mut Vec<Action>,
    profile: &Profile,
    fullscreen: bool,
) {
    skin(ctx);
    let bar = Frame::new()
        .fill(BASE)
        .inner_margin(Margin::symmetric(16, 0));
    if !fullscreen {
        TopBottomPanel::top("header")
            .exact_height(60.)
            .frame(bar)
            .show(ctx, |ui| header(ui, d, s, a));
        TopBottomPanel::bottom("transport")
            .exact_height(82.)
            .frame(bar)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!d.exporting, |ui| transport(ui, s, d, a, profile));
            });
        if s.sidebar {
            let narrow = ctx.screen_rect().width() < 570.;
            let width = if narrow {
                ctx.screen_rect().width().min(286.)
            } else {
                276.
            };
            SidePanel::left("controls")
                .exact_width(width)
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(PANEL)
                        .inner_margin(Margin::symmetric(13, 10)),
                )
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 3.);
                    ui.horizontal(|ui| {
                        for (name, tab) in [("Modes", Tab::Modes), ("Settings", Tab::Settings)] {
                            let text = RichText::new(name).size(15.).color(if s.tab == tab {
                                FG
                            } else {
                                MUTED
                            });
                            if ui
                                .add_sized(
                                    [87., 32.],
                                    Button::new(text).fill(if s.tab == tab { LINE } else { PANEL }),
                                )
                                .clicked()
                            {
                                s.tab = tab;
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon(ui, "Hide sidebar", |p, c, col| {
                                p.add(Shape::line(
                                    vec![c + vec2(3., -5.), c + vec2(-2., 0.), c + vec2(3., 5.)],
                                    Stroke::new(2., col),
                                ));
                            })
                            .clicked()
                            {
                                s.sidebar = false;
                            }
                        });
                    });
                    ui.add_space(5.);
                    ui.separator();
                    ScrollArea::vertical()
                        .id_salt(s.tab as u8)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_enabled_ui(!d.exporting || s.tab == Tab::Export, |ui| {
                                details(ui, s, d, a)
                            });
                        });
                });
        }
        if ctx.available_rect().width() > 190. {
            TopBottomPanel::top("scene")
                .exact_height(46.)
                .frame(bar.fill(Color32::from_rgb(8, 9, 16)))
                .show(ctx, |ui| {
                    let w = ui.available_width();
                    ui.horizontal_centered(|ui| {
                        ui.label(RichText::new(d.modes[d.sel].0).size(18.).strong())
                            .on_hover_text(d.modes[d.sel].1);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w > 540. {
                                ui.label(
                                    RichText::new(format!("{} fps", d.fps))
                                        .size(12.)
                                        .color(MUTED),
                                );
                                ui.add_space(8.);
                            }
                            if w > 405. {
                                palette(ui, d, a);
                                let pal = style::active();
                                for col in [pal.amber, pal.teal, pal.teal_deep] {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(7., 12.), Sense::hover());
                                    ui.painter().circle_filled(
                                        r.center(),
                                        5.,
                                        Color32::from_rgb(
                                            (col.r * 255.) as u8,
                                            (col.g * 255.) as u8,
                                            (col.b * 255.) as u8,
                                        ),
                                    );
                                }
                            }
                        });
                    });
                });
        }
        let r = ctx.available_rect();
        s.viewport = macroquad::prelude::Rect::new(r.left(), r.top(), r.width(), r.height());
    }
    if s.about_open {
        Window::new("Cherry Visualizer")
            .open(&mut s.about_open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0., 0.])
            .show(ctx, |ui| {
                ui.label(concat!("Version ", env!("CARGO_PKG_VERSION")));
                caption(ui, "SHORTCUTS");
                Grid::new("keys").spacing([28., 7.]).show(ui, |ui| {
                    for (key, desc) in [
                        ("Ctrl + O", "Open audio"),
                        ("Space", "Play / pause"),
                        ("Tab", "Next mode"),
                        ("R", "Restart"),
                        ("F / Esc", "Fullscreen / exit"),
                        ("←  →", "Seek 5 seconds"),
                        ("↑  ↓", "Volume"),
                    ] {
                        ui.monospace(key);
                        ui.label(desc);
                        ui.end_row();
                    }
                });
            });
    }
    if d.loading || d.exporting {
        Window::new("busy")
            .title_bar(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0., 0.])
            .show(ctx, |ui| {
                if d.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Analyzing audio…");
                    });
                } else {
                    ui.set_width(295.);
                    ui.label(&d.export_status);
                    ui.add(ProgressBar::new(d.export_progress).show_percentage());
                    if !d.export_status.starts_with("Choose")
                        && ui.button("Cancel export").clicked()
                    {
                        a.push(Action::CancelExport);
                    }
                }
            });
    }
    if let Some((msg, _)) = &s.banner {
        Window::new("alert")
            .title_bar(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0., 63.])
            .show(ctx, |ui| {
                ui.colored_label(ROSE, msg);
            });
    }
}

// egui can focus a button on Tab during the same pass. Handle the shortcut
// independently of wants_keyboard_input, and leave popup navigation alone.
pub fn take_mode_shortcut(ctx: &Context) -> bool {
    if ctx.memory(|m| m.any_popup_open())
        || !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab))
    {
        return false;
    }
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MODE_COUNT, make_mode, next_mode};

    #[test]
    fn tab_cycles_from_settings_once_and_respects_popups() {
        let ctx = Context::default();
        let modes: Vec<_> = (0..MODE_COUNT).map(make_mode).collect();
        let mut selected = modes.iter().position(|m| m.name() == "Spectrum").unwrap();
        for popup in [false, true] {
            let mut input = RawInput::default();
            input.events.push(Event::Key {
                key: Key::Tab,
                physical_key: Some(Key::Tab),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.button("Settings").request_focus();
                    if popup {
                        ui.memory_mut(|m| m.open_popup(Id::new("theme")));
                    }
                });
                if take_mode_shortcut(ctx) {
                    selected = next_mode(&modes, selected);
                }
                assert!(!take_mode_shortcut(ctx));
                if !popup {
                    assert!(!ctx.wants_keyboard_input());
                }
            });
            assert_eq!(modes[selected].name(), "Oscilloscope");
        }
    }
}
