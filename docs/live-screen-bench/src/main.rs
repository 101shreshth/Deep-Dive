//! Event-driven screen understanding, measured in its own small window. Pixels stay in memory.
use anyhow::{Context, Result, bail};
use std::{collections::VecDeque, sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering::SeqCst}, mpsc}, thread, time::{Duration, Instant}};
use windows::{
    core::{Interface, w, HSTRING, IInspectable}, Foundation::TypedEventHandler,
    Graphics::{Capture::*, DirectX::{DirectXPixelFormat, Direct3D11::IDirect3DDevice}, Imaging::{BitmapPixelFormat, SoftwareBitmap}},
    Media::Ocr::OcrEngine, Storage::Streams::DataWriter,
    Win32::{Foundation::*, Graphics::{Direct3D::*, Direct3D11::*, Dxgi::{*, Common::*}, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::*, WinRT::{Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess}, Graphics::Capture::IGraphicsCaptureItemInterop}},
        UI::{HiDpi::*, WindowsAndMessaging::*}},
};
const W: i32 = 900; const H: i32 = 560;
#[derive(Clone, Default)]
struct Scene { title: String, lines: Vec<String>, boxed: String, popup: Option<String>, spin: u32 }
static SCENE: OnceLock<Mutex<Scene>> = OnceLock::new();
static HWND_: AtomicIsize = AtomicIsize::new(0);
static COLOR: AtomicU32 = AtomicU32::new(0);
fn scene() -> std::sync::MutexGuard<'static, Scene> { SCENE.get_or_init(Default::default).lock().unwrap() }
fn hwnd() -> HWND { HWND(HWND_.load(SeqCst) as *mut _) }

unsafe fn paint(dc: HDC, s: &Scene, w: i32, h: i32) { unsafe {
    let fill = |r: RECT, c: u32| { let b = CreateSolidBrush(COLORREF(c)); FillRect(dc, &r, b); let _ = DeleteObject(b); };
    fill(RECT { left: 0, top: 0, right: w, bottom: h }, 0xFFFFFF);
    let font = |px: i32, weight: i32| CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI"));
    SetBkMode(dc, TRANSPARENT);
    let text = |x: i32, y: i32, t: &str| { let t: Vec<u16> = t.encode_utf16().collect(); let _ = TextOutW(dc, x, y, &t); };
    let big = font(26, 600); let old = SelectObject(dc, big); text(24, 14, &s.title);
    let small = font(17, 400); SelectObject(dc, small);
    for (i, l) in s.lines.iter().enumerate() { text(24, 62 + i as i32 * 26, l); }
    fill(RECT { left: 20, top: h - 60, right: w - 160, bottom: h - 20 }, 0xF0F0F0); text(30, h - 50, &s.boxed);
    fill(RECT { left: w - 90, top: h - 60, right: w - 50, bottom: h - 20 }, COLOR.load(SeqCst));
    fill(RECT { left: w - 86 + (s.spin % 30) as i32, top: h - 54, right: w - 80 + (s.spin % 30) as i32, bottom: h - 26 }, 0x804000);
    if let Some(p) = &s.popup { fill(RECT { left: 240, top: 190, right: 680, bottom: 320 }, 0xC8E6FF); SelectObject(dc, big); text(264, 236, p); }
    SelectObject(dc, old); let _ = DeleteObject(big); let _ = DeleteObject(small);
}}
extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT { unsafe { match m {
    WM_PAINT => { let mut ps = PAINTSTRUCT::default(); let dc = BeginPaint(h, &mut ps);
        let mem = CreateCompatibleDC(dc); let bmp = CreateCompatibleBitmap(dc, W, H); let old = SelectObject(mem, bmp);
        paint(mem, &scene().clone(), W, H); let _ = BitBlt(dc, 0, 0, W, H, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old); let _ = DeleteObject(bmp); let _ = DeleteDC(mem); let _ = EndPaint(h, &ps); LRESULT(0) }
    WM_ERASEBKGND => LRESULT(1), WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
    WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
    _ => DefWindowProcW(h, m, wp, lp) } } }
/// Repaints `r` (or everything) and returns when it was asked for.
fn redraw(r: Option<RECT>) -> Instant { let at = Instant::now(); unsafe { let _ = InvalidateRect(hwnd(), r.as_ref().map(|r| r as *const _), false); } at }
const BOX: RECT = RECT { left: W - 90, top: H - 60, right: W - 50, bottom: H - 20 };

