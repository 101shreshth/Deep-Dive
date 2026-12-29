//! Answers written straight onto the screen, without a panel behind them.
use crate::placement::{CELL, NOTCH, ScreenMap};
use crate::panel::{caption_screens, escape_down, Panel};
use crate::screenshot::capture_without;
use crate::typography::{draw_outlined, inter, measure_text};
use fontdue::Font;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const TITLE: &str = "BUA Dive Answer";
const SIZE: f32 = 18.;
const LINE: f32 = 25.;
/// Column widths to try. Narrow ones fit beside a page.
const WIDTHS: [f32; 3] = [400., 320., 250.];
const MAX_LINES: usize = 20;
/// Lines set aside while the length of an answer is still unknown, if there is space for them.
const ROOMS: [usize; 2] = [9, 4];
const EDGE: f32 = 6.;
const FADE: f32 = 0.25;
/// Pause between words.
const PACE: Duration = Duration::from_millis(40);

enum Message {
    /// An answer so far. More may follow.
    Part(String),
    /// A whole answer, and how long it stays once written out.
    Whole(String, Duration),
    Clear,
}

/// Long enough to read, including the time to notice it.
pub fn reading_time(text: &str) -> Duration {
    Duration::from_millis((5000 + 380 * text.split_whitespace().count() as u64).clamp(8000, 45_000))
}

/// Writes click-through text word by word in a quiet area of each display, moving if that
/// fills up. Finishes an answer started with `stream_caption`. Esc hides it.
pub fn show_caption(text: &str, duration: Duration) {
    send(Message::Whole(text.to_owned(), duration));
}

/// Shows an answer that is still arriving. Pass all of the text so far each time.
pub fn stream_caption(text: &str) {
    send(Message::Part(text.to_owned()));
}

pub fn clear_caption() {
    send(Message::Clear);
}

fn send(message: Message) {
    static CAPTION: OnceLock<mpsc::Sender<Message>> = OnceLock::new();
    let tx = CAPTION.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("buadive-caption".into()).spawn(move || run(rx));
        if let Err(e) = spawned {
            tracing::warn!("Answer text could not start: {e}");
        }
        tx
    });
    let _ = tx.send(message);
}

/// How often the place is checked while text is showing.
const RECHECK: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    x: i32,
    y: i32,
    width: f32,
    light: bool,
    /// Nowhere is blank enough, so the words need shading behind them.
    busy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Screen {
    /// Global left, top, right and bottom in desktop coordinates.
    pub bounds: (i32, i32, i32, i32),
    pub scale: f32,
}

fn distinct_screens(screens: Vec<Screen>) -> Vec<Screen> {
    let mut result = Vec::new();
    for screen in screens {
        let (l, t, r, b) = screen.bounds;
        if r > l && b > t && !result.iter().any(|s: &Screen| s.bounds == screen.bounds) {
            result.push(screen);
        }
    }
    result
}

// Each display chooses its own column, contrast and backing resolution.
struct View {
    screen: Screen,
    lines: Vec<String>,
    pixmap: Pixmap,
    room: usize,
    spot: Spot,
    unsettled: bool,
    since: Instant,
    opacity: f32,
}

impl View {
    fn new(screen: Screen, text: &str, (spot, room): (Spot, usize)) -> Option<Self> {
        Some(Self {
            screen, spot, room,
            lines: wrap(text, inter(true), spot.width),
            pixmap: blank(spot.width, room, screen.scale)?,
            unsettled: false, since: Instant::now(), opacity: 0.,
        })
    }

    fn update(&mut self, text: &str, words: usize) {
        let lines = wrap(text, inter(true), self.spot.width);
        let changed = !continues(&self.lines, &lines);
        self.lines = lines;
        if self.lines.len() > self.room {
            self.room = (self.lines.len() + 2).min(MAX_LINES);
            self.unsettled = true;
            self.redraw(words);
        } else if changed {
            self.redraw(words);
        }
    }

    fn check(&mut self, text: &str, arriving: bool, words: usize) {
        let room = if arriving { self.room } else { self.lines.len() };
        let Some((spot, room)) = place(self.screen, text, arriving, Some((self.spot, room))) else { return };
        // Wait for two successive checks so a passing window doesn't move the answer.
        let better = spot != self.spot;
        if better && self.unsettled {
            (self.spot, self.room, self.since) = (spot, room, Instant::now());
            self.lines = wrap(text, inter(true), spot.width);
            self.redraw(words);
            self.unsettled = false;
        } else {
            self.unsettled = better;
        }
    }

