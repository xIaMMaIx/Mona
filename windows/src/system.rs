//! What Windows knows: displays, pointer shape, controls, volume and sound.
use crate::geom::*;
use crate::pose::Interest;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

/// One monitor, in the simulation's coordinates: Y up, and pixels divided by
/// the primary monitor's scale so that all displays share one plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display { pub full: Rect, pub visible: Rect, pub scale: f64, pub primary: bool }

#[derive(Clone, Debug, PartialEq)]
pub struct Displays { pub all: Vec<Display>, pub unit: f64 }

impl Displays {
    pub fn read() -> Displays {
        unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
            unsafe {
                let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(m, &mut info).as_bool() {
                    let (mut x, mut y) = (96, 96);
                    let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                    (*(out.0 as *mut Vec<(MONITORINFO, u32)>)).push((info, x));
                }
                TRUE
            }
        }
        let mut found: Vec<(MONITORINFO, u32)> = vec![];
        unsafe { let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut found as isize)); }
        let primary = |i: &MONITORINFO| i.dwFlags & 1 != 0;
        let unit = found.iter().find(|m| primary(&m.0)).map_or(1.0, |m| m.1 as f64 / 96.0);
        let convert = |r: RECT| rect(r.left as f64 / unit, -r.bottom as f64 / unit, (r.right - r.left) as f64 / unit, (r.bottom - r.top) as f64 / unit);
        let all = found.iter().map(|(i, dpi)| Display {
            full: convert(i.rcMonitor), visible: convert(i.rcWork), scale: *dpi as f64 / 96.0, primary: primary(i),
        }).collect();
        Displays { all, unit }
    }
    pub fn at(&self, p: Point) -> Option<Display> {
        // A pixel row belongs to the rectangle above it once Y points up.
        let q = pt(p.x, p.y - 0.5 / self.unit);
        self.all.iter().find(|d| d.full.contains(q)).or_else(|| self.all.iter().find(|d| d.primary)).or(self.all.first()).copied()
    }
    pub fn pointer(&self) -> Option<Point> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        Some(pt(p.x as f64 / self.unit, -p.y as f64 / self.unit))
    }
}

pub fn swapped() -> bool { unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 } }

/// Bit 0 left, bit 1 right, bit 2 middle.
pub fn buttons() -> u32 {
    let down = |k: VIRTUAL_KEY| (unsafe { GetAsyncKeyState(k.0 as i32) } < 0) as u32;
    let (l, r) = if swapped() { (VK_RBUTTON, VK_LBUTTON) } else { (VK_LBUTTON, VK_RBUTTON) };
    down(l) | down(r) << 1 | down(VK_MBUTTON) << 2
}

pub struct Cursors(Vec<(isize, Interest)>);
impl Default for Cursors {
    fn default() -> Self {
        use Interest::*;
        let shapes = [(IDC_IBEAM, Text), (IDC_HAND, Link), (IDC_HELP, Help), (IDC_CROSS, Crosshair), (IDC_SIZEALL, Grab),
                      (IDC_NO, Forbidden), (IDC_SIZENS, Resize), (IDC_SIZEWE, Resize), (IDC_SIZENESW, Resize), (IDC_SIZENWSE, Resize)];
        Cursors(shapes.into_iter().filter_map(|(id, i)| Some((unsafe { LoadCursorW(None, id) }.ok()?.0 as isize, i))).collect())
    }
}
impl Cursors {
    /// Only the shared system shapes are recognised. An app's own cursor
    /// image says nothing reliable about its meaning.
    pub fn sample(&self) -> Interest {
        let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if unsafe { GetCursorInfo(&mut info) }.is_err() { return Interest::Plain }
        self.0.iter().find(|c| c.0 == info.hCursor.0 as isize).map_or(Interest::Plain, |c| c.1)
    }
}

