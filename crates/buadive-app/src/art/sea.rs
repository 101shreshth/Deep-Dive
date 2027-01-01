//! The sea behind the home screen, from the sky down to the floor. Every sprite is original.
//! Painted once per window size and step, one byte triple per art pixel, then scaled without smoothing.

const BAYER: [[f32; 4]; 4] = [[0., 8., 2., 10.], [12., 4., 14., 6.], [3., 11., 1., 9.], [15., 7., 13., 5.]];
// The logo's sky and blues, carried down into the dark.
const SKY: [u32; 6] = [0xf4607a, 0xf9707f, 0xfd8284, 0xff9488, 0xffa68f, 0xffbba3];
const STRIPES: [u32; 6] = [0x12295a, 0x173a78, 0x1f5a9e, 0x2f7fbe, 0x1f5a9e, 0x173a78];
const WATER: [u32; 11] = [
    0x2f7fbe, 0x2368a8, 0x1f5a9e, 0x1a4888, 0x173a78, 0x132f66, 0x102655, 0x0c1d44, 0x091634, 0x061027, 0x050b1d,
];

/// The logo's wave without its circle: W foam, w its shade, B stripes, S snow, F the mountain.
const WAVE: [&str; 24] = [
    "                                ",
    "                                ",
    "           WWWW W               ",
    "        WWWWWWWWWW  W           ",
    "      WWWwWWWwWWWWWW            ",
    "    WWWwBBwWwBBwWWwWWW W        ",
    "   WWwBBBBBwBBBBwWWwWWWW        ",
    "  WWwBBBBBBBBBBBBwwBwWWWWW      ",
    " WWwBBBBBBBBBBBBBBBwWwWWwWWW    ",
    " WwBBBBBBBBBBBwwWWwWWWWWWWWW W  ",
    "WWBBBBBBBBBBwWWWWWWWwWWwWWwWWW  ",
    "WwBBBBBBBBBwWWwWWwWWW WWW WWwWW ",
    "wBBBBBBBBBwWWwWW WW WW WW  WW WW",
    "BBBBBBBBBBwWWW W  W  W  W   W  W",
    "BBBBBBBBBwWWwW  W  W  W   W   W ",
    "BBBBBBBBBwWW  W          W      ",
    "BBBBBBBBBwWWW             W  W  ",
    "BBBBBBBBBBwW  W                 ",
    "BBBBBBBBBBwWW         S         ",
    "BBBBBBBBBBBwW        SSS        ",
    "BBBBBBBBBBBBwW      SSSSS       ",
    "BBBBBBBBBBBBBwW    FSFSFSF      ",
    "BBBBBBBBBBBBBBwWW FFFFFFFFF  WWW",
    "BBBBBBBBBBBBBBBwwWWFFFFFFFWWWWwB",
];
const SUB: &[&str] = &[
    "        K K       ",
    "        KKK       ",
    "      yYYYYYy     ",
    "   yYYYYYYYYYYy   ",
    "K yYYCCYYYCCYYYYK ",
    "KKYYCWCCYCWCCYYYKL",
    "K oYYCCYYYCCYYYoK ",
    "   oYYYYYYYYYYo   ",
    "     oooooooo     ",
];
const JELLY: &[&str] = &[
    "   PPPPP   ",
    "  PppWWppP ",
    " PppppppppP",
    " PppppppppP",
    " PPPPPPPPPP",
    "  P p P p P",
    "  p P p P p",
    "  P  p  P p",
    "   p  P  p ",
    "  p  p  P  ",
    "      p    ",
];
const CORAL_FISH: &[&str] = &[
    "   RRR    ",
    " RRRWRRR R",
    "RKRRWRRRRR",
    "RRRRWRRRRR",
    " RRRWRRR R",
    "   RR     ",
];
const GOLD_FISH: &[&str] = &[
    "  YYY  ",
    "YKYYYYY",
    "YYYYYYY",
    "  oo   ",
];
const ANGLER: &[&str] = &[
    "  ddd           ",
    " d   d          ",
    "L    dDDDDD     ",
    "    DDDDDDDDD  D",
    "  DDDWKDDDDDDDDD",
    " WdWdWDDDDDDDDDD",
    "  ddddDDDDDDDD D",
    " WWdWWDDDDDDD   ",
    "   DDDDDDDD     ",
];
const TURTLE: &[&str] = &[
    "      GGGGG     ",
    "    GGgGgGgG    ",
    " TT GgGgGgGGG   ",
    "TKTTGGGGGGGGGTT ",
    "TTTTtttttttttT  ",
    "   TTT    TT    ",
    "  TTT      TT   ",
];
/// Cloud rows as (left, width), widest at the bottom.
const CLOUDS: [&[(i32, i32)]; 3] = [
    &[(12, 8), (9, 15), (4, 25), (0, 36), (3, 30)],
    &[(6, 9), (3, 17), (0, 26), (4, 17)],
    &[(20, 7), (10, 21), (6, 31), (0, 45), (2, 40), (9, 20)],
];
const CORALS: [(&[&str], [u32; 2]); 4] = [
    (&["  a   a  ", "a a a a a", "aaa aaa a", " a   aaa ", " aaaaa a ", "   aa aa ", "   aaaa  ", "    bb   "], [0xf0627f, 0xa83c62]),
    (&["  aaa  ", " abbba ", "abbabba", "abbbbba", " aabaa "], [0xe59a5c, 0xa75f45]),
    (&["a  a  a", "a  a  a", "ba a ab", " baaab ", "  bab  ", "   b   "], [0x9a6fd0, 0x5f4793]),
    (&["a   a", "a a a", "a a a", "bababa", " bbb "], [0x46c7b4, 0x25776f]),
];

