//! Pixel artwork is baked into the executable. Nothing is drawn per frame.
use image::{Rgba, RgbaImage, imageops};
use tiny_skia::Pixmap;

pub fn scaled(src: &RgbaImage, size: u32) -> RgbaImage {
    let filter = if size < src.width() {
        imageops::FilterType::Triangle
    } else {
        imageops::FilterType::Nearest
    };
    imageops::resize(src, size, size, filter)
}

fn colour(rgb: u32) -> Rgba<u8> {
    Rgba([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255])
}

// A curling breaker, cut out against the open water inside the wave.
pub fn emblem(tile: bool) -> RgbaImage {
    let mut mark = RgbaImage::new(32, 32);
    if tile {
        for y in 0..32 {
            for x in 0..32 {
                let d = x.min(31 - x) + y.min(31 - y);
                if d >= 4 {
                    mark.put_pixel(
                        x,
                        y,
                        colour(if d == 4 {
                            0x256083
                        } else if y < 16 {
                            0x0b2b47
                        } else {
                            0x06192e
                        }),
                    );
                }
            }
        }
    }
    let wave = [
        "              WWWWW",
        "           WWWWWWWWWWW",
        "         WWwwwwwwwwwwWWW",
        "        WwwwTTTTTTwwwwwwW",
        "       WwwTTTTTTTttttwwwWW",
        "      WwTTTTtttttttttttwwW",
        "     WwTTtttttttWWWWWtttwW",
        "     wwTttttttWW    WWWttW",
        "    WwTtttbbbWW       WWW",
        "    wTTttbbbWW         W",
        "   WwTttbbbW      W",
        "   wTttbbbWW         w",
        "  WwTtbbbbW",
        "  wTttbbbBW           W",
        " wwTtbbbbBWw         Ww",
        " wTttbbbBBBWw       WwT",
        "wwTttbbbBBBBWww   WwwwT  W",
        "wTTtbbbBBBBBBWWwwwwwTTTwww",
        " TTtbbbBBBBBBbbwwTTTtttTTt",
        "  tbbbBBBBBbbbTTTTttttttt",
        "   bbBBBBBbbbtttttbbbbbb",
        "     BBBBbbttttbbbbbbbb",
        "       BbbttbbbbbbBBB",
        "          bbbbBBBB",
    ];
    for (y, line) in wave.iter().enumerate() {
        for (x, c) in line.bytes().enumerate() {
            let rgb = match c {
                b'W' => 0xe4ffff,
                b'w' => 0x89ffeb,
                b'T' => 0x2de3cf,
                b't' => 0x13abc9,
                b'b' => 0x1374c9,
                b'B' => 0x174b9c,
                _ => continue,
            };
            mark.put_pixel(x as u32 + 3, y as u32 + 4, colour(rgb));
        }
    }
    for (x, y) in [(6, 7), (8, 5), (5, 12), (28, 17), (26, 19)] {
        mark.put_pixel(x, y, colour(0xa7fff0));
    }
    if tile {
        mark
    } else {
        imageops::crop_imm(&mark, 2, 2, 28, 28).to_image()
    }
}

pub fn horizon(mark: &RgbaImage) -> Pixmap {
    // Large pixel clusters, staggered shafts of light, distant reefs and two shoals.
    let mut sea = RgbaImage::new(360, 81);
    let mut seed = 173u32;
    let mut rand = |n: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 10) % n
    };
    let water = [
        0x396c91, 0x176790, 0x115882, 0x104c76, 0x0c4268, 0x0c385a, 0x092e50, 0x092643, 0x091f38,
        0x07192e,
    ];
    let colour_of = |x: i32, y: i32| {
        let d = (x - 180).abs() as f32;
        let fade = ((180. - d) / 37.).clamp(0., 1.);
        let wave = (x as f32 * 0.09).sin() + 0.8 * (x as f32 * 0.22).sin();
        let floor = 76. - 0.25 * d + 6. * (x as f32 * 0.064).sin() + wave;
        let r = x + y / 2;
        let ray = (r * 7 / 5).rem_euclid(79);
        let gleam = matches!(ray,1..=9 | 15..=17 | 41..=46);
        let lit = if gleam && y < 55 { 1 } else { 0 };
        let depth = ((y as f32 + wave * 2. + d * 0.09) / 9.) as i32;
        let mut rgb = water[(depth - lit).clamp(0, 9) as usize];
        if y < 3 + (wave * 1.3) as i32 {
            rgb = if gleam { 0x9af5ef } else { 0x40bcca };
        }
        if y > floor as i32 - 11 {
            rgb = 0x123858;
        }
        if y > floor as i32 {
            rgb = 0x0b2945;
        }
        if y > floor as i32 + 11 {
            rgb = 0x061a31;
        }
        let mut p = colour(rgb);
        p[3] = (fade * 255.) as u8;
        p
    };
    for x in 0..360 {
        for y in 0..81 {
            sea.put_pixel(x, y, colour_of(x as i32, y as i32));
        }
    }
    for _ in 0..130 {
        let x = 25 + rand(300);
        let y = rand(6);
        let length = 2 + rand(10);
        let c = if rand(3) == 1 { 0xbefbf1 } else { 0x4cbdcd };
        for i in 0..length {
            sea.put_pixel(x + i, y, colour(c));
        }
    }
    for _ in 0..74 {
        let x = 38 + rand(284);
        let y = 8 + rand(65);
        let rgb = if rand(4) == 0 { 0x75d8df } else { 0x397998 };
        sea.put_pixel(x, y, colour(rgb));
    }
    for i in 0..52 {
        let left = i % 2 == 0;
        let root = 38 + rand(80);
        let height = 6 + rand(28) * (124 - root) / 80;
        let c = if i < 34 { 0x094459 } else { 0x04182a };
        for k in 0..height {
            let x = (root as f32 + 2.3 * (k as f32 * 0.22 + i as f32).sin()) as u32;
            let x = if left { x } else { 359 - x };
            sea.put_pixel(x, 80 - k, colour(c));
            if k % 4 < 2 {
                sea.put_pixel(if k % 8 < 4 { x - 1 } else { x + 1 }, 80 - k, colour(c));
            }
        }
    }
    for (x, y) in [
        (71, 32),
        (83, 24),
        (87, 37),
        (97, 30),
        (113, 33),
        (253, 45),
        (270, 42),
        (282, 46),
        (286, 36),
    ] {
        let side = if x < 180 { 1 } else { -1 };
        for (j, row) in ["#  ##  ", " ######", "#  ##  "].iter().enumerate() {
            for (i, b) in row.bytes().enumerate() {
                if b == b'#' {
                    sea.put_pixel((x + side * i as i32) as u32, y + j as u32, colour(0x05223c));
                }
            }
        }
    }
    let symbol = scaled(mark, 56);
    imageops::overlay(&mut sea, &symbol, 152, 13);
    let rgba = imageops::resize(&sea, 1440, 324, imageops::FilterType::Nearest);
    let mut frame = Pixmap::new(1440, 324).unwrap();
    for (src, dst) in rgba.pixels().zip(frame.pixels_mut()) {
        let [r, g, b, a] = src.0;
        *dst = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    frame
}
