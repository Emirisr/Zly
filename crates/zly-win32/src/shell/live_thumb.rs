//! Zero-copy GPU-to-GPU live DWM window thumbnails (`DwmRegisterThumbnail`).
//!
//! Renders true 60–240 FPS live previews of open Windows applications directly inside Zly's
//! Mission Control and Snap Assist cards with ZERO CPU pixel copy and ZERO extra RAM!

use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize,
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::core::BOOL;

/// Desired live thumbnail placement inside a host window's physical client coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveThumbPlacement {
    pub src_hwnd: isize,
    /// `[left, top, right, bottom]` in destination window physical client pixels.
    pub dest_rect: [i32; 4],
    pub opacity: u8,
}

struct RegisteredThumb {
    handle: isize,
    last_rect: [i32; 4],
    last_opacity: u8,
}

/// Manages a dynamic set of live DWM thumbnails bound to one destination Zly overlay HWND.
/// Automatically registers new sources, updates moved/resized rects without redundant DWM calls,
/// and unregisters stale thumbnails on hide or Drop (zero handle leaks).
pub struct DwmThumbnailHost {
    dest_hwnd: isize,
    active: HashMap<isize, RegisteredThumb>,
}

impl DwmThumbnailHost {
    pub fn new(dest_hwnd: isize) -> Self {
        Self {
            dest_hwnd,
            active: HashMap::with_capacity(12),
        }
    }

    pub fn set_dest_hwnd(&mut self, dest_hwnd: isize) {
        if self.dest_hwnd != dest_hwnd {
            self.clear();
            self.dest_hwnd = dest_hwnd;
        }
    }

    /// Synchronizes live DWM thumbnails to match `placements`, preserving aspect ratio cleanly
    /// inside each target box (letterboxed/centered cleanly — zero distortion!).
    /// Returns the list of `src_hwnd`s that successfully have a live non-empty DWM thumbnail.
    pub fn sync(&mut self, placements: &[LiveThumbPlacement]) -> Vec<isize> {
        if self.dest_hwnd == 0 {
            self.clear();
            return Vec::new();
        }
        let dest = HWND(self.dest_hwnd as *mut _);

        // Remove thumbnails no longer requested
        let mut stale = Vec::new();
        for &src in self.active.keys() {
            if !placements.iter().any(|p| p.src_hwnd == src) {
                stale.push(src);
            }
        }
        for src in stale {
            if let Some(t) = self.active.remove(&src) {
                unsafe {
                    let _ = DwmUnregisterThumbnail(t.handle);
                }
            }
        }

        let mut live_ok = Vec::with_capacity(placements.len());
        for p in placements {
            if p.src_hwnd == 0 || p.src_hwnd == self.dest_hwnd {
                continue;
            }
            let box_w = p.dest_rect[2] - p.dest_rect[0];
            let box_h = p.dest_rect[3] - p.dest_rect[1];
            if box_w < 16 || box_h < 16 {
                continue;
            }

            let handle = if let Some(existing) = self.active.get(&p.src_hwnd) {
                existing.handle
            } else {
                let src = HWND(p.src_hwnd as *mut _);
                match unsafe { DwmRegisterThumbnail(dest, src) } {
                    Ok(h) if h != 0 => {
                        self.active.insert(
                            p.src_hwnd,
                            RegisteredThumb {
                                handle: h,
                                last_rect: [0; 4],
                                last_opacity: 0,
                            },
                        );
                        h
                    }
                    _ => continue,
                }
            };

            // Query native source size to fit cleanly with exact aspect ratio (zero stretching!)
            let Ok(src_sz) = (unsafe { DwmQueryThumbnailSourceSize(handle) }) else {
                if let Some(t) = self.active.remove(&p.src_hwnd) {
                    unsafe {
                        let _ = DwmUnregisterThumbnail(t.handle);
                    }
                }
                continue;
            };
            if src_sz.cx <= 8 || src_sz.cy <= 8 {
                if let Some(t) = self.active.remove(&p.src_hwnd) {
                    unsafe {
                        let _ = DwmUnregisterThumbnail(t.handle);
                    }
                }
                continue;
            }

            let fitted = fit_aspect_rect(p.dest_rect, src_sz.cx, src_sz.cy);
            if let Some(entry) = self.active.get_mut(&p.src_hwnd) {
                if entry.last_rect != fitted || entry.last_opacity != p.opacity {
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_OPACITY
                            | DWM_TNP_SOURCECLIENTAREAONLY,
                        rcDestination: RECT {
                            left: fitted[0],
                            top: fitted[1],
                            right: fitted[2],
                            bottom: fitted[3],
                        },
                        rcSource: RECT::default(),
                        opacity: p.opacity,
                        fVisible: BOOL(1),
                        fSourceClientAreaOnly: BOOL(0),
                    };
                    if unsafe { DwmUpdateThumbnailProperties(handle, &props) }.is_ok() {
                        entry.last_rect = fitted;
                        entry.last_opacity = p.opacity;
                        live_ok.push(p.src_hwnd);
                    }
                } else {
                    live_ok.push(p.src_hwnd);
                }
            }
        }
        live_ok
    }

    /// Unregisters all active DWM thumbnails immediately (called when Mission Control / Snap Assist hides).
    pub fn clear(&mut self) {
        for (_, t) in self.active.drain() {
            unsafe {
                let _ = DwmUnregisterThumbnail(t.handle);
            }
        }
    }
}

impl Drop for DwmThumbnailHost {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Centers a `(src_w x src_h)` source rectangle cleanly inside `box_rect = [l, t, r, b]`
/// preserving exact aspect ratio with zero distortion.
pub(crate) fn fit_aspect_rect(box_rect: [i32; 4], src_w: i32, src_h: i32) -> [i32; 4] {
    let bw = (box_rect[2] - box_rect[0]).max(1) as f32;
    let bh = (box_rect[3] - box_rect[1]).max(1) as f32;
    let sw = src_w.max(1) as f32;
    let sh = src_h.max(1) as f32;
    let scale = (bw / sw).min(bh / sh);
    let fw = (sw * scale).round().max(1.0) as i32;
    let fh = (sh * scale).round().max(1.0) as i32;
    let x = box_rect[0] + ((bw as i32 - fw) / 2);
    let y = box_rect[1] + ((bh as i32 - fh) / 2);
    [x, y, x + fw, y + fh]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_fit_preserves_ratio_and_centers() {
        // 16:9 source in a 200x200 square -> 200x113 centered vertically
        let r = fit_aspect_rect([10, 20, 210, 220], 1920, 1080);
        assert_eq!(r[0], 10);
        assert_eq!(r[2], 210);
        assert_eq!(r[3] - r[1], 113);
        assert!((r[1] - 20 - (220 - r[3])).abs() <= 1);
    }
}
