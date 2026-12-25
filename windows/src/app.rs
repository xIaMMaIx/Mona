//! The desktop loop, input and the tray menu.
use crate::bed::{Bed, energy_color};
use crate::context::PointerContext;
use crate::crossing::*;
use crate::geom::*;
use crate::gpu::Gpu;
use crate::layer::Layer;
use crate::motion::*;
use crate::paint::{self, Pen, Placement};
use crate::pose::*;
use crate::settings::Settings;
use crate::social::Intent;
use crate::space::CompanionSpace;
use crate::system::*;
use crate::touch::TouchLandmarks;
use std::cell::{Cell, RefCell};
use std::time::Instant;
use tiny_skia::{Pixmap, Transform};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const TRAY: u32 = WM_APP + 1;
const CLASS: PCWSTR = w!("MonaDesktopCat");

struct App {
    start: Instant,
    settings: Settings,
    thai: bool,
    gpu: Option<Gpu>,
    gpu_retry: f64,
    displays: Displays,
    displays_read: f64,
    cursors: Cursors,
    volume: Volume,
    meow: Meow,
    cat: Layer,
    bed_art: Layer,
    bed_button: Layer,
    bed: Option<Bed>,
    bed_began: f64,
    bed_display: Option<Rect>,
    motion: Motion,
    space: CompanionSpace,
    context: PointerContext,
    local: LocalCrossing,
    crossing: bool,
    rest_after_landing: bool,
    landmarks: Option<TouchLandmarks>,
    control: (f64, Interest),
    foreground: isize,
    last_change: f64,
    last_mouse: Point,
    raised: f64,
    rate: f64,
    menu_open: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
}

