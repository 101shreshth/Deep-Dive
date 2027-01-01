//! Answers written straight onto the screen, without a panel behind them.
use crate::placement::{CELL, NOTCH, ScreenMap};
use crate::panel::{escape_down, Panel};
#[cfg(unix)]
use crate::panel::{main_scale, monitor_at};
use crate::screenshot::capture_without;
use crate::typography::{draw_outlined, inter, measure_text};
use fontdue::Font;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const TITLE: &str = "Deep Dive Answer";
const SIZE: f32 = 18.;
const LINE: f32 = 25.;
/// Column widths to try. Narrow ones fit beside a page.
const WIDTHS: [f32; 3] = [400., 320., 250.];
const MAX_LINES: usize = if cfg!(windows) { 8 } else { 20 };
/// Lines set aside while the length of an answer is still unknown, if there is space for them.
const ROOMS: [usize; 2] = [8, 4];
const EDGE: f32 = 6.;
const FADE: f32 = 0.25;
/// Pause between words.
const PACE: Duration = Duration::from_millis(40);

enum Message {
    /// An answer so far. More may follow.
    Part(String),
    /// A whole answer, and how long it stays once written out.
    Whole(String, Duration),
    #[cfg(windows)]
    Position(Option<(i32, i32)>),
    Clear,
}

/// Long enough to read, including the time to notice it.
pub fn reading_time(text: &str) -> Duration {
    Duration::from_millis((5000 + 380 * text.split_whitespace().count() as u64).clamp(8000, 45_000))
}

/// Writes click-through text word by word on the emptiest part of the main display, moving if that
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

struct Shown {
    text: String,
    lines: Vec<String>,
    /// How long it stays once written out. `None` while more text may arrive.
    stay: Option<Duration>,
    /// Words written so far.
    words: usize,
    wrote: Instant,
    pixmap: Pixmap,
    /// Lines the pixmap has room for.
    room: usize,
    spot: Spot,
    /// A better place seen by the last check. Moving waits for a second one, so a passing change is ignored.
    unsettled: bool,
    checked: Instant,
    since: Instant,
    end: Option<Instant>,
}

impl Shown {
    fn new(text: String, stay: Option<Duration>) -> Option<Self> {
        let (spot, room) = place(&text, stay.is_none(), None)?;
        let now = Instant::now();
        Some(Self {
            lines: wrap(&text, inter(true), spot.width),
            pixmap: blank(spot.width, room)?,
            text, spot, stay, room, words: 0, wrote: now, unsettled: false, checked: now, since: now, end: None,
        })
    }

    fn update(&mut self, text: String, stay: Option<Duration>) {
        let lines = wrap(&text, inter(true), self.spot.width);
        let changed = !continues(&self.lines, &lines);
        (self.text, self.lines, self.stay, self.end) = (text, lines, stay, None);
        if self.lines.len() > self.room {
            self.room = (self.lines.len() + 2).min(MAX_LINES);
            // It may now reach content below, so look for a better place right away.
            (self.checked, self.unsettled) = (Instant::now() - RECHECK, true);
            self.redraw();
        } else if changed {
            self.redraw();
        }
    }

    /// Looks for a better place. Returns true if the text moved.
    fn check(&mut self) -> bool {
        self.checked = Instant::now();
        // Once the answer is complete, only the lines it uses matter.
        let room = if self.stay.is_some() { self.lines.len() } else { self.room };
        let Some((spot, room)) = place(&self.text, self.stay.is_none(), Some((self.spot, room))) else { return false };
        let better = spot != self.spot;
        let moves = better && self.unsettled;
        if moves {
            (self.spot, self.room, self.since) = (spot, room, Instant::now());
            self.lines = wrap(&self.text, inter(true), spot.width);
            self.redraw();
        }
        self.unsettled = better && !moves;
        moves
    }

    fn total(&self) -> usize {
        self.lines.iter().map(|l| l.split(' ').count()).sum()
    }

    fn redraw(&mut self) {
        if let Some(pixmap) = blank(self.spot.width, self.room) {
            self.pixmap = pixmap;
            draw(&mut self.pixmap, &self.lines, 0..self.words, self.spot);
        }
    }

    /// Writes the next words, faster when many are waiting. Returns whether any were added.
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
        draw(&mut self.pixmap, &self.lines, self.words..next, self.spot);
        (self.words, self.wrote) = (next.min(self.total()), Instant::now());
        true
    }
}

