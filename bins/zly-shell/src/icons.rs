//! Background COM worker thread extracting real Windows native 256x256 icons,
//! Quick Look thumbnails, custom user logo images (PNG/JPG/WEBP/BMP), PATH executables,
//! and cached website favicons without ever stalling the GPU render loop.

use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use zly_win32::{NativeBitmap, Win32Platform, Win32Shell};

use crate::storage::detect_web_url;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct IconRequest {
    pub key: String,
    pub path: PathBuf,
    pub size_px: u32,
    pub is_preview: bool,
}

pub struct IconResult {
    pub key: String,
    pub is_preview: bool,
    pub bitmap: NativeBitmap,
}

pub struct AsyncIconLoader {
    tx: Sender<IconRequest>,
    rx: Receiver<IconResult>,
    inflight_icons: HashSet<String>,
    last_preview_key: String,
}

impl AsyncIconLoader {
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<IconRequest>();
        let (res_tx, res_rx) = mpsc::channel::<IconResult>();

        std::thread::Builder::new()
            .name("zly-icon-worker".into())
            .spawn(move || {
                Win32Platform::init_com_thread();
                while let Ok(req) = req_rx.recv() {
                    // Coalesce burst preview requests so rapid scrolling never lags behind.
                    let mut latest_req = req;
                    if latest_req.is_preview {
                        while let Ok(next) = req_rx.try_recv() {
                            if next.is_preview {
                                latest_req = next;
                            } else {
                                handle_icon_request(next, &res_tx);
                            }
                        }
                    }
                    handle_icon_request(latest_req, &res_tx);
                }
            })
            .expect("spawn icon worker");

        Self {
            tx: req_tx,
            rx: res_rx,
            inflight_icons: HashSet::with_capacity(256),
            last_preview_key: String::new(),
        }
    }

    /// Requests a crisp Retina 256x256 icon, custom logo image, or website favicon if not already in flight.
    pub fn request_icon(&mut self, key: &str) {
        if key.trim().is_empty() || self.inflight_icons.contains(key) {
            return;
        }
        self.inflight_icons.insert(key.to_owned());
        let _ = self.tx.send(IconRequest {
            key: key.to_owned(),
            path: PathBuf::from(key),
            size_px: 256,
            is_preview: false,
        });
    }

    /// Allows an icon key to be re-requested cleanly (e.g. after user replaces a custom logo file).
    #[allow(dead_code)]
    pub fn invalidate_icon(&mut self, key: &str) {
        self.inflight_icons.remove(key);
    }

    /// Requests a high-res 256x256 Quick Look thumbnail/icon for the selected item.
    pub fn request_preview(&mut self, path: &str) {
        if self.last_preview_key == path {
            return;
        }
        self.last_preview_key = path.to_owned();
        let _ = self.tx.send(IconRequest {
            key: path.to_owned(),
            path: PathBuf::from(path),
            size_px: 256,
            is_preview: true,
        });
    }

    /// Drains any completed bitmaps ready to upload to the GPU.
    pub fn drain_ready(&mut self) -> Vec<IconResult> {
        let mut out = Vec::new();
        while let Ok(res) = self.rx.try_recv() {
            out.push(res);
        }
        out
    }
}