fn ink(c: u8) -> Option<u32> {
    Some(match c {
        b'Y' => 0xffcf5c, b'y' => 0xffe69a, b'o' => 0xd08a34, b'K' => 0x16263a, b'C' => 0x49d6e6,
        b'W' => 0xf4ffff, b'w' => 0xc5d9e2, b'L' => 0xfff6b0, b'P' => 0xff8fae, b'p' => 0xffc0d0,
        b'R' => 0xff6b7d, b'r' => 0xc8485f, b'D' => 0x24506e, b'd' => 0x193a54, b'G' => 0x3f9c7c,
        b'g' => 0x7fd0a0, b'T' => 0x9ad6a8, b't' => 0xdff0c0,
        _ => return None,
    })
}

pub struct Canvas { pub w: i32, pub h: i32, pub rgba: Vec<u8> }

impl Canvas {
    pub fn put(&mut self, x: i32, y: i32, rgb: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { return; }
        let at = ((y * self.w + x) * 4) as usize;
        self.rgba[at..at + 4].copy_from_slice(&[(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255]);
    }

    fn mix(&mut self, x: i32, y: i32, rgb: u32, a: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { return; }
        let at = ((y * self.w + x) * 4) as usize;
        for (i, shift) in [16, 8, 0].into_iter().enumerate() {
            let old = f32::from(self.rgba[at + i]);
            self.rgba[at + i] = (old + (f32::from((rgb >> shift) as u8) - old) * a) as u8;
        }
    }

    fn sprite(&mut self, x: i32, y: i32, rows: &[&str], flip: bool) {
        for (j, row) in rows.iter().enumerate() {
            for (i, c) in row.bytes().enumerate() {
                let i = if flip { row.len() - 1 - i } else { i };
                if let Some(rgb) = ink(c) { self.put(x + i as i32, y + j as i32, rgb); }
            }
        }
    }
}

/// How far down the sky ends, in art pixels. Small windows keep enough water for the command box.
pub fn waterline(h: i32) -> i32 {
    (h * 3 / 10).min(h - 84).clamp(4, 84)
}

/// `step` moves the surface and the animals. The same arguments always give the same picture.
pub fn paint(w: i32, h: i32, top: i32, step: u32) -> Canvas {
    let (w, h) = (w.max(8), h.max(8));
    let mut c = Canvas { w, h, rgba: vec![255; (w * h * 4) as usize] };
    let deep = (h - top) as f32;
    let (fw, t) = (w as f32, step as f32);

    // Anything in the water is a change of depth, so it takes its colour from around it.
    let mut shade = vec![0f32; (w * h) as usize];
    let mut dim = |x: i32, y: i32, by: f32| {
        if x >= 0 && y >= 0 && x < w && y < h { let at = (y * w + x) as usize; shade[at] = shade[at].max(by); }
    };
    // A whale, far away.
    let (cx, cy) = ((fw * 0.79 - t * 0.12).rem_euclid(fw + 90.) as i32 - 20, top + (deep * 0.23) as i32);
    for i in 0..52 {
        let half = match i { 0..=13 => 7. * (1. - ((13 - i) as f32 / 14.).powi(2)).sqrt(), 14..=41 => 7. * (1. - (i - 13) as f32 / 31.).powf(0.72), _ => 1. };
        for j in -(half * 0.72) as i32..=half as i32 { dim(cx + i, cy + j, 1.25); }
        if i > 42 { let s = i - 43; for j in [-s / 2 - 1, -s / 2, s / 3, s / 3 - 1] { dim(cx + i, cy + j, 1.25); } }
    }
    for i in 0..9 { dim(cx + 15 + i, cy + 6 + i / 2, 1.25); dim(cx + 16 + i, cy + 6 + i / 2, 1.25); }
    // Two shoals. Each fish is a few pixels.
    for (n, (x0, y0, speed, dir)) in [(0.10, 0.34, 0.5, 1.), (0.72, 0.56, 0.35, -1.)].into_iter().enumerate() {
        for i in 0..11 {
            let dx = (i * 13 % 37) as f32 + (i * 5) as f32 * 0.4;
            let x = (fw * x0 + dx + dir * t * speed).rem_euclid(fw + 12.) as i32 - 6;
            let y = top + (deep * y0) as i32 + (i * 7 + n as i32 * 3) % 17;
            for (ox, oy) in [(0, 0), (1, 0), (2, 0), (1, -1), (-1, -1), (-1, 1)] { dim(x + ox * dir as i32, y + oy, 2.6); }
        }
    }
    let ridge = |x: f32, a: f32, b: f32| (x * a).sin() * 3.4 + (x * a * 2.3 + b).sin() * 2. + (x * a * 5.1 + b).sin() * 0.9;
    let floor = |x: i32| h as f32 - 9. - ridge(x as f32, 0.041, 0.6) - 5. * ((x as f32 / fw - 0.5).abs() * 2.).powi(2);

    for y in 0..top {
        for x in 0..w {
            let dither = BAYER[(y & 3) as usize][(x & 3) as usize] / 16. - 0.47;
            c.put(x, y, SKY[((y as f32 / top as f32) * 5.4 + dither * 0.9).clamp(0., 5.) as usize]);
        }
    }
    if top >= 20 { above(&mut c, top, t); }
    for x in 0..w {
        let swell = ((x as f32 * 0.105 + t * 0.20).sin() * 1.1 + (x as f32 * 0.041 - t * 0.12).sin() * 1.5).round() as i32;
        let surface = top + swell;
        let far = h as f32 - 27. - ridge(x as f32, 0.027, 2.) * 1.7;
        let near = floor(x);
        for y in surface.max(0)..h {
            let dither = BAYER[(y & 3) as usize][(x & 3) as usize] / 16. - 0.47;
            c.put(x, y, if y == surface { 0xf8fdf6 } else if y == surface + 1 { 0xa9d3e4 } else {
                let d = (y - surface) as f32 / deep;
                // Shafts of light lean the same way and fade with depth.
                let lean = (x * 5 + (y - top) * 2).rem_euclid(331);
                let shaft = if matches!(lean, 0..=52 | 84..=104 | 190..=262) { (1. - d / 0.62).max(0.) * 1.15 } else { 0. };
                let mut depth = 0.6 + d.powf(0.78) * 9.4 - shaft + shade[(y * w + x) as usize];
                if y as f32 > far { depth += 1.; }
                if y as f32 > near { depth = 9.3 + (y as f32 - near) * 0.18; }
                WATER[(depth + dither * 0.85).clamp(0., 10.) as usize]
            });
        }
    }
    below(&mut c, top, deep, t, &floor);
    c
}

/// The logo's wave, dot for dot, each dot `block` wide. Smoothing it turns the foam into spikes.
/// `x` is its back, and `dir` is 1 to break to the right or -1 to the left.
/// In open water (`open`), the back slopes down into the sea.
fn great_wave(c: &mut Canvas, x: i32, base: i32, block: i32, dir: i32, open: bool) {
    let mut dot = |u: i32, v: i32, rgb: u32| {
        let left = if dir > 0 { x + u * block } else { x - (u + 1) * block };
        let y = base - (WAVE.len() as i32 - v) * block;
        for (i, j) in (0..block).flat_map(|i| (0..block).map(move |j| (i, j))) { c.put(left + i, y + j, rgb); }
    };
    let stripe = |u: f32, v: f32| STRIPES[(((u - 19.) * 0.95).hypot((v - 12.) * 0.72) * 1.05 + v * 0.12) as usize % 6];
    for (v, row) in WAVE.iter().enumerate() {
        if open && v >= 10 {
            let back = ((v as f32 - 9.) / 14.).powf(1.7) * 17.;
            for k in 1..=back as i32 + 2 {
                let edge = back as i32 + 2 - k;
                dot(-k, v as i32, match edge { 0 => 0xf8fdf6, 1 => 0xa9d3e4, _ => stripe(-k as f32, v as f32) });
            }
        }
        for (u, kind) in row.bytes().enumerate() {
            dot(u as i32, v as i32, match kind {
                b'W' => 0xf8fdf6, b'w' => 0xa9d3e4, b'B' => stripe(u as f32, v as f32),
                // Only the biggest wave frames the little mountain.
                b'S' if !open && dir > 0 => 0xfdf3ee, b'F' if !open && dir > 0 => 0x2a3f78,
                _ => continue,
            });
        }
    }
}

/// Peaks with hollow slopes and ragged snow, drawn in dots of two.
fn mountains(c: &mut Canvas, top: i32, peaks: &[(f32, f32)], rock: [u32; 2], snow: [u32; 2], cap: f32) {
    for x in 0..c.w / 2 + 1 {
        let at = x as f32 * 2.;
        // The tallest slope at this column, how far down its peak is, and which side we're on.
        let (height, peak, side) = peaks.iter().map(|&(centre, tall)| {
            let (tall, away) = (top as f32 * tall, at - c.w as f32 * centre);
            (tall * (1. - away.abs() / (tall * 2.1)).max(0.).powf(1.45), tall, away)
        }).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        let rough = ((x * 7 % 5) + (x * 3 % 4)) as f32;
        for y in 0..(height / 2.) as i32 {
            let shadow = usize::from(side > 0.);
            let rgb = if y as f32 * 2. > peak * cap + rough { snow[shadow] } else { rock[shadow] };
            for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] { c.put(x * 2 + i, top + 2 - y * 2 + j, rgb); }
        }
    }
}

