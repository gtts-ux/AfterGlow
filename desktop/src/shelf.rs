//! The library as a shelf of game disks: the chosen one large in the middle,
//! its neighbours smaller beside it. Clicking the large disk turns it over.
use super::*;

const FILTERS: [&str; 6] = ["All", "Favorites", "GB", "GBC", "GBA", "Battery"];
/// Seconds a disk takes to turn over.
const TURN: f32 = 0.22;

#[derive(Default)]
pub(crate) struct Shelf {
    pub art: art::Gallery,
    /// The chosen game, kept by identity so filtering does not move it.
    chosen: Option<(u32, Option<PathBuf>)>,
    /// Where the row is scrolled to, in disks.
    at: f32,
    pub(crate) flipped: bool,
    wheel: f32,
    query: (String, usize),
    /// Generated plastic for each console's front and back.
    shells: std::collections::HashMap<(Console, bool), TextureHandle>,
    shadow: Option<TextureHandle>,
}

impl Shelf {
    fn shell(&mut self, ctx: &Context, console: Console, back: bool) -> TextureHandle {
        self.shells
            .entry((console, back))
            .or_insert_with(|| {
                let image = disk::shell(console.plastic(), back);
                ctx.load_texture("disk-shell", image, TextureOptions::LINEAR)
            })
            .clone()
    }
    fn shadow(&mut self, ctx: &Context) -> TextureHandle {
        self.shadow
            .get_or_insert_with(|| {
                ctx.load_texture("disk-shadow", disk::shadow(), TextureOptions::LINEAR)
            })
            .clone()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Console {
    Gb,
    Gbc,
    Gba,
}

impl Console {
    pub fn of(game: &Game) -> Self {
        let ext = game
            .path
            .as_ref()
            .and_then(|p| p.extension())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_ref().and_then(|e| e.to_str()) {
            _ if game.mapper == "GBA" => Self::Gba,
            Some("gbc") => Self::Gbc,
            _ => Self::Gb,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Gb => "Game Boy",
            Self::Gbc => "Game Boy Color",
            Self::Gba => "Game Boy Advance",
        }
    }
    fn short(self) -> &'static str {
        match self {
            Self::Gb => "GB",
            Self::Gbc => "GBC",
            Self::Gba => "GBA",
        }
    }
    /// Disk plastic: yellow like the classic cards, then blue and indigo.
    fn plastic(self) -> [u8; 3] {
        match self {
            Self::Gb => [226, 172, 38],
            Self::Gbc => [34, 118, 190],
            Self::Gba => [92, 76, 172],
        }
    }
    fn color(self) -> Color32 {
        let [r, g, b] = self.plastic();
        Color32::from_rgb(r, g, b)
    }
    /// The colour of its name printed on the paper label.
    fn print(self) -> Color32 {
        self.color().gamma_multiply(0.75).to_opaque()
    }
}

fn matches(game: &Game, query: &str, filter: usize) -> bool {
    (query.is_empty() || game.title.to_lowercase().contains(query))
        && match filter {
            1 => game.favorite,
            2 => Console::of(game) == Console::Gb,
            3 => Console::of(game) == Console::Gbc,
            4 => Console::of(game) == Console::Gba,
            5 => game.battery,
            _ => true,
        }
}

/// Center and side length of the disk `away` places from the chosen one.
fn place(away: f32, middle: Pos2, big: f32, small: f32) -> (Pos2, f32) {
    let near = away.abs().min(1.0);
    let beyond = (away.abs() - 1.0).max(0.0);
    let x = near * (big / 2.0 + small / 2.0 + 22.0) + beyond * (small + 16.0);
    (
        pos2(middle.x + x.copysign(away), middle.y),
        big - (big - small) * near,
    )
}

const PAPER: Color32 = Color32::from_rgb(0xf4, 0xf1, 0xe8);
const INK: Color32 = Color32::from_rgb(0x1d, 0x20, 0x26);

/// Draws on a disk in units of its width, squeezed while it turns.
struct Face<'a> {
    painter: &'a Painter,
    center: Pos2,
    side: f32,
    squeeze: f32,
    /// Below white for disks standing further back.
    tint: Color32,
}