/// Skipped when the state is already in use further up the stack, as it is
/// when Windows calls back into the window procedure during a tick.
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    fn now(&self) -> f64 { 1000.0 + self.start.elapsed().as_secs_f64() }
    fn away(&self) -> bool { self.motion.snapshot().den == Den::Away }

    fn wake_up(&mut self) {
        self.last_change = self.now();
        self.rate = 60.0;
    }

    fn demo(&mut self, pose: Pose, audible: bool) {
        if !self.settings.enabled || self.crossing || !self.away() { return }
        let now = self.now();
        if pose == Pose::Meow && audible && self.settings.voice { self.meow.play(now) }
        let pointer = self.displays.pointer();
        self.motion.trigger(pose, now, pose.seconds(), pointer);
        self.wake_up();
    }

    fn send_home(&mut self, rest: bool) {
        if self.crossing { self.rest_after_landing = rest; return }
        if rest { self.motion.rest() } else { self.motion.recall() }
        self.wake_up();
    }

    fn hide(&mut self) {
        self.cat.hide();
        self.hide_bed();
        self.context = Default::default();
        self.local = Default::default();
        self.crossing = false;
        self.rest_after_landing = false;
    }
    fn hide_bed(&mut self) { self.bed_art.hide(); self.bed_button.hide() }

    fn react(&mut self, mouse: &RAWMOUSE) {
        let bits = unsafe { mouse.Anonymous.Anonymous };
        let (flags, data) = (bits.usButtonFlags as u32, bits.usButtonData as i16 as f64);
        if flags == 0 || !self.settings.enabled || self.menu_open || self.crossing || !self.away() { return }
        let now = self.now();
        let detent = data / 120.0 * 36.0;
        if flags & (RI_MOUSE_WHEEL | RI_MOUSE_HWHEEL) != 0 {
            if buttons() == 0 {
                self.motion.scroll(if flags & RI_MOUSE_WHEEL != 0 { pt(0.0, -detent) } else { pt(-detent, 0.0) }, now);
                self.wake_up();
            }
            return;
        }
        if self.context.current.quiet() { return }
        let (left, right) = if swapped() { (RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_DOWN) }
            else { (RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN) };
        if flags & left != 0 { if let Some(p) = self.displays.pointer() { self.motion.click(p, now) } }
        else if flags & right != 0 { self.motion.trigger(Pose::Right, now, 0.42, None) }
        else if flags & RI_MOUSE_MIDDLE_BUTTON_DOWN != 0 { self.motion.trigger(Pose::Both, now, 0.53, None) }
        else { return }
        self.wake_up();
    }

    /// Advance and draw one frame, then choose the next interval.
    fn tick(&mut self) {
        let t = self.now();
        if !self.settings.enabled { self.hide(); self.rate = 2.0; return }
        if t - self.displays_read > 2.0 {
            self.displays_read = t;
            let fresh = Displays::read();
            if fresh != self.displays { self.displays = fresh; self.local = Default::default() }
        }
        // The pointer is unavailable on the lock screen and in UAC prompts.
        let mouse = self.displays.pointer().unwrap_or(self.last_mouse);
        let before = self.motion.snapshot();
        let resting = before.den != Den::Away;
        // An active fall stays on its display even if the pointer moves on.
        let location = if before.state == State::Dizzy { before.position } else { mouse };
        let pinned = self.bed_display.filter(|_| resting).and_then(|r| self.displays.all.iter().find(|d| d.full == r).copied());
        let Some(screen) = pinned.or_else(|| self.displays.at(location)) else { self.hide(); self.rate = 5.0; return };
        if !resting && mouse != self.last_mouse { self.last_change = t; self.last_mouse = mouse }
        let unit = self.displays.unit;
        let size = self.settings.size * screen.scale / unit;
        let bounds = screen.visible;

        let flight = if resting || before.state == State::Dizzy { self.local = Default::default(); None } else {
            self.local.step(t, mouse, (screen.full, bounds), size, before.position, self.motion.moment(), self.motion.carry())
        };
        if self.crossing && flight.is_none() {
            self.last_change = t;
            self.space = Default::default();
            self.context = Default::default();
            // Stay on the side she landed on instead of running through the cursor.
            self.space.destination(mouse, bounds, size, None);
            self.space.approach(before.position, mouse);
            if std::mem::take(&mut self.rest_after_landing) { self.motion.rest() }
        }
        self.crossing = flight.is_some();
        let sign = if self.settings.bed_on_left { 1.0 } else { -1.0 };
        let edge = if self.settings.bed_on_left { bounds.x } else { bounds.max_x() };
        let pillow = pt(edge + sign * (size / 2.0 + 12.0), bounds.y + size / 2.0 + 7.0);

        let mask = if resting || self.crossing || self.menu_open { 0 } else { buttons() };
        self.notice_window(t, resting);
        if let Some(audible) = self.volume.changed(t) { self.demo(Pose::Meow, audible) }
        let control = if self.settings.control_reactions && !resting && !self.crossing {
            if t - self.control.0 > 0.08 { self.control = (t, crate::system::control(mouse, unit)) }
            self.control.1
        } else { Interest::Plain };
        let shape = if self.settings.cursor_reactions && !resting { self.cursors.sample() } else { Interest::Plain };
        let previous = self.context.current;
        let focus = self.context.sample(shape, control, t, mask);
        if previous != focus { self.last_change = t }

        if let Some(f) = &flight {
            self.motion.cross(f.clone(), t, mouse, f.visible, size);
        } else {
            let target = (!resting).then(|| self.space.destination(mouse, bounds, size, None));
            self.motion.update(&Input {
                now: t, mouse, screen: bounds, size, buttons: mask, nap_after: self.settings.nap, companion_target: target,
                interest: focus, bed: Some(pillow), auto_rest: self.settings.auto_rest, allow_idle_wash: self.cat.visible,
                landmarks: self.landmarks.as_ref(), social: self.cat.visible, ..Default::default()
            });
        }
        let m = self.motion.moment().clone();
        let s = self.motion.snapshot();
        if s.den != before.den {
            self.last_change = t;
            self.context = Default::default();
            if s.den == Den::Away { self.bed_display = None; self.space = Default::default() } else { self.bed_display = Some(screen.full) }
        }
        if t - self.raised > 2.0 {
            self.raised = t;
            for l in [&self.bed_art, &self.bed_button, &self.cat] { if l.visible { l.raise() } }
        }
        if s.den == Den::Away { self.hide_bed() } else {
            self.show_bed(t, pillow, size, screen.scale, &m, &s);
            if s.den.occupied() {
                self.cat.hide();
                self.rate = if s.den == Den::Asleep { 8.0 } else { 60.0 };
                return;
            }
        }
        if m.hunt == Hunt::Pouncing && before.hunt != Hunt::Pouncing { self.space.approach(before.position, s.last_seen.unwrap_or(mouse)) }
        self.show_cat(mouse, size, screen.scale, &m, flight.as_ref(), s.den != Den::Away);

        let calm = matches!(m.pose, Pose::Idle | Pose::Sleep | Pose::Sit);
        let settling = s.intent != Intent::Follow || m.previous.is_some() || s.spin.abs() > 0.1 || m.scroll != V4::ZERO;
        let busy = settling || self.crossing || !calm || m.trick != Trick::None || m.hunt != Hunt::Tracking
            || m.interest != Interest::Plain || t - self.last_change < 0.62;
        self.rate = if busy { 60.0 } else if m.pose == Pose::Sleep { 8.0 } else { 15.0 };
    }

    fn notice_window(&mut self, t: f64, resting: bool) {
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        if front == self.foreground { return }
        let known = self.foreground != 0;
        self.foreground = front;
        if known && front != 0 && !resting && !self.crossing && !self.menu_open && self.settings.cursor_reactions {
            self.context.activated(t);
            self.last_change = t;
        }
    }

    fn gpu(&mut self, t: f64) -> Option<&mut Gpu> {
        if self.gpu.is_none() && t > self.gpu_retry {
            self.gpu_retry = t + 1.0;
            self.gpu = Gpu::new().ok();
        }
        self.gpu.as_mut()
    }

    fn show_cat(&mut self, mouse: Point, size: f64, scale: f64, m: &Moment, flight: Option<&EdgeFrame>, returning: bool) {
        let unit = self.displays.unit;
        let side = (size * unit).round().max(16.0);
        let c = self.motion.snapshot().position;
        // Pixels, with Y down.
        let (panel, offset) = match flight {
            Some(f) => viewport(f, size),
            None => (rect(c.x - size / 2.0, c.y - size / 2.0, size, size), Point::ZERO),
        };
        let (x, y) = ((panel.x * unit).round(), (-panel.max_y() * unit).round());
        let (w, h) = if flight.is_some() { ((panel.w * unit).round(), (panel.h * unit).round()) } else { (side, side) };
        let Some(mut map) = Pixmap::new(w as u32, h as u32) else { return };
        let at = Placement { side: side as u32, x: (offset.x * unit).round() as i32, y: (offset.y * unit).round() as i32, scale: scale as f32 };
        let now = self.now();
        let Some(gpu) = self.gpu(now) else { return };
        match paint::draw(gpu, &mut map, m, &at) {
            Ok(joints) => self.landmarks = TouchLandmarks::new(&joints),
            Err(_) => { self.gpu = None; return }
        }
        let cursor = pt(mouse.x * unit - x, -mouse.y * unit - y);
        paint::protect(&mut map, cursor * (1.0 / scale), side / scale, scale, m.touch_presence);
        let on_sprite = cursor - pt(at.x as f64, at.y as f64);
        let clear = if flight.is_some() { 1.0 } else { CompanionSpace::opacity(on_sprite, side, m.touch_presence) };
        let _ = self.cat.present(&map, x as i32, y as i32, clear * if returning { 0.83 } else { 1.0 });
    }

    fn show_bed(&mut self, t: f64, pillow: Point, size: f64, scale: f64, m: &Moment, s: &Snapshot) {
        let unit = self.displays.unit;
        let side = (size * unit).round().max(16.0) as u32;
        if !self.bed_art.visible { self.bed_began = t }
        let bed = self.bed.get_or_insert_with(|| Bed::new(side));
        bed.resize(side);
        let Some(mut map) = Pixmap::new(side, side) else { return };
        self.bed.as_ref().unwrap().draw(&mut map, false, 0, 0);
        if s.den.occupied() {
            if let Some(gpu) = self.gpu(t) {
                let at = Placement { side, x: 0, y: 0, scale: scale as f32 };
                if paint::draw(gpu, &mut map, m, &at).is_err() { self.gpu = None }
            }
        }
        self.bed.as_ref().unwrap().draw(&mut map, true, 0, 0);
        if s.stamina < 0.999 {
            let k = side as f32;
            let (x, y, w) = (k * 0.22, k * 0.93 + 1.5 * scale as f32, k * 0.56);
            let mut g = Pen { map: &mut map, t: Transform::identity(), alpha: 1.0, clip: None };
            g.stroke(&paint::line(x, y, x + w, y), 3.0 * scale as f32, paint::rgba(0.0, 0.0, 0.0, 0.24));
            g.stroke(&paint::line(x, y, x + w * (s.stamina as f32).max(0.01), y), 3.0 * scale as f32, energy_color(s.stamina));
        }
        let (x, y) = (((pillow.x - size / 2.0) * unit).round() as i32, (-(pillow.y + size / 2.0) * unit).round() as i32);
        let fade = crate::geom::unit((t - self.bed_began) / 0.23);
        let _ = self.bed_art.present(&map, x, y, fade);
        if s.den == Den::Emerging { self.bed_button.hide(); return }
        if fade < 0.8 { return }
        // Only the cushion is a button, though the artwork is a square.
        let k = side as f64;
        let (w, h) = ((k * 0.82) as u32, (k * 0.395) as u32);
        if let Some(mut pad) = Pixmap::new(w.max(1), h.max(1)) {
            pad.fill(tiny_skia::Color::from_rgba8(255, 255, 255, 2));
            let _ = self.bed_button.present(&pad, x + (k * 0.09) as i32, y + (k * 0.49) as i32, 1.0);
        }
    }
}

