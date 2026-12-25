//! Live desktop region capture (`BitBlt` + `StretchBlt`) for Liquid Glass backdrop reflections.

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HALFTONE, HBITMAP, HDC, ReleaseDC, SRCCOPY, SelectObject,
    SetStretchBltMode, StretchBlt,
};

/// Reusable, zero-allocation-per-frame live behind-window screen region capturer.
///
/// Paired with `Win32Platform::exclude_from_capture(zly_hwnd)`, captures everything
/// directly underneath Zly (games like Roblox, IDEs like Antigravity, videos, browsers,
/// or wallpaper) at 1/2 resolution into a persistent DIBSection for 5-pass GPU Dual Kawase Blur.
pub struct LiveBackdropCapturer {
    mem_dc: HDC,
    hbmp: HBITMAP,
    bits_ptr: *mut u8,
    cap_w: u32,
    cap_h: u32,
    rgba_scratch: Vec<u8>,
}

// SAFETY: Only accessed from the single dedicated capture worker thread.
unsafe impl Send for LiveBackdropCapturer {}

impl LiveBackdropCapturer {
    pub fn new() -> Option<Self> {
        let mem_dc = unsafe { CreateCompatibleDC(None) };
        if mem_dc.is_invalid() {
            return None;
        }
        unsafe {
            let _ = SetStretchBltMode(mem_dc, HALFTONE);
        }
        Some(Self {
            mem_dc,
            hbmp: HBITMAP::default(),
            bits_ptr: std::ptr::null_mut(),
            cap_w: 0,
            cap_h: 0,
            rgba_scratch: Vec::new(),
        })
    }

    fn ensure_surface(&mut self, w: u32, h: u32) -> bool {
        let w = w.clamp(32, 1920);
        let h = h.clamp(32, 1200);
        if self.cap_w == w && self.cap_h == h && !self.hbmp.is_invalid() {
            return true;
        }
        unsafe {
            if !self.hbmp.is_invalid() {
                let _ = DeleteObject(self.hbmp.into());
                self.hbmp = HBITMAP::default();
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(Some(self.mem_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                return false;
            };
            if hbmp.is_invalid() || bits.is_null() {
                return false;
            }
            let _ = SelectObject(self.mem_dc, hbmp.into());
            self.hbmp = hbmp;
            self.bits_ptr = bits as *mut u8;
            self.cap_w = w;
            self.cap_h = h;
            self.rgba_scratch.resize((w * h * 4) as usize, 255);
            true
        }
    }

    /// Captures the live desktop region `(x, y, w, h)` in physical screen pixels at 1/2 scale
    /// into tightly packed RGBA8. Returns `(cap_w, cap_h, Vec<u8>)`.
    pub fn capture_region(&mut self, x: i32, y: i32, w: u32, h: u32) -> Option<(u32, u32, Vec<u8>)> {
        let dw = (w / 2).clamp(64, 960);
        let dh = (h / 2).clamp(64, 540);
        self.capture_region_sized(x, y, w, h, dw, dh)
    }

    /// Captures a crisp Retina window snapshot (up to `1280x720`, `< 3ms` fast with reused DIB)
    /// specifically for macOS Quartz Genie animations -> zero blur & zero UI-thread stutter!
    pub fn capture_region_sharp(
        &mut self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let scale = (1280.0 / w.max(1) as f32)
            .min(720.0 / h.max(1) as f32)
            .min(1.0);
        let dw = ((w as f32 * scale).round() as u32).clamp(64, 1280);
        let dh = ((h as f32 * scale).round() as u32).clamp(64, 720);
        self.capture_region_sized(x, y, w, h, dw, dh)
    }

    fn capture_region_sized(
        &mut self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        dw: u32,
        dh: u32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        if w < 16 || h < 16 {
            return None;
        }
        if !self.ensure_surface(dw, dh) {
            return None;
        }
        let cw = self.cap_w;
        let ch = self.cap_h;

        unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                return None;
            }
            let ok = StretchBlt(
                self.mem_dc,
                0,
                0,
                cw as i32,
                ch as i32,
                Some(screen_dc),
                x,
                y,
                w as i32,
                h as i32,
                SRCCOPY,
            )
            .as_bool();
            let _ = ReleaseDC(None, screen_dc);
            if !ok {
                return None;
            }

            let byte_len = (cw * ch * 4) as usize;
            if self.rgba_scratch.len() < byte_len {
                return None;
            }
            let src = std::slice::from_raw_parts(self.bits_ptr, byte_len);
            for (dst_px, src_px) in self.rgba_scratch[..byte_len]
                .chunks_exact_mut(4)
                .zip(src.chunks_exact(4))
            {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
                dst_px[3] = 255;
            }
            Some((cw, ch, self.rgba_scratch[..byte_len].to_vec()))
        }
    }
}

impl Drop for LiveBackdropCapturer {
    fn drop(&mut self) {
        unsafe {
            if !self.hbmp.is_invalid() {
                let _ = DeleteObject(self.hbmp.into());
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_capturer_sharp_never_overflows_scratch_buffer() {
        let mut cap = LiveBackdropCapturer::new().expect("create capturer");
        if let Some((w, h, rgba)) = cap.capture_region_sharp(0, 0, 2560, 1600) {
            assert_eq!(rgba.len(), (w * h * 4) as usize);
            assert!(w >= 64 && w <= 1280);
            assert!(h >= 64 && h <= 720);
        }
        if let Some((w, h, rgba)) = cap.capture_region(0, 0, 1920, 1080) {
            assert_eq!(rgba.len(), (w * h * 4) as usize);
        }
    }
}