    fn redraw(&mut self, words: usize) {
        if let Some(pixmap) = blank(self.spot.width, self.room, self.screen.scale) {
            self.pixmap = pixmap;
            draw(&mut self.pixmap, &self.lines, 0..words, self.spot);
            self.opacity = 0.;
        }
    }
}

// One word clock and one expiry for all panels, even when line wrapping differs.
struct Shown {
    text: String,
    stay: Option<Duration>,
    words: usize,
    wrote: Instant,
    checked: Instant,
    end: Option<Instant>,
    views: Vec<View>,
}

impl Shown {
    fn new(text: String, stay: Option<Duration>) -> Self {
        let now = Instant::now();
        Self {
            text, stay, words: 0, wrote: now, checked: now - RECHECK, end: None, views: Vec::new(),
        }
    }

    // Preserve existing placements on hotplug. New screens join at the current word.
    fn sync(&mut self, screens: Vec<Screen>, locate: impl Fn(Screen, &str, bool) -> Option<(Spot, usize)>) -> bool {
        let screens = distinct_screens(screens);
        let previous = self.views.len();
        self.views.retain(|v| screens.contains(&v.screen));
        let mut changed = self.views.len() != previous;
        for screen in screens {
            if !self.views.iter().any(|v| v.screen == screen)
                && let Some(position) = locate(screen, &self.text, self.stay.is_none())
                && let Some(mut view) = View::new(screen, &self.text, position)
            {
                if self.words > 0 { view.redraw(self.words); }
                self.views.push(view);
                changed = true;
            }
        }
        self.checked = Instant::now();
        changed
    }

    fn update(&mut self, text: String, stay: Option<Duration>) {
        (self.text, self.stay, self.end) = (text, stay, None);
        for view in &mut self.views {
            let old_room = view.room;
            view.update(&self.text, self.words);
            if view.room > old_room {
                self.checked = Instant::now() - RECHECK;
            }
        }
    }

    fn total(&self) -> usize {
        self.views.iter()
            .map(|v| v.lines.iter().map(|l| l.split(' ').count()).sum())
            .max()
            .unwrap_or(0)
    }

    fn write(&mut self) -> bool {
        let waiting = self.total().saturating_sub(self.words);
        if waiting == 0 {
            if self.end.is_none() && let Some(stay) = self.stay {
                self.end = Some(Instant::now() + stay);
            }
            return false;
        }
        if self.wrote.elapsed() < PACE {
            return false;
        }
        let next = self.words + 1 + waiting / 12;
        for v in &mut self.views {
            draw(&mut v.pixmap, &v.lines, self.words..next, v.spot);
        }
        (self.words, self.wrote) = (next.min(self.total()), Instant::now());
        true
    }
}