impl Face<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.center + vec2((x - 0.5) * self.squeeze, y - disk::TALL / 2.) * self.side
    }
    fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_max(self.at(x, y), self.at(x + w, y + h))
    }
    fn shade(&self, color: Color32) -> Color32 {
        let t = |a: u8, b: u8| (u16::from(a) * u16::from(b) / 255) as u8;
        Color32::from_rgba_premultiplied(
            t(color.r(), self.tint.r()),
            t(color.g(), self.tint.g()),
            t(color.b(), self.tint.b()),
            color.a(),
        )
    }
    fn block(&self, x: f32, y: f32, w: f32, h: f32, round: f32, color: Color32) {
        self.painter.rect_filled(
            self.area(x, y, w, h),
            (round * self.side) as u8,
            self.shade(color),
        );
    }
    fn picture(&self, texture: &TextureHandle, area: Rect) {
        self.painter.image(
            texture.id(),
            area,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            self.tint,
        );
    }
    /// Centered text, only while the disk faces the viewer.
    fn words(&self, x: f32, y: f32, size: f32, color: Color32, s: &str, rows: usize) {
        if self.squeeze < 0.9 {
            return;
        }
        let mut job = text::LayoutJob::simple(
            s.to_owned(),
            FontId::proportional((size * self.side).max(8.0)),
            self.shade(color),
            self.side * 0.8,
        );
        job.wrap.max_rows = rows;
        job.halign = Align::Center;
        let galley = self.painter.layout_job(job);
        self.painter.galley(self.at(x, y), galley, color);
    }
    /// Lettering moulded into the plastic: a lit edge below, a shaded one above.
    fn moulded(&self, x: f32, y: f32, size: f32, plastic: Color32, s: &str) {
        let step = 0.004;
        self.words(x, y + step, size, Color32::from_white_alpha(110), s, 1);
        self.words(x, y - step, size, Color32::from_black_alpha(120), s, 1);
        self.words(x, y, size, plastic.gamma_multiply(0.93).to_opaque(), s, 1);
    }
}

/// The name without the region and language notes.
fn short_title(game: &Game) -> &str {
    game.title.split(" (").next().unwrap_or(&game.title)
}

fn front(face: &Face, game: &Game, art: Option<&art::Art>, shell: &TextureHandle) {
    let console = Console::of(game);
    face.picture(shell, face.area(0., 0., 1., disk::TALL));
    face.moulded(0.17, 0.065, 0.062, console.color(), console.short());
    face.moulded(0.83, 0.065, 0.062, console.color(), "A");

    let [left, top, right, bottom] = disk::LABEL;
    face.block(left, top, right - left, bottom - top, 0.022, PAPER);
    let screen = face.area(left + 0.02, top + 0.02, right - left - 0.04, 0.37);
    let surround = art.map_or(Color32::from_rgb(0x14, 0x17, 0x1c), |a| a.edge);
    face.painter
        .rect_filled(screen, (0.01 * face.side) as u8, face.shade(surround));
    if let Some(art) = art {
        let [w, h] = art.texture.size().map(|v| v as f32);
        let width = (screen.height() * w / h).min(face.side * (right - left - 0.04));
        let size = vec2(width * face.squeeze, width * h / w);
        face.picture(&art.texture, Rect::from_center_size(screen.center(), size));
    } else {
        let initials: String = short_title(game)
            .split_whitespace()
            .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
            .take(3)
            .collect();
        face.words(
            0.5,
            0.52,
            0.14,
            console.color(),
            &initials.to_uppercase(),
            1,
        );
    }
    face.words(0.5, 0.803, 0.050, INK, short_title(game), 1);
    face.words(0.5, 0.866, 0.032, console.print(), console.name(), 1);
    // A stripe of the disk's colour down the label edge.
    face.block(
        left,
        bottom - 0.014,
        right - left,
        0.014,
        0.004,
        console.color(),
    );
    face.moulded(0.5, 0.955, 0.078, console.color(), "AFTERGLOW");
}