fn handle_icon_request(req: IconRequest, res_tx: &Sender<IconResult>) {
    // 1. Custom logo image file (PNG/JPG/WEBP/BMP) -> decode directly with crisp aspect-preserving pad!
    if !req.is_preview
        && is_direct_image_ext(&req.path)
        && req.path.is_file()
        && let Some(bitmap) = load_image_as_square_bitmap(&req.path, 128)
    {
        let _ = res_tx.send(IconResult {
            key: req.key,
            is_preview: false,
            bitmap,
        });
        return;
    }

    // 2. Website URL / domain -> load from local disk cache or fetch favicon on a detached thread!
    if !req.is_preview
        && let Some(url) = detect_web_url(&req.key)
        && let Some(host) = extract_url_host(&url)
    {
        if let Some(cache_path) = favicon_cache_path(&host)
            && cache_path.is_file()
            && let Some(bitmap) = load_image_as_square_bitmap(&cache_path, 128)
        {
            let _ = res_tx.send(IconResult {
                key: req.key,
                is_preview: false,
                bitmap,
            });
            return;
        }
        let key_owned = req.key.clone();
        let tx_bg = res_tx.clone();
        std::thread::spawn(move || {
            Win32Platform::init_com_thread();
            if let Some(bitmap) = fetch_and_cache_favicon(&host) {
                let _ = tx_bg.send(IconResult {
                    key: key_owned,
                    is_preview: false,
                    bitmap,
                });
            }
        });
        return;
    }

    // 3. Bare command / PATH executable / WindowsApps Store alias (e.g. `wt.exe`, `calc.exe`, `chrome.exe`, `code`)
    let mut target_path = req.path.clone();
    if !req.is_preview
        && !req.key.to_ascii_lowercase().starts_with("shell:")
        && !target_path.exists()
        && !req.key.contains('\\')
        && !req.key.contains('/')
        && let Some(resolved) = resolve_bare_command_path(&req.key)
    {
        target_path = resolved;
    }

    // 3b. Windows Store App Execution Aliases (`...\Microsoft\WindowsApps\*.exe`) are 0-byte
    //     reparse stubs with NO embedded Win32 icon — resolve their real `shell:AppsFolder\<AUMID>`!
    if !req.is_preview
        && target_path
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains(r"\microsoft\windowsapps\")
    {
        let stem = target_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(aumid_key) = resolve_windowsapps_aumid(&stem) {
            target_path = PathBuf::from(aumid_key);
        }
    }

    // 4. Standard Win32 Shell icon / thumbnail extraction (`IShellItemImageFactory`)
    if let Some(bitmap) =
        Win32Platform::extract_shell_bitmap(&target_path, req.size_px, req.is_preview)
    {
        let _ = res_tx.send(IconResult {
            key: req.key,
            is_preview: req.is_preview,
            bitmap,
        });
    }
}

fn is_direct_image_ext(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "bmp"
        )
    })
}

fn pixel_luma_chroma(r: u8, g: u8, b: u8) -> (f32, f32) {
    let rf = r as f32;
    let gf = g as f32;
    let bf = b as f32;
    let luma = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
    let chroma = rf.max(gf).max(bf) - rf.min(gf).min(bf);
    (luma, chroma)
}