// ---- Tray ----

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

fn tray(hwnd: HWND, message: NOTIFY_ICON_MESSAGE, welcome: Option<&str>) {
    unsafe {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = TRAY;
        let module = GetModuleHandleW(None).unwrap_or_default();
        let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        d.hIcon = LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, w, h, LR_SHARED).map(|h| HICON(h.0)).unwrap_or_default();
        let copy = |to: &mut [u16], s: &str| for (a, b) in to.iter_mut().zip(wide(s)) { *a = b };
        copy(&mut d.szTip, "Mona");
        if let Some(text) = welcome {
            d.uFlags |= NIF_INFO;
            d.dwInfoFlags = NIIF_NONE;
            copy(&mut d.szInfoTitle, "Mona");
            copy(&mut d.szInfo, text);
        }
        let _ = Shell_NotifyIconW(message, &d);
    }
}

const SIZES: [f64; 5] = [48.0, 64.0, 78.0, 96.0, 128.0];
const NAPS: [f64; 6] = [AUTOMATIC_NAP, 5.0, 15.0, 30.0, 60.0, 0.0];
const PLAYS: [(Pose, &str, &str); 9] = [
    (Pose::Meow, "Meow", "ร้องเหมียว"), (Pose::Purr, "Purr", "ครางอย่างมีความสุข"), (Pose::Stretch, "Stretch", "บิดขี้เกียจ"),
    (Pose::Roll, "Roll", "กลิ้ง"), (Pose::Yarn, "Yarn", "เล่นไหมพรม"), (Pose::Sniff, "Sniff", "ดมกลิ่น"),
    (Pose::Left, "Left paw", "ตบซ้าย"), (Pose::Right, "Right paw", "ตบขวา"), (Pose::Dizzy, "Spin", "หมุนจนเวียนหัว"),
];
const TRICKS: [(Trick, &str, &str); 7] = [
    (Trick::Knead, "Knead\tL L L", "นวดแป้ง\tซ้าย ×3"), (Trick::Peek, "Peekaboo\tR R R", "จ๊ะเอ๋\tขวา ×3"),
    (Trick::CatchAir, "Catch the air\tL L R", "คว้าอากาศ\tซ้าย ซ้าย ขวา"), (Trick::Dance, "Dance\tL R L R", "เต้น\tซ้าย ขวา ซ้าย ขวา"),
    (Trick::Hug, "Hug\tL + R", "กอด\tกดซ้ายพร้อมขวา"), (Trick::Bounce, "Bounce\tHold L", "กระโดดเด้ง\tกดซ้ายค้าง"),
    (Trick::Flop, "Flop\tL ×6, fast", "ล้มกลิ้ง\tซ้ายรัว ×6"),
];

