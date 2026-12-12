use eframe::egui::*;
pub const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub const BG: Color32 = rgb(0x101214);
pub const PANEL: Color32 = rgb(0x17191c);
pub const BOX: Color32 = rgb(0x212429);
pub const LINE: Color32 = rgb(0x303338);
pub const TEXT: Color32 = rgb(0xf2f4f4);
pub const MUTED: Color32 = rgb(0x9ca3aa);
pub const ACCENT: Color32 = rgb(0xc0f58a);
pub const INK: Color32 = rgb(0x182318);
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
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = rgb(0x415944);
    v.selection.stroke = Stroke::new(1_f32, ACCENT);
    v.widgets.inactive.bg_fill = BOX;
    v.widgets.inactive.weak_bg_fill = BOX;
    v.widgets.hovered.bg_fill = LINE;
    v.widgets.hovered.weak_bg_fill = LINE;
    v.widgets.active.bg_fill = rgb(0x3c5042);
    v.widgets.active.weak_bg_fill = rgb(0x3c5042);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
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
    fill(ui, rect(x, y, w, 1.), 0, LINE)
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
            ACCENT
        } else {
            Color32::from_gray((35. + 20. * t) as u8)
        },
    );
    center(ui, b, s, 14., if active { INK } else { TEXT });
    a
}
pub fn toggle(ui: &Ui, x: f32, y: f32, s: &str, on: &mut bool) {
    let a = hit(ui, rect(x, y - 16., 244., 32.));
    if a.clicked() {
        *on = !*on
    }
    let t = ui.ctx().animate_bool(a.id.with("switch"), *on);
    let r = rect(x + 206., y - 10., 38., 20.);
    text(ui, x, y, s, 14., if a.hovered() { ACCENT } else { TEXT });
    fill(ui, r, 10, if *on { ACCENT } else { rgb(0x40444b) });
    ui.painter().circle_filled(
        pos2(x + 216. + 18. * t, y),
        7.,
        if *on { INK } else { TEXT },
    );
}
pub fn mark(ui: &Ui, x: f32, y: f32) {
    for (i, c) in [ACCENT, rgb(0x8ccf8a), rgb(0x5ca783)]
        .into_iter()
        .enumerate()
    {
        fill(
            ui,
            rect(x + 6. - i as f32 * 3., y + 8. * i as f32, 23., 6.),
            2,
            c,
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
            ACCENT
        } else {
            Color32::from_white_alpha((t * 22.) as u8)
        },
    );
    glyph(ui, r.center(), id, if accent { INK } else { TEXT });
    a.clicked()
}