#[cfg(unix)]
fn screen() -> (i32, i32, i32, i32) {
    monitor_at(0, 0).unwrap_or((0, 0, 1280, 720))
}

/// True if `new` only adds words after `old`, so what is already written can stay.
fn continues(old: &[String], new: &[String]) -> bool {
    let Some((last, before)) = old.split_last() else { return true };
    new.len() >= old.len() && new[..before.len()] == *before
        && new[before.len()].strip_prefix(last.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

// Placement uses logical pixels. Keep each reply on the monitor where it
// started even when the mouse moves onto a different display while reading.
#[cfg(windows)]
thread_local! {
    static DISPLAY: std::cell::RefCell<crate::MonitorBinding> =
        std::cell::RefCell::new(crate::MonitorBinding::from_physical_point(0, 0));
    static PIN: std::cell::Cell<Option<(i32,i32)>> = const { std::cell::Cell::new(None) };
    static PREVIEW: std::cell::RefCell<Option<Panel>> = const { std::cell::RefCell::new(None) };
}

#[cfg(windows)]
pub fn position_replies(pin: Option<(i32, i32)>) {
    send(Message::Position(pin));
}

#[cfg(windows)]
pub fn work_area(display: &crate::MonitorBinding) -> (i32, i32, i32, i32) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(HMONITOR(display.monitor_id as *mut _), &mut info) }.as_bool() {
        let r = info.rcWork;
        (r.left, r.top, r.right, r.bottom)
    } else {
        display.monitor_rect
    }
}

#[cfg(windows)]
fn pinned_spot((x, y): (i32, i32), room: usize) -> Spot {
    let (l, t, _, _) = screen();
    let (left, top, right, bottom) = DISPLAY.with(|d| work_area(&d.borrow()));
    let scale = main_scale();
    let width = WIDTHS[0].min(((right - left) as f32 / scale - 2. * EDGE).max(1.));
    let (w, h) = size(width, room);
    let origin = |v: i32, start: i32, end: i32, len: f32, base: i32| {
        let max = (end - (len * scale).ceil() as i32).max(start);
        ((v.clamp(start, max) - base) as f32 / scale).round() as i32
    };
    Spot { x: origin(x, left, right, w, l), y: origin(y, top, bottom, h, t),
           width, light: false, busy: true }
}

/// The preview runs on the pill thread so dragging never interrupts a spoken reply.
#[cfg(windows)]
pub fn preview_reply(point: Option<(i32, i32)>) {
    PREVIEW.with_borrow_mut(|slot| {
        let Some((x, y)) = point else { *slot = None; return };
        if slot.is_none() { *slot = Panel::new("DeepDiveReplyPreview", "Deep Dive placement").ok(); }
        let Some(panel) = slot else { return };
        DISPLAY.with(|d| *d.borrow_mut() = crate::MonitorBinding::from_physical_point(x, y));
        let spot = pinned_spot((x, y), 1);
        let Some(mut frame) = blank(spot.width, 1) else { return };
        draw(&mut frame, &["Replies will appear here".to_owned()], 0..4, spot);
        let (left, top, _, _) = screen();
        panel.present(left + (spot.x as f32 * main_scale()).round() as i32,
                      top + (spot.y as f32 * main_scale()).round() as i32, &frame, 1.);
        panel.set_visible(true);
    });
}

#[cfg(windows)]
fn main_scale() -> f32 {
    DISPLAY.with(|d| d.borrow().scale.clamp(1., 3.))
}

#[cfg(windows)]
fn screen() -> (i32, i32, i32, i32) {
    DISPLAY.with(|d| d.borrow().monitor_rect)
}