fn cpu() -> f64 { unsafe { let (mut a, mut b, mut k, mut u) = Default::default(); let _ = GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u);
    let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e4; f(k) + f(u) } }
fn stats(mut v: Vec<f64>) -> String { if v.is_empty() { return "none".into(); } v.sort_by(f64::total_cmp); format!("median {:.1}, p95 {:.1}, max {:.1} (n={})", v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)], v[v.len() - 1], v.len()) }
fn window_rect() -> RECT { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(hwnd(), &mut r); } r }

struct Dup { ctx: ID3D11DeviceContext, dev: ID3D11Device, dup: IDXGIOutputDuplication, origin: (i32, i32), adapter: String }
impl Dup {
    fn open() -> Result<Self> { unsafe {
        let mon = MonitorFromWindow(hwnd(), MONITOR_DEFAULTTOPRIMARY);
        let f: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. { let Ok(ad) = f.EnumAdapters1(a) else { break };
            for o in 0.. { let Ok(out) = ad.EnumOutputs(o) else { break }; let d = out.GetDesc()?;
                if d.Monitor != mon { continue; }
                let (mut dev, mut ctx) = (None, None);
                D3D11CreateDevice(&ad, D3D_DRIVER_TYPE_UNKNOWN, None, D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
                let dev: ID3D11Device = dev.unwrap(); let dup = out.cast::<IDXGIOutput1>()?.DuplicateOutput(&dev)?;
                return Ok(Self { ctx: ctx.unwrap(), dev, dup, origin: (d.DesktopCoordinates.left, d.DesktopCoordinates.top), adapter: String::from_utf16_lossy(&ad.GetDesc1()?.Description).trim_end_matches('\0').into() });
            } }
        bail!("no output") } }
    /// The changed parts of our window, in window coordinates, and the frame while it is held.
    fn next(&self, ms: u32, mut want: impl FnMut(&[RECT], &ID3D11Texture2D) -> Result<()>) -> Result<Option<Vec<RECT>>> { unsafe {
        let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        match self.dup.AcquireNextFrame(ms, &mut info, &mut res) { Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None), r => r? }
        let mut rects = Vec::new();
        if info.TotalMetadataBufferSize > 0 && info.LastPresentTime != 0 {
            let mut buf = vec![RECT::default(); info.TotalMetadataBufferSize as usize / size_of::<RECT>() + 1]; let mut used = 0;
            self.dup.GetFrameDirtyRects((buf.len() * size_of::<RECT>()) as u32, buf.as_mut_ptr(), &mut used)?;
            let w = window_rect();
            for r in &buf[..used as usize / size_of::<RECT>()] { let mut x = RECT::default();
                let s = RECT { left: r.left + self.origin.0, top: r.top + self.origin.1, right: r.right + self.origin.0, bottom: r.bottom + self.origin.1 };
                if IntersectRect(&mut x, &s, &w).as_bool() { rects.push(RECT { left: x.left - w.left, top: x.top - w.top, right: x.right - w.left, bottom: x.bottom - w.top }); } }
        }
        let out = if let Some(res) = res { want(&rects, &res.cast()?) } else { Ok(()) };
        self.dup.ReleaseFrame()?; out?; Ok(Some(rects)) } }
}
fn ocr(engine: &OcrEngine, px: &[u8], w: i32, h: i32) -> Result<String> {
    let wr = DataWriter::new()?; wr.WriteBytes(px)?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&wr.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
    let r = engine.RecognizeAsync(&b)?.get()?; let mut out = Vec::new(); for l in r.Lines()? { out.push(l.Text()?.to_string()); } Ok(out.join("\n"))
}
/// A frame feed through Windows.Graphics.Capture. `on` gets each frame.
struct Wgc { s: GraphicsCaptureSession, p: Direct3D11CaptureFramePool, newest: ID3D11Texture2D, dev: ID3D11Device, ctx: ID3D11DeviceContext }
impl Wgc {
    fn open(min_ms: i64, on: impl Fn(Instant, Vec<RECT>) + Send + 'static) -> Result<Self> { unsafe {
        let d = Dup::open()?; let dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d.dev.cast::<IDXGIDevice>()?)?.cast()?;
        let item: GraphicsCaptureItem = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(hwnd())?;
        let p = Direct3D11CaptureFramePool::CreateFreeThreaded(&dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
        let s = p.CreateCaptureSession(&item)?;
        let _ = s.SetIsCursorCaptureEnabled(false);
        s.SetIsBorderRequired(false)?; s.SetDirtyRegionMode(GraphicsCaptureDirtyRegionMode::ReportOnly)?; s.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: min_ms * 10_000 })?;
        let _ = d.ctx.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let size = item.Size()?; let desc = D3D11_TEXTURE2D_DESC { Width: size.Width as u32, Height: size.Height as u32, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, ..Default::default() };
        let mut t = None; d.dev.CreateTexture2D(&desc, None, Some(&mut t))?; let newest = t.unwrap(); let (keep, ctx) = (newest.clone(), d.ctx.clone());
        p.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |p, _| { if let Some(p) = p { if let Ok(f) = p.TryGetNextFrame() {
            let tex: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?; ctx.CopyResource(&keep, &tex);
            let rects = f.DirtyRegions().map(|v| v.into_iter().map(|r| RECT { left: r.X, top: r.Y, right: r.X + r.Width, bottom: r.Y + r.Height }).collect()).unwrap_or_default();
            on(Instant::now(), rects); let _ = f.Close(); } } Ok(()) }))?;
        s.StartCapture()?; Ok(Self { s, p, newest, dev: d.dev.clone(), ctx: d.ctx.clone() }) } }
    fn crop(&self, r: RECT) -> Result<Vec<u8>> { unsafe {
        let (cw, ch) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
        let d = D3D11_TEXTURE2D_DESC { Width: cw, Height: ch, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default() };
        let mut st = None; self.dev.CreateTexture2D(&d, None, Some(&mut st))?; let st = st.unwrap();
        self.ctx.CopySubresourceRegion(&st, 0, 0, 0, 0, &self.newest, 0, Some(&D3D11_BOX { left: r.left as u32, top: r.top as u32, front: 0, right: r.right as u32, bottom: r.bottom as u32, back: 1 }));
        let mut m = D3D11_MAPPED_SUBRESOURCE::default(); self.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let mut out = Vec::with_capacity((cw * ch * 4) as usize);
        for y in 0..ch { out.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch) as usize), cw as usize * 4)); }
        self.ctx.Unmap(&st, 0); Ok(out) } }
}
impl Drop for Wgc { fn drop(&mut self) { let _ = self.s.Close(); let _ = self.p.Close(); } }

