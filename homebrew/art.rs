//! Draw both screens, deduplicate tiles and emit DMG two-bit planes for RGBDS.
use std::fs;
struct Surface(Vec<u8>);
impl Surface {
    fn dot(&mut self, x: i32, y: i32, v: u8) {
        if (0..160).contains(&x) && (0..144).contains(&y) {
            self.0[(y * 160 + x) as usize] = v
        }
    }
    fn span(&mut self, x: i32, y: i32, width: i32, v: u8) {
        for i in 0..width {
            self.dot(x + i, y, v)
        }
    }
    fn star(&mut self, x: i32, y: i32, r: i32) {
        for i in -r..=r {
            self.dot(x + i, y, 1);
            self.dot(x, y + i, 1)
        }
        self.dot(x, y, 0)
    }
    fn text(&mut self, s: &str, x: i32, y: i32, k: i32, c: u8) {
        for (i, ch) in s.chars().enumerate() {
            for (j, row) in glyph(ch).iter().enumerate() {
                for n in 0..5 {
                    if row & (16 >> n) != 0 {
                        for d in 0..k {
                            self.span(
                                x + (i as i32 * 6 + n) * k + (6 - j as i32) * (k - 1) / 5,
                                y + j as i32 * k + d,
                                k,
                                c,
                            );
                        }
                    }
                }
            }
        }
    }
    fn tile(&self, x: i32, y: i32) -> Vec<u8> {
        let mut tile = vec![];
        for dy in 0..8 {
            for bit in 0..2 {
                let row = (0..8).fold(0, |v, dx| {
                    v << 1 | ((self.0[((y + dy) * 160 + x + dx) as usize] >> bit) & 1)
                });
                tile.push(row);
            }
        }
        tile
    }
    fn map(&self, tiles: &mut Vec<Vec<u8>>) -> Vec<u8> {
        let mut map = vec![128; 32 * 18];
        for y in 0..18 {
            for x in 0..20 {
                let tile = self.tile(x * 8, y * 8);
                let i = tiles.iter().position(|t| *t == tile).unwrap_or_else(|| {
                    tiles.push(tile);
                    tiles.len() - 1
                });
                map[(y * 32 + x) as usize] = (i + 128) as u8;
            }
        }
        map
    }
}
fn glyph(c: char) -> [u8; 7] {
    match c {
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 6, 8, 16, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        _ => [0; 7],
    }
}
fn main() {
    let mut p = Surface(vec![3; 160 * 144]);
    let mut seed = 5215u32;
    let mut rnd = |n: i32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 8) % (n as u32)) as i32
    };
    for _ in 0..72 {
        p.dot(rnd(160), rnd(72), 1 + rnd(2) as u8)
    }
    for (x, y, r) in [
        (9, 19, 1),
        (32, 13, 2),
        (80, 20, 1),
        (54, 62, 1),
        (147, 9, 1),
        (114, 56, 2),
        (7, 49, 1),
        (95, 7, 1),
        (153, 63, 1),
    ] {
        p.star(x, y, r)
    }
    for (x, y) in [(44, 22), (93, 58), (14, 66)] {
        for i in 0..20 {
            p.dot(x + i, y - i / 2, 1 + (i / 10) as u8)
        }
        p.star(x, y, 2)
    }
    for y in 0..=32 {
        for x in 104..=145 {
            if (x - 125) * (x - 125) + (y - 18) * (y - 18) < 144
                && (x - 130) * (x - 130) + (y - 13) * (y - 13) > 116
            {
                p.dot(x, y, 0)
            }
        }
    }
    for y in 72..119 {
        p.span(0, y, 160, if y < 86 { 2 } else { 1 })
    }
    for (cx, cy, w) in [
        (0, 69, 34),
        (25, 74, 27),
        (65, 78, 36),
        (112, 69, 32),
        (144, 65, 41),
        (150, 79, 31),
    ] {
        for _ in 0..9 {
            let x = cx + rnd(w) - w / 2;
            let r = 2 + rnd(7);
            for i in -r..=r {
                for j in -r..=0 {
                    if i * i + j * j <= r * r {
                        p.dot(x + i, cy + j, 2)
                    }
                }
            }
        }
        for i in 0..4 {
            p.span(cx - w / 2, cy + i, w, 2)
        }
        p.span(cx - w / 2 - 3, cy + 4, w, 1);
    }
    for (cx, cy, r) in [
        (11, 80, 40),
        (75, 69, 51),
        (102, 78, 42),
        (164, 72, 48),
        (37, 84, 38),
    ] {
        for i in 0..r {
            let d = i + rnd(3) - 1;
            p.span(cx - d, cy + i, d, 2);
            p.span(cx, cy + i, d + 1, 3);
            if i < 9 {
                p.span(cx - d, cy + i, d + 1 + rnd(2), 0)
            } else if i < 16 {
                p.span(cx - d, cy + i, (16 - i) / 2 + rnd(3), 1)
            }
            if i > 5 && i < 24 {
                p.span(cx - i / 2, cy + i, rnd(4), 1)
            }
        }
    }
    for x in 0..160 {
        let base = 100 + (x.min(160 - x) as i32) / 6 + rnd(4);
        for y in base..120 {
            p.dot(x, y, 3)
        }
    }
    for x in (0..160).step_by(4) {
        let h = 8 + rnd(9) + (60 - x.min(160 - x)).max(0) / 4;
        for y in 0..h {
            let r = (y / 5 - (y % 5) / 3).max(0);
            p.span(x - r, 110 - h + y, r * 2 + 1, 3);
        }
    }
    for y in 118..144 {
        p.span(0, y, 160, if y < 122 { 1 } else { 2 })
    }
    for _ in 0..54 {
        p.span(
            rnd(160),
            118 + rnd(26),
            rnd(10) + 1,
            if rnd(2) == 0 { 1 } else { 3 },
        )
    }
    for i in 0..13 {
        p.span(110 + rnd(14), 118 + i * 2, rnd(12) + 2, 0)
    }
    let mut tiles = vec![];
    fs::write("play.map", p.map(&mut tiles)).unwrap();
    println!("{} play tiles", tiles.len());
    assert!(tiles.len() <= 256);
    let mut bytes = tiles.concat();
    bytes.resize(4096, 0);
    fs::write("play.2bpp", bytes).unwrap();
    tiles.clear();
    for y in 30..56 {
        p.span(6, y, 148, 3)
    }
    p.text("STARFALL", 9, 34, 3, 2);
    p.text("STARFALL", 9, 31, 3, 0);
    for y in 95..110 {
        p.span(40, y, 80, 3)
    }
    p.text("PRESS START", 48, 99, 1, 0);
    for i in 0i32..5 {
        let w = 3 - (i - 2).abs();
        p.span(40, 100 + i, w, 1);
        p.span(121 - w, 100 + i, w, 1)
    }
    fs::write("title.map", p.map(&mut tiles)).unwrap();
    println!("{} background tiles", tiles.len());
    assert!(tiles.len() <= 256);
    let mut bytes = tiles.concat();
    bytes.resize(4096, 0);
    fs::write("land.2bpp", bytes).unwrap();
    let mut obj = Surface(vec![0; 160 * 144]);
    for (y, row) in [
        "0000000330000000",
        "0000003113000000",
        "0000031221300000",
        "0000031111300000",
        "3111111111111113",
        "0312222222222130",
        "0031111111111300",
        "0003333333333000",
    ]
    .iter()
    .enumerate()
    {
        for (x, ch) in row.bytes().enumerate() {
            obj.dot(x as i32, y as i32, ch - b'0')
        }
    }
    for (y, row) in [
        "00033000", "00311300", "33311333", "31111113", "03111130", "03111130", "31133113",
        "33300333",
    ]
    .iter()
    .enumerate()
    {
        for (x, ch) in row.bytes().enumerate() {
            obj.dot(16 + x as i32, y as i32, ch - b'0')
        }
    }
    for i in 0..10 {
        obj.text(&i.to_string(), 24 + i * 8, 0, 1, 1)
    }
    fs::write(
        "obj.2bpp",
        (0..13).flat_map(|x| obj.tile(x * 8, 0)).collect::<Vec<_>>(),
    )
    .unwrap();
}