/// A line of rolling swells behind the surface, striped and capped with foam.
fn swells(c: &mut Canvas, top: i32, high: f32, long: f32, drift: f32, pale: f32) {
    for x in 0..c.w / 2 + 1 {
        let u = x as f32 * 2. * long + drift;
        // Narrow crests and wide troughs.
        let roll = (1. - (u.sin() * 0.5 + 0.5).powf(0.55)) * 0.8 + ((u * 0.37 + 1.).sin() * 0.5 + 0.5) * 0.45;
        let crest = top - (high * roll / 2.).round() as i32 * 2;
        for d in 0..(top + 4 - crest) / 2 + 1 {
            let rgb = match d { 0 => 0xf8fdf6, 1 if x % 3 != 0 => 0xf8fdf6, 1 | 2 => 0xa9d3e4, _ => STRIPES[(d as usize / 2 + 1) % 6] };
            for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                c.put(x * 2 + i, crest + d * 2 + j, rgb);
                c.mix(x * 2 + i, crest + d * 2 + j, 0xff9f93, pale);
            }
        }
    }
}

fn above(c: &mut Canvas, top: i32, t: f32) {
    let (w, fw) = (c.w, c.w as f32);
    // Far peaks take the sky's colour. Nearer ones turn blue.
    mountains(c, top, &[(0.02, 0.34), (0.20, 0.44), (0.40, 0.36), (0.55, 0.42), (0.83, 0.47), (1.0, 0.38)], [0xe0657c, 0xd25a78], [0xffb9ae, 0xf29a98], 0.72);
    mountains(c, top, &[(0.335, 0.26), (0.47, 0.30), (0.66, 0.66), (0.90, 0.33)], [0x6a5490, 0x4c4684], [0xfdf3ee, 0xe3c3cf], 0.62);
    let [light, dark] = [0xffe2da, 0xffb3a8];
    for (i, (x, y, kind)) in [(0.47, 0.22, 1), (0.82, 0.10, 2), (0.57, 0.60, 0), (0.93, 0.44, 1), (0.12, 0.03, 1)].into_iter().enumerate() {
        let x = (fw * x + t * (0.05 + i as f32 * 0.012)).rem_euclid(fw + 50.) as i32 - 25;
        let rows = CLOUDS[kind];
        for (j, &(left, width)) in rows.iter().enumerate() {
            for k in 0..width {
                let low = j + 1 == rows.len() || (j + 2 == rows.len() && k % 9 > 5);
                c.put(x + left + k, (top as f32 * y) as i32 + j as i32, if low { dark } else { light });
            }
        }
    }
    // The first two rows of the wave are empty sky.
    let block = ((top + 2) / (WAVE.len() as i32 - 2)).max(1);
    let lift = |speed: f32, late: f32| ((t * speed + late).sin() * 1.2).round() as i32;
    swells(c, top, top as f32 * 0.20, 0.047, t * 0.03, 0.12);
    if w > 130 { great_wave(c, (fw * 0.47) as i32, top + 3 + lift(0.08, 2.), (block - 2).max(1), 1, true); }
    swells(c, top, top as f32 * 0.13, 0.071, 2. - t * 0.045, 0.);
    if w > 220 { great_wave(c, w, top + 3 + lift(0.09, 4.), (block - 1).max(1), -1, false); }
    great_wave(c, 0, top + 3 + lift(0.10, 0.), block, 1, false);
}

