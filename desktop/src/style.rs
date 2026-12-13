use eframe::egui::*;
pub const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
/// Application colors. Cartridge palettes and icon colors are independent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub box_fill: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub ink: Color32,
    pub selection: Color32,
    pub stage: Color32,
    pub dot: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

pub const THEMES: [Theme; 4] = [
    Theme {
        name: "Graphite",
        dark: true,
        bg: rgb(0x101214),
        panel: rgb(0x17191c),
        box_fill: rgb(0x212429),
        line: rgb(0x303338),
        text: rgb(0xf2f4f4),
        muted: rgb(0x9ca3aa),
        accent: rgb(0xc0f58a),
        ink: rgb(0x182318),
        selection: rgb(0x263329),
        stage: rgb(0x161b1c),
        dot: rgb(0x292d30),
        warning: rgb(0xffbf72),
        danger: rgb(0xff937d),
    },
    Theme {
        name: "Midnight",
        dark: true,
        bg: rgb(0x0b1325),
        panel: rgb(0x111c31),
        box_fill: rgb(0x1a2941),
        line: rgb(0x31425f),
        text: rgb(0xe9f2ff),
        muted: rgb(0xa1b7d6),
        accent: rgb(0x83d1ff),
        ink: rgb(0x0d2542),
        selection: rgb(0x1f364e),
        stage: rgb(0x142440),
        dot: rgb(0x2b405f),
        warning: rgb(0xffd192),
        danger: rgb(0xff998c),
    },
    Theme {
        name: "Ember",
        dark: true,
        bg: rgb(0x201615),
        panel: rgb(0x2a1d1b),
        box_fill: rgb(0x3a2825),
        line: rgb(0x503a34),
        text: rgb(0xfff2de),
        muted: rgb(0xcfafa3),
        accent: rgb(0xffad70),
        ink: rgb(0x331b10),
        selection: rgb(0x452923),
        stage: rgb(0x31201b),
        dot: rgb(0x533930),
        warning: rgb(0xffd875),
        danger: rgb(0xff938c),
    },
    Theme {
        name: "Paper",
        dark: false,
        bg: rgb(0xeeefeb),
        panel: rgb(0xfafbf8),
        box_fill: rgb(0xe1e6e1),
        line: rgb(0xc4cec9),
        text: rgb(0x142829),
        muted: rgb(0x465655),
        accent: rgb(0x075d4a),
        ink: rgb(0xfbfffc),
        selection: rgb(0xcbe4dc),
        stage: rgb(0xe2e7e1),
        dot: rgb(0xb7c4c0),
        warning: rgb(0x7d4300),
        danger: rgb(0x9f2034),
    },
];

/// Resolve from this UI's visuals so widgets in a single frame always agree,
/// even on the frame that changes styles.
pub fn theme(ui: &Ui) -> &'static Theme {
    let bg = ui.visuals().panel_fill;
    THEMES.iter().find(|t| t.bg == bg).unwrap_or(&THEMES[0])
}

pub fn apply_theme(ctx: &Context, index: usize) {
    let t = THEMES.get(index).unwrap_or(&THEMES[0]);
    let mut v = if t.dark {
        ctx.set_theme(eframe::egui::Theme::Dark);
        Visuals::dark()
    } else {
        ctx.set_theme(eframe::egui::Theme::Light);
        Visuals::light()
    };
    v.panel_fill = t.bg;
    v.window_fill = t.panel;
    v.window_stroke.color = t.line;
    v.faint_bg_color = t.box_fill;
    v.extreme_bg_color = t.bg;
    v.code_bg_color = t.box_fill;
    v.override_text_color = Some(t.text);
    v.warn_fg_color = t.warning;
    v.error_fg_color = t.danger;
    v.hyperlink_color = t.accent;
    v.selection.bg_fill = t.selection;
    v.selection.stroke = Stroke::new(1.0_f32, t.accent);
    v.text_cursor.stroke.color = t.accent;
    for (widget, fill, border) in [
        (&mut v.widgets.noninteractive, t.panel, t.line),
        (&mut v.widgets.inactive, t.box_fill, t.line),
        (&mut v.widgets.hovered, t.line, t.muted),
        (&mut v.widgets.active, t.selection, t.accent),
        (&mut v.widgets.open, t.selection, t.accent),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke.color = border;
        widget.fg_stroke.color = t.text;
    }
    ctx.set_visuals(v);
    ctx.request_repaint();
}