/// Window buttons, menus and the taskbar. Asks the window under the pointer
/// which part was hit, and reads neither its text nor its contents.
pub fn control(point: Point, unit: f64) -> Interest {
    unsafe {
        let p = POINT { x: (point.x * unit).round() as i32, y: (-point.y * unit).round() as i32 };
        let child = WindowFromPoint(p);
        let window = GetAncestor(child, GA_ROOT);
        if window.is_invalid() { return Interest::Plain }
        let mut name = [0u16; 64];
        let n = GetClassNameW(window, &mut name) as usize;
        match String::from_utf16_lossy(&name[..n]).as_str() {
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => return Interest::Dock,
            "#32768" => return Interest::Menu,
            _ => {}
        }
        let mut hit = 0usize;
        let at = LPARAM(((p.y as u16 as u32) << 16 | p.x as u16 as u32) as isize);
        let sent = SendMessageTimeoutW(window, WM_NCHITTEST, WPARAM(0), at, SMTO_ABORTIFHUNG | SMTO_BLOCK, 12, Some(&mut hit));
        if sent.0 == 0 { return Interest::Plain }
        match hit as u32 {
            HTCLOSE => Interest::Close,
            HTMINBUTTON => Interest::Minimize,
            HTMAXBUTTON => Interest::Zoom,
            HTMENU | HTSYSMENU => Interest::Menu,
            _ => Interest::Plain,
        }
    }
}

/// Polls the default output, so that turning a volume knob gets a meow.
#[derive(Default)]
pub struct Volume { endpoint: Option<IAudioEndpointVolume>, last: Option<(f32, bool)>, bound: f64, read: f64 }
impl Volume {
    fn open() -> windows::core::Result<IAudioEndpointVolume> {
        unsafe {
            let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            list.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
        }
    }
    /// Some(audible) when the level or mute state was just changed.
    pub fn changed(&mut self, now: f64) -> Option<bool> {
        if now - self.read < 0.12 { return None }
        self.read = now;
        if self.endpoint.is_none() || now - self.bound > 5.0 {
            // Another output has its own level. Do not mistake it for a change.
            let fresh = Self::open().ok();
            let level = fresh.as_ref().and_then(Self::level);
            if self.endpoint.is_none() || self.bound == 0.0 { self.last = level }
            self.endpoint = fresh;
            self.bound = now;
        }
        let level = self.endpoint.as_ref().and_then(Self::level);
        if level.is_none() { self.endpoint = None }
        let old = std::mem::replace(&mut self.last, level);
        match (old, level) {
            (Some(a), Some(b)) if (a.0 - b.0).abs() > 0.001 || a.1 != b.1 => Some(b.0 > 0.001 && !b.1),
            _ => None,
        }
    }
    fn level(e: &IAudioEndpointVolume) -> Option<(f32, bool)> {
        unsafe { Some((e.GetMasterVolumeLevelScalar().ok()?, e.GetMute().ok()?.as_bool())) }
    }
}

pub struct Meow { wave: Vec<u8>, last: f64 }
impl Default for Meow {
    fn default() -> Self { Meow { wave: soften(include_bytes!("../assets/Meow.wav")), last: -10.0 } }
}
impl Meow {
    pub fn play(&mut self, now: f64) {
        if now - self.last < 0.72 { return }
        self.last = now;
        let sound = PCWSTR(self.wave.as_ptr().cast());
        unsafe { let _ = PlaySoundW(sound, None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT); }
    }
}
impl Drop for Meow {
    // The mixer reads our buffer until playback ends.
    fn drop(&mut self) { unsafe { let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0)); } }
}

/// Lower the level of a 16-bit wave and fade its tail out before 1.88 s.
fn soften(wave: &[u8]) -> Vec<u8> {
    let mut out = wave.to_vec();
    let word = |i: usize| u32::from_le_bytes(wave[i..i + 4].try_into().unwrap()) as usize;
    let (mut at, mut rate) = (12, 0);
    while at + 8 <= wave.len() {
        let (id, size) = (&wave[at..at + 4], word(at + 4));
        if id == b"fmt " { rate = word(at + 16) }
        if id == b"data" {
            let end = (at + 8 + size).min(wave.len());
            for (i, s) in out[at + 8..end].chunks_exact_mut(2).enumerate() {
                let t = i as f64 * 2.0 / rate.max(1) as f64;
                let v = i16::from_le_bytes([s[0], s[1]]) as f64 * 0.4 * unit((1.88 - t) / 0.12);
                s.copy_from_slice(&(v as i16).to_le_bytes());
            }
            break;
        }
        at += 8 + size + size % 2;
    }
    out
}

pub fn thai() -> bool { unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x1e } }

pub fn alert(text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Mona"), MB_OK | MB_ICONWARNING); }
}
