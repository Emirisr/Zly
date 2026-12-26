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

fn load_image_as_square_bitmap(path: &Path, target_px: u32) -> Option<NativeBitmap> {
    // Always guess format from magic bytes (never fail on `.tmp` or extensionless cached files!).
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let rgba_src = img.to_rgba8();
    let (w, h) = rgba_src.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (target_px as f32 / w.max(h) as f32).min(4.0);
    let nw = ((w as f32 * scale).round() as u32).clamp(1, target_px);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, target_px);
    let resized = image::imageops::resize(
        &rgba_src,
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
    let mut transparent_cnt = 0u64;
    for px in canvas.chunks_exact(4) {
        if px[3] > 32 {
            r_sum += px[0] as u64;
            g_sum += px[1] as u64;
            b_sum += px[2] as u64;
            cnt += 1;
        } else {
            transparent_cnt += 1;
        }
    }
    // If a transparent favicon/logo is pure black (e.g. GitHub / Vercel / Apple / Notion),
    // gently invert dark monochrome marks to crisp off-white `#ECECF0` so they stay legible on OLED dark!
    if cnt > 0 && transparent_cnt > (target_px as u64 * target_px as u64) / 8 {
        let avg_r = (r_sum / cnt) as f32;
        let avg_g = (g_sum / cnt) as f32;
        let avg_b = (b_sum / cnt) as f32;
        let avg_luma = 0.2126 * avg_r + 0.7152 * avg_g + 0.0722 * avg_b;
        let chroma = avg_r.max(avg_g).max(avg_b) - avg_r.min(avg_g).min(avg_b);
        if avg_luma < 42.0 && chroma < 24.0 {
            for px in canvas.chunks_exact_mut(4) {
                if px[3] > 0 {
                    px[0] = (238u16.saturating_sub(px[0] as u16)) as u8;
                    px[1] = (238u16.saturating_sub(px[1] as u16)) as u8;
                    px[2] = (242u16.saturating_sub(px[2] as u16)) as u8;
                }
            }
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
    Some(PathBuf::from(local).join("Zly").join("favicons").join(format!("{safe}_v2.png")))
}

fn fetch_and_cache_favicon(host: &str) -> Option<NativeBitmap> {
    let cache_path = favicon_cache_path(host)?;
    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp_path = cache_path.with_extension("tmp");
    let favicon_urls = [
        format!("https://www.google.com/s2/favicons?domain={host}&sz=128"),
        format!("https://{host}/favicon.ico"),
    ];
    for fetch_url in &favicon_urls {
        let status = std::process::Command::new("curl.exe")
            .args([
                "-fsSL",
                "--max-time",
                "4",
                "-A",
                "Mozilla/5.0",
                "-o",
                &tmp_path.to_string_lossy(),
                fetch_url,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if status.is_ok_and(|s| s.success()) && tmp_path.is_file() {
            if let Some(bmp) = load_image_as_square_bitmap(&tmp_path, 128) {
                let _ = std::fs::rename(&tmp_path, &cache_path);
                return Some(bmp);
            }
            // Fallback for `.ico` files via Windows Shell extractor!
            let ico_tmp = cache_path.with_extension("ico");
            if std::fs::rename(&tmp_path, &ico_tmp).is_ok() {
                let bmp = Win32Platform::extract_shell_bitmap(&ico_tmp, 128, false);
                let _ = std::fs::remove_file(&ico_tmp);
                if let Some(b) = bmp {
                    // Persist decoded RGBA as PNG so future startups load in <0.3ms!
                    if let Some(img) = image::RgbaImage::from_raw(b.width, b.height, b.rgba.clone()) {
                        let _ = img.save(&cache_path);
                    }
                    return Some(b);
                }
            }
        }
        let _ = std::fs::remove_file(&tmp_path);
    }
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