pub const PALETTES: [(&str, [u32; 4]); 6] = [
    ("Meadow", [0xe1f6b3, 0x98c87a, 0x437466, 0x122f33]),
    ("DMG", [0x9bbc0f, 0x8bac0f, 0x306230, 0x0f380f]),
    ("Pocket", [0xe7e8d9, 0xa9aea1, 0x646960, 0x222522]),
    ("Glacier", [0xd7f4ff, 0x80c7dc, 0x487099, 0x172842]),
    ("Amber", [0xffedb5, 0xf5b86b, 0xb56844, 0x40252d]),
    ("Orchid", [0xfce1fb, 0xd3a8df, 0x8d6dab, 0x362a51]),
];
pub fn configure(ctx: &Context) {
    let mut f = FontDefinitions::default();
    for (name, bytes, family) in [
        (
            "Manrope",
            include_bytes!("../assets/Manrope.ttf").as_slice(),
            FontFamily::Proportional,
        ),
        (
            "Plex Mono",
            include_bytes!("../assets/PlexMono.ttf").as_slice(),
            FontFamily::Monospace,
        ),
    ] {
        f.font_data
            .insert(name.into(), FontData::from_static(bytes).into());
        f.families.get_mut(&family).unwrap().insert(0, name.into());
    }
    ctx.set_fonts(f);
    apply_theme(ctx, 0);
    ctx.all_styles_mut(|s| {
        s.animation_time = 0.15;
        s.spacing.item_spacing = vec2(8., 8.);
        s.spacing.button_padding = vec2(10., 6.);
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
    });
}
pub fn icon() -> IconData {
    IconData {
        rgba: crate::icon::rgba(128),
        width: 128,
        height: 128,
    }
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn fill(ui: &Ui, r: Rect, rad: u8, color: Color32) {
    ui.painter().rect_filled(r, rad, color);
}
pub fn outline(ui: &Ui, r: Rect, rad: u8, color: Color32) {
    ui.painter()
        .rect_stroke(r, rad, Stroke::new(1_f32, color), StrokeKind::Inside);
}
pub fn text(ui: &Ui, x: f32, y: f32, s: impl AsRef<str>, size: f32, c: Color32) {
    ui.painter().text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        s.as_ref(),
        FontId::proportional(size),
        c,
    );
}
pub fn mono(ui: &Ui, x: f32, y: f32, s: impl AsRef<str>, size: f32, c: Color32) {
    ui.painter().text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        s.as_ref(),
        FontId::monospace(size),
        c,
    );
}
pub fn center(ui: &Ui, r: Rect, s: impl AsRef<str>, size: f32, c: Color32) {
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        s.as_ref(),
        FontId::proportional(size),
        c,
    );
}
pub fn label_fit(ui: &Ui, r: Rect, s: &str, size: f32, c: Color32) {
    let mut job =
        epaint::text::LayoutJob::simple_singleline(s.into(), FontId::proportional(size), c);
    job.wrap.max_width = r.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = ui.fonts(|f| f.layout_job(job));
    ui.painter()
        .galley(pos2(r.left(), r.center().y - g.size().y / 2.), g, c);
}
pub fn line(ui: &Ui, x: f32, y: f32, w: f32) {
    fill(ui, rect(x, y, w, 1.), 0, theme(ui).line)
}
pub fn hit(ui: &Ui, r: Rect) -> Response {
    ui.interact(
        r,
        ui.id().with((r.min.x.to_bits(), r.min.y.to_bits())),
        Sense::click(),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}
pub fn button(ui: &Ui, r: Rect, s: &str, active: bool) -> Response {
    let colors = theme(ui);
    let a = hit(ui, r);
    let t = ui.ctx().animate_bool(a.id.with("hover"), a.hovered());
    let b = if a.is_pointer_button_down_on() {
        r.shrink(1.5)
    } else {
        r
    };
    fill(
        ui,
        b,
        8,
        if active {
            colors.accent
        } else {
            colors.box_fill.lerp_to_gamma(colors.line, t)
        },
    );
    center(ui, b, s, 14., if active { colors.ink } else { colors.text });
    a
}
pub fn toggle(ui: &Ui, x: f32, y: f32, s: &str, on: &mut bool) {
    let colors = theme(ui);
    let a = hit(ui, rect(x, y - 16., 244., 32.));
    if a.clicked() {
        *on = !*on
    }
    let t = ui.ctx().animate_bool(a.id.with("switch"), *on);
    let r = rect(x + 206., y - 10., 38., 20.);
    text(
        ui,
        x,
        y,
        s,
        14.,
        if a.hovered() {
            colors.accent
        } else {
            colors.text
        },
    );
    fill(
        ui,
        r,
        10,
        if *on {
            colors.accent
        } else {
            colors.line.lerp_to_gamma(colors.muted, 0.3)
        },
    );
    ui.painter().circle_filled(
        pos2(x + 216. + 18. * t, y),
        7.,
        if *on { colors.ink } else { colors.text },
    );
}
pub fn mark(ui: &Ui, x: f32, y: f32, color: Color32) {
    // The icon colors target a dark backing, even on a light toolbar.
    if !theme(ui).dark {
        fill(ui, rect(x - 5., y - 8.5, 39., 39.), 10, THEMES[0].panel);
    }
    let bars = crate::icon::bars([color.r(), color.g(), color.b()]);
    for (i, [r, g, b]) in bars.into_iter().enumerate() {
        fill(
            ui,
            rect(x + 6. - i as f32 * 3., y + 8. * i as f32, 23., 6.),
            2,
            Color32::from_rgb(r, g, b),
        )
    }
}
pub fn glyph(ui: &Ui, c: Pos2, id: &str, col: Color32) {
    let p = ui.painter();
    let stroke = Stroke::new(1.7_f32, col);
    let at = |x, y| c + vec2(x, y);
    let path = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let tri = |x: f32, w: f32| {
        p.add(Shape::convex_polygon(
            vec![at(x, -7.), at(x + w, 0.), at(x, 7.)],
            col,
            Stroke::NONE,
        ));
    };
    match id {
        "settings" => {
            for (x, y) in [(-3., -6.), (3., 0.), (-3., 6.)] {
                p.line_segment([at(-9., y), at(x - 2.3, y)], stroke);
                p.circle_stroke(at(x, y), 2.3, stroke);
                p.line_segment([at(x + 2.3, y), at(9., y)], stroke);
            }
        }
        "plus" => {
            path(&[(-6., 0.), (6., 0.)]);
            path(&[(0., -6.), (0., 6.)])
        }
        "pause" => {
            for x in [-5., 2.] {
                fill(ui, rect(c.x + x, c.y - 7., 3.5, 14.), 1, col)
            }
        }
        "play" => tri(-4., 11.),
        "fast" => {
            tri(-8., 8.);
            tri(0., 8.)
        }
        "reset" => {
            path(&[(-8., -8.), (-8., -2.), (-2., -2.)]);
            let points = (0..27)
                .map(|i| {
                    let a = 3.55 + i as f32 * 0.203;
                    at(a.cos() * 7.8, a.sin() * 7.8)
                })
                .collect();
            p.add(Shape::line(points, stroke));
        }
        "save" | "load" => {
            let d = if id == "load" { -1. } else { 1. };
            path(&[(0., -7. * d), (0., 4. * d)]);
            path(&[(-4., 0.), (0., 4. * d), (4., 0.)]);
            path(&[(-7., 4. * d), (-7., 8. * d), (7., 8. * d), (7., 4. * d)])
        }
        "full" => {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    path(&[(x * 3., y * 8.), (x * 8., y * 8.), (x * 8., y * 3.)])
                }
            }
        }
        "sound" | "mute" => {
            path(&[
                (-8., -3.),
                (-5., -3.),
                (0., -7.),
                (0., 7.),
                (-5., 3.),
                (-8., 3.),
                (-8., -3.),
            ]);
            if id == "sound" {
                path(&[(3., -4.), (5., -2.), (5., 2.), (3., 4.)]);
                path(&[(6., -7.), (9., -3.), (9., 3.), (6., 7.)])
            } else {
                path(&[(3., -3.), (9., 3.)]);
                path(&[(3., 3.), (9., -3.)])
            }
        }
        "keys" => {
            outline(ui, Rect::from_center_size(c, vec2(20., 14.)), 3, col);
            for y in [-3., 0.] {
                for x in [-6., -2., 2., 6.] {
                    p.circle_filled(at(x, y), 0.9, col);
                }
            }
            path(&[(-4., 3.), (4., 3.)])
        }
        "code" => {
            path(&[(-4., -5.), (-9., 0.), (-4., 5.)]);
            path(&[(4., -5.), (9., 0.), (4., 5.)]);
            path(&[(-2., 8.), (2., -8.)])
        }
        "library" => {
            for x in [-7., -2., 3.] {
                path(&[(x, -7.), (x, 7.)])
            }
            path(&[(6., -6.), (9., 7.)])
        }
        "screen" => {
            outline(ui, Rect::from_center_size(c, vec2(18., 13.)), 3, col);
            path(&[(-4., 9.), (4., 9.)])
        }
        "star" => {
            let mut pts = vec![];
            for i in 0..=10 {
                let a = i as f32 * std::f32::consts::TAU / 10.;
                let r = if i % 2 == 0 { 9. } else { 4.3 };
                pts.push(at(a.sin() * r, -a.cos() * r))
            }
            p.add(Shape::line(pts, stroke));
        }
        _ => unreachable!(),
    }
}
pub fn tool(ui: &Ui, r: Rect, id: &str, tip: &str, accent: bool) -> bool {
    let colors = theme(ui);
    let a = hit(ui, r).on_hover_text(tip);
    let t = ui.ctx().animate_bool(a.id.with("hover"), a.hovered());
    fill(
        ui,
        if a.is_pointer_button_down_on() {
            r.shrink(2.)
        } else {
            r
        },
        10,
        if accent {
            colors.accent
        } else {
            colors.box_fill.lerp_to_gamma(colors.line, t)
        },
    );
    glyph(
        ui,
        r.center(),
        id,
        if accent { colors.ink } else { colors.text },
    );
    a.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_styles_across_dark_and_light_contexts() {
        let ctx = Context::default();
        for index in [0, 3, 1, 2, usize::MAX] {
            apply_theme(&ctx, index);
            let expected = THEMES.get(index).unwrap_or(&THEMES[0]);
            let _ = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(theme(ui), expected);
                    assert_eq!(ui.visuals().dark_mode, expected.dark);
                    assert_eq!(ui.visuals().text_color(), expected.text);
                    assert_eq!(ui.visuals().selection.stroke.color, expected.accent);
                });
            });
        }
    }

    #[test]
    fn text_remains_legible_on_each_surface() {
        fn luminance(c: Color32) -> f32 {
            let [r, g, b, _] = Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        fn contrast(a: Color32, b: Color32) -> f32 {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
        for t in THEMES {
            assert!(contrast(t.ink, t.accent) >= 4.5, "{}", t.name);
            for fg in [t.text, t.muted, t.accent, t.warning, t.danger] {
                for bg in [t.bg, t.panel, t.box_fill, t.line, t.selection] {
                    assert!(contrast(fg, bg) >= 4.5, "{} {fg:?} on {bg:?}", t.name);
                }
            }
        }
    }
}