fn run(rx: mpsc::Receiver<Message>) {
    let Ok(panel) = Panel::new("BUADiveAnswerOverlay", TITLE) else {
        tracing::warn!("Unable to create reply overlay");
        return;
    };
    let mut visible = false;
    let hide = |visible: &mut bool| {
        panel.set_visible(false);
        *visible = false;
    };
    let mut shown: Option<Shown> = None;
    // Esc was pressed while the answer was arriving, so the rest of it stays hidden.
    let mut dismissed = false;
    let mut opacity = 0.;
    loop {
        #[cfg(windows)]
        crate::panel::pump_messages();
        let busy = shown.as_ref().is_some_and(|s| {
            opacity < 1. || s.words < s.total() || s.end.is_none_or(|end| Instant::now() + Duration::from_millis(300) > end)
        });
        let wait = if busy { 16 } else if shown.is_some() { 50 } else { 150 };
        let (text, stay) = match rx.recv_timeout(Duration::from_millis(wait)) {
            // The last word may be cut in half.
            Ok(Message::Part(text)) => (text.rfind(char::is_whitespace).map(|end| text[..end].to_owned()), None),
            Ok(Message::Whole(text, stay)) => (Some(text), Some(stay)),
            #[cfg(windows)]
            Ok(Message::Position(pin)) => {
                PIN.set(pin);
                if let Some(mut s) = shown.take() {
                    if let Some((x, y)) = pin.or_else(crate::cursor_pos) {
                        DISPLAY.with(|d| *d.borrow_mut() = crate::MonitorBinding::from_physical_point(x, y));
                    }
                    if let Some((spot, room)) = place(&s.text, s.stay.is_none(), None) {
                        (s.spot, s.room) = (spot, room);
                        s.lines = wrap(&s.text, inter(true), spot.width);
                        s.redraw();
                        opacity = 0.;
                    }
                    shown = Some(s);
                }
                (None, None)
            }
            Ok(Message::Clear) => {
                if shown.take().is_some() { hide(&mut visible); }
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
                        hide(&mut visible);
                        #[cfg(windows)]
                        if let Some((x, y)) = PIN.get().or_else(crate::cursor_pos) {
                            DISPLAY.with(|d| *d.borrow_mut() = crate::MonitorBinding::from_physical_point(x, y));
                        }
                        shown = Shown::new(text, stay);
                        opacity = 0.;
                    }
                }
            }
        }
        let Some(s) = &mut shown else { continue };
        let left = s.end.map_or(f32::MAX, |end| end.saturating_duration_since(Instant::now()).as_secs_f32());
        if left == 0. || (!crate::input::is_synthetic_escape_active() && escape_down()) {
            dismissed = left != 0. && s.stay.is_none();
            hide(&mut visible);
            shown = None;
            continue;
        }
        // The user may switch windows or scroll while reading.
        if !cfg!(target_os = "linux")
            && (opacity == 1. || s.unsettled)
            && s.checked.elapsed() >= RECHECK
        {
            if s.check() {
                hide(&mut visible);
                opacity = 0.;
            }
        }
        let wrote = s.write();
        let next = (s.since.elapsed().as_secs_f32() / FADE).min(left / FADE).clamp(0.02, 1.);
        if next != opacity || wrote {
            opacity = next;
            #[cfg(unix)]
            panel.present_scaled(s.spot.x, s.spot.y, &s.pixmap, s.pixmap.width() as f32 / size(s.spot.width, 1).0, opacity);
            #[cfg(windows)]
            {
                let (left, top, _, _) = screen();
                let scale = main_scale();
                panel.present(left + (s.spot.x as f32 * scale).round() as i32,
                              top + (s.spot.y as f32 * scale).round() as i32, &s.pixmap, opacity);
            }
            if !visible {
                panel.set_visible(true);
                visible = true;
            }
        }
    }
}

