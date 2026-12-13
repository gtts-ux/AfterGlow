//! Display preferences live entirely in the desktop frontend.
use super::*;

pub const COLORS: [(&str, Color32); 7] = [
    ("Lime", rgb(0xc0f58a)),
    ("Mint", rgb(0x54e2b9)),
    ("Sky", rgb(0x78cdff)),
    ("Iris", rgb(0xb49bff)),
    ("Rose", rgb(0xff91b7)),
    ("Coral", rgb(0xff8979)),
    ("Honey", rgb(0xffcc66)),
];

#[derive(Default)]
pub(crate) struct Preferences {
    icon: Option<usize>,
    thumbnails: Vec<TextureHandle>,
    dog: Vec<TextureHandle>,
    save_at: Option<Instant>,
    /// The Gameplay half of Settings is showing.
    pub(crate) gameplay: bool,
}

fn channels(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

// Original 16 × 16 sprite, with the same PXS pipeline as the game.
/// The preview sprite and the shade of each dot, as a game screen supplies them.
pub(crate) fn dog() -> (ColorImage, Vec<u8>) {
    let rows = [
        "................",
        "...##......##...",
        "..#oo#....#oo#..",
        "..#poo####oop#..",
        "..#poooooooop#..",
        "..#ooooWWoooo#..",
        ".#oooooWWooooo#.",
        ".#oo##oWWo##oo#.",
        ".#oo##oWWo##oo#.",
        ".#WoooWWWWoooW#.",
        ".#WWWW####WWWW#.",
        "..#WWWW##WWWW#..",
        "...#WW#pp#WW#...",
        "....###pp###....",
        ".......##.......",
        "................",
    ];
    let colors = [
        (b'#', 0x2a2029),
        (b'o', 0xf8a554),
        (b'p', 0xff7685),
        (b'W', 0xfff1d4),
        (b'.', 0x77c8bb),
    ];
    let shades: Vec<u8> = rows
        .iter()
        .flat_map(|row| row.bytes())
        .map(|c| colors.iter().position(|&(key, _)| key == c).unwrap() as u8)
        .collect();
    let mut image = ColorImage::new([16, 16], Color32::TRANSPARENT);
    for (pixel, &shade) in image.pixels.iter_mut().zip(&shades) {
        *pixel = rgb(colors[usize::from(shade)].1);
    }
    (image, shades)
}

impl Preferences {
    fn previews(&mut self, ctx: &Context) {
        if self.thumbnails.is_empty() {
            for (name, color) in COLORS {
                let pixels = icon::colored(112, channels(color));
                self.thumbnails.push(ctx.load_texture(
                    name,
                    ColorImage::from_rgba_unmultiplied([112, 112], &pixels),
                    TextureOptions::LINEAR,
                ));
            }
        }
        if self.dog.is_empty() {
            let (source, shades) = dog();
            let scaled = (0..=pxs::DETAIL).flat_map(|style| [(2, style), (4, style)]);
            for (factor, style) in std::iter::once((1, 0)).chain(scaled) {
                let image = pxs::expand_style(&source, Some(&shades), factor, style);
                self.dog.push(ctx.load_texture(
                    format!("PXS {factor} style {style}"),
                    image,
                    TextureOptions::NEAREST,
                ));
            }
        }
    }
}

fn section(ui: &Ui, r: Rect) {
    fill(ui, r, 16, theme(ui).panel);
    outline(ui, r, 16, theme(ui).line);
}

fn check(ui: &Ui, c: Pos2, color: Color32) {
    ui.painter().add(Shape::line(
        vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(5., -4.)],
        Stroke::new(1.9_f32, color),
    ));
}

/// A titled card with two lines of help above a row of exclusive choices.
fn choice_card(
    ui: &Ui,
    r: Rect,
    title: &str,
    help: &str,
    note: &str,
    choices: &[(&str, u16)],
    value: &mut u16,
) {
    let t = theme(ui);
    section(ui, r);
    let (x, y, w) = (r.left() + 22., r.top(), r.width() - 44.);
    text(ui, x, y + 34., title, 19., t.text);
    text(ui, x, y + 76., help, 14., t.text);
    text(ui, x, y + 102., note, 14., t.muted);
    let n = choices.len() as f32;
    let bw = (w - 8. * (n - 1.)) / n;
    for (i, &(label, choice)) in choices.iter().enumerate() {
        let at = rect(x + i as f32 * (bw + 8.), y + 140., bw, 37.);
        if button(ui, at, label, *value == choice).clicked() {
            *value = choice;
        }
    }
}

