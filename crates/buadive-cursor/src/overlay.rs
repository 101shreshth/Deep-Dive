use crate::panel::{escape_down, pump_messages, Panel};
use anyhow::Result;
use buadive_core::SteeringHub;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
const TIP: i32 = 40;

#[derive(Debug, Clone)]
pub struct CursorState {
    pub x: i32,
    pub y: i32,
    pub label: String,
    pub visible: bool,
}

enum CursorCmd {
    GlideTo {
        x: i32,
        y: i32,
        duration_ms: u64,
        ripple: bool,
    },
    Follow(i32, i32),
    Hide,
    Shutdown,
}

/// Click-through agent pointer. Status text belongs in the notch.
#[derive(Clone)]
pub struct CursorAnimator {
    tx: mpsc::Sender<CursorCmd>,
    hub: SteeringHub,
}

impl CursorAnimator {
    pub fn start(hub: SteeringHub, human_override: bool) -> Result<Self> {
        let (tx, rx) = mpsc::channel::<CursorCmd>();

        let worker = hub.clone();
        std::thread::Builder::new()
            .name("buadive-cursor-overlay".into())
            .spawn(move || {
                if let Err(e) = run_overlay_loop(rx, worker, human_override) {
                    tracing::warn!("Cursor overlay thread ended: {e:#}");
                }
            })?;

        Ok(Self { tx, hub })
    }

    /// Presentation runs independently. Never put animation on the input path.
    pub fn glide_to(&self, x: i32, y: i32, duration_ms: u64, _label: impl Into<String>, ripple: bool) -> bool {
        if self.hub.is_cancelled() || is_escape_pressed() {
            self.hub.request_cancel();
            return false;
        }
        let _ = self.tx.send(CursorCmd::GlideTo { x, y, duration_ms, ripple });
        true
    }

    /// Track submitted gesture samples. The renderer coalesces them at frame rate.
    pub fn follow(&self, x: i32, y: i32) {
        let _ = self.tx.send(CursorCmd::Follow(x, y));
    }

    pub fn hide(&self) {
        let _ = self.tx.send(CursorCmd::Hide);
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(CursorCmd::Shutdown);
    }
}

struct Motion {
    start: Instant,
    from: (f32, f32),
    to: (f32, f32),
    duration: f32,
    ripple: bool,
    tracking: bool,
}

impl Motion {
    fn sample(&self, now: Instant) -> ((f32, f32), f32, f32) {
        let ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.;
        let t = (ms / self.duration).min(1.);
        let u = 1. - (1. - t).powi(3);
        let (dx, dy) = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        let arc = if self.tracking { 0. } else {
            4. * u * (1. - u) * 0.085f32.min(48. / dx.hypot(dy).max(1.))
        };
        let pos = (self.from.0 + dx * u - dy * arc, self.from.1 + dy * u + dx * arc);
        let arrival = ms - self.duration;
        let pulse = if self.ripple { (arrival / 320.).clamp(0., 1.) } else { 0. };
        let alpha = ((820. - arrival) / 190.).clamp(0., 1.);
        (pos, pulse, alpha)
    }
}