/// Where the text goes and how many lines there is room for: a blank area, or the least busy one.
/// Text already at `current` stays there unless it covers something and another place is clearly better.
fn place(text: &str, arriving: bool, current: Option<(Spot, usize)>) -> Option<(Spot, usize)> {
    #[cfg(windows)]
    if let Some(pin) = PIN.get() {
        let room = wrap(text, inter(true), pinned_spot(pin, 1).width).len();
        return (room > 0).then(|| (pinned_spot(pin, room), room));
    }
    let (left, top, right, bottom) = screen();
    let bounds = (left, top, right - left, bottom - top);
    #[cfg(windows)]
    let (left, top, right, bottom) = (0, 0, (bounds.2 as f32 / main_scale()) as i32,
                                             (bounds.3 as f32 / main_scale()) as i32);
    let (cols, rows) = ((right - left) / CELL, (bottom - top) / CELL);
    let map = capture_without(Some(TITLE), bounds, cols, rows)
        .ok()
        .and_then(|bgra| ScreenMap::new(&bgra, cols as usize, rows as usize));
    let Some(map) = map else {
        // The screen can't be read.
        return current.or_else(|| {
            let room = wrap(text, inter(true), WIDTHS[0]).len();
            let (w, h) = size(WIDTHS[0], room);
            let (x, y) = (left + (right - left - w as i32) / 2, top + ((bottom - top - h as i32) / 3).max(NOTCH));
            (room > 0).then_some((Spot { x, y, width: WIDTHS[0], light: false, busy: true }, room))
        });
    };
    // The pill is excluded from screen captures, so mark its live bounds explicitly.
    #[cfg(windows)]
    let map = {
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect, IsWindowVisible};
        use windows::core::w;
        let mut map = map;
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("BUADiveDynamicNotchClass"), w!("Deep Dive Pill"))
                && IsWindowVisible(hwnd).as_bool() && GetWindowRect(hwnd, &mut r).is_ok() {
                let cell = |v: i32| (v as f32 / main_scale() / CELL as f32).round() as i32;
                map.avoid = Some((cell(r.left - bounds.0), cell(r.top - bounds.1),
                                  cell(r.right - bounds.0), cell(r.bottom - bounds.1)));
            }
        }
        map
    };
    pick(&map, text, arriving, current.map(|(s, room)| (Spot { x: s.x - left, y: s.y - top, ..s }, room)))
        .map(|(s, room)| (Spot { x: s.x + left, y: s.y + top, ..s }, room))
        .or_else(|| {
            let room = wrap(text, inter(true), WIDTHS[2]).len();
            (room > 0).then_some((Spot { x: left + 16, y: top + 48, width: WIDTHS[2], light: false, busy: true }, room))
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
            let room = (if lines > *spare { lines + if arriving { 2 } else { 0 } } else { *spare }).min(MAX_LINES);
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
        let mut pixmap = blank(400., 1).unwrap();
        draw(&mut pixmap, &lines, 0..2, Spot { x: 0, y: 0, width: 400., light: false, busy });
        pixmap.pixels().iter().filter(|p| p.alpha() == 0).count() as f32 / pixmap.pixels().len() as f32
    };
    let (plain, shaded) = (clear(false), clear(true));
    assert!(plain > shaded + 0.05 && shaded > 0.5, "{plain} {shaded}");
}

fn size(width: f32, lines: usize) -> (f32, f32) {
    (width + EDGE * 2., lines as f32 * LINE + EDGE * 2.)
}

fn blank(width: f32, lines: usize) -> Option<Pixmap> {
    let (scale, (w, h)) = (main_scale(), size(width, lines));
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
            *last = if cfg!(windows) { "More in Timeline…".to_string() } else {
                format!("{}…", crate::typography::fit(last, SIZE, font, width - SIZE).trim_end_matches('…'))
            };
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

#[cfg(windows)]
#[test]
#[ignore = "Shows a temporary, local-only caption on the interactive desktop"]
fn live_windows_reply_lifecycle() {
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowLongW, IsWindowVisible, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT
    };
    use windows::core::w;
    let visible = || unsafe {
        let h = FindWindowW(w!("BUADiveAnswerOverlay"), w!("Deep Dive Answer")).ok()?;
        IsWindowVisible(h).as_bool().then_some(h)
    };
    let wait_for = |wanted: bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while visible().is_some() != wanted && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(visible().is_some(), wanted);
    };
    stream_caption("Deep Dive is ");
    wait_for(true);
    let style = unsafe { GetWindowLongW(visible().unwrap(), GWL_EXSTYLE) } as u32;
    assert_ne!(style & WS_EX_TRANSPARENT.0, 0);
    assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
    show_caption("Deep Dive is ready. This is a display test.", Duration::from_secs(2));
    wait_for(false);
    let display = crate::MonitorBinding::from_physical_point(0, 0);
    let (left, top, _, _) = work_area(&display);
    let pin = (left + 60, top + 110);
    position_replies(Some(pin));
    show_caption("Testing dismissal", Duration::from_secs(8));
    wait_for(true);
    let mut rect = windows::Win32::Foundation::RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(visible().unwrap(), &mut rect).unwrap(); }
    assert!(rect.left.abs_diff(pin.0) <= 2 && rect.top.abs_diff(pin.1) <= 2, "{rect:?}");
    clear_caption();
    position_replies(None);
    wait_for(false);
}