/// Runs a modal loop, so the app state must not be borrowed meanwhile.
fn menu(hwnd: HWND) {
    let Some((s, thai, away, energy)) = with(|a| {
        a.menu_open = true;
        (a.settings.clone(), a.thai, a.away(), a.motion.snapshot().stamina)
    }) else { return };
    let tr = |en: &'static str, th: &'static str| if thai { th } else { en };
    let command = unsafe {
        let make = || CreatePopupMenu().unwrap_or_default();
        let add = |menu: HMENU, id: usize, text: &str, on: bool, live: bool| {
            let flags = MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED } | if live { MF_ENABLED } else { MF_GRAYED };
            let _ = AppendMenuW(menu, flags, id, PCWSTR(wide(text).as_ptr()));
        };
        let root = make();
        let line = || { let _ = AppendMenuW(root, MF_SEPARATOR, 0, None); };
        let sub = |menu: HMENU, text: &str| { let _ = AppendMenuW(root, MF_POPUP, menu.0 as usize, PCWSTR(wide(text).as_ptr())); };
        let here = s.enabled && away;
        let bed = if away { tr("Go to Bed", "ไปนอน") } else { tr("Wake Mona", "ปลุก Mona") };
        add(root, 1, &format!("{bed}  ·  {}{:.0}%", tr("energy ", "พลังงาน "), energy * 100.0), false, s.enabled);
        add(root, 2, tr("Pounce", "ตะครุบ"), false, here);
        add(root, 3, tr("Groom", "เลียขน"), false, here);
        let plays = make();
        for (i, p) in PLAYS.iter().enumerate() { add(plays, 100 + i, tr(p.1, p.2), false, here) }
        sub(plays, tr("Play", "เล่นท่า"));
        let tricks = make();
        for (i, p) in TRICKS.iter().enumerate() { add(tricks, 200 + i, tr(p.1, p.2), false, here) }
        sub(tricks, tr("Tricks", "ลูกเล่นจากจังหวะคลิก"));
        line();
        let sizes = make();
        for (i, v) in SIZES.iter().enumerate() { add(sizes, 300 + i, &format!("{v}"), s.size == *v, true) }
        sub(sizes, tr("Size", "ขนาด"));
        let naps = make();
        for (i, &v) in NAPS.iter().enumerate() {
            let text = if v < 0.0 { tr("Automatic", "อัตโนมัติ").into() } else if v == 0.0 { tr("Never", "ไม่งีบ").into() }
                else { format!("{v} {}", tr("seconds", "วินาที")) };
            add(naps, 400 + i, &text, s.nap == v, true);
        }
        sub(naps, tr("Nap After", "งีบเมื่อเมาส์นิ่ง"));
        add(root, 10, tr("Meow Sounds", "เสียงเหมียว"), s.voice, true);
        add(root, 11, tr("React to Pointer Shape", "ตอบสนองต่อรูปเคอร์เซอร์"), s.cursor_reactions, true);
        add(root, 12, tr("React to Window Buttons", "ตอบสนองต่อปุ่มหน้าต่างและทาสก์บาร์"), s.control_reactions, true);
        add(root, 13, tr("Go to Bed When Tired", "ไปนอนเองเมื่อเหนื่อย"), s.auto_rest, true);
        add(root, 14, tr("Bed on the Left", "วางที่นอนด้านซ้าย"), s.bed_on_left, true);
        line();
        add(root, 20, if s.enabled { tr("Hide Mona", "ซ่อน Mona") } else { tr("Show Mona", "แสดง Mona") }, false, true);
        add(root, 21, tr("Quit", "ออก"), false, true);

        // Keep her moving while the menu's own message loop runs.
        SetTimer(Some(hwnd), 1, 16, None);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Without this the menu would stay open after a click elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(root, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None).0 as usize;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = KillTimer(Some(hwnd), 1);
        let _ = DestroyMenu(root);
        chosen
    };
    with(|a| { a.menu_open = false; a.command(command, hwnd) });
}