/// Dark-mode logo & favicon refinement:
/// 1. Detects uniform opaque neutral (white or near-black) outer backgrounds along the image perimeter.
/// 2. For monochrome logos (GitHub, Notion, Vercel, X, Apple), converts the core mark to crisp
///    off-white (`#EEEEF2`) via exact luminance-to-alpha matting so both outer margins AND interior
///    cutouts become smoothly transparent — revealing Zly's active dark theme with zero halo.
/// 3. For colorful logos sitting on an opaque white square, removes ONLY the border-connected white
///    background via BFS flood-fill while preserving all brand colors and interior white marks.
/// 4. Tightly auto-crops to visible non-transparent bounds and fits cleanly with subtle breathing margin.
pub(crate) fn process_logo_rgba(src: &image::RgbaImage, target_px: u32) -> Option<NativeBitmap> {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 || target_px == 0 {
        return None;
    }

    let mut work = src.clone();
    let total_px = (w as usize) * (h as usize);

    // Inspect perimeter pixels to detect solid opaque white or solid opaque dark square backgrounds.
    let mut border_total = 0usize;
    let mut border_white = 0usize;
    let mut border_dark = 0usize;
    let mut inspect_border = |x: u32, y: u32| {
        let p = work.get_pixel(x, y).0;
        border_total += 1;
        if p[3] >= 200 {
            let (luma, chroma) = pixel_luma_chroma(p[0], p[1], p[2]);
            if chroma < 24.0 {
                if luma > 218.0 {
                    border_white += 1;
                } else if luma < 56.0 {
                    border_dark += 1;
                }
            }
        }
    };
    for x in 0..w {
        inspect_border(x, 0);
        if h > 1 {
            inspect_border(x, h - 1);
        }
    }
    for y in 1..h.saturating_sub(1) {
        inspect_border(0, y);
        if w > 1 {
            inspect_border(w - 1, y);
        }
    }
    let had_white_bg = border_total > 0 && border_white * 100 >= border_total * 55;
    let had_dark_bg = border_total > 0 && border_dark * 100 >= border_total * 55;

    // Classify overall chromaticity, dark ink, bright ink, and transparency.
    let mut opaque_cnt = 0usize;
    let mut transparent_cnt = 0usize;
    let mut color_cnt = 0usize;
    let mut dark_cnt = 0usize;
    let mut bright_cnt = 0usize;
    let mut opaque_luma_sum = 0.0f64;
    for p in work.pixels() {
        let [r, g, b, a] = p.0;
        if a < 32 {
            transparent_cnt += 1;
            continue;
        }
        opaque_cnt += 1;
        let (luma, chroma) = pixel_luma_chroma(r, g, b);
        opaque_luma_sum += luma as f64;
        if chroma >= 28.0 {
            color_cnt += 1;
        } else if luma < 92.0 {
            dark_cnt += 1;
        } else if luma > 185.0 {
            bright_cnt += 1;
        }
    }

    let is_monochrome = opaque_cnt > 0 && (color_cnt * 100) < (opaque_cnt * 8);
    let avg_luma = if opaque_cnt > 0 {
        (opaque_luma_sum / opaque_cnt as f64) as f32
    } else {
        128.0
    };

    if is_monochrome && had_white_bg && dark_cnt > 0 {
        // Dark monochrome mark on opaque white background (e.g. GitHub 32x32, Notion):
        // Luminance-to-alpha extracts the exact crisp core mark in `#EEEEF2` and makes both outer
        // white corners and interior white cutouts smoothly transparent.
        for p in work.pixels_mut() {
            let [r, g, b, a] = p.0;
            if a == 0 {
                continue;
            }
            let (luma, _) = pixel_luma_chroma(r, g, b);
            let ink = ((242.0 - luma) / (242.0 - 52.0)).clamp(0.0, 1.0);
            let out_a = ((a as f32) * ink).round().clamp(0.0, 255.0) as u8;
            if out_a == 0 {
                *p = image::Rgba([0, 0, 0, 0]);
            } else {
                *p = image::Rgba([238, 238, 242, out_a]);
            }
        }
    } else if is_monochrome && had_dark_bg && bright_cnt > 0 {
        // Bright monochrome mark on opaque black/charcoal square (e.g. GitHub apple-touch-icon,
        // Vercel, X): luminance-to-alpha strips the dark outer box AND dark interior cutouts cleanly.
        for p in work.pixels_mut() {
            let [r, g, b, a] = p.0;
            if a == 0 {
                continue;
            }
            let (luma, _) = pixel_luma_chroma(r, g, b);
            let ink = ((luma - 44.0) / (228.0 - 44.0)).clamp(0.0, 1.0);
            let out_a = ((a as f32) * ink).round().clamp(0.0, 255.0) as u8;
            if out_a == 0 {
                *p = image::Rgba([0, 0, 0, 0]);
            } else {
                *p = image::Rgba([238, 238, 242, out_a]);
            }
        }
    } else if is_monochrome && transparent_cnt * 8 > total_px && avg_luma < 68.0 {
        // Transparent dark monochrome mark (e.g. black SVG-exported PNG on transparent canvas):
        // Lift dark silhouette to crisp off-white `#EEEEF2` so it reads sharply on OLED dark.
        for p in work.pixels_mut() {
            let [r, g, b, a] = p.0;
            if a > 0 {
                let (luma, _) = pixel_luma_chroma(r, g, b);
                if luma < 140.0 {
                    *p = image::Rgba([238, 238, 242, a]);
                }
            }
        }
    } else if had_white_bg {
        // Colorful logo sitting on an opaque white square:
        // Strip ONLY border-connected outer white pixels via 4-way BFS so interior white features
        // (e.g. YouTube play triangle, white lettering inside colored badges) stay 100% intact.
        let mut visited = vec![false; total_px];
        let mut removed = vec![false; total_px];
        let mut queue = std::collections::VecDeque::<(u32, u32)>::new();
        let is_outer_white = |rgba: [u8; 4]| -> bool {
            if rgba[3] < 16 {
                return true;
            }
            let (luma, chroma) = pixel_luma_chroma(rgba[0], rgba[1], rgba[2]);
            luma > 220.0 && chroma < 24.0
        };

        let mut enqueue = |x: u32, y: u32, q: &mut std::collections::VecDeque<(u32, u32)>| {
            let idx = (y as usize) * (w as usize) + (x as usize);
            if !visited[idx] && is_outer_white(work.get_pixel(x, y).0) {
                visited[idx] = true;
                q.push_back((x, y));
            }
        };
        for x in 0..w {
            enqueue(x, 0, &mut queue);
            if h > 1 {
                enqueue(x, h - 1, &mut queue);
            }
        }
        for y in 1..h.saturating_sub(1) {
            enqueue(0, y, &mut queue);
            if w > 1 {
                enqueue(w - 1, y, &mut queue);
            }
        }

        while let Some((x, y)) = queue.pop_front() {
            let idx = (y as usize) * (w as usize) + (x as usize);
            removed[idx] = true;
            let neighbors = [
                x.checked_sub(1).map(|nx| (nx, y)),
                (x + 1 < w).then_some((x + 1, y)),
                y.checked_sub(1).map(|ny| (x, ny)),
                (y + 1 < h).then_some((x, y + 1)),
            ];
            for nb in neighbors.into_iter().flatten() {
                enqueue(nb.0, nb.1, &mut queue);
            }
        }
        drop(enqueue);

        for y in 0..h {
            for x in 0..w {
                if removed[(y as usize) * (w as usize) + (x as usize)] {
                    work.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                }
            }
        }

        // Soften 1-pixel anti-alias fringe touching the stripped white exterior.
        for y in 0..h {
            for x in 0..w {
                let idx = (y as usize) * (w as usize) + (x as usize);
                if removed[idx] {
                    continue;
                }
                let touches_removed = (x > 0 && removed[idx - 1])
                    || (x + 1 < w && removed[idx + 1])
                    || (y > 0 && removed[idx - w as usize])
                    || (y + 1 < h && removed[idx + w as usize]);
                if touches_removed {
                    let [r, g, b, a] = work.get_pixel(x, y).0;
                    let (luma, chroma) = pixel_luma_chroma(r, g, b);
                    if luma > 200.0 && chroma < 30.0 {
                        let fade = ((245.0 - luma) / 45.0).clamp(0.0, 1.0);
                        work.put_pixel(x, y, image::Rgba([r, g, b, ((a as f32) * fade) as u8]));
                    }
                }
            }
        }
    }

    // Stage 3: Tight auto-crop to visible non-transparent bounds so marks fill their frame cleanly.
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut has_visible = false;
    for y in 0..h {
        for x in 0..w {
            if work.get_pixel(x, y).0[3] > 14 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                has_visible = true;
            }
        }
    }
    let cropped: image::RgbaImage = if has_visible {
        let cw = max_x - min_x + 1;
        let ch = max_y - min_y + 1;
        image::imageops::crop_imm(&work, min_x, min_y, cw, ch).to_image()
    } else {
        work
    };

    let (cw, ch) = cropped.dimensions();
    let pad = (target_px / 18).max(2).min(target_px / 6);
    let inner_px = target_px.saturating_sub(pad * 2).max(1);
    let scale = inner_px as f32 / cw.max(ch) as f32;
    let nw = ((cw as f32 * scale).round() as u32).clamp(1, inner_px);
    let nh = ((ch as f32 * scale).round() as u32).clamp(1, inner_px);
    let resized = image::imageops::resize(
        &cropped,
        nw,
        nh,
        image::imageops::FilterType::Lanczos3,
    );

    let mut canvas = vec![0u8; (target_px * target_px * 4) as usize];
    let ox = (target_px - nw) / 2;
    let oy = (target_px - nh) / 2;
    for y in 0..nh {
        let src_row = (y * nw * 4) as usize;
        let dst_row = (((oy + y) * target_px + ox) * 4) as usize;
        let len = (nw * 4) as usize;
        canvas[dst_row..dst_row + len].copy_from_slice(&resized.as_raw()[src_row..src_row + len]);
    }

    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut cnt = 0u64;
    for px in canvas.chunks_exact(4) {
        if px[3] > 32 {
            r_sum += px[0] as u64;
            g_sum += px[1] as u64;
            b_sum += px[2] as u64;
            cnt += 1;
        }
    }
    let dominant_rgb = if cnt > 0 {
        [(r_sum / cnt) as u8, (g_sum / cnt) as u8, (b_sum / cnt) as u8]
    } else {
        [0x84, 0x84, 0x8E]
    };

    Some(NativeBitmap {
        width: target_px,
        height: target_px,
        rgba: canvas,
        dominant_rgb,
    })
}

