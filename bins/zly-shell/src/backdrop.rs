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

use zly_win32::LiveBackdropCapturer;

pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Live sampled RGB of the active maximized app's bottom chrome (just above the Dock)
    /// for Zly's optional `Adaptive App Harmony` Dock shelf!
    pub bottom_app_rgb: [u8; 3],
    /// Per-span `[x0_norm, x1_norm] -> [r, g, b]` colors for Split-Screen Multi-Zone App Harmony
    /// (e.g. left half = File Explorer tone, right half = Antigravity IDE tone).
    pub bottom_span_colors: Vec<([f32; 2], [u8; 3])>,
}

/// Samples a calm, desaturated chrome color strictly inside a horizontal normalized span
/// `[x0_norm, x1_norm]` (`0.0..=1.0`) along that window's lower chrome band just above the Dock
/// and its left/right side gutters — giving pixel-aligned split-color Dock harmony!
pub(crate) fn sample_span_app_rgb(
    rgba: &[u8],
    cw: u32,
    ch: u32,
    x0_norm: f32,
    x1_norm: f32,
) -> [u8; 3] {
    if cw < 32 || ch < 32 || x1_norm <= x0_norm + 0.02 {
        return sample_bottom_app_rgb(rgba, cw, ch);
    }
    let sx0 = ((cw as f32 * x0_norm.clamp(0.0, 1.0)).round() as u32).min(cw - 1);
    let sx1 = ((cw as f32 * x1_norm.clamp(0.0, 1.0)).round() as u32).clamp(sx0 + 1, cw - 1);
    let sw = (sx1 - sx0).max(4);

    let mut rs = Vec::with_capacity(192);
    let mut gs = Vec::with_capacity(192);
    let mut bs = Vec::with_capacity(192);
    let mut push_px = |x: u32, y: u32| {
        let i = ((y * cw + x) * 4) as usize;
        if i + 2 < rgba.len() {
            rs.push(rgba[i]);
            gs.push(rgba[i + 1]);
            bs.push(rgba[i + 2]);
        }
    };

    // 1. Lower window chrome strip just above the Dock (`76%..88%` vertically across the span)
    let by0 = ((ch as f32 * 0.78) as u32).clamp(1, ch - 2);
    let by1 = ((ch as f32 * 0.87) as u32).clamp(by0, ch - 1);
    let x_step = (sw / 16).max(1);
    let mut x = sx0 + (sw / 12).max(1);
    while x < sx1.saturating_sub((sw / 12).max(1)) {
        push_px(x, by0);
        push_px(x, (by0 + by1) / 2);
        push_px(x, by1);
        x += x_step;
    }

    // 2. Span's own left/right outer gutters (`22%..84%` vertically)
    let y_start = ((ch as f32 * 0.22) as u32).clamp(1, ch - 2);
    let y_end = ((ch as f32 * 0.84) as u32).clamp(y_start, ch - 1);
    let y_step = ((y_end - y_start) / 20).max(1);
    let lx = (sx0 + ((sw as f32 * 0.03) as u32).max(1)).min(sx1);
    let rx = sx1.saturating_sub(((sw as f32 * 0.03) as u32).max(1)).max(sx0);
    let mut y = y_start;
    while y <= y_end {
        push_px(lx, y);
        push_px(rx, y);
        y += y_step;
    }

    if rs.is_empty() {
        return [0x14, 0x14, 0x18];
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = rs.len() / 2;
    let r = rs[mid] as f32;
    let g = gs[mid] as f32;
    let b = bs[mid] as f32;
    let luma = r * 0.299 + g * 0.587 + b * 0.114;
    let keep_sat = 0.36;
    [
        (luma + (r - luma) * keep_sat).round().clamp(0.0, 255.0) as u8,
        (luma + (g - luma) * keep_sat).round().clamp(0.0, 255.0) as u8,
        (luma + (b - luma) * keep_sat).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Samples the active maximized app's TRUE UI theme/chrome color strictly from its outer side
/// gutters (`0.5%..4.5%` left sidebar + `95.5%..99.5%` right margin) and upper header strip
/// (`4.5%..6.5%` right below Zly Top Bar) — completely IGNORING center scrolling content like
/// YouTube video thumbnails! Also damps chroma by 68% so scrolling bright media NEVER turns
/// the Dock rainbow-colored!
pub(crate) fn sample_bottom_app_rgb(rgba: &[u8], cw: u32, ch: u32) -> [u8; 3] {
    if cw < 32 || ch < 32 {
        return [0x14, 0x14, 0x18];
    }
    let mut rs = Vec::with_capacity(256);
    let mut gs = Vec::with_capacity(256);
    let mut bs = Vec::with_capacity(256);

    let mut push_px = |x: u32, y: u32| {
        let i = ((y * cw + x) * 4) as usize;
        if i + 2 < rgba.len() {
            rs.push(rgba[i]);
            gs.push(rgba[i + 1]);
            bs.push(rgba[i + 2]);
        }
    };

    // 1. Left & right outer chrome margins (20%..84% vertically — skips center YouTube thumbnails!)
    let y_start = ((ch as f32 * 0.20) as u32).clamp(1, ch - 2);
    let y_end = ((ch as f32 * 0.84) as u32).clamp(y_start, ch - 1);
    let y_step = ((y_end - y_start) / 28).max(1);
    let lx0 = ((cw as f32 * 0.008) as u32).clamp(0, cw - 1);
    let lx1 = ((cw as f32 * 0.036) as u32).clamp(lx0, cw - 1);
    let rx0 = ((cw as f32 * 0.964) as u32).clamp(0, cw - 1);
    let rx1 = ((cw as f32 * 0.992) as u32).clamp(rx0, cw - 1);

    let mut y = y_start;
    while y <= y_end {
        push_px(lx0, y);
        push_px((lx0 + lx1) / 2, y);
        push_px(rx0, y);
        push_px((rx0 + rx1) / 2, y);
        y += y_step;
    }

    // 2. Top app header / titlebar chrome (4.2%..6.2% down, right under Zly Top Bar)
    let hy = ((ch as f32 * 0.052) as u32).clamp(1, ch - 2);
    let x_step = (cw / 24).max(1);
    let mut x = (cw / 10).max(1);
    while x < cw - (cw / 10).max(1) {
        push_px(x, hy);
        x += x_step;
    }

    if rs.is_empty() {
        return [0x14, 0x14, 0x18];
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = rs.len() / 2;
    let r = rs[mid] as f32;
    let g = gs[mid] as f32;
    let b = bs[mid] as f32;
    // Damp excess saturation by 68% so UI stays calm architectural neutral (e.g. YouTube #0F0F0F,
    // Antigravity #181818, light mode soft matte slate) — NEVER garish neon rainbow!
    let luma = r * 0.299 + g * 0.587 + b * 0.114;
    let keep_sat = 0.32;
    [
        (luma + (r - luma) * keep_sat).round().clamp(0.0, 255.0) as u8,
        (luma + (g - luma) * keep_sat).round().clamp(0.0, 255.0) as u8,
        (luma + (b - luma) * keep_sat).round().clamp(0.0, 255.0) as u8,
    ]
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
    /// Active bottom-edge full-coverage window spans `[x0_norm, x1_norm]` for split-color App Harmony.
    harmony_spans: Mutex<Vec<[f32; 2]>>,
}

pub struct LiveBackdropWorker {
    state: Arc<SharedState>,
    latest: Arc<Mutex<Option<CapturedFrame>>>,
}

/// Smoothly inpaints each Zly window rectangle inside the captured desktop frame STRICTLY from
/// the real live screen pixels immediately surrounding that window (NEVER bleeding the desktop
/// wallpaper through open apps like Antigravity!). Zero mirror feedback, zero double-exposure,
/// and zero `WDA_EXCLUDEFROMCAPTURE`!
fn inpaint_excluded_rects(
    rgba: &mut [u8],
    cw: u32,
    ch: u32,
    mon_x: i32,
    mon_y: i32,
    mon_w: u32,
    mon_h: u32,
    rects: &[[i32; 4]],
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
                let (r, g, b) = if w_acc > 0.001 {
                    (r_acc / w_acc, g_acc / w_acc, b_acc / w_acc)
                } else {
                    (14.0, 14.0, 18.0)
                };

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
            harmony_spans: Mutex::new(Vec::new()),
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
                            // Sample the active app's bottom chrome BEFORE inpainting Zly's own
                            // transparent Dock window bounds so we capture true app pixels!
                            let bottom_app_rgb = sample_bottom_app_rgb(&rgba, cw, ch);
                            let spans = s_bg
                                .harmony_spans
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            let bottom_span_colors: Vec<([f32; 2], [u8; 3])> = if spans.len() >= 2 {
                                spans
                                    .into_iter()
                                    .map(|sp| (sp, sample_span_app_rgb(&rgba, cw, ch, sp[0], sp[1])))
                                    .collect()
                            } else {
                                Vec::new()
                            };
                            let rects = s_bg
                                .exclude_rects
                                .lock()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            inpaint_excluded_rects(
                                &mut rgba, cw, ch, x, y, w, h, &rects,
                            );
                            if let Ok(mut slot) = l_bg.lock() {
                                *slot = Some(CapturedFrame {
                                    width: cw,
                                    height: ch,
                                    rgba,
                                    bottom_app_rgb,
                                    bottom_span_colors,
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

    pub fn update_harmony_spans(&self, spans: Vec<[f32; 2]>) {
        if let Ok(mut g) = self.state.harmony_spans.lock() {
            *g = spans;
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