impl App {
    fn command(&mut self, id: usize, hwnd: HWND) {
        let old = self.settings.clone();
        let s = &mut self.settings;
        match id {
            1 => { let rest = self.away(); self.send_home(rest) }
            2 => self.demo(Pose::Both, false),
            3 => self.demo(Pose::Groom, false),
            100..200 => if let Some(p) = PLAYS.get(id - 100) { self.demo(p.0, true) },
            200..300 => if let Some(p) = TRICKS.get(id - 200) {
                let now = self.now();
                if !self.crossing { self.motion.perform(p.0, now); self.wake_up() }
            },
            300..400 => if let Some(&v) = SIZES.get(id - 300) { s.size = v },
            400..500 => if let Some(&v) = NAPS.get(id - 400) { s.nap = v },
            10 => s.voice ^= true,
            11 => s.cursor_reactions ^= true,
            12 => s.control_reactions ^= true,
            13 => s.auto_rest ^= true,
            14 => s.bed_on_left ^= true,
            20 => s.enabled ^= true,
            21 => unsafe { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); },
            _ => {}
        }
        if self.settings != old {
            // A read-only folder only costs the preference, not the cat.
            let _ = self.settings.save();
            self.wake_up();
        }
    }
}

// ---- Windows ----

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_INPUT => {
                let mut raw = RAWINPUT::default();
                let mut size = size_of::<RAWINPUT>() as u32;
                let read = GetRawInputData(HRAWINPUT(lp.0 as _), RID_INPUT, Some((&raw mut raw).cast()), &mut size, size_of::<RAWINPUTHEADER>() as u32);
                if read != u32::MAX && raw.header.dwType == RIM_TYPEMOUSE.0 { with(|a| a.react(&raw.data.mouse)); }
            }
            WM_TIMER => { with(App::tick); }
            TRAY => if matches!(lp.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) && with(|a| a.menu_open) == Some(false) { menu(hwnd) },
            WM_COMMAND => { with(|a| a.command(wp.0 & 0xffff, hwnd)); }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { with(|a| a.displays_read = 0.0); }
            WM_LBUTTONDOWN => { with(|a| if hwnd == a.bed_button.hwnd { a.send_home(false) }); }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_CLOSE => PostQuitMessage(0),
            m if m != 0 && m == TASKBAR.get() => tray(hwnd, NIM_ADD, None),
            _ => {}
        }
        DefWindowProcW(hwnd, message, wp, lp)
    }
}