/// True if `new` only adds words after `old`, so what is already written can stay.
fn continues(old: &[String], new: &[String]) -> bool {
    let Some((last, before)) = old.split_last() else { return true };
    new.len() >= old.len() && new[..before.len()] == *before
        && new[before.len()].strip_prefix(last.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

fn run(rx: mpsc::Receiver<Message>) {
    // Reuse native windows between answers so capture filters can exclude them.
    let mut panels: Vec<Panel> = Vec::new();
    let hide = |panels: &[Panel]| {
        for panel in panels { panel.set_visible(false); }
    };
    let mut shown: Option<Shown> = None;
    // Esc was pressed while the answer was arriving, so the rest of it stays hidden.
    let mut dismissed = false;
    loop {
        let busy = shown.as_ref().is_some_and(|s| {
            s.views.iter().any(|v| v.opacity < 1.) || s.words < s.total() || s.end.is_none_or(|end| Instant::now() + Duration::from_millis(300) > end)
        });
        let wait = if busy { 16 } else if shown.is_some() { 50 } else { 150 };
        let (text, stay) = match rx.recv_timeout(Duration::from_millis(wait)) {
            // The last word may be cut in half.
            Ok(Message::Part(text)) => (text.rfind(char::is_whitespace).map(|end| text[..end].to_owned()), None),
            Ok(Message::Whole(text, stay)) => (Some(text), Some(stay)),
            Ok(Message::Clear) => {
                if shown.take().is_some() { hide(&panels); }
                dismissed = false;
                (None, None)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (None, None),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        if let Some(text) = text {
            if dismissed {
                dismissed = stay.is_none();
            } else {
                match &mut shown {
                    Some(s) if s.stay.is_none() => s.update(text, stay),
                    _ => {
                        hide(&panels);
                        shown = Some(Shown::new(text, stay));
                    }
                }
            }
        }
        let Some(s) = &mut shown else { continue };
        let left = s.end.map_or(f32::MAX, |end| end.saturating_duration_since(Instant::now()).as_secs_f32());
        if left == 0. || (!crate::input::is_synthetic_escape_active() && escape_down()) {
            dismissed = left != 0. && s.stay.is_none();
            hide(&panels);
            shown = None;
            continue;
        }
        if s.checked.elapsed() >= RECHECK {
            if s.sync(caption_screens(), |screen, text, arriving| place(screen, text, arriving, None)) {
                hide(&panels);
                for v in &mut s.views { v.opacity = 0.; }
            }
            if !cfg!(target_os = "linux") {
                for v in &mut s.views {
                    if v.opacity == 1. || v.unsettled {
                        v.check(&s.text, s.stay.is_none(), s.words);
                    }
                }
            }
        }
        let wrote = s.write();
        while panels.len() < s.views.len() {
            let Ok(panel) = Panel::new("", TITLE) else { break };
            panels.push(panel);
        }
        for (v, panel) in s.views.iter_mut().zip(&panels) {
            let next = (v.since.elapsed().as_secs_f32() / FADE).min(left / FADE).clamp(0.02, 1.);
            if next != v.opacity || wrote {
                panel.present_scaled(v.spot.x, v.spot.y, &v.pixmap, v.screen.scale, next);
                if v.opacity == 0. { panel.set_visible(true); }
                v.opacity = next;
            }
        }
    }
}

/// Where the text goes and how many lines there is room for: a blank area, or the least busy one.
/// Text already at `current` stays there unless it covers something and another place is clearly better.
fn place(screen: Screen, text: &str, arriving: bool, current: Option<(Spot, usize)>) -> Option<(Spot, usize)> {
    let (left, top, right, bottom) = screen.bounds;
    let (cols, rows) = ((right - left) / CELL, (bottom - top) / CELL);
    let map = capture_without(Some(TITLE), (left, top, right - left, bottom - top), cols, rows)
        .ok()
        .and_then(|bgra| ScreenMap::new(&bgra, cols as usize, rows as usize));
    place_on(screen, map.as_ref(), text, arriving, current)
}

fn place_on(
    screen: Screen, map: Option<&ScreenMap>, text: &str, arriving: bool, current: Option<(Spot, usize)>,
) -> Option<(Spot, usize)> {
    let (left, top, right, bottom) = screen.bounds;
    let local = current.map(|(s, room)| (Spot { x: s.x - left, y: s.y - top, ..s }, room));
    if let Some((s, room)) = map.and_then(|m| pick(m, text, arriving, local)) {
        return Some((Spot { x: s.x + left, y: s.y + top, ..s }, room));
    }
    // A display outside a screen-sharing grant can still show shaded text.
    current.or_else(|| {
        let width = WIDTHS[0].min((right - left) as f32 - 2. * EDGE);
        if width <= 0. { return None; }
        let room = wrap(text, inter(true), width).len();
        let (w, h) = size(width, room);
        let spare = (bottom - top - h as i32).max(0);
        let x = left + (right - left - w as i32) / 2;
        let y = top + (spare / 3).max(NOTCH).min(spare);
        (room > 0).then_some((Spot { x, y, width, light: false, busy: true }, room))
    })
}

fn pick(map: &ScreenMap, text: &str, arriving: bool, current: Option<(Spot, usize)>) -> Option<(Spot, usize)> {
    let cells = |width, room| {
        let (w, h) = size(width, room);
        ((w as i32 / CELL + 1) as usize, (h as i32 / CELL + 1) as usize)
    };
    let now = current.and_then(|(s, room)| {
        let (w, h) = cells(s.width, room);
        Some((s, room, map.at((s.x / CELL) as usize, (s.y / CELL) as usize, w, h)?))
    });
    let light = |area, (w, h)| {
        // Near the limit the colour stays as it was, so it doesn't flicker.
        let limit = match current { Some((s, _)) if s.light => 120, Some(_) => 160, None => 140 };
        map.brightness(area, w, h) > limit
    };
    if let Some((s, room, area)) = now.filter(|n| n.2.is_blank()) {
        return Some((Spot { light: light(area, cells(s.width, room)), busy: false, ..s }, room));
    }
    // Wide and roomy first; a later shape is used only if it covers clearly less.
    let mut best: Option<(f32, usize, crate::placement::Area)> = None;
    for spare in if arriving { &ROOMS[..] } else { &[0][..] } {
        for width in WIDTHS {
            let lines = wrap(text, inter(true), width).len();
            if lines == 0 { return None; }
            // An answer still arriving keeps some space for its next lines.
            let room = if lines > *spare { lines + if arriving { 2 } else { 0 } } else { *spare };
            let (w, h) = cells(width, room);
            if let Some(area) = map.best(w, h) && best.as_ref().is_none_or(|b| area.beats(&b.2)) {
                best = Some((width, room, area));
            }
        }
    }
    match (best, now) {
        (Some((width, room, area)), now) if now.as_ref().is_none_or(|n| area.beats(&n.2)) => {
            let (x, y) = (area.x as i32 * CELL, area.y as i32 * CELL);
            Some((Spot { x, y, width, light: light(area, cells(width, room)), busy: !area.is_blank() }, room))
        }
        (_, Some((s, room, area))) => Some((Spot { light: light(area, cells(s.width, room)), busy: true, ..s }, room)),
        (_, None) => current,
    }
}

#[test]
fn answers_follow_display_changes_without_restarting_the_stream() {
    let main = Screen { bounds: (0, 0, 1440, 900), scale: 2. };
    let left = Screen { bounds: (-1280, 0, 0, 720), scale: 1. };
    let above = Screen { bounds: (0, -900, 1600, 0), scale: 1. };
    let locate = |screen, text: &str, arriving| place_on(screen, None, text, arriving, None);
    let mut answer = Shown::new("One two three".into(), None);
    assert!(answer.sync(vec![main, left, main], locate));
    assert_eq!(answer.views.len(), 2);
    assert_eq!(answer.views[0].pixmap.width(), 2 * answer.views[1].pixmap.width());
    assert!(!answer.sync(vec![left, main], locate));
    answer.wrote -= PACE;
    assert!(answer.write());
    assert_eq!(answer.words, 1);
    assert!(answer.sync(vec![left, above], locate));
    assert_eq!(answer.views.len(), 2);
    for view in &answer.views {
        assert_ne!(view.screen, main);
        let (l, t, r, b) = view.screen.bounds;
        let (x, y) = (view.spot.x, view.spot.y);
        assert!(x >= l && x + view.pixmap.width() as i32 <= r);
        assert!(y >= t && y + view.pixmap.height() as i32 <= b);
        assert!(view.pixmap.pixels().iter().any(|pixel| pixel.alpha() > 0));
    }
    answer.update("One two three four".into(), Some(Duration::from_secs(8)));
    assert_eq!(answer.words, 1);
    for _ in 0..4 {
        answer.wrote -= PACE;
        answer.write();
    }
    assert_eq!(answer.words, 4);
    assert!(answer.end.is_some());
}

#[test]
fn each_display_uses_its_own_background_and_global_origin() {
    let text = "The answer is 42.";
    for (x, y, level) in [(-800, 0, 250), (0, -600, 12)] {
        let screen = Screen { bounds: (x, y, x + 800, y + 600), scale: 1. };
        let map = ScreenMap::new(&vec![level; 400 * 300 * 4], 400, 300).unwrap();
        let position = place_on(screen, Some(&map), text, false, None).unwrap();
        let (spot, _) = position;
        assert_eq!(spot.light, level == 250);
        assert!(!spot.busy && spot.x >= x && spot.y >= y + NOTCH);
        assert_eq!(place_on(screen, Some(&map), text, false, Some(position)), Some(position));
    }
}

#[test]
fn a_narrower_column_is_used_when_only_a_margin_is_blank() {
    let (cols, rows) = (750, 490);
    // Text covers the page except for 320 points on the right.
    let mut bgra = vec![250u8; cols * rows * 4];
    for y in 0..rows {
        for x in (0..cols - 160).step_by(3) {
            if y % 9 < 5 { bgra[(y * cols + x) * 4..][..3].fill(30); }
        }
    }
    let map = ScreenMap::new(&bgra, cols, rows).unwrap();
    let text = "Air molecules scatter short blue wavelengths of sunlight far more than red.";
    for arriving in [false, true] {
        let (spot, room) = pick(&map, text, arriving, None).unwrap();
        assert!(!spot.busy && spot.light && spot.width == 250. && spot.x >= 1180, "{spot:?}");
        assert!(room >= wrap(text, inter(true), spot.width).len());
        assert_eq!(pick(&map, text, arriving, Some((spot, room))), Some((spot, room)), "it stays there");
        // From on top of the page it moves into the margin.
        let over = Spot { x: 300, y: 300, width: 400., light: true, busy: true };
        assert!(!pick(&map, text, arriving, Some((over, 4))).unwrap().0.busy);
    }
    assert!(pick(&map, "  ", false, None).is_none());
}

#[test]
fn only_words_over_other_content_are_shaded() {
    let lines = ["One two".to_string()];
    let clear = |busy| {
        let mut pixmap = blank(400., 1, 1.).unwrap();
        draw(&mut pixmap, &lines, 0..2, Spot { x: 0, y: 0, width: 400., light: false, busy });
        pixmap.pixels().iter().filter(|p| p.alpha() == 0).count() as f32 / pixmap.pixels().len() as f32
    };
    let (plain, shaded) = (clear(false), clear(true));
    assert!(plain > shaded + 0.05 && shaded > 0.5, "{plain} {shaded}");
}

fn size(width: f32, lines: usize) -> (f32, f32) {
    (width + EDGE * 2., lines as f32 * LINE + EDGE * 2.)
}

fn blank(width: f32, lines: usize, scale: f32) -> Option<Pixmap> {
    let (w, h) = size(width, lines);
    Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32)
}

/// Fills left, top, right and height with a mostly opaque colour.
fn shade(pixmap: &mut Pixmap, (r, g, b): (u8, u8, u8), [left, top, right, height]: [f32; 4]) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(r, g, b, 218);
    paint.blend_mode = tiny_skia::BlendMode::Source;
    if let Some(rect) = tiny_skia::Rect::from_ltrb(left.round(), top.round(), right.round(), (top + height).round()) {
        pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
    }
}

/// Draws the words in `range`, counted over all lines. Lines start at the left so that written words stay put.
fn draw(pixmap: &mut Pixmap, lines: &[String], range: std::ops::Range<usize>, spot: Spot) {
    let Some(font) = inter(true) else { return };
    let scale = pixmap.width() as f32 / size(spot.width, 1).0;
    let (white, black) = ((255, 255, 255), (14, 14, 16));
    let (face, edge) = if spot.light { (black, white) } else { (white, black) };
    let mut index = 0;
    for (i, line) in lines.iter().enumerate() {
        let mut x = EDGE;
        for word in line.split(' ') {
            if range.contains(&index) {
                if spot.busy {
                    let end = x + measure_text(word, SIZE, Some(font)) + EDGE;
                    shade(pixmap, edge, [if x == EDGE { 0. } else { x }, EDGE + i as f32 * LINE, end, LINE].map(|v| v * scale));
                }
                draw_outlined(pixmap, font, word, SIZE, scale, x, EDGE + i as f32 * LINE + 18., face, edge);
            }
            x += measure_text(word, SIZE, Some(font)) + measure_text(" ", SIZE, Some(font));
            index += 1;
        }
    }
}

#[test]
fn an_arriving_answer_adds_words_without_moving_written_ones() {
    let text = "Red, green and blue make white light, which is why screens use tiny dots of each.\nPrinters use cyan, magenta and yellow.";
    let ends: Vec<_> = text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i).collect();
    for pair in ends.windows(2) {
        let [old, new] = [pair[0], pair[1]].map(|end| wrap(&text[..end], inter(true), WIDTHS[0]));
        assert!(continues(&old, &new), "{old:?} -> {new:?}");
    }
    let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(!continues(&lines(&["Opened Maps"]), &lines(&["Opened Mapsy"])));
    assert!(!continues(&lines(&["One", "two"]), &lines(&["One"])));
}

fn wrap(text: &str, font: Option<&Font>, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.replace("**", "").replace('`', "").lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let word = crate::typography::fit(word, SIZE, font, width);
            let longer = if line.is_empty() { word.clone() } else { format!("{line} {word}") };
            if measure_text(&longer, SIZE, font) <= width {
                line = longer;
            } else {
                lines.push(std::mem::replace(&mut line, word));
            }
        }
        if !line.is_empty() { lines.push(line); }
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        if let Some(last) = lines.last_mut() {
            *last = format!("{}…", crate::typography::fit(last, SIZE, font, width - SIZE).trim_end_matches('…'));
        }
    }
    lines
}

#[test]
fn answers_wrap_within_the_width_and_long_ones_end_with_an_ellipsis() {
    let font = inter(true);
    let lines = wrap("The **total** is 42.\n\nIt adds `6` sevens.", font, 400.);
    assert_eq!(lines, ["The total is 42.", "It adds 6 sevens."]);
    let long = wrap(&"several words that need wrapping ".repeat(80), font, 400.);
    assert_eq!(long.len(), MAX_LINES);
    assert!(long.last().unwrap().ends_with('…'));
    assert!(long.iter().all(|l| measure_text(l, SIZE, font) <= 400.));
    assert!(wrap("  ", font, 400.).is_empty());
    assert!(reading_time("42") >= Duration::from_secs(8));
}
