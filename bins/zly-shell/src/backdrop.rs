//! Dedicated low-overhead background thread capturing the live screen environment
//! for real Liquid Glass optical reflections & curved-edge refractions.
//!
//! IMPORTANT: Zly NEVER uses `WDA_EXCLUDEFROMCAPTURE` so Snipping Tool (`Win+Shift+S`),
//! PrintScreen, OBS, and Discord Screen Share ALWAYS capture 100% of Zly's UI!
//! Instead, to prevent infinite mirror feedback without hiding Zly from screenshots,
//! any pixel inside Zly's own visible window rectangles is smoothly inpainted from the
//! surrounding live screen border pixels blended with the user's real desktop wallpaper.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zly_win32::{LiveBackdropCapturer, Win32Platform};

pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct SharedState {
    x: AtomicI32,
    y: AtomicI32,
    w: AtomicU32,
    h: AtomicU32,
    active: AtomicBool,
    shutdown: AtomicBool,
    /// Visible Zly window rects `[x, y, w, h]` in physical screen coordinates.
    exclude_rects: Mutex<Vec<[i32; 4]>>,
}

pub struct LiveBackdropWorker {
    state: Arc<SharedState>,
    latest: Arc<Mutex<Option<CapturedFrame>>>,
}

fn load_wallpaper_resized(target_w: u32, target_h: u32) -> Option<Vec<u8>> {
    let path = Win32Platform::desktop_wallpaper_path()?;
    let bytes = std::fs::read(&path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let resized = img.resize_exact(target_w, target_h, image::imageops::FilterType::Triangle);
    Some(resized.to_rgba8().into_raw())
}

/// Smoothly inpaints each Zly window rectangle inside the captured desktop frame using the
/// real live screen border pixels immediately outside that window (blended with the real
/// desktop wallpaper for interior continuity). Zero mirror feedback, zero capture exclusion!
fn inpaint_excluded_rects(
    rgba: &mut [u8],
    cw: u32,
    ch: u32,
    mon_x: i32,
    mon_y: i32,
    mon_w: u32,
    mon_h: u32,
    rects: &[[i32; 4]],
    wallpaper: Option<&[u8]>,
) {
    if cw < 8 || ch < 8 || mon_w == 0 || mon_h == 0 || rects.is_empty() {
        return;
    }
    let sx = cw as f32 / mon_w as f32;
    let sy = ch as f32 / mon_h as f32;
    let cw_i = cw as i32;
    let ch_i = ch as i32;

    for &[rx, ry, rw, rh] in rects {
        if rw <= 0 || rh <= 0 {
            continue;
        }
        // Pad by 2 capture pixels to cover anti-aliased drop shadows completely
        let x0 = (((rx - mon_x) as f32 * sx).floor() as i32 - 2).clamp(0, cw_i - 1);
        let y0 = (((ry - mon_y) as f32 * sy).floor() as i32 - 2).clamp(0, ch_i - 1);
        let x1 = (((rx + rw - mon_x) as f32 * sx).ceil() as i32 + 2).clamp(0, cw_i - 1);
        let y1 = (((ry + rh - mon_y) as f32 * sy).ceil() as i32 + 2).clamp(0, ch_i - 1);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }

        let has_top = y0 > 1;
        let has_bot = y1 < ch_i - 2;
        let has_left = x0 > 1;
        let has_right = x1 < cw_i - 2;
        let top_y = (y0 - 2).max(0) as u32;
        let bot_y = (y1 + 2).min(ch_i - 1) as u32;
        let left_x = (x0 - 2).max(0) as u32;
        let right_x = (x1 + 2).min(cw_i - 1) as u32;

        let span_x = (x1 - x0).max(1) as f32;
        let span_y = (y1 - y0).max(1) as f32;

        for y in y0..=y1 {
            let ty = (y - y0) as f32 / span_y;
            let row_off = (y as u32 * cw) as usize;
            for x in x0..=x1 {
                let tx = (x - x0) as f32 / span_x;
                let mut r_acc = 0.0f32;
                let mut g_acc = 0.0f32;
                let mut b_acc = 0.0f32;
                let mut w_acc = 0.0f32;

                if has_top {
                    let i = ((top_y * cw + x as u32) * 4) as usize;
                    let w = (1.0 - ty) * (1.0 - ty) + 0.15;
                    r_acc += rgba[i] as f32 * w;
                    g_acc += rgba[i + 1] as f32 * w;
                    b_acc += rgba[i + 2] as f32 * w;
                    w_acc += w;
                }
                if has_bot {
                    let i = ((bot_y * cw + x as u32) * 4) as usize;
                    let w = ty * ty + 0.15;
                    r_acc += rgba[i] as f32 * w;
                    g_acc += rgba[i + 1] as f32 * w;
                    b_acc += rgba[i + 2] as f32 * w;
                    w_acc += w;
                }
                if has_left {
                    let i = ((y as u32 * cw + left_x) * 4) as usize;
                    let w = (1.0 - tx) * (1.0 - tx) + 0.12;
                    r_acc += rgba[i] as f32 * w;
                    g_acc += rgba[i + 1] as f32 * w;
                    b_acc += rgba[i + 2] as f32 * w;
                    w_acc += w;
                }
                if has_right {
                    let i = ((y as u32 * cw + right_x) * 4) as usize;
                    let w = tx * tx + 0.12;
                    r_acc += rgba[i] as f32 * w;
                    g_acc += rgba[i + 1] as f32 * w;
                    b_acc += rgba[i + 2] as f32 * w;
                    w_acc += w;
                }

                let dst = (row_off + x as usize) * 4;
                let (mut r, mut g, mut b) = if w_acc > 0.001 {
                    (r_acc / w_acc, g_acc / w_acc, b_acc / w_acc)
                } else {
                    (18.0, 18.0, 22.0)
                };

                // Blend gently with the real wallpaper deep inside large windows for rich reflections
                if let Some(wp) = wallpaper
                    && dst + 3 < wp.len()
                {
                    let edge_dist = tx.min(1.0 - tx).min(ty).min(1.0 - ty);
                    let wp_w = (edge_dist * 2.2).clamp(0.0, 0.42);
                    r = r * (1.0 - wp_w) + wp[dst] as f32 * wp_w;
                    g = g * (1.0 - wp_w) + wp[dst + 1] as f32 * wp_w;
                    b = b * (1.0 - wp_w) + wp[dst + 2] as f32 * wp_w;
                }

                rgba[dst] = r.round().clamp(0.0, 255.0) as u8;
                rgba[dst + 1] = g.round().clamp(0.0, 255.0) as u8;
                rgba[dst + 2] = b.round().clamp(0.0, 255.0) as u8;
                rgba[dst + 3] = 255;
            }
        }
    }
}