fn below(c: &mut Canvas, top: i32, deep: f32, t: f32, floor: &dyn Fn(i32) -> f32) {
    let (w, h, fw) = (c.w, c.h, c.w as f32);
    let y = |f: f32| top + (deep * f) as i32;
    let bob = |speed: f32, by: f32| ((t * speed).sin() * by).round() as i32;
    for i in 0..(w * h / 900) {
        // Plankton, thinning towards the light.
        let (x, d) = ((i * 149 + 17) % w, ((i * 61 + 11) % 97) as f32 / 97.);
        c.mix(x, y(0.1 + d * 0.8) - (t * 0.2) as i32 % 5, 0xbdf3f0, if i % 5 == 0 { 0.55 } else { 0.24 });
    }
    // Plants and corals grow thickest at the sides, clear of the text.
    for i in 0..(w / 5) {
        let x = (i * 37 + 5) % w;
        let side = ((x as f32 / fw - 0.5).abs() * 2.).powf(1.4);
        let tall = (4. + side * (9 + i * 7 % 19) as f32) as i32;
        let root = floor(x) as i32 + 2;
        for k in 0..tall {
            let sway = ((k as f32 * 0.32 + i as f32 + t * 0.16).sin() * (k as f32 / 9.).min(1.5)).round() as i32;
            let rgb = if i % 3 == 0 { 0x1c6a86 } else if i % 3 == 1 { 0x164f74 } else { 0x0e3560 };
            c.put(x + sway, root - k, rgb);
            if k % 4 == 1 { c.put(x + sway + if k % 8 < 4 { 1 } else { -1 }, root - k, rgb); }
        }
    }
    for (i, f) in [0.05, 0.13, 0.21, 0.78, 0.87, 0.95].into_iter().enumerate() {
        let (rows, ink) = CORALS[i % 4];
        let x = (fw * f) as i32;
        let root = floor(x + 3) as i32 + 2 - rows.len() as i32;
        for (j, row) in rows.iter().enumerate() {
            for (k, b) in row.bytes().enumerate() {
                if b != b' ' { c.put(x + k as i32, root + j as i32, ink[usize::from(b == b'b')]); }
            }
        }
    }
    let sub = ((fw * 0.05) as i32 + bob(0.05, 3.), y(0.70) + bob(0.2, 1.4));
    for i in 0..26 {
        for j in -(i / 4) - 1..=(i / 4) + 1 {
            if (i + j) % 2 == 0 || i < 9 { c.mix(sub.0 + 18 + i, sub.1 + 5 + j, 0xfff6b0, 0.34 - i as f32 * 0.012); }
        }
    }
    c.sprite(sub.0, sub.1, SUB, false);
    c.sprite((fw * 0.855) as i32, y(0.36) + bob(0.17, 2.2), JELLY, false);
    if w > 170 { c.sprite((fw * 0.89) as i32, y(0.60) + bob(0.14, 2.), JELLY, true); }
    c.sprite((fw * 0.045) as i32 + bob(0.07, 4.), y(0.47), CORAL_FISH, true);
    c.sprite((fw * 0.235) as i32 + bob(0.07, 4.), y(0.84), GOLD_FISH, true);
    c.sprite((fw * 0.80) as i32 - bob(0.06, 4.), y(0.66), GOLD_FISH, false);
    if w > 170 { c.sprite((fw * 0.07) as i32, y(0.19) + bob(0.1, 1.5), TURTLE, true); }
    let angler = ((fw * 0.83) as i32 + bob(0.05, 2.), y(0.80));
    for (x, y) in [(-1, 0), (1, 0), (0, -1), (0, 1)] { c.mix(angler.0 + x, angler.1 + 2 + y, 0xffc46a, 0.6); }
    c.sprite(angler.0, angler.1, ANGLER, false);
}

#[test]
fn every_size_paints_a_full_picture_and_keeps_room_for_the_command_box() {
    for (w, h) in [(8, 8), (80, 67), (160, 213), (313, 246), (640, 360), (1280, 720)] {
        let top = waterline(h);
        assert!(top >= 4 && (h < 90 || h - top >= 84));
        for step in [0, 1, 977, u32::MAX] {
            let picture = paint(w, h, top.min(h - 1), step);
            assert_eq!(picture.rgba.len(), (w * h * 4) as usize);
            assert!(picture.rgba.chunks_exact(4).all(|p| p[3] == 255));
        }
    }
}

#[test]
fn the_same_step_gives_the_same_picture_and_the_next_one_moves() {
    assert!(paint(313, 246, 73, 5).rgba == paint(313, 246, 73, 5).rgba);
    assert!(paint(313, 246, 73, 5).rgba != paint(313, 246, 73, 12).rgba);
}