impl App {
    pub(crate) fn apply_preferences(&mut self, ctx: &Context) {
        if self.options.icon != Some(self.cfg.icon_color) {
            let color = COLORS[self.cfg.icon_color].1;
            let data = IconData {
                rgba: icon::colored(256, channels(color)),
                width: 256,
                height: 256,
            };
            #[cfg(target_os = "macos")]
            if !icon::set_dock_icon(&data) {
                self.notify("Could not update the Dock icon");
            }
            ctx.send_viewport_cmd(ViewportCommand::Icon(Some(data.into())));
            self.options.icon = Some(self.cfg.icon_color);
        }
        if self
            .options
            .save_at
            .is_some_and(|t| Instant::now() >= t || self.page != Page::Settings)
        {
            self.options.save_at = None;
            self.save_config();
        }
    }

    pub(crate) fn settings(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let t = theme(ui);
        self.options.previews(ui.ctx());
        let before = (
            self.cfg.style,
            self.cfg.icon_color,
            self.cfg.max_fps,
            self.cfg.pxs,
            self.cfg.pxs_style,
        );
        let play = (self.cfg.rewind, self.cfg.run_ahead, self.cfg.clarity_mode());
        let width = (w - 76.).min(964.);
        let x = (w - width) / 2.;
        let stretch = ((h - 650.) / 170.).clamp(0., 1.);
        let top = 146. + 28. * stretch + ((h - 820.).max(0.) * 0.25).min(60.);
        let height = 474. + 128. * stretch;
        let gap = 16. + 4. * stretch;
        let appearance = rect(x, top, (width - gap) * 0.54, 254. + 56. * stretch);
        let fps = rect(
            x,
            appearance.bottom() + gap,
            appearance.width(),
            height - appearance.height() - gap,
        );
        let px = rect(appearance.right() + gap, top, (width - gap) * 0.46, height);

        text(ui, x, top - 40. - 12. * stretch, "Settings", 30., t.text);
        let restore = rect(px.right() - 158., top - 58. - 12. * stretch, 158., 37.);
        if button(ui, restore, "Restore defaults", false)
            .on_hover_text("Reset style, icon, frame limit, PXS, rewind and run-ahead")
            .clicked()
        {
            let defaults = Config::default();
            self.cfg.style = defaults.style;
            self.cfg.icon_color = defaults.icon_color;
            self.cfg.max_fps = defaults.max_fps;
            self.cfg.pxs = defaults.pxs;
            self.cfg.pxs_style = defaults.pxs_style;
            self.cfg.clarity = defaults.clarity;
            self.cfg.adaptive_clarity = defaults.adaptive_clarity;
            self.cfg.rewind = defaults.rewind;
            self.cfg.run_ahead = defaults.run_ahead;
        }

        for (i, label) in ["Display", "Gameplay"].into_iter().enumerate() {
            let at = rect(
                x + 140. + i as f32 * 100.,
                top - 57. - 12. * stretch,
                94.,
                34.,
            );
            if button(ui, at, label, self.options.gameplay == (i == 1)).clicked() {
                self.options.gameplay = i == 1;
            }
        }
        if self.options.gameplay {
            let half = (width - gap) / 2.;
            self.rewind_controls(ui, rect(x, top, half, 236.));
            self.run_ahead_controls(ui, rect(x + half + gap, top, half, 236.));
        } else {
            self.appearance(ui, appearance, stretch);
            self.fps_limit(ui, fps, stretch);
            self.pxs_controls(ui, px, stretch);
        }
        let after = (
            self.cfg.style,
            self.cfg.icon_color,
            self.cfg.max_fps,
            self.cfg.pxs,
            self.cfg.pxs_style,
        );
        if play.1 != self.cfg.run_ahead {
            self.timeline.ahead = None;
            if self.cfg.run_ahead == 0 || play.1 == 0 {
                self.timeline.reset_prediction();
            }
        }
        if play != (self.cfg.rewind, self.cfg.run_ahead, self.cfg.clarity_mode()) {
            self.options.save_at = Some(Instant::now());
            ui.ctx().request_repaint();
        }
        if before != after {
            if before.0 != after.0 {
                apply_theme(ui.ctx(), self.cfg.style)
            }
            // Coalesce slider drags into one disk write.
            self.options.save_at = Some(Instant::now() + Duration::from_millis(180));
            ui.ctx().request_repaint();
        }
    }