impl LiveBackdropWorker {
    pub fn spawn() -> Self {
        let state = Arc::new(SharedState {
            x: AtomicI32::new(0),
            y: AtomicI32::new(0),
            w: AtomicU32::new(0),
            h: AtomicU32::new(0),
            active: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            exclude_rects: Mutex::new(Vec::new()),
        });
        let latest: Arc<Mutex<Option<CapturedFrame>>> = Arc::new(Mutex::new(None));

        let s_bg = Arc::clone(&state);
        let l_bg = Arc::clone(&latest);

        std::thread::Builder::new()
            .name("zly-live-backdrop".into())
            .spawn(move || {
                let Some(mut cap) = LiveBackdropCapturer::new() else {
                    return;
                };
                let mut cached_wp: Option<(u32, u32, Vec<u8>)> = None;

                while !s_bg.shutdown.load(Ordering::Relaxed) {
                    if !s_bg.active.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(60));
                        continue;
                    }
                    let x = s_bg.x.load(Ordering::Relaxed);
                    let y = s_bg.y.load(Ordering::Relaxed);
                    let w = s_bg.w.load(Ordering::Relaxed);
                    let h = s_bg.h.load(Ordering::Relaxed);

                    if w >= 64 && h >= 64 {
                        if let Some((cw, ch, mut rgba)) = cap.capture_region(x, y, w, h) {
                            let need_wp = cached_wp
                                .as_ref()
                                .is_none_or(|(ww, wh, _)| *ww != cw || *wh != ch);
                            if need_wp {
                                cached_wp =
                                    load_wallpaper_resized(cw, ch).map(|buf| (cw, ch, buf));
                            }
                            let rects = s_bg
                                .exclude_rects
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            inpaint_excluded_rects(
                                &mut rgba,
                                cw,
                                ch,
                                x,
                                y,
                                w,
                                h,
                                &rects,
                                cached_wp.as_ref().map(|(_, _, b)| b.as_slice()),
                            );
                            if let Ok(mut slot) = l_bg.lock() {
                                *slot = Some(CapturedFrame {
                                    width: cw,
                                    height: ch,
                                    rgba,
                                });
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
            })
            .expect("spawn backdrop capture thread");

        Self { state, latest }
    }

    pub fn update_bounds(&self, x: i32, y: i32, w: u32, h: u32, active: bool) {
        self.state.x.store(x, Ordering::Relaxed);
        self.state.y.store(y, Ordering::Relaxed);
        self.state.w.store(w, Ordering::Relaxed);
        self.state.h.store(h, Ordering::Relaxed);
        self.state.active.store(active, Ordering::Release);
    }

    pub fn update_exclude_rects(&self, rects: Vec<[i32; 4]>) {
        if let Ok(mut g) = self.state.exclude_rects.lock() {
            *g = rects;
        }
    }

    pub fn take_latest(&self) -> Option<CapturedFrame> {
        self.latest.lock().ok()?.take()
    }
}

impl Drop for LiveBackdropWorker {
    fn drop(&mut self) {
        self.state.shutdown.store(true, Ordering::Relaxed);
    }
}