#[derive(Clone, Copy, PartialEq, Debug)] enum How { Poll250, Poll33, Dxgi, Wgc }
/// Runs one detector. Every detection goes to `tx`.
fn detector(how: How, stop: Arc<AtomicBool>, tx: mpsc::Sender<Instant>, frames: Arc<AtomicU64>) -> thread::JoinHandle<Result<()>> { thread::spawn(move || {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    match how {
        How::Poll250 | How::Poll33 => { let gap = Duration::from_millis(if how == How::Poll33 { 33 } else { 250 }); let mut last: Option<buadive_cursor::cv_watch::LumaFrame> = None;
            while !stop.load(SeqCst) { let now = buadive_cursor::cv_watch::capture_cv_frame(Some(HWND_.load(SeqCst)))?; frames.fetch_add(1, SeqCst);
                if last.as_ref().is_some_and(|l| l.diff(&now).is_visual_change()) { let _ = tx.send(Instant::now()); } last = Some(now); thread::sleep(gap); } }
        How::Dxgi => { let d = Dup::open()?; while !stop.load(SeqCst) { if let Some(r) = d.next(250, |_, _| Ok(()))? { frames.fetch_add(1, SeqCst); if !r.is_empty() { let _ = tx.send(Instant::now()); } } } }
        How::Wgc => { let f = frames.clone(); let _w = Wgc::open(16, move |at, _| { f.fetch_add(1, SeqCst); let _ = tx.send(at); })?; while !stop.load(SeqCst) { thread::sleep(Duration::from_millis(50)); } }
    } Ok(()) }) }