fn load_image_as_square_bitmap(path: &Path, target_px: u32) -> Option<NativeBitmap> {
    // Always guess format from magic bytes (never fail on `.tmp` or extensionless cached files!).
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let rgba_src = img.to_rgba8();
    process_logo_rgba(&rgba_src, target_px)
}

pub(crate) fn extract_url_host(url: &str) -> Option<String> {
    let stripped = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))
        .unwrap_or(url.trim());
    let host_port = stripped.split(['/', '?', '#']).next()?;
    let host = host_port.split(':').next()?.trim().to_ascii_lowercase();
    if host.len() < 3 || !host.contains('.') {
        return None;
    }
    Some(host)
}

fn favicon_cache_path(host: &str) -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let safe: String = host
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    Some(PathBuf::from(local).join("Zly").join("favicons").join(format!("{safe}_v3.png")))
}

fn decode_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    Some((img.width(), img.height()))
}

fn download_url_to_path(url: &str, dest: &Path, max_secs: &str) -> bool {
    std::process::Command::new("curl.exe")
        .args([
            "-fsSL",
            "--max-time",
            max_secs,
            "-A",
            "Mozilla/5.0",
            "-o",
            &dest.to_string_lossy(),
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
        && dest.is_file()
}

fn fetch_and_cache_favicon(host: &str) -> Option<NativeBitmap> {
    let cache_path = favicon_cache_path(host)?;
    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp_path = cache_path.with_extension("tmp");
    let hi_tmp_path = cache_path.with_extension("hi.tmp");

    // 1. Fetch from Google s2/favicons first (fast global CDN, returns 128px for most domains).
    let s2_url = format!("https://www.google.com/s2/favicons?domain={host}&sz=128");
    if download_url_to_path(&s2_url, &tmp_path, "4") {
        let dims = decode_image_dimensions(&tmp_path);
        // 1b. If Google only returned a low-res icon (< 64px, e.g. github.com 32x32),
        //     opportunistically upgrade to crisp Retina `/apple-touch-icon.png`!
        let mut best_path = tmp_path.clone();
        if dims.is_some_and(|(w, h)| w.max(h) < 64) {
            let apple_url = format!("https://{host}/apple-touch-icon.png");
            if download_url_to_path(&apple_url, &hi_tmp_path, "2")
                && decode_image_dimensions(&hi_tmp_path).is_some_and(|(w, h)| w.max(h) >= 64)
            {
                let _ = std::fs::remove_file(&tmp_path);
                best_path = hi_tmp_path.clone();
            } else {
                let _ = std::fs::remove_file(&hi_tmp_path);
            }
        }
        if let Some(bmp) = load_image_as_square_bitmap(&best_path, 128) {
            // Persist the already-refined transparent RGBA PNG so future startups load in <0.3ms!
            if let Some(img) = image::RgbaImage::from_raw(bmp.width, bmp.height, bmp.rgba.clone()) {
                let _ = img.save(&cache_path);
            } else {
                let _ = std::fs::rename(&best_path, &cache_path);
            }
            let _ = std::fs::remove_file(&best_path);
            return Some(bmp);
        }
        let _ = std::fs::remove_file(&best_path);
    }

    // 2. Fallback: direct `/favicon.ico` decoded via image crate or Win32 Shell extractor.
    let ico_url = format!("https://{host}/favicon.ico");
    if download_url_to_path(&ico_url, &tmp_path, "4") {
        if let Some(bmp) = load_image_as_square_bitmap(&tmp_path, 128) {
            if let Some(img) = image::RgbaImage::from_raw(bmp.width, bmp.height, bmp.rgba.clone()) {
                let _ = img.save(&cache_path);
            }
            let _ = std::fs::remove_file(&tmp_path);
            return Some(bmp);
        }
        let ico_tmp = cache_path.with_extension("ico");
        if std::fs::rename(&tmp_path, &ico_tmp).is_ok() {
            let raw_bmp = Win32Platform::extract_shell_bitmap(&ico_tmp, 128, false);
            let _ = std::fs::remove_file(&ico_tmp);
            if let Some(b) = raw_bmp {
                let refined = image::RgbaImage::from_raw(b.width, b.height, b.rgba.clone())
                    .and_then(|img| process_logo_rgba(&img, 128))
                    .unwrap_or(b);
                if let Some(img) =
                    image::RgbaImage::from_raw(refined.width, refined.height, refined.rgba.clone())
                {
                    let _ = img.save(&cache_path);
                }
                return Some(refined);
            }
        }
    }
    let _ = std::fs::remove_file(&tmp_path);
    let _ = std::fs::remove_file(&hi_tmp_path);
    None
}

fn resolve_bare_command_path(cmd: &str) -> Option<PathBuf> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut candidates = vec![trimmed.to_owned()];
    if !trimmed.contains('.') {
        candidates.push(format!("{trimmed}.exe"));
        candidates.push(format!("{trimmed}.cmd"));
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(win) = std::env::var("WINDIR") {
        search_dirs.push(PathBuf::from(&win).join("System32"));
        search_dirs.push(PathBuf::from(&win));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        search_dirs.push(PathBuf::from(&local).join(r"Microsoft\WindowsApps"));
        search_dirs.push(PathBuf::from(&local).join(r"Programs\Microsoft VS Code\bin"));
        search_dirs.push(PathBuf::from(&local).join(r"Programs\Microsoft VS Code"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        search_dirs.push(PathBuf::from(&pf).join(r"Google\Chrome\Application"));
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            search_dirs.push(dir);
        }
    }

    for dir in search_dirs {
        for cand in &candidates {
            let full = dir.join(cand);
            if full.is_file() {
                // Prefer actual `.exe` over `.cmd` shim when `code.cmd` is in `VS Code\bin`
                if full.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd"))
                    && let Some(parent) = full.parent().and_then(|p| p.parent())
                {
                    let exe_up = parent.join("Code.exe");
                    if exe_up.is_file() {
                        return Some(exe_up);
                    }
                }
                return Some(full);
            }
        }
    }
    None
}

fn resolve_windowsapps_aumid(alias_stem: &str) -> Option<String> {
    let lower = alias_stem.to_ascii_lowercase();
    let query = match lower.as_str() {
        "wt" => "Windows Terminal",
        "notepad" => "Notepad",
        "calc" => "Calculator",
        "mspaint" => "Paint",
        "snippingtool" => "Snipping Tool",
        other => other,
    };
    Win32Shell::resolve_app_icon_key(query).or_else(|| {
        if lower == "wt" {
            Some("shell:AppsFolder\\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".to_owned())
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px_at(bmp: &NativeBitmap, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * bmp.width + x) * 4) as usize;
        [bmp.rgba[i], bmp.rgba[i + 1], bmp.rgba[i + 2], bmp.rgba[i + 3]]
    }

    #[test]
    fn dark_monochrome_ring_on_white_strips_outer_and_inner_white() {
        // Simulates GitHub 32x32 favicon: opaque white square + dark circle ring + white inner cutout.
        let mut img = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        for y in 0..64i32 {
            for x in 0..64i32 {
                let dx = x - 32;
                let dy = y - 32;
                let r2 = dx * dx + dy * dy;
                if (12 * 12..=24 * 24).contains(&r2) {
                    img.put_pixel(x as u32, y as u32, image::Rgba([36, 41, 47, 255]));
                }
            }
        }
        let bmp = process_logo_rgba(&img, 128).expect("processed bitmap");
        // Corner must be 100% transparent (white square eliminated)
        assert_eq!(px_at(&bmp, 2, 2)[3], 0);
        // Center cutout must be 100% transparent (Zly dark theme shows through)
        assert_eq!(px_at(&bmp, 64, 64)[3], 0);
        // Ring body must be crisp bright off-white `#EEEEF2`
        let ring = px_at(&bmp, 64, 24);
        assert!(ring[3] > 230, "ring alpha should be opaque, got {:?}", ring);
        assert!(ring[0] > 220 && ring[1] > 220 && ring[2] > 220);
    }

    #[test]
    fn bright_monochrome_mark_on_dark_square_strips_outer_and_inner_dark() {
        // Simulates GitHub apple-touch-icon / Vercel / X: dark square + bright ring + dark center.
        let mut img = image::RgbaImage::from_pixel(64, 64, image::Rgba([35, 31, 32, 255]));
        for y in 0..64i32 {
            for x in 0..64i32 {
                let dx = x - 32;
                let dy = y - 32;
                let r2 = dx * dx + dy * dy;
                if (12 * 12..=24 * 24).contains(&r2) {
                    img.put_pixel(x as u32, y as u32, image::Rgba([255, 255, 255, 255]));
                }
            }
        }
        let bmp = process_logo_rgba(&img, 128).expect("processed bitmap");
        assert_eq!(px_at(&bmp, 2, 2)[3], 0);
        assert_eq!(px_at(&bmp, 64, 64)[3], 0);
        let ring = px_at(&bmp, 64, 24);
        assert!(ring[3] > 230, "ring alpha should be opaque, got {:?}", ring);
        assert!(ring[0] > 220 && ring[1] > 220 && ring[2] > 220);
    }

    #[test]
    fn colorful_logo_on_white_strips_outer_white_but_keeps_color_and_inner_white() {
        // Simulates YouTube-like red badge on opaque white square with an enclosed white center.
        let mut img = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        for y in 12..52u32 {
            for x in 10..54u32 {
                img.put_pixel(x, y, image::Rgba([230, 30, 30, 255]));
            }
        }
        for y in 26..38u32 {
            for x in 26..38u32 {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let bmp = process_logo_rgba(&img, 128).expect("processed bitmap");
        // Outer white corners stripped
        assert_eq!(px_at(&bmp, 2, 2)[3], 0);
        // Red body preserved
        let red = px_at(&bmp, 30, 64);
        assert!(red[3] > 230 && red[0] > 200 && red[1] < 60 && red[2] < 60, "got {:?}", red);
        // Enclosed white play-icon center preserved!
        let inner = px_at(&bmp, 64, 64);
        assert!(inner[3] > 230 && inner[0] > 235 && inner[1] > 235 && inner[2] > 235, "got {:?}", inner);
    }
}