const PALE: Color32 = Color32::from_rgb(0xf2, 0xf4, 0xf8);
const DIM: Color32 = Color32::from_rgb(0x8d, 0x95, 0xa3);

fn back(face: &Face, game: &Game, art: Option<&art::Art>, shell: &TextureHandle) {
    let console = Console::of(game);
    face.picture(shell, face.area(0., 0., 1., disk::TALL));
    face.moulded(0.5, 0.988, 0.052, console.color(), "AFTERGLOW");

    // The title picture heads the plate.
    let banner = face.area(0.13, 0.11, 0.74, 0.25);
    face.painter.rect_filled(
        banner.expand(face.side * 0.008),
        (0.02 * face.side) as u8,
        face.shade(console.color()),
    );
    let surround = art.map_or(Color32::BLACK, |a| a.edge);
    face.painter
        .rect_filled(banner, (0.012 * face.side) as u8, face.shade(surround));
    if let Some(art) = art {
        let [w, h] = art.texture.size().map(|v| v as f32);
        let width = banner.height() * w / h;
        let size = vec2(width, banner.height());
        face.picture(&art.texture, Rect::from_center_size(banner.center(), size));
    }

    face.words(0.5, 0.385, 0.056, PALE, short_title(game), 1);
    let notes = game.title[short_title(game).len()..].trim();
    face.words(0.5, 0.455, 0.030, DIM, notes, 1);

    let size = if game.size >= 1024 {
        format!("{:.1} MiB", game.size as f32 / 1024.)
    } else {
        format!("{} KiB", game.size)
    };
    let saves = if game.battery { "Yes" } else { "No" };
    let id = format!("{:08X}", game.crc);
    for (x, y, w, name, value) in [
        (0.13, 0.505, 0.74, "CONSOLE", console.name()),
        (0.13, 0.590, 0.364, "SIZE", size.as_str()),
        (0.506, 0.590, 0.364, "SAVES", saves),
        (0.13, 0.675, 0.364, "CARTRIDGE", game.mapper.as_str()),
        (0.506, 0.675, 0.364, "ID", id.as_str()),
    ] {
        face.block(x, y, w, 0.075, 0.016, Color32::from_black_alpha(120));
        if face.squeeze < 0.9 {
            continue;
        }
        face.painter.text(
            face.at(x + 0.022, y + 0.020),
            Align2::LEFT_CENTER,
            name,
            FontId::monospace((0.022 * face.side).max(7.)),
            face.shade(DIM),
        );
        face.painter.text(
            face.at(x + 0.022, y + 0.051),
            Align2::LEFT_CENTER,
            value,
            FontId::proportional((0.036 * face.side).max(9.)),
            face.shade(PALE),
        );
    }
}

/// A rounded button on the plate.
fn key(ui: &Ui, r: Rect, label: &str, color: Color32, outlined: bool) -> Response {
    let a = hit(ui, r);
    let lift = ui.ctx().animate_bool(a.id.with("hover"), a.hovered());
    let b = if a.is_pointer_button_down_on() {
        r.shrink(1.5)
    } else {
        r
    };
    let round = (b.height() / 2.) as u8;
    let painter = ui.painter();
    if outlined {
        painter.rect_filled(b, round, Color32::from_white_alpha((lift * 22.) as u8));
        painter.rect_stroke(b, round, Stroke::new(1.3_f32, color), StrokeKind::Inside);
    } else {
        painter.rect_filled(b, round, color.lerp_to_gamma(Color32::WHITE, lift * 0.15));
    }
    painter.text(
        b.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(b.height() * 0.42),
        PALE,
    );
    a
}