fn measure(how: How) -> Result<()> {
    let run = |secs: f64, mut act: Box<dyn FnMut(&mpsc::Receiver<Instant>)>| -> Result<(f64, u64)> {
        let (stop, frames, (tx, rx)) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), mpsc::channel());
        let t = detector(how, stop.clone(), tx, frames.clone()); thread::sleep(Duration::from_millis(700)); while rx.try_recv().is_ok() {}
        let (c, f, at) = (cpu(), frames.load(SeqCst), Instant::now());
        if secs > 0. { let end = at + Duration::from_secs_f64(secs); while Instant::now() < end { act(&rx); } } else { act(&rx); }
        let r = ((cpu() - c) / at.elapsed().as_secs_f64(), ((frames.load(SeqCst) - f) as f64 / at.elapsed().as_secs_f64()) as u64);
        stop.store(true, SeqCst); t.join().unwrap()?; Ok(r) };
    let idle = run(4., Box::new(|_| thread::sleep(Duration::from_millis(100))))?;
    let busy = run(3., Box::new(|_| { scene().spin += 1; redraw(Some(BOX)); thread::sleep(Duration::from_millis(33)); }))?;
    let mut text = String::new();
    for (kind, n) in [("one line of text", 12u32), ("a popup", 12), ("a scrolled list", 12)] {
        let lat = Arc::new(Mutex::new(Vec::new())); let l = lat.clone();
        run(0., Box::new(move |rx| for i in 0..n { while rx.try_recv().is_ok() {}
            { let mut s = scene(); match kind { "one line of text" => s.title = if i % 2 == 0 { "Upload finished" } else { "Deep Dive capture benchmark" }.into(),
                "a popup" => s.popup = (i % 2 == 0).then(|| "Payment failed: card expired".into()), _ => s.lines.rotate_left(5) } }
            let at = redraw(None);
            if let Ok(t) = rx.recv_timeout(Duration::from_millis(700)) { l.lock().unwrap().push((t - at).as_secs_f64() * 1e3); }
            thread::sleep(Duration::from_millis(120 + (i as u64 * 37) % 130)); }))?;
        scene().popup = None; let v = lat.lock().unwrap().clone(); text += &format!("\n     {kind}: seen {}/{n}, ms {}", v.len(), stats(v));
    }
    println!("[DETECT] {how:?}: idle {:.1} ms CPU/s ({} looks/s), 30 fps spinner {:.1} ms CPU/s ({} looks/s){text}", idle.0, idle.1, busy.0, busy.1);
    Ok(())
}

fn offscreen(s: &Scene, w: i32, h: i32) -> Vec<u8> { unsafe {
    let dc = CreateCompatibleDC(None); let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut bits = std::ptr::null_mut(); let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap(); let old = SelectObject(dc, bmp);
    paint(dc, s, w, h); let _ = GdiFlush(); let mut v = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec(); v.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    SelectObject(dc, old); let _ = DeleteObject(bmp); let _ = DeleteDC(dc); v } }
fn recall(want: &str, got: &str) -> (usize, usize) { let norm = |s: &str| -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect() };
    let mut g = norm(got); let w = norm(want); let n = w.iter().filter(|x| g.iter().position(|y| y == *x).map(|i| g.swap_remove(i)).is_some()).count(); (n, w.len()) }
const WORDS: [&str; 24] = ["Invoice 4821 was paid on 14 March by Priya Nair", "Build failed: missing semicolon in parser.rs line 207", "Meeting moved to Thursday at 3:30 pm in Room 12", "Download complete: holiday-photos.zip (482 MB)", "Your subscription renews on 9 April for 499 rupees", "New message from Arjun: can you send the final cut?", "Battery at 18 percent, plug in your charger", "Flight AI 302 is delayed by 45 minutes", "3 files changed, 42 insertions, 7 deletions", "Search results for quarterly revenue report", "Warning: unsaved changes will be lost", "Temperature today 31 degrees, humidity 64 percent",
    "Kal subah meeting hai, please time par aana", "Yeh file abhi upload karo aur link bhejo", "Order number 77120 has been shipped", "Password must contain at least 12 characters", "Export finished in 2 minutes 14 seconds", "Comments (18)  Likes (204)  Shares (9)", "Select a folder to continue the installation", "Camera access is blocked by your settings", "Playback speed 1.25x, quality 1080p", "Draft saved at 11:42 am", "Connection lost. Trying again in 5 seconds", "Sort by: date modified, newest first"];
