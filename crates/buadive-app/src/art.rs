//! Original pixel artwork, drawn in code. Each picture is kept until its size or step changes.
mod letters;
mod sea;

use parking_lot::Mutex;
use rune::{El, ImageFilter, Pixels, el};
use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// One art pixel, in points, as a whole number of screen pixels so every dot is the same size.
fn dot(points: f32) -> f32 {
    (points * scale()).round().max(1.) / scale()
}

/// Screen pixels per point, in thousandths. Set before each view is drawn.
static SCALE: AtomicU32 = AtomicU32::new(1000);

pub fn set_scale(scale: f32) {
    SCALE.store((scale.clamp(0.5, 8.) * 1000.).round() as u32, Ordering::Relaxed);
}

fn scale() -> f32 { SCALE.load(Ordering::Relaxed) as f32 / 1000. }

const SEA_DOT: f32 = 3.;

/// Where the sky meets the water in a window this tall, in points.
pub fn waterline(height: f32) -> f32 {
    let px = dot(SEA_DOT);
    sea::waterline((height / px).ceil() as i32) as f32 * px
}

/// The sea, filling `size` from the top left. `sky` is the waterline's depth in points.
pub fn sea((width, height): (f32, f32), sky: f32, step: u32) -> El {
    type Key = (i32, i32, i32, u32);
    static LAST: Mutex<Option<(Key, Pixels)>> = Mutex::new(None);
    let px = dot(SEA_DOT);
    let (w, h) = ((width / px).ceil().max(8.) as i32, (height / px).ceil().max(8.) as i32);
    let key = (w, h, (sky / px).round() as i32, step);
    let mut last = LAST.lock();
    if last.as_ref().is_none_or(|(k, _)| *k != key) {
        let picture = sea::paint(w, h, key.2.clamp(0, h - 1), step);
        *last = Some((key, Pixels::from_rgba(w as u32, h as u32, picture.rgba)));
    }
    let picture = &last.as_ref().unwrap().1;
    el().key("sea").pin(Some(0.), Some(0.), None, None).size(w as f32 * px, h as f32 * px)
        .pixels(picture).image_filter(ImageFilter::Nearest).a11y_hidden()
}

/// A heading in pixel letters, no wider than `room`. `None` when it needs a character they lack.
pub fn heading(text: &str, points: f32, room: f32) -> Option<El> {
    static DRAWN: LazyLock<Mutex<HashMap<String, Option<(Pixels, f32, f32)>>>> = LazyLock::new(Default::default);
    let mut drawn = DRAWN.lock();
    let (picture, w, h) = drawn.entry(text.to_owned()).or_insert_with(|| {
        letters::heading(text).map(|(w, h, rgba)| (Pixels::from_rgba(w, h, rgba), w as f32, h as f32))
    }).as_ref()?;
    let mut px = dot(points);
    while px * *w > room && px * scale() > 1.5 { px -= 1. / scale(); }
    Some(el().size(w * px, h * px).pixels(picture).image_filter(ImageFilter::Nearest)
        .role("heading").label(text.to_owned()))
}
