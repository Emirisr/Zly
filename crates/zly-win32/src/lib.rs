//! Official, zero-injection, Ring-3 Windows 11 backend implementing `zly-pal`,
//! plus native Shell icon/thumbnail extraction (`IShellItemImageFactory`),
//! real Windows 11 Acrylic/DirectComposition glass backdrop, and native Clipboard.
//!
//! Safety guarantees:
//! - ZERO kernel drivers (BSOD impossible)
//! - ZERO DLL injection into `explorer.exe`, `dwm.exe`, or games (0% anti-cheat risk)
//! - ZERO registry `Winlogon\Shell` or system file mutations

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub mod extras;
pub mod hotkeys;
pub mod recorder;
pub mod shell;
pub mod telemetry;
pub use extras::{
    AudioAppSession, AudioOutputDevice, BluetoothDeviceInfo, NetworkSnapshot, SystemHealthMetrics,
    SystemHealthSampler, WifiNetworkInfo, Win32Extras,
};
pub use hotkeys::{ChordHookEvent, GlobalChordEngine, HotkeyActionId, HotkeyBinding, KeyChord};
pub use recorder::ScreenRecorder;
pub use shell::{
    CapturedNotification, DesktopHitTarget, DesktopRightClickHook, GlobalHotkeyHandle,
    GlobalMinimizeHook, MonitorMetrics, RunningAppInfo, SystemStatus, Win32Shell, WindowSnapMode,
    WpnNotificationWatcher,
};
pub use telemetry::{
    ClipboardEntry, ClipboardHistory, DiskSpaceInfo, FpsMonitor, FpsTelemetry, GpuTelemetry,
    NvmlSampler, PickedColor, PingMonitor, PingTelemetry, local_ipv4_address,
    pick_color_under_cursor, sample_system_disk,
};

use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CLOAK, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, GetObjectW,
    HALFTONE, HBITMAP, HDC, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, ReleaseDC,
    SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
};
use windows::Win32::Storage::FileSystem::GetLogicalDrives;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, GetForegroundWindow, GetWindowRect, SPI_GETDESKWALLPAPER, SW_HIDE,
    SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowDisplayAffinity, SetWindowPos,
    ShowWindow, SystemParametersInfoW, WDA_EXCLUDEFROMCAPTURE,
};
use windows::core::{BOOL, Interface, PCWSTR, w};
use zly_pal::{
    BackdropKind, CompositorBackdrop, ContextMenuBackend, FsIndexBackend, InputGestureBackend,
    NativeWindowId, RectPx, SystemTrayBackend, WindowBackend,
};

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Decoded RGBA bitmap returned from Windows Shell (`IShellItemImageFactory`).
#[derive(Debug, Clone)]
pub struct NativeBitmap {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8 pixels (top-to-bottom).
    pub rgba: Vec<u8>,
    /// Dominant non-transparent accent tint `[r, g, b]` for tinted squircle tiles.
    pub dominant_rgb: [u8; 3],
}

/// Keeps the Windows 11 DirectComposition device, HWND target, and root visual alive
/// so `wgpu` DX12 can render true per-pixel alpha over live Windows 11 Acrylic glass!
pub struct DirectCompositionHost {
    device: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
}

impl DirectCompositionHost {
    pub fn attach_to_hwnd(hwnd_raw: isize) -> Result<Self, String> {
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let device: IDCompositionDevice = DCompositionCreateDevice(None)
                .map_err(|e| format!("DCompositionCreateDevice: {e}"))?;
            let target = device
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| format!("CreateTargetForHwnd: {e}"))?;
            let visual = device
                .CreateVisual()
                .map_err(|e| format!("CreateVisual: {e}"))?;
            target
                .SetRoot(&visual)
                .map_err(|e| format!("SetRoot: {e}"))?;
            device.Commit().map_err(|e| format!("Commit: {e}"))?;
            Ok(Self {
                device,
                _target: target,
                visual,
            })
        }
    }

    /// Raw `IDCompositionVisual*` pointer for `wgpu::SurfaceTargetUnsafe::CompositionVisual`.
    pub fn visual_raw(&self) -> *mut core::ffi::c_void {
        self.visual.as_raw()
    }

    /// Commits visual tree updates (call after swapchain creation/reconfiguration).
    pub fn commit(&self) {
        unsafe {
            let _ = self.device.Commit();
        }
    }
}

