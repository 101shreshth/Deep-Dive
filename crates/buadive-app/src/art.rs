//! Original, cached Rune artwork. Only the reveal and layout animate.
use rune::{El, Pixels, el};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

fn pixels(canvas: Pixmap) -> Pixels {
    let rgba = canvas.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }).collect();
    Pixels::from_rgba(canvas.width(), canvas.height(), rgba)
}

/// Transparent mark, with the same aspect ratio as the source artwork.
pub fn sidebar_mark(height: f32) -> El {
    static MARK: OnceLock<(Pixels, f32)> = OnceLock::new();
    let (mark, aspect) = MARK.get_or_init(|| {
        let image = Pixmap::decode_png(include_bytes!(concat!(env!("OUT_DIR"), "/mark.png")))
            .expect("Deep Dive mark");
        let aspect = image.width() as f32 / image.height() as f32;
        (pixels(image), aspect)
    });
    el().size(height * aspect, height).pixels(mark)
}

pub fn light(width: f32, reveal: f32) -> El {
    static LIGHT: OnceLock<Pixels> = OnceLock::new();
    let picture = LIGHT.get_or_init(|| pixels(Pixmap::decode_png(
        include_bytes!(concat!(env!("OUT_DIR"), "/horizon.png"))
    ).expect("Deep Dive horizon")));
    el().size(width * (0.6 + 0.4 * reveal), width * 0.225).pixels(picture).opacity(reveal)
}

pub fn signature(t: f32) -> El {
    static LETTERS: OnceLock<Pixels> = OnceLock::new();
    let letters = LETTERS.get_or_init(|| {
        let font = buadive_cursor::typography::inter(false);
        let mut canvas = Pixmap::new(960, 192).unwrap();
        if let Some(font) = font {
            let word = "Welcome to";
            let size = 129.;
            let width: f32 = buadive_cursor::typography::measure_text(word, size, Some(font));
            buadive_cursor::typography::draw_text(&mut canvas, font, word, size, ((960. - width) / 2.) as i32, 134, (246,243,249));
        }
        pixels(canvas)
    });
    el().size(320.,64.).child(el().size(320.*t,64.).clip_rounded(0.1)
        .child(el().size(320.,64.).min_w(320.).pixels(letters)))
}