/// Light falling on the middle of the shelf.
fn spotlight(painter: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color.gamma_multiply(0.22));
    const STEPS: u32 = 48;
    for i in 0..=STEPS {
        let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(
            center + vec2(a.cos(), a.sin()) * radius,
            Color32::TRANSPARENT,
        );
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    painter.add(mesh);
}

impl App {
    pub(crate) fn library(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let colors = theme(ui);
        let ctx = ui.ctx().clone();
        let x = (w * 0.06).round();
        let right = w - x;
        text(ui, x, 110., "ROM library", 30., colors.text);
        let chips = right - (FILTERS.len() as f32 * 92. - 6.);
        let search = rect(x, 140., chips - x - 16., 40.);
        fill(ui, search, 9, colors.box_fill);
        let response = ui.put(
            search,
            TextEdit::singleline(&mut self.search)
                .frame(false)
                .desired_width(search.width() - 24.)
                .hint_text("Search games…")
                .margin(vec2(12., 9.)),
        );
        outline(
            ui,
            search,
            9,
            if response.has_focus() {
                colors.accent
            } else {
                colors.line
            },
        );
        for (i, title) in FILTERS.iter().enumerate() {
            let at = rect(chips + i as f32 * 92., 140., 86., 40.);
            if button(ui, at, title, self.filter == i).clicked() {
                self.filter = i;
            }
        }

        let query = self.search.to_lowercase();
        let found: Vec<usize> = (0..self.cfg.games.len())
            .filter(|&i| matches(&self.cfg.games[i], &query, self.filter))
            .collect();
        if self.shelf.query != (query.clone(), self.filter) {
            self.shelf.query = (query, self.filter);
            self.shelf.chosen = None;
        }
        if found.is_empty() {
            let area = rect(x, 220., right - x, h - 260.);
            center(ui, area, "No matching cartridges", 16., colors.muted);
            return;
        }
        let last = found.len() - 1;
        let same = |g: &Game, key: &(u32, Option<PathBuf>)| g.crc == key.0 && g.path == key.1;
        let mut chosen = self
            .shelf
            .chosen
            .as_ref()
            .and_then(|key| found.iter().position(|&i| same(&self.cfg.games[i], key)))
            .unwrap_or(0);
        let before = chosen;

        // Keys and the wheel move along the row.
        let typing = ctx.wants_keyboard_input();
        let mut turn = false;
        let mut play = false;
        let mut like = false;
        if !typing {
            ui.input_mut(|i| {
                let mut press = |k| i.consume_key(Modifiers::NONE, k);
                if press(Key::ArrowLeft) {
                    chosen = chosen.saturating_sub(1);
                }
                if press(Key::ArrowRight) {
                    chosen = (chosen + 1).min(last);
                }
                if press(Key::PageUp) {
                    chosen = chosen.saturating_sub(10);
                }
                if press(Key::PageDown) {
                    chosen = (chosen + 10).min(last);
                }
                if press(Key::Home) {
                    chosen = 0;
                }
                if press(Key::End) {
                    chosen = last;
                }
                turn = press(Key::Space);
                play = press(Key::Enter);
                like = press(Key::F);
            });
        }
        let stage = rect(0., 196., w, h - 196. - 56.);
        if ui.rect_contains_pointer(stage) {
            let delta = ui.input(|i| i.smooth_scroll_delta);
            self.shelf.wheel -= if delta.x.abs() > delta.y.abs() {
                delta.x
            } else {
                delta.y
            };
            let steps = (self.shelf.wheel / 45.).trunc();
            self.shelf.wheel -= steps * 45.;
            chosen = (chosen as isize + steps as isize).clamp(0, last as isize) as usize;
        }
        let big = ((stage.height() - 24.) / disk::TALL)
            .min(w * 0.4)
            .clamp(200., 460.);
        let small = big * 0.6;
        let middle = stage.center();
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        // A long jump starts close by instead of spinning past hundreds.
        let target = chosen as f32;
        self.shelf.at = self.shelf.at.clamp(target - 3., target + 3.);
        self.shelf.at += (target - self.shelf.at) * (1. - (-14. * dt).exp());
        if (target - self.shelf.at).abs() < 0.002 {
            self.shelf.at = target;
        } else {
            ctx.request_repaint();
        }

        // Nearest first, so their pictures are made first.
        let reach = ((w / 2. - big / 2.) / small).ceil() as usize + 2;
        let from = chosen.saturating_sub(reach);
        let mut near: Vec<usize> = (from..=(chosen + reach).min(last)).collect();
        near.sort_by_key(|&n| n.abs_diff(chosen));
        let art: Vec<_> = near
            .iter()
            .map(|&n| {
                let g = &self.cfg.games[found[n]];
                (n, self.shelf.art.get(&ctx, &self.dir, g.crc, &g.path))
            })
            .collect();

        // Draw far disks first so nearer ones sit on top.
        let flip = ctx.animate_bool_with_time(Id::new("disk-turn"), self.shelf.flipped, TURN);
        let mut picked = None;
        let accent = Console::of(&self.cfg.games[found[chosen]]).color();
        spotlight(ui.painter(), middle, vec2(big * 1.25, big * 0.82), accent);
        let shadow = self.shelf.shadow(&ctx);
        for (n, art) in art.iter().rev() {
            let game = self.cfg.games[found[*n]].clone();
            let console = Console::of(&game);
            let away = *n as f32 - self.shelf.at;
            let (center, side) = place(away, middle, big, small);
            let lift = if *n == chosen { flip } else { 0. };
            let turned = lift > 0.5;
            let shell = self.shelf.shell(&ctx, console, turned);
            // Neighbors stand a little further back, in less light.
            let light = 255. - 105. * away.abs().min(1.) - 25. * (away.abs() - 1.).clamp(0., 2.);
            let face = Face {
                painter: ui.painter(),
                center,
                side,
                squeeze: (lift * std::f32::consts::PI).cos().abs().max(0.02),
                tint: Color32::from_gray(light as u8),
            };
            let area = face.area(0., 0., 1., disk::TALL);
            let full = Rect::from_center_size(center, vec2(side, side * disk::TALL));
            let response = ui
                .interact(
                    full,
                    Id::new(("disk", game.crc, &game.path)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let spread = side * disk::SPREAD;
            face.painter.image(
                shadow.id(),
                area.expand2(vec2(spread * face.squeeze, spread))
                    .translate(vec2(0., side * 0.045)),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            if turned {
                back(&face, &game, art.as_ref(), &shell);
            } else {
                front(&face, &game, art.as_ref(), &shell);
            }
            if game.favorite && face.squeeze > 0.9 {
                glyph(
                    ui,
                    face.at(0.9, 0.44),
                    "star",
                    Color32::from_rgb(0xff, 0xc4, 0x1f),
                );
            }
            if response.clicked() {
                picked = Some(*n);
            }
        }
        // Arrows go on top of the disks.
        for (at, label, step) in [(34., "‹", -1isize), (w - 34., "›", 1)] {
            let area = Rect::from_center_size(pos2(at, stage.center().y), vec2(44., 64.));
            let arrow = button(ui, area, "", false);
            center(ui, area.translate(vec2(0., -3.)), label, 34., colors.text);
            if arrow.clicked() {
                chosen = (chosen as isize + step).clamp(0, last as isize) as usize;
                picked = None;
            }
        }
        match picked {
            Some(n) if n == chosen => turn = true,
            Some(n) => chosen = n,
            None => {}
        }
        if chosen != before {
            self.shelf.flipped = false;
            ctx.request_repaint();
        } else if turn {
            self.shelf.flipped = !self.shelf.flipped;
            ctx.request_repaint();
        }

        let index = found[chosen];
        let game = self.cfg.games[index].clone();
        self.shelf.chosen = Some((game.crc, game.path.clone()));
        let resume = game.crc == self.game.crc;
        let mut remove = false;
        // The back is only usable once the disk has finished turning.
        if self.shelf.flipped && flip > 0.95 && chosen == before {
            let (center, side) = place(chosen as f32 - self.shelf.at, middle, big, small);
            let face = Face {
                painter: ui.painter(),
                center,
                side,
                squeeze: 1.,
                tint: Color32::WHITE,
            };
            let color = Console::of(&game).color();
            let label = if resume { "▶  Resume" } else { "▶  Play" };
            let bright = color.lerp_to_gamma(Color32::WHITE, 0.08);
            play |= key(
                ui,
                face.area(0.13, 0.775, 0.74, 0.085),
                label,
                bright,
                false,
            )
            .clicked();
            let heart = if game.favorite {
                "★  Favorite"
            } else {
                "☆  Favorite"
            };
            let gold = if game.favorite {
                Color32::from_rgb(0xff, 0xc4, 0x1f)
            } else {
                DIM
            };
            let removable = !storage::bundled(&game, &self.dir);
            let wide = if removable { 0.45 } else { 0.74 };
            like |= key(ui, face.area(0.13, 0.875, wide, 0.058), heart, gold, true).clicked();
            if removable {
                remove = key(
                    ui,
                    face.area(0.595, 0.875, 0.275, 0.058),
                    "Remove",
                    DIM,
                    true,
                )
                .on_hover_text("Remove from list only")
                .clicked();
            }
        }

        let hint = if self.shelf.flipped {
            "Space turns it back · Enter plays · F favorite"
        } else {
            "← → browse · Space flips · Enter plays · F favorite"
        };
        center(
            ui,
            rect(x, h - 50., right - x, 20.),
            format!("{} of {}    ·    {hint}", chosen + 1, found.len()),
            13.,
            colors.muted,
        );

        if like {
            self.cfg.games[index].favorite = !game.favorite;
            self.save_config();
            ctx.request_repaint();
        }
        if remove {
            self.cfg.games.remove(index);
            self.shelf.flipped = false;
            self.shelf.chosen = found
                .get(chosen + 1)
                .map(|&i| i - 1)
                .or_else(|| chosen.checked_sub(1).map(|n| found[n]))
                .and_then(|i| self.cfg.games.get(i))
                .map(|g| (g.crc, g.path.clone()));
            self.save_config();
            ctx.request_repaint();
        } else if play {
            self.shelf.flipped = false;
            if resume {
                self.page = Page::Player;
                self.paused = false;
                self.resume_clock();
            } else {
                self.open(game.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(title: &str, path: &str, mapper: &str) -> Game {
        Game {
            path: Some(path.into()),
            title: title.into(),
            mapper: mapper.into(),
            size: 32,
            favorite: false,
            battery: false,
            crc: 1,
        }
    }

    #[test]
    fn filters_pick_the_console_and_the_name() {
        let advance = game("Doom II", "d.gba", "GBA");
        let color = game("Zelda", "z.GBC", "MBC5");
        let plain = game("Tetris", "t.gb", "ROM only");
        assert!(matches(&advance, "doom", 4) && !matches(&advance, "doom", 2));
        assert!(matches(&color, "", 3) && !matches(&color, "", 4));
        assert!(matches(&plain, "", 2) && !matches(&plain, "doom", 0));
        assert!(!matches(&plain, "", 1) && !matches(&plain, "", 5));
    }

    #[test]
    fn the_chosen_disk_is_largest_and_neighbours_do_not_overlap() {
        let middle = pos2(500., 300.);
        let (c, big) = place(0., middle, 300., 180.);
        assert_eq!((c, big), (middle, 300.));
        let mut edge = c.x + big / 2.;
        for away in 1..5 {
            let (c, side) = place(away as f32, middle, 300., 180.);
            assert_eq!(side, 180.);
            assert!(c.x - side / 2. > edge);
            edge = c.x + side / 2.;
            let (mirror, _) = place(-(away as f32), middle, 300., 180.);
            assert_eq!(mirror.x - middle.x, middle.x - c.x);
        }
    }
}