/// Official Windows 11 platform implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct Win32Platform;

impl Win32Platform {
    /// Enables genuine Windows 11 live Acrylic frosted glass backdrop compatible with
    /// `wgpu` DX12 DirectComposition (`DxgiFromVisual`) per-pixel transparency!
    pub fn configure_liquid_glass_window(hwnd_raw: isize, enable_dwm_acrylic: bool) {
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            // 1. Dark mode frame semantics
            let dark: BOOL = BOOL(1);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );

            // 2. Disable Windows 11's native outer rectangular border/frame on our DirectComposition
            //    window so our SDF shader renders crisp macOS squircle corners with ZERO hollow box
            //    artifact during Genie minimize or open/close spring scale animations!
            let corner_pref = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_pref as *const _ as *const _,
                std::mem::size_of_val(&corner_pref) as u32,
            );
            // DWMWA_COLOR_NONE = 0xFFFFFFFE -> removes Windows 11's thin outer HWND border completely
            let no_border: u32 = 0xFFFF_FFFE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &no_border as *const _ as *const _,
                std::mem::size_of_val(&no_border) as u32,
            );

            // 3. Extend DWM glass frame only when Acrylic is active; reset to 0 for pure matte carbon
            let margins = if enable_dwm_acrylic {
                MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                }
            } else {
                MARGINS {
                    cxLeftWidth: 0,
                    cxRightWidth: 0,
                    cyTopHeight: 0,
                    cyBottomHeight: 0,
                }
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

            // 4. Request Windows 11 native Acrylic transient backdrop for real live desktop blur
            let backdrop = if enable_dwm_acrylic {
                DWMSBT_TRANSIENTWINDOW
            } else {
                DWMSBT_NONE
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                std::mem::size_of_val(&backdrop) as u32,
            );
        }
    }

    /// Initializes COM on the calling worker thread (safe to call repeatedly).
    pub fn init_com_thread() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }

    /// Extracts the real native Windows Shell icon or thumbnail for any file, folder,
    /// `.lnk` shortcut, `.exe`, image, video, or PDF as a crisp RGBA8 `NativeBitmap`.
    ///
    /// Runs completely in user mode via Microsoft's official `IShellItemImageFactory`.
    pub fn extract_shell_bitmap(
        path: &Path,
        size_px: u32,
        prefer_thumbnail: bool,
    ) -> Option<NativeBitmap> {
        let is_shell_app = path
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with("shell:appsfolder\\");
        let wide = to_wide_null(path.as_os_str());
        unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;

            let size = SIZE {
                cx: size_px as i32,
                cy: size_px as i32,
            };

            let hbmp: HBITMAP = if prefer_thumbnail {
                factory
                    .GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK | SIIGBF_RESIZETOFIT)
                    .or_else(|_| factory.GetImage(size, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK))
                    .ok()?
            } else if is_shell_app {
                // Packaged MSIX/UWP apps (WhatsApp, Snipping Tool, Photos, Terminal, etc.):
                // query high-res unplated AppList logo via `shell:AppsFolder\<AUMID>`!
                factory
                    .GetImage(size, SIIGBF_BIGGERSIZEOK | SIIGBF_RESIZETOFIT)
                    .or_else(|_| {
                        factory.GetImage(
                            size,
                            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK | SIIGBF_RESIZETOFIT,
                        )
                    })
                    .ok()?
            } else {
                factory
                    .GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK | SIIGBF_RESIZETOFIT)
                    .or_else(|_| factory.GetImage(size, SIIGBF_RESIZETOFIT))
                    .ok()?
            };

            let mut result = hbitmap_to_rgba(hbmp);
            let _ = DeleteObject(hbmp.into());
            if !prefer_thumbnail
                && let Some(ref mut bmp) = result
            {
                normalize_icon_visual_bounds(bmp);
            }
            result
        }
    }

    /// Copies UTF-8 text to the Windows clipboard natively (`CF_UNICODETEXT`).
    pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
        const CF_UNICODETEXT: u32 = 13;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        unsafe {
            OpenClipboard(None).map_err(|e| format!("OpenClipboard: {e}"))?;
            let _ = EmptyClipboard();
            let hmem: HGLOBAL = match GlobalAlloc(GMEM_MOVEABLE, bytes) {
                Ok(h) => h,
                Err(e) => {
                    let _ = CloseClipboard();
                    return Err(format!("GlobalAlloc: {e}"));
                }
            };
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                let _ = CloseClipboard();
                return Err("GlobalLock returned null".into());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            let res = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0)));
            let _ = CloseClipboard();
            res.map(|_| ()).map_err(|e| format!("SetClipboardData: {e}"))
        }
    }

    /// Returns the live OS cursor position in physical screen coordinates (for 144Hz non-modal dragging).
    pub fn cursor_screen_pos() -> Option<(i32, i32)> {
        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt).ok()? };
        Some((pt.x, pt.y))
    }

    /// Returns true while the physical left mouse button is currently held down.
    pub fn is_left_mouse_down() -> bool {
        unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
    }

    /// Synchronously cloaks and hides an HWND in DWM before DirectComposition/swapchain teardown
    /// so Windows NEVER paints a 1-frame white `COLOR_WINDOW` flash when closing or hiding!
    pub fn hide_window_instantly(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let cloak: BOOL = BOOL(1);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                &cloak as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }

    /// Uncloaks an HWND when making it visible again (paired with `hide_window_instantly`).
    pub fn uncloak_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let cloak: BOOL = BOOL(0);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                &cloak as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
    }

    /// Excludes Zly's own HWND from screen capture while keeping it 100% visible on screen!
    /// This allows Zly to capture EXACTLY what is behind it (Roblox, Antigravity, Chrome,
    /// or desktop wallpaper) with ZERO infinite-mirror feedback loop.
    pub fn exclude_from_capture(hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok() }
    }

    /// Reads the current user's live Windows 11 desktop wallpaper path with ZERO Admin privileges.
    pub fn desktop_wallpaper_path() -> Option<PathBuf> {
        let mut buf = [0u16; 1024];
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                buf.len() as u32,
                Some(buf.as_mut_ptr() as *mut _),
                Default::default(),
            )
        };
        if ok.is_ok() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            if end > 0 {
                let p = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
                if p.exists() {
                    return Some(p);
                }
            }
        }
        // Fallback: Windows cached transcoded wallpaper
        if let Ok(appdata) = std::env::var("APPDATA") {
            let fallback = PathBuf::from(appdata)
                .join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
            if fallback.exists() {
                return Some(fallback);
            }
        }
        None
    }

    /// Lists mounted drive roots (`C:\`, `D:\`, ...) cleanly.
    pub fn list_drives() -> Vec<PathBuf> {
        let mask = unsafe { GetLogicalDrives() };
        let mut drives = Vec::new();
        for bit in 0..26u32 {
            if (mask & (1 << bit)) != 0 {
                let letter = (b'A' + bit as u8) as char;
                let p = PathBuf::from(format!("{letter}:\\"));
                if p.exists() {
                    drives.push(p);
                }
            }
        }
        drives
    }

    /// Safe recovery routine: ensures native Windows taskbar is visible on exit/panic.
    pub fn restore_native_taskbar() {
        unsafe {
            if let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null())
                && !tray.is_invalid()
            {
                let _ = ShowWindow(tray, SW_SHOW);
            }
        }
    }
}

