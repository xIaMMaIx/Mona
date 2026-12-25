//! A borderless window with per-pixel transparency.
use tiny_skia::Pixmap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result};

pub struct Layer { pub hwnd: HWND, dc: HDC, bitmap: HBITMAP, old: HGDIOBJ, bits: *mut u8, size: (i32, i32), pub visible: bool }

impl Layer {
    /// `solid` windows receive clicks. The others are invisible to the mouse.
    pub fn new(class: PCWSTR, title: PCWSTR, solid: bool) -> Result<Layer> {
        let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
            | if solid { WINDOW_EX_STYLE(0) } else { WS_EX_TRANSPARENT };
        unsafe {
            let hwnd = CreateWindowExW(style, class, title, WS_POPUP, 0, 0, 1, 1, None, None, None, None)?;
            Ok(Layer { hwnd, dc: CreateCompatibleDC(None), bitmap: HBITMAP::default(), old: HGDIOBJ::default(),
                       bits: std::ptr::null_mut(), size: (0, 0), visible: false })
        }
    }

    fn resize(&mut self, w: i32, h: i32) -> Result<()> {
        if self.size == (w, h) { return Ok(()) }
        self.release();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h,
                                          biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        unsafe {
            let mut bits = std::ptr::null_mut();
            self.bitmap = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            self.old = SelectObject(self.dc, self.bitmap.into());
            self.bits = bits.cast();
        }
        self.size = (w, h);
        Ok(())
    }

    fn release(&mut self) {
        if self.bits.is_null() { return }
        unsafe { SelectObject(self.dc, self.old); let _ = DeleteObject(self.bitmap.into()); }
        self.bits = std::ptr::null_mut();
        self.size = (0, 0);
    }

    pub fn present(&mut self, map: &Pixmap, x: i32, y: i32, opacity: f64) -> Result<()> {
        let (w, h) = (map.width() as i32, map.height() as i32);
        self.resize(w, h)?;
        // GDI wants premultiplied BGRA.
        let out = unsafe { std::slice::from_raw_parts_mut(self.bits, map.data().len()) };
        for (d, s) in out.chunks_exact_mut(4).zip(map.data().chunks_exact(4)) { d.copy_from_slice(&[s[2], s[1], s[0], s[3]]) }
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0,
                                    SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let (at, size, from) = (POINT { x, y }, SIZE { cx: w, cy: h }, POINT::default());
        unsafe { UpdateLayeredWindow(self.hwnd, None, Some(&at), Some(&size), Some(self.dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA)?; }
        if !self.visible { self.raise(); self.visible = true }
        Ok(())
    }

    /// Back above other topmost windows, without taking the focus.
    pub fn raise(&self) {
        unsafe { let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER); }
    }
    pub fn hide(&mut self) {
        if self.visible { unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); } self.visible = false }
    }
}
impl Drop for Layer {
    fn drop(&mut self) { self.release(); unsafe { let _ = DeleteDC(self.dc); let _ = DestroyWindow(self.hwnd); } }
}