    fn rewind_controls(&mut self, ui: &Ui, r: Rect) {
        let taken = self
            .cfg
            .bindings(false)
            .iter()
            .any(|k| Key::from_name(k) == Some(Key::R));
        let hint = if taken {
            "R is bound to a game button. Change it in Controls."
        } else {
            "Hold R while playing to go back in time."
        };
        let choices = [("Off", 0), ("10 s", 10), ("30 s", 30), ("60 s", 60)];
        let value = &mut self.cfg.rewind;
        choice_card(
            ui,
            r,
            "Rewind",
            hint,
            "How far back you can go.",
            &choices,
            value,
        );
    }

    fn run_ahead_controls(&mut self, ui: &Ui, r: Rect) {
        let choices = [("Off", 0), ("Up to 1", 1), ("Up to 2", 2)];
        // What the running game allows, once a button press has shown it.
        let note = match self.timeline.delay {
            Some(0) => "This game reacts at once: nothing to skip.",
            Some(1) => "This game can skip 1 frame.",
            Some(_) => "This game can skip 2 frames.",
            None if self.timeline.probes_exhausted() => {
                "No response detected. Toggle off and on to retry."
            }
            None => "Checks the game when you press a button.",
        };
        let mut value = u16::from(self.cfg.run_ahead);
        choice_card(
            ui,
            r,
            "Run-ahead",
            "The game answers your buttons sooner.",
            note,
            &choices,
            &mut value,
        );
        self.cfg.run_ahead = value as u8;
    }

    fn appearance(&mut self, ui: &Ui, r: Rect, extra: f32) {
        let t = theme(ui);
        section(ui, r);
        let x = r.left() + 22.;
        let y = r.top();
        let width = r.width() - 44.;
        text(ui, x, y + 30. + extra * 4., "Interface style", 19., t.text);
        let card_width = (width - 27.) / 4.;
        for (i, p) in THEMES.iter().enumerate() {
            let at = x + i as f32 * (card_width + 9.);
            let area = rect(at, y + 55. + extra * 8., card_width, 89. + extra * 21.);
            let response = hit(ui, area);
            if response.clicked() {
                self.cfg.style = i;
            }
            let selected = self.cfg.style == i;
            let model = rect(at, area.top(), card_width, area.height() - 25.);
            fill(ui, model, 8, p.bg);
            fill(
                ui,
                rect(at + 6., model.top() + 6., card_width - 12., 10.),
                3,
                p.panel,
            );
            for j in 0..3 {
                ui.painter().circle_filled(
                    pos2(at + 12. + j as f32 * 6., model.top() + 11.),
                    1.6,
                    if j == 0 { p.accent } else { p.muted },
                );
            }
            let left = at + 7.;
            let screen = rect(
                left,
                model.top() + 21.,
                (card_width - 19.) * 0.61,
                model.height() - 28.,
            );
            fill(ui, screen, 4, p.selection);
            let block = screen.width() / 7.;
            for (col, row) in [
                (0, 0),
                (1, 0),
                (2, 0),
                (1, 1),
                (2, 1),
                (3, 1),
                (2, 2),
                (3, 2),
                (4, 2),
            ] {
                fill(
                    ui,
                    rect(
                        screen.left() + block * (col as f32 + 1.),
                        screen.center().y + block * (row as f32 - 1.5),
                        block + 0.25,
                        block + 0.25,
                    ),
                    0,
                    p.accent,
                )
            }
            let side = screen.right() + 5.;
            let sw = model.right() - 7. - side;
            for k in 0..2 {
                fill(
                    ui,
                    rect(side, screen.top() + k as f32 * 8., sw - 3. * k as f32, 3.),
                    2,
                    p.line,
                )
            }
            fill(ui, rect(side, screen.bottom() - 9., sw, 9.), 3, p.accent);
            outline(
                ui,
                model,
                8,
                if selected {
                    t.accent
                } else if response.hovered() {
                    t.muted
                } else {
                    t.line
                },
            );
            if selected {
                let c = model.right_top() + vec2(-10., 10.);
                ui.painter().circle_filled(c, 9., t.accent);
                check(ui, c, t.ink);
            }
            center(
                ui,
                rect(at, model.bottom() + 3., card_width, 24.),
                p.name,
                13.,
                if selected { t.accent } else { t.text },
            );
        }
        let bottom = r.bottom();
        line(ui, x, bottom - 95. - extra * 15., width);
        text(ui, x, bottom - 72. - extra * 11., "Icon color", 15., t.text);
        let current = self.cfg.icon_color;
        let c = pos2(x + 25., bottom - 36. - extra * 4.);
        ui.painter().image(
            self.options.thumbnails[current].id(),
            Rect::from_center_size(c, vec2(56., 56.)),
            rect(0., 0., 1., 1.),
            Color32::WHITE,
        );
        text(ui, x + 58., c.y, COLORS[current].0, 14., t.muted);
        let spacing = (width - 154.) / 6.;
        for (i, (name, color)) in COLORS.iter().enumerate() {
            let center = pos2(x + width - 17. - (6 - i) as f32 * spacing, c.y);
            let a = hit(
                ui,
                Rect::from_center_size(center, vec2(spacing.min(38.), 38.)),
            )
            .on_hover_text(*name);
            if a.clicked() {
                self.cfg.icon_color = i;
            }
            ui.painter()
                .circle_filled(center, if a.hovered() { 13.5 } else { 12. }, *color);
            if i == self.cfg.icon_color {
                ui.painter()
                    .circle_stroke(center, 16., Stroke::new(1.5_f32, t.text));
                check(ui, center, rgb(0x222026));
            }
        }
    }