unsafe fn hbitmap_to_rgba(hbmp: HBITMAP) -> Option<NativeBitmap> {
    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            hbmp.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut _),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }

    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut buf = vec![0u8; (w * h * 4) as usize];
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        return None;
    }
    let lines = unsafe {
        GetDIBits(
            hdc,
            hbmp,
            0,
            h,
            Some(buf.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };
    let _ = unsafe { DeleteDC(hdc) };
    if lines == 0 {
        return None;
    }

    // Convert BGRA -> straight RGBA cleanly (IShellItemImageFactory returns premultiplied or straight
    // 32bpp DIBs; detect premultiplication and un-premultiply so semi-transparent icon edges NEVER
    // suffer double-darkened black halos!), and compute dominant brand color.
    let mut any_alpha = false;
    let mut is_premultiplied = true;
    for px in buf.chunks_exact(4) {
        let a = px[3];
        if a > 0 {
            any_alpha = true;
            if a < 255 && (px[0] > a || px[1] > a || px[2] > a) {
                is_premultiplied = false;
            }
        }
    }

    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut weight_sum = 0u64;

    for px in buf.chunks_exact_mut(4) {
        let mut b = px[0];
        let mut g = px[1];
        let mut r = px[2];
        let a = if any_alpha { px[3] } else { 255 };

        if is_premultiplied && a > 0 && a < 255 {
            let af = 255.0 / a as f32;
            r = (r as f32 * af).round().min(255.0) as u8;
            g = (g as f32 * af).round().min(255.0) as u8;
            b = (b as f32 * af).round().min(255.0) as u8;
        }
        px[0] = r;
        px[1] = g;
        px[2] = b;
        px[3] = a;

        if a > 80 {
            let max_c = r.max(g).max(b) as u64;
            let min_c = r.min(g).min(b) as u64;
            let sat_w = 1 + (max_c - min_c) / 16;
            r_sum += r as u64 * sat_w;
            g_sum += g as u64 * sat_w;
            b_sum += b as u64 * sat_w;
            weight_sum += sat_w;
        }
    }

    let dominant_rgb = if weight_sum > 0 {
        [
            (r_sum / weight_sum) as u8,
            (g_sum / weight_sum) as u8,
            (b_sum / weight_sum) as u8,
        ]
    } else {
        [36, 36, 44]
    };

    Some(NativeBitmap {
        width: w,
        height: h,
        rgba: buf,
        dominant_rgb,
    })
}

/// Auto-trims oversized transparent margins on Windows Shell / UWP / Win32 app icons (e.g. Snipping Tool,
/// Notepad, Terminal) and centers the tight visual icon uniformly at 90% optical fill so EVERY pinned
/// AND unpinned running app in the Dock shares the EXACT same visual size and horizontal baseline!
fn normalize_icon_visual_bounds(bmp: &mut NativeBitmap) {
    let w = bmp.width as usize;
    let h = bmp.height as usize;
    if w < 16 || h < 16 || bmp.rgba.len() < w * h * 4 {
        return;
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..w {
            if bmp.rgba[row + x * 4 + 3] > 20 {
                if x < min_x { min_x = x; }
                if x > max_x { max_x = x; }
                if y < min_y { min_y = y; }
                if y > max_y { max_y = y; }
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return;
    }
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    let content_span = bw.max(bh) as f32;
    let canvas_span = w.max(h) as f32;
    let fill_ratio = content_span / canvas_span;
    let cx_off = (((min_x + max_x) as f32 * 0.5) - (w as f32 * 0.5)).abs() / canvas_span;
    let cy_off = (((min_y + max_y) as f32 * 0.5) - (h as f32 * 0.5)).abs() / canvas_span;

    // Only normalize if the icon is visibly undersized (<85% fill) or off-center (>4% drift)
    if fill_ratio >= 0.85 && cx_off <= 0.04 && cy_off <= 0.04 {
        return;
    }

    let out_sz = w.max(h);
    let target_span = (out_sz as f32 * 0.90).max(8.0);
    let scale = target_span / content_span.max(1.0);
    let dst_w = (bw as f32 * scale).round().clamp(1.0, out_sz as f32);
    let dst_h = (bh as f32 * scale).round().clamp(1.0, out_sz as f32);
    let off_x = ((out_sz as f32 - dst_w) * 0.5).floor();
    let off_y = ((out_sz as f32 - dst_h) * 0.5).floor();

    let mut out = vec![0u8; out_sz * out_sz * 4];
    for dy in 0..out_sz {
        let ny = (dy as f32 - off_y) / dst_h;
        if !(0.0..1.0).contains(&ny) {
            continue;
        }
        let sy = min_y as f32 + ny * (bh as f32 - 1.0).max(0.0);
        let y0 = (sy.floor() as usize).min(h - 1);
        let y1 = (y0 + 1).min(h - 1);
        let fy = sy - y0 as f32;
        for dx in 0..out_sz {
            let nx = (dx as f32 - off_x) / dst_w;
            if !(0.0..1.0).contains(&nx) {
                continue;
            }
            let sx = min_x as f32 + nx * (bw as f32 - 1.0).max(0.0);
            let x0 = (sx.floor() as usize).min(w - 1);
            let x1 = (x0 + 1).min(w - 1);
            let fx = sx - x0 as f32;

            let i00 = (y0 * w + x0) * 4;
            let i10 = (y0 * w + x1) * 4;
            let i01 = (y1 * w + x0) * 4;
            let i11 = (y1 * w + x1) * 4;
            let dst = (dy * out_sz + dx) * 4;
            for c in 0..4 {
                let top = bmp.rgba[i00 + c] as f32 * (1.0 - fx) + bmp.rgba[i10 + c] as f32 * fx;
                let bot = bmp.rgba[i01 + c] as f32 * (1.0 - fx) + bmp.rgba[i11 + c] as f32 * fx;
                out[dst + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    bmp.width = out_sz as u32;
    bmp.height = out_sz as u32;
    bmp.rgba = out;
}

impl WindowBackend for Win32Platform {
    fn is_fullscreen_3d_active(&self) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_invalid() {
                return false;
            }
            let mut wr = RECT::default();
            if GetWindowRect(fg, &mut wr).is_err() {
                return false;
            }
            let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return false;
            }
            let mr = mi.rcMonitor;
            wr.left <= mr.left
                && wr.top <= mr.top
                && wr.right >= mr.right
                && wr.bottom >= mr.bottom
        }
    }

    fn cloak_window(&self, id: NativeWindowId, cloak: bool) -> Result<(), String> {
        let hwnd = HWND(id.0 as *mut _);
        let val: BOOL = BOOL(if cloak { 1 } else { 0 });
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                &val as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            )
            .map_err(|e| format!("DWMWA_CLOAK failed: {e}"))
        }
    }

    fn set_window_rect(&self, id: NativeWindowId, rect: RectPx) -> Result<(), String> {
        let hwnd = HWND(id.0 as *mut _);
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                rect.x,
                rect.y,
                rect.width as i32,
                rect.height as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .map_err(|e| format!("SetWindowPos failed: {e}"))
        }
    }
}

impl FsIndexBackend for Win32Platform {
    fn default_user_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(&profile);
            let user_start = base.join(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs");
            if user_start.exists() {
                roots.push(user_start);
            }
        }
        if let Ok(prog_data) = std::env::var("ProgramData") {
            let sys_start = PathBuf::from(prog_data).join(r"Microsoft\Windows\Start Menu\Programs");
            if sys_start.exists() {
                roots.push(sys_start);
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(&profile);
            for sub in [
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Music",
                "Videos",
            ] {
                let p = base.join(sub);
                if p.exists() {
                    roots.push(p);
                }
            }
        }
        let dev = PathBuf::from(r"C:\antigravityKod");
        if dev.exists() {
            roots.push(dev);
        }
        roots
    }

    fn open_path(&self, path: &Path) -> Result<(), String> {
        let wide = to_wide_null(path.as_os_str());
        let res = unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res.0 as isize) <= 32 {
            Err(format!("ShellExecuteW failed with code {}", res.0 as isize))
        } else {
            Ok(())
        }
    }

    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), String> {
        let arg = format!("/select,\"{}\"", path.display());
        let wide_arg = to_wide_null(OsStr::new(&arg));
        let res = unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(
                None,
                w!("open"),
                w!("explorer.exe"),
                PCWSTR(wide_arg.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res.0 as isize) <= 32 {
            Err(format!("Explorer reveal failed with code {}", res.0 as isize))
        } else {
            Ok(())
        }
    }
}