pub fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _single = CreateMutexW(None, true, w!("Local\\MonaDesktopCat"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS { return Ok(()) }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let gpu = Gpu::new()?;
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance.into(), lpszClassName: CLASS,
                                    hCursor: LoadCursorW(None, IDC_HAND)?, ..Default::default() });
        // The hidden owner of the tray icon, and of raw mouse input.
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("Mona"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance.into()), None)?;
        TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let device = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
        RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32)?;

        let first = Settings::file().is_some_and(|f| !f.exists());
        let settings = Settings::load();
        if first { let _ = settings.save(); }
        let displays = Displays::read();
        let mouse = displays.pointer().unwrap_or_default();
        let app = App {
            start: Instant::now(), settings, thai: thai(), gpu: Some(gpu), gpu_retry: 0.0, displays, displays_read: 0.0,
            cursors: Default::default(), volume: Default::default(), meow: Default::default(),
            cat: Layer::new(CLASS, w!("Mona cat"), false)?, bed_art: Layer::new(CLASS, w!("Mona bed"), false)?,
            bed_button: Layer::new(CLASS, w!("Wake Mona"), true)?, bed: None, bed_began: 0.0, bed_display: None,
            motion: Default::default(), space: Default::default(), context: Default::default(), local: Default::default(),
            crossing: false, rest_after_landing: false, landmarks: None, control: (0.0, Interest::Plain), foreground: 0,
            last_change: 1000.0, last_mouse: mouse, raised: 0.0, rate: 60.0, menu_open: false,
        };
        let hint = if app.thai { "Mona มาแล้ว คลิกไอคอนแมวในถาดระบบเพื่อเปิดเมนู" } else { "Mona is here. Click the cat in the system tray for her menu." };
        APP.set(Some(app));
        tray(hwnd, NIM_ADD, first.then_some(hint));

        // The default timer is too coarse for 60 frames a second.
        let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)?;
        let mut next = Instant::now();
        'run: loop {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT { break 'run }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let now = Instant::now();
            let period = std::time::Duration::from_secs_f64(1.0 / with(|a| a.rate).unwrap_or(60.0));
            // Input can raise the rate in the middle of a long wait.
            next = next.min(now + period);
            if now >= next {
                with(App::tick);
                let period = std::time::Duration::from_secs_f64(1.0 / with(|a| a.rate).unwrap_or(60.0));
                next = (next + period).max(Instant::now());
            }
            let due = -((next.saturating_duration_since(Instant::now()).as_nanos() / 100).max(1) as i64);
            SetWaitableTimer(timer, &due, 0, None, None, false)?;
            MsgWaitForMultipleObjectsEx(Some(&[timer]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
        tray(hwnd, NIM_DELETE, None);
        drop(APP.take());
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}