fn ocr_bench(e: &OcrEngine) -> Result<()> {
    for (name, w, h, n) in [("full 2560x1440 window", 2560, 1440, 24usize), ("1280x720 window", 1280, 720, 22), ("one changed line 760x160", 760, 160, 1), ("popup 440x130", 440, 130, 0)] {
        let s = Scene { title: "Inbox and notifications".into(), lines: WORDS[..n].iter().map(|s| s.to_string()).collect(), boxed: String::new(), popup: None, spin: 0 };
        let px = offscreen(&s, w, h); let (mut t, mut got) = (Vec::new(), String::new());
        let c = cpu(); for _ in 0..8 { let at = Instant::now(); got = ocr(e, &px, w, h)?; t.push(at.elapsed().as_secs_f64() * 1e3); }
        let (a, b) = recall(&(s.title.clone() + " " + &s.lines.join(" ")), &got);
        println!("[OCR] {name}: ms {}, CPU {:.0} ms each, words right {a}/{b}", stats(t), (cpu() - c) / 8.);
    } Ok(()) }

/// The proposed pipeline: changed parts -> wait until they settle -> read only those -> one line of text.
fn pipeline(e: &OcrEngine, script: &[(u64, &'static str, fn())], secs: u64) -> Result<()> {
    // The same spinner for the same share of the time, with nothing watching.
    let (c0, t0) = (cpu(), Instant::now()); while t0.elapsed() < Duration::from_secs(4) { if t0.elapsed() < Duration::from_millis(1200) { scene().spin += 1; redraw(Some(BOX)); } thread::sleep(Duration::from_millis(33)); }
    let draw = (cpu() - c0) / 4.; scene().spin = 0; thread::sleep(Duration::from_millis(300));
    let (ftx, frx) = mpsc::channel(); let d = Wgc::open(100, move |at, r| { let _ = ftx.send((at, r)); })?; let begin = Instant::now(); let mut journal: Vec<(f64, String)> = Vec::new(); let (mut reads, mut read_ms, mut px_read) = (0, Vec::new(), 0u64);
    let mut dirty: Option<RECT> = None; let (mut first, mut last) = (begin, begin); let mut hot: VecDeque<(Instant, RECT)> = VecDeque::new(); let mut seen: Vec<String> = Vec::new();
    let mut next = 0; let mut at_event: Vec<(Instant, &'static str)> = Vec::new(); let c = cpu(); let mut anim = Instant::now();
    while begin.elapsed() < Duration::from_secs(secs) {
        while next < script.len() && begin.elapsed() >= Duration::from_millis(script[next].0) { let (_, name, f) = script[next]; f(); redraw(None); at_event.push((Instant::now(), name)); next += 1; }
        if scene().spin > 0 && anim.elapsed() > Duration::from_millis(33) { scene().spin += 1; redraw(Some(BOX)); anim = Instant::now(); }
        let r = frx.recv_timeout(Duration::from_millis(if scene().spin > 0 { 10 } else { 30 })).ok().map(|f| f.1);
        let now = Instant::now(); hot.retain(|(t, _)| now - *t < Duration::from_millis(1000));
        for r in r.unwrap_or_default() {
            // A small part that keeps repainting is an animation, not news.
            let near = hot.iter().filter(|(_, h)| h.left <= r.left && h.top <= r.top && h.right >= r.right && h.bottom >= r.bottom).count(); hot.push_back((now, r));
            if near > 4 && (r.right - r.left) * (r.bottom - r.top) < W * H / 20 { continue; }
            if dirty.is_none() { first = now; } last = now;
            dirty = Some(match dirty { None => r, Some(d) => RECT { left: d.left.min(r.left), top: d.top.min(r.top), right: d.right.max(r.right), bottom: d.bottom.max(r.bottom) } });
        }
        if let Some(r) = dirty { if now - last > Duration::from_millis(180) || now - first > Duration::from_millis(1200) {
            dirty = None; let pad = 12; let r = RECT { left: 0, top: (r.top - pad).max(0), right: W, bottom: (r.bottom + pad).min(H) };
            let (w, h) = (r.right - r.left, r.bottom - r.top); if w < 40 || h < 24 { continue; }
            let t = Instant::now(); let px = d.crop(r)?; let text = ocr(e, &px, w, h)?; read_ms.push(t.elapsed().as_secs_f64() * 1e3); reads += 1; px_read += (w * h) as u64;
            let new: Vec<String> = text.lines().filter(|l| l.len() > 2 && !seen.iter().any(|s| s == l)).map(str::to_owned).collect();
            if !new.is_empty() { seen.extend(new.iter().cloned()); if seen.len() > 60 { seen.drain(..20); } journal.push((begin.elapsed().as_secs_f64(), new.join(" | "))); }
        } }
    }
    let chars: usize = journal.iter().map(|j| j.1.len() + 8).sum();
    println!("[PIPELINE] {secs} s, {} scripted events, {reads} local reads (ms {}), CPU {:.1} ms/s including drawing, {} journal lines, {chars} characters", script.len(), stats(read_ms), (cpu() - c) / secs as f64, journal.len());
    println!("[DRAWING] the test window alone costs {draw:.1} ms CPU/s");
    println!("[PIPELINE] pixels read {:.1}% of reading every frame at 1 fps", px_read as f64 * 100. / (secs as f64 * (W * H) as f64));
    for j in &journal { println!("   {:5.2}s  {}", j.0, j.1.chars().take(150).collect::<String>()); }
    for (t, n) in at_event { println!("   scripted {:5.2}s {n}", (t - begin).as_secs_f64()); } Ok(())
}
fn main() -> Result<()> {
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); CoInitializeEx(None, COINIT_MULTITHREADED).ok()?; }
    *scene() = Scene { title: "Deep Dive capture benchmark".into(), lines: WORDS[..14].iter().map(|s| s.to_string()).collect(), ..Default::default() };
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || unsafe { let inst = GetModuleHandleW(None).unwrap(); let cls = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("live-screen-bench"), ..Default::default() }; RegisterClassW(&cls);
        let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("live-screen-bench"), &HSTRING::from("Deep Dive capture benchmark"), WS_POPUP, 60, 60, W, H, None, None, inst, None).unwrap();
        HWND_.store(h.0 as isize, SeqCst); let _ = ShowWindow(h, SW_SHOWNOACTIVATE); let _ = tx.send(()); let mut m = MSG::default(); while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); } });
    rx.recv()?; thread::sleep(Duration::from_millis(500));
    println!("display adapter: {}", Dup::open().context("duplication")?.adapter);
    let which = std::env::args().nth(1).unwrap_or_default(); let e = OcrEngine::TryCreateFromUserProfileLanguages()?;
    if which != "pipe" { for h in [How::Poll250, How::Poll33, How::Dxgi, How::Wgc] { if let Err(x) = measure(h) { println!("[DETECT] {h:?} failed: {x:#}"); } }
        let mut t = Vec::new(); for _ in 0..12 { let at = Instant::now(); let r = window_rect(); let s = buadive_cursor::capture_screenshot(buadive_cursor::ScreenResolution::P480, buadive_cursor::ScreenshotScope::Region { left: r.left, top: r.top, width: W, height: H }, &[])?; t.push(at.elapsed().as_secs_f64() * 1e3); std::hint::black_box(s); }
        println!("[SHOT] today's 480p screenshot of the window, ms {}", stats(t));
        ocr_bench(&e)?; }
    scene().lines.truncate(10); scene().title = "Inbox (2)".into(); redraw(None); thread::sleep(Duration::from_millis(600));
    let script: &[(u64, &str, fn())] = &[
        (1000, "title changes to Inbox (3)", || scene().title = "Inbox (3)".into()),
        (2500, "typing starts", || scene().boxed = "send the".into()), (2700, "typing", || scene().boxed = "send the final".into()), (2900, "typing ends", || scene().boxed = "send the final cut to Arjun".into()),
        (4500, "popup: Payment failed", || scene().popup = Some("Payment failed: card expired".into())), (7000, "popup closes", || scene().popup = None),
        (8500, "list scrolls", || scene().lines = WORDS[12..22].iter().map(|s| s.to_string()).collect()), (10500, "spinner starts", || scene().spin = 1),
        (15000, "Upload finished while the spinner runs", || scene().title = "Upload finished".into()), (16500, "spinner stops", || scene().spin = 0)];
    pipeline(&e, script, 20)?;
    Ok(())
}