impl CompositorBackdrop for Win32Platform {
    fn apply_backdrop(&self, id: NativeWindowId, kind: BackdropKind) -> Result<(), String> {
        let hwnd = HWND(id.0 as *mut _);
        let val = match kind {
            BackdropKind::None => DWMSBT_NONE,
            BackdropKind::AcrylicGlass => DWMSBT_TRANSIENTWINDOW,
            BackdropKind::Mica => DWMSBT_MAINWINDOW,
        };
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &val as *const _ as *const _,
                std::mem::size_of_val(&val) as u32,
            )
            .map_err(|e| format!("backdrop failed: {e}"))
        }
    }
}

impl ContextMenuBackend for Win32Platform {
    fn is_shell_extension_registered(&self) -> bool {
        false
    }
}

impl InputGestureBackend for Win32Platform {
    fn supports_precision_gestures(&self) -> bool {
        true
    }
}

impl SystemTrayBackend for Win32Platform {
    fn active_tray_item_count(&self) -> usize {
        0
    }
}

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

/// RAII safety guard guaranteeing native Windows restoration if the process exits or panics.
pub struct SafeRecoveryGuard {
    restore_taskbar: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_autohide: std::sync::Arc<std::sync::atomic::AtomicBool>,
    autohide_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_win_arranging: std::sync::Arc<std::sync::atomic::AtomicBool>,
    win_arranging_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_toasts_enabled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    toasts_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    orig_min_animate: std::sync::Arc<std::sync::atomic::AtomicBool>,
    min_animate_saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
    appbar_hwnd: std::sync::Arc<std::sync::atomic::AtomicIsize>,
    bottom_appbar_hwnd: std::sync::Arc<std::sync::atomic::AtomicIsize>,
    orig_work_area: std::sync::Arc<std::sync::Mutex<Option<[i32; 4]>>>,
}

