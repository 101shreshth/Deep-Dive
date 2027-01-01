//! The logo. Original pixel art, after Hokusai's Great Wave, baked into the executable.
use image::{Rgba, RgbaImage, imageops};

pub fn scaled(src: &RgbaImage, size: u32) -> RgbaImage {
    let filter = if size < src.width() {
        imageops::FilterType::Triangle
    } else {
        imageops::FilterType::Nearest
    };
    imageops::resize(src, size, size, filter)
}

// W foam, w its shade, B the striped wave, S snow, F the mountain, `.` sky.
const WAVE: [&str; 32] = [
    "            ........            ",
    "         ..............         ",
    "        ...WWWW.W.......        ",
    "      ..WWWWWWWWWW..W.....      ",
    "     .WWWwWWWwWWWWWW.......     ",
    "    ..WWWwwWwBBwWWwWWW.W....    ",
    "   ..WWWwBBwBBBBwWWwWWWW.....   ",
    "   ..WWwBBBBBBBBBwwBwWWWWW...   ",
    "  ..WWwBBBBBBBBBBBBwWwWWwWWW..  ",
    " ..WWwBBBBBBBBwwWWwWWWWWWWWWW.W ",
    " .WWwBBBBBBBwWWWWWWWwWWwWWwWWW. ",
    " .WWwBBBBBBwWWwWWwWWW.WWW.WWwWW ",
    ".WWwBBBBBBwWWwWW.WW.WW.WW..WW.WW",
    ".WwBBBBBBBwWWW.W..W..W..W...W..W",
    "WwBBBBBBBwWWwW..W..W..W...W...W.",
    "wBBBBBBBBwWW..W..........W......",
    "BBBBBBBBBwWWW.............W..W..",
    "BBBBBBBBBBwW..W.................",
    "BBBBBBBBBBwWW.........S.........",
    "BBBBBBBBBBBwW........SSS........",
    " BBBBBBBBBBBwW......SSSSS...... ",
    " BBBBBBBBBBBBwW....FSFSFSF..... ",
    " BBBBBBBBBBBBBwWW.FFFFFFFFF..WW ",
    "  BBBBBBBBBBBBBwwWWFFFFFFFWWWW  ",
    "   WWwBBBBBBBBBBBBBwwWWWWWwwB   ",
    "   BWWwBBBBBBBBBBBBBBwwwwBBBw   ",
    "    BwWWwBBBBBBBBBBBBBBBBwWW    ",
    "     BBwWWWwwBBBBBBBBwwWWWw     ",
    "      BBBwWWWWWWWWWWWWWwBB      ",
    "        BBBBwwwWWwwwBBBB        ",
    "         BBBBBBBBBBBBBB         ",
    "            BBBBBBBB            ",
];
/// The print's cream sky, as a pinkish coral.
const SKY: [u32; 5] = [0xf4607a, 0xf9707f, 0xfd8284, 0xff9488, 0xffa68f];
const STRIPES: [u32; 6] = [0x12295a, 0x173a78, 0x1f5a9e, 0x2f7fbe, 0x1f5a9e, 0x173a78];

pub fn emblem() -> RgbaImage {
    let mut mark = RgbaImage::new(32, 32);
    for (y, line) in WAVE.iter().enumerate() {
        for (x, c) in line.bytes().enumerate() {
            let (fx, fy) = (x as f32, y as f32);
            let rgb = match c {
                b'W' => 0xf8fdf6,
                b'w' => 0xa9d3e4,
                b'S' => 0xfdf3ee,
                b'F' => 0x2a3f78,
                b'.' => SKY[(y * 5 / 24).min(4)],
                b'B' => {
                    // One sweep of stripes, round the hollow and along the swell.
                    let rim = (fx - 15.5).hypot(fy - 15.5);
                    let band = if y >= 26 && rim > 13. {
                        rim * 1.5 + 2.
                    } else if y >= 23 || (x > 15 && y > 20) {
                        fy * 1.15 + (fx * 0.24).sin() * 2.2 + 1.
                    } else {
                        ((fx - 19.) * 0.95).hypot((fy - 12.) * 0.72) * 1.05 + fy * 0.12
                    };
                    STRIPES[band as usize % 6]
                }
                _ => continue,
            };
            mark.put_pixel(x as u32, y as u32, Rgba([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255]));
        }
    }
    mark
}