    fn fps_limit(&mut self, ui: &mut Ui, r: Rect, extra: f32) {
        let t = theme(ui);
        section(ui, r);
        let x = r.left() + 22.;
        let w = r.width() - 44.;
        let y = r.top();
        text(ui, x, y + 31. + 4. * extra, "Maximum FPS", 19., t.text);
        let readout = rect(x + w - 93., y + 15. + 4. * extra, 93., 33.);
        fill(ui, readout, 8, t.selection);
        center(
            ui,
            readout,
            format!("{} FPS", self.cfg.max_fps),
            15.,
            t.accent,
        );
        text(
            ui,
            x,
            y + 62. + extra * 9.,
            "Limits redraws without changing game speed.",
            14.,
            t.muted,
        );
        let slider = rect(x + 7., y + 94. + extra * 23., w - 14., 26.);
        let response = ui
            .interact(
                slider.expand2(vec2(7., 0.)),
                Id::new("max-frame-rate"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if let Some(pos) = response.interact_pointer_pos() {
            self.cfg.max_fps = (30.
                + 210. * ((pos.x - slider.left()) / slider.width()).clamp(0., 1.))
            .round() as u16;
        }
        if response.has_focus() {
            let delta = ui.input(|i| {
                i16::from(i.key_pressed(Key::ArrowRight)) - i16::from(i.key_pressed(Key::ArrowLeft))
            });
            self.cfg.max_fps = (self.cfg.max_fps as i16 + delta).clamp(30, 240) as u16;
        }
        let progress = f32::from(self.cfg.max_fps - 30) / 210.;
        let track = rect(slider.left(), slider.center().y - 2., slider.width(), 4.);
        fill(ui, track, 2, t.line);
        fill(
            ui,
            rect(track.left(), track.top(), track.width() * progress, 4.),
            2,
            t.accent,
        );
        let knob = pos2(slider.left() + slider.width() * progress, slider.center().y);
        ui.painter().circle_filled(
            knob,
            if response.hovered() || response.dragged() {
                8.
            } else {
                7.
            },
            t.accent,
        );
        let choices = [30, 60, 90, 120, 144, 165, 240];
        let bw = (w - 6. * 6.) / 7.;
        for (i, v) in choices.into_iter().enumerate() {
            let at = rect(
                x + (bw + 6.) * i as f32,
                r.bottom() - 54. - extra * 14.,
                bw,
                33. + extra * 3.,
            );
            if button(ui, at, &v.to_string(), self.cfg.max_fps == v).clicked() {
                self.cfg.max_fps = v
            }
        }
    }

    fn pxs_controls(&mut self, ui: &Ui, r: Rect, extra: f32) {
        let t = theme(ui);
        section(ui, r);
        let x = r.left() + 22.;
        let w = r.width() - 44.;
        let y = r.top();
        text(
            ui,
            x,
            y + 31. + 4. * extra,
            "Pixel Expansion System",
            19.,
            t.text,
        );
        let edge_y = y + 64. + extra * 7.;
        text(ui, x, edge_y, "Edge style", 15., t.text);
        let edge_width = (w - 84. - 15.) / 4.;
        for (i, (label, help)) in [
            ("Smooth", "Blend neighboring colors for softer transitions"),
            (
                "Crisp",
                "Keep fine lines and lettering sharp while smoothing diagonals",
            ),
            (
                "Clean",
                "Solid outlines and smooth slopes. Only soft shading is blended",
            ),
            (
                "Detail",
                "Keep fine textures and thin strokes while smoothing diagonal edges",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let at = rect(
                x + 84. + i as f32 * (edge_width + 5.),
                edge_y - 15.,
                edge_width,
                30.,
            );
            if button(ui, at, label, self.cfg.pxs_style == i)
                .on_hover_text(help)
                .clicked()
            {
                self.cfg.pxs_style = i;
            }
            if label == "Clean" {
                center(
                    ui,
                    rect(at.left() - 12., at.bottom() + 3., at.width() + 24., 14.),
                    "Recommended",
                    11.,
                    t.accent,
                );
            }
        }
        let bw = (w - 16.) / 3.;
        let controls_y = y + 103. + extra * 11.;
        for (i, (label, value)) in [("Off", 1), ("2×", 2), ("4×", 4)].into_iter().enumerate() {
            if button(
                ui,
                rect(x + i as f32 * (bw + 8.), controls_y, bw, 37.),
                label,
                self.cfg.pxs == value,
            )
            .clicked()
            {
                self.cfg.pxs = value;
            }
        }
        use pxs::Clarity;
        let clarity_y = controls_y + 66. + extra * 3.;
        text(ui, x, clarity_y, "Clarity", 15., t.text);
        for (i,(mode,label,help)) in [
            (Clarity::Off,"Off","Keep the original contrast"),
            (Clarity::On,"On","Boost local contrast in color games at 2× and 4×"),
            (Clarity::Adaptive,"Adaptive","Bring out faint shapes while protecting highlights and busy textures in color games"),
        ].into_iter().enumerate() {
            let at = rect(x + w - 232. + i as f32 * 79., clarity_y - 15., 74., 30.);
            if button(ui, at, label, self.cfg.clarity_mode() == mode).on_hover_text(help).clicked(){
                self.cfg.clarity = mode != Clarity::Off;
                self.cfg.adaptive_clarity = mode == Clarity::Adaptive;
            }
        }
        let top = clarity_y + 29. + extra * 4.;
        let preview = rect(x, top, w, r.bottom() - 96. - extra * 6. - top);
        fill(ui, preview, 10, t.bg);
        for col in 0..(w / 17.) as usize {
            for row in 0..(preview.height() / 17.) as usize {
                let dot = preview.min + vec2(10. + col as f32 * 17., 10. + row as f32 * 17.);
                ui.painter().circle_filled(dot, 0.9, t.dot);
            }
        }
        let compare = self.cfg.pxs > 1
            && hit(ui, preview)
                .on_hover_text("Hold to see the original pixels")
                .is_pointer_button_down_on();
        let factor = if compare { 1 } else { self.cfg.pxs };
        let index = match factor {
            2 => 1 + 2 * self.cfg.pxs_style,
            4 => 2 + 2 * self.cfg.pxs_style,
            _ => 0,
        };
        let image = &self.options.dog[index];
        let side = ((preview.height() - 42.).min(w - 24.) / 16.).floor() * 16.;
        let area = Rect::from_center_size(preview.center() - vec2(0., 13.), Vec2::splat(side));
        ui.painter()
            .image(image.id(), area, rect(0., 0., 1., 1.), Color32::WHITE);
        let sample = if factor == 1 {
            "Original  ·  16 × 16".into()
        } else {
            format!("16 × 16   →   {} × {}", 16 * factor, 16 * factor)
        };
        center(
            ui,
            rect(x, preview.bottom() - 30., w, 22.),
            sample,
            13.,
            t.muted,
        );
        let native = self.screen_size();
        let result = rect(x, r.bottom() - 72. - extra * 3., w, 22.);
        text(ui, x, result.center().y, "Game output", 15., t.text);
        let output = format!(
            "{} × {}",
            native.x as usize * self.cfg.pxs,
            native.y as usize * self.cfg.pxs
        );
        ui.painter().text(
            result.right_center(),
            Align2::RIGHT_CENTER,
            output,
            FontId::monospace(15.),
            t.accent,
        );
        text(
            ui,
            x,
            r.bottom() - 28. - extra * 3.,
            if self.cfg.pxs == 1 {
                "Choose 2× or 4× to preview this edge style."
            } else {
                "Hold the preview to see the original."
            },
            14.,
            t.muted,
        );
    }
}