impl SafeRecoveryGuard {
    pub fn new(restore_taskbar: bool) -> Self {
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(restore_taskbar));
        let orig_ah = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ah_saved = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let orig_wa_snap = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let wa_snap_saved = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let orig_toasts = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let toasts_sv = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let orig_min_anim = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let min_anim_sv = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ab_hwnd = std::sync::Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let bot_ab_hwnd = std::sync::Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let orig_wa: std::sync::Arc<std::sync::Mutex<Option<[i32; 4]>>> =
            std::sync::Arc::new(std::sync::Mutex::new(None));
        let panic_flag = std::sync::Arc::clone(&flag);
        let panic_ah = std::sync::Arc::clone(&orig_ah);
        let panic_ah_saved = std::sync::Arc::clone(&ah_saved);
        let panic_snap = std::sync::Arc::clone(&orig_wa_snap);
        let panic_snap_saved = std::sync::Arc::clone(&wa_snap_saved);
        let panic_toasts = std::sync::Arc::clone(&orig_toasts);
        let panic_toasts_saved = std::sync::Arc::clone(&toasts_sv);
        let panic_min_anim = std::sync::Arc::clone(&orig_min_anim);
        let panic_min_anim_saved = std::sync::Arc::clone(&min_anim_sv);
        let panic_ab = std::sync::Arc::clone(&ab_hwnd);
        let panic_bot_ab = std::sync::Arc::clone(&bot_ab_hwnd);
        let panic_wa = std::sync::Arc::clone(&orig_wa);
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // Persist crash diagnostics to `%LOCALAPPDATA%\Zly\last_panic.txt` for instant GUI debugging
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                let dir = std::path::PathBuf::from(local).join("Zly");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("last_panic.txt"), format!("{info}\n"));
            }
            let h = panic_ab.swap(0, std::sync::atomic::Ordering::AcqRel);
            if h != 0 {
                Win32Shell::unregister_appbar(h);
            }
            let bh = panic_bot_ab.swap(0, std::sync::atomic::Ordering::AcqRel);
            if bh != 0 {
                Win32Shell::unregister_appbar(bh);
            }
            if panic_flag.load(std::sync::atomic::Ordering::Acquire) {
                if panic_ah_saved.load(std::sync::atomic::Ordering::Acquire) {
                    Win32Shell::set_taskbar_autohide(
                        panic_ah.load(std::sync::atomic::Ordering::Acquire),
                    );
                }
                Win32Shell::set_native_taskbar_visible(true);
            }
            if panic_snap_saved.load(std::sync::atomic::Ordering::Acquire) {
                Win32Shell::set_win_arranging(
                    panic_snap.load(std::sync::atomic::Ordering::Acquire),
                );
            }
            if panic_toasts_saved.load(std::sync::atomic::Ordering::Acquire) {
                Win32Shell::restore_native_windows_toast_host();
                Win32Shell::set_windows_toasts_enabled(
                    panic_toasts.load(std::sync::atomic::Ordering::Acquire),
                );
            }
            if panic_min_anim_saved.load(std::sync::atomic::Ordering::Acquire) {
                Win32Shell::set_min_animate(
                    panic_min_anim.load(std::sync::atomic::Ordering::Acquire),
                );
            }
            if let Ok(mut g) = panic_wa.lock()
                && let Some([l, t, r, b]) = g.take()
            {
                Win32Shell::set_work_area(l, t, r, b);
            }
            prev(info);
        }));
        Self {
            restore_taskbar: flag,
            orig_autohide: orig_ah,
            autohide_saved: ah_saved,
            orig_win_arranging: orig_wa_snap,
            win_arranging_saved: wa_snap_saved,
            orig_toasts_enabled: orig_toasts,
            toasts_saved: toasts_sv,
            orig_min_animate: orig_min_anim,
            min_animate_saved: min_anim_sv,
            appbar_hwnd: ab_hwnd,
            bottom_appbar_hwnd: bot_ab_hwnd,
            orig_work_area: orig_wa,
        }
    }

    /// Snapshots original Windows native toast popup state once before Zly silences duplicates.
    pub fn track_windows_toasts(&self) {
        if !self
            .toasts_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            // Keep `NOC_GLOBAL_SETTING_TOASTS_ENABLED = 1` as restore default so Windows always
            // returns to normal toast delivery cleanly after Zly exits!
            self.orig_toasts_enabled
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }

    /// Snapshots original Windows minimize/maximize animation flag once before Zly Quartz Genie takes over.
    pub fn track_min_animate(&self) {
        if !self
            .min_animate_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            let orig = Win32Shell::get_min_animate();
            self.orig_min_animate
                .store(orig, std::sync::atomic::Ordering::Release);
        }
    }

    /// Restores original Windows minimize/maximize animation flag immediately.
    pub fn restore_min_animate_now(&self) {
        if self
            .min_animate_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_min_animate(
                self.orig_min_animate
                    .load(std::sync::atomic::Ordering::Acquire),
            );
        }
    }

    /// Restores original Windows native toast popup host & registry state immediately.
    pub fn restore_windows_toasts_now(&self) {
        Win32Shell::restore_native_windows_toast_host();
        if self
            .toasts_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_windows_toasts_enabled(
                self.orig_toasts_enabled
                    .load(std::sync::atomic::Ordering::Acquire),
            );
        }
    }

    /// Snapshots original Windows Snap/Arranging state once before Zly blocks the top Snap Bar.
    pub fn track_win_arranging(&self) {
        if !self
            .win_arranging_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            let orig = Win32Shell::get_win_arranging();
            self.orig_win_arranging
                .store(orig, std::sync::atomic::Ordering::Release);
        }
    }

    /// Restores the original Windows Snap/Arranging state immediately.
    pub fn restore_win_arranging_now(&self) {
        if self
            .win_arranging_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_win_arranging(
                self.orig_win_arranging
                    .load(std::sync::atomic::Ordering::Acquire),
            );
        }
    }

    /// Arms the guard and snapshots the taskbar's original autohide state once.
    pub fn arm(&self) {
        if !self
            .autohide_saved
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            let was_autohide = Win32Shell::get_taskbar_autohide();
            self.orig_autohide
                .store(was_autohide, std::sync::atomic::Ordering::Release);
        }
        self.restore_taskbar
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// Restores the taskbar's original autohide state & visibility immediately.
    pub fn restore_taskbar_now(&self) {
        if self
            .autohide_saved
            .load(std::sync::atomic::Ordering::Acquire)
        {
            Win32Shell::set_taskbar_autohide(
                self.orig_autohide.load(std::sync::atomic::Ordering::Acquire),
            );
        }
        Win32Shell::set_native_taskbar_visible(true);
    }

    /// Saves the original Windows desktop work area once so exit/panic always restores it cleanly.
    pub fn save_original_work_area(&self, left: i32, top: i32, right: i32, bottom: i32) {
        if let Ok(mut g) = self.orig_work_area.lock()
            && g.is_none()
        {
            *g = Some([left, top, right, bottom]);
        }
    }

    /// Restores the saved original Windows desktop work area immediately.
    pub fn restore_work_area_now(&self) {
        if let Ok(g) = self.orig_work_area.lock()
            && let Some([l, t, r, b]) = *g
        {
            Win32Shell::set_work_area(l, t, r, b);
        }
    }

    /// Registers the Top Bar HWND so its AppBar desktop work-area reservation is always removed on exit/panic.
    pub fn track_appbar(&self, hwnd_raw: isize) {
        self.appbar_hwnd
            .store(hwnd_raw, std::sync::atomic::Ordering::Release);
    }

    /// Registers the Dock bottom AppBar HWND so it is always removed cleanly on exit/panic.
    pub fn track_bottom_appbar(&self, hwnd_raw: isize) {
        self.bottom_appbar_hwnd
            .store(hwnd_raw, std::sync::atomic::Ordering::Release);
    }
}

impl Drop for SafeRecoveryGuard {
    fn drop(&mut self) {
        let h = self.appbar_hwnd.swap(0, std::sync::atomic::Ordering::AcqRel);
        if h != 0 {
            Win32Shell::unregister_appbar(h);
        }
        let bh = self.bottom_appbar_hwnd.swap(0, std::sync::atomic::Ordering::AcqRel);
        if bh != 0 {
            Win32Shell::unregister_appbar(bh);
        }
        if self.restore_taskbar.load(std::sync::atomic::Ordering::Acquire) {
            self.restore_taskbar_now();
        }
        self.restore_win_arranging_now();
        self.restore_windows_toasts_now();
        self.restore_min_animate_now();
        if let Ok(mut g) = self.orig_work_area.lock()
            && let Some([l, t, r, b]) = g.take()
        {
            Win32Shell::set_work_area(l, t, r, b);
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