fn run_overlay_loop(
    rx: mpsc::Receiver<CursorCmd>,
    hub: SteeringHub,
    _human_override: bool,
) -> Result<()> {
    let panel = Panel::new("BUADiveCursorOverlayClass", "BUADive Cursor")?;
    let mut motion: Option<Motion> = None;
    let mut visible = false;
    let mut next_frame = Instant::now();
    // Retain the agent's own position across fades, independently of the OS cursor.
    #[cfg(target_os = "linux")]
    let mut position = None;
    let mut pending = None;
    'worker: loop {
        pump_messages();
        let timeout = if motion.is_some() {
            next_frame.saturating_duration_since(Instant::now())
        } else { Duration::from_millis(100) };
        match rx.recv_timeout(timeout) {
            Err(mpsc::RecvTimeoutError::Disconnected) | Ok(CursorCmd::Shutdown) => break,
            Ok(first) => {
                for cmd in std::iter::once(first).chain(rx.try_iter().take(256)) {
                    match cmd {
                        CursorCmd::Shutdown => break 'worker,
                        CursorCmd::Hide => { motion = None; pending = None; }
                        CursorCmd::GlideTo { x, y, duration_ms, ripple } => {
                            let now = Instant::now();
                            let to = (x as f32, y as f32);
                            let from = motion.as_ref().map(|m| m.sample(now).0);
                            #[cfg(target_os = "linux")]
                            let from = from.or(position);
                            let from = from.unwrap_or((to.0 - 76., to.1 + 40.));
                            motion = Some(Motion { start: now, from, to,
                                duration: duration_ms.clamp(85, 340) as f32,
                                ripple, tracking: false });
                            pending = None;
                        }
                        CursorCmd::Follow(x, y) => pending = Some((x as f32, y as f32)),
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if visible && is_escape_pressed() { hub.request_cancel(); }
        let now = Instant::now();
        if hub.is_cancelled() { motion = None; pending = None; }
        if let Some(m) = &mut motion {
            if now < next_frame { continue; }
            let (pos, pulse, alpha) = m.sample(now);
            #[cfg(target_os = "linux")]
            {
                position = Some(pos);
            }
            if let Some(target) = pending.take() {
                m.from = pos;
                m.to = target;
                m.start = now;
                m.duration = 47.;
                m.ripple = false;
                m.tracking = true;
            }
            if alpha > 0. {
                if let Some(frame) = pointer_frame(pulse, (0., 0.)) {
                    panel.present(pos.0.round() as i32 - TIP, pos.1.round() as i32 - TIP, &frame, alpha);
                }
                if !visible {
                    panel.set_visible(true);
                    visible = true;
                }
                next_frame = now + Duration::from_millis(14);
            } else { motion = None; }
        }
        if visible && motion.is_none() {
            panel.set_visible(false);
            visible = false;
        }
    }
    Ok(())
}

#[test]
fn glide_reaches_target_before_pulse_and_fades_even_without_hide() {
    let start = Instant::now();
    let m = Motion { start, from: (10., 20.), to: (-600., 90.), duration: 180.,
        ripple: true, tracking: false };
    assert_eq!(m.sample(start).0, m.from);
    assert_eq!(m.sample(start + Duration::from_millis(180)).0, m.to);
    assert!(m.sample(start + Duration::from_millis(250)).1 > 0.);
    assert_eq!(m.sample(start + Duration::from_millis(1100)).2, 0.);
}

/// The hot spot stays at the center of the overlay even during a press or a turn.
fn pointer_frame(pulse: f32, velocity: (f32, f32)) -> Option<Pixmap> {
    let mut frame = Pixmap::new((TIP * 2) as u32, (TIP * 2) as u32)?;
    let (x, y) = (TIP as f32, TIP as f32);
    let mut paint = Paint::default();
    if pulse > 0. && pulse < 1. {
        let radius = 5. + 29. * (1. - (1. - pulse).powi(2));
        let circle = PathBuilder::from_circle(x, y, radius)?;
        let fade = (1. - pulse).powi(2);
        paint.set_color_rgba8(70, 130, 255, (75. * fade) as u8);
        frame.fill_path(&circle, &paint, FillRule::Winding, Transform::identity(), None);
        for (width, color) in [(4., (40, 90, 220, 125.)), (1.9, (176, 215, 255, 255.))] {
            paint.set_color_rgba8(color.0, color.1, color.2, (color.3 * fade) as u8);
            frame.stroke_path(&circle, &paint, &Stroke { width, ..Default::default() }, Transform::identity(), None);
        }
    }

    // Rounded BUA silhouette, tilted very slightly into the direction of travel.
    let mut body = PathBuilder::new();
    body.move_to(0., 0.);
    body.cubic_to(-1.8, -1.2, -3., -0.3, -5., 1.4);
    body.line_to(-21., 15.4);
    body.cubic_to(-23.1, 17.3, -22., 19.7, -19., 19.5);
    body.line_to(-11.8, 19.);
    body.quad_to(-10.4, 18.9, -9.7, 20.2);
    body.line_to(-6., 27.2);
    body.cubic_to(-4.8, 29.7, -2., 29.3, -1.6, 26.4);
    body.line_to(0.9, 3.);
    body.quad_to(1.1, 0.8, 0., 0.);
    let path = body.finish()?;
    let press = (pulse * 2.6).min(1.) * std::f32::consts::PI;
    let scale = 1. - 0.13 * press.sin();
    let angle = (velocity.0 * 0.035).clamp(-0.16, 0.16);
    let (s, c) = angle.sin_cos();
    let pose = |dy| Transform::from_row(scale*c, scale*s, -scale*s, scale*c, x, y + dy);
    for (width, dy, alpha) in [(7., 2., 22), (4., 1., 50), (2.4, 1., 85)] {
        paint.set_color_rgba8(3, 9, 29, alpha);
        frame.stroke_path(&path, &paint, &Stroke { width, ..Default::default() }, pose(dy), None);
    }
    paint.set_color_rgba8(245, 249, 255, 255);
    frame.stroke_path(&path, &paint, &Stroke { width: 2.6, ..Default::default() }, pose(0.), None);
    paint.shader = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(-4., 0.), tiny_skia::Point::from_xy(-8., 28.),
        vec![tiny_skia::GradientStop::new(0., Color::from_rgba8(159, 202, 255, 255)),
             tiny_skia::GradientStop::new(0.55, Color::from_rgba8(70, 132, 255, 255)),
             tiny_skia::GradientStop::new(1., Color::from_rgba8(52, 91, 244, 255))],
        tiny_skia::SpreadMode::Pad, Transform::identity())?;
    frame.fill_path(&path, &paint, FillRule::Winding, pose(0.), None);
    paint.set_color_rgba8(9, 18, 40, 250);
    for x in [-7.1, -3.55] {
        let mut eye = PathBuilder::new();
        eye.move_to(x, 8.4);
        eye.line_to(x, 10.8);
        let stroke = Stroke { width: 2.15, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
        frame.stroke_path(&eye.finish()?, &paint, &stroke, pose(0.), None);
    }
    Some(frame)
}

fn is_escape_pressed() -> bool {
    !crate::input::is_synthetic_escape_active() && escape_down()
}
