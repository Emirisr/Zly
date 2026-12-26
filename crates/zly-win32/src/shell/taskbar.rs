//! Shell overlay configuration, AppBar work area, native taskbar control, Core Audio volume, registry flags, and system status.
#![allow(unused_imports)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TEXT_COLOR, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMSBT_NONE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmFlush,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, CreateRoundRectRgn, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, ScreenToClient, SetWindowRgn,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IServiceProvider};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_SZ, RegCloseKey,
    RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
    UnregisterHotKey, VK_OEM_3, VK_Q, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_TOP, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE,
    ABS_AUTOHIDE, APPBARDATA, FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT,
    IFolderView, IShellBrowser, IShellWindows, QUNS_RUNNING_D3D_FULL_SCREEN,
    SEE_MASK_INVOKEIDLIST, SHAppBarMessage, SHCNE_ASSOCCHANGED, SHCNE_CREATE, SHCNE_MKDIR,
    SHCNF_FLUSH, SHCNF_IDLIST, SHCNF_PATHW, SHChangeNotify, SHEmptyRecycleBinW, SHELLEXECUTEINFOW,
    SHFILEOPSTRUCTW, SHFileOperationW, SHGetNameFromIDList, SHQueryUserNotificationState,
    SID_STopLevelBrowser, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
    SVGIO_ALLVIEW, SVSI_DESELECTOTHERS, SVSI_ENSUREVISIBLE, SVSI_POSITIONITEM, SVSI_SELECT,
    SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellExecuteExW, ShellExecuteW, ShellWindows,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    ANIMATIONINFO, CallNextHookEx, EVENT_SYSTEM_MINIMIZESTART, EnumWindows, FindWindowExW,
    FindWindowW, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetParent, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, HHOOK, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, IsWindowVisible, IsZoomed, MSG,
    MSLLHOOKSTRUCT, PostMessageW, PostThreadMessageW, SPI_GETANIMATION, SPI_SETANIMATION,
    SPI_SETWORKAREA, SPIF_SENDCHANGE, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    SW_SHOWNA, SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowLongW, SetWindowPos, SetWindowsHookExW, ShowWindow, SystemParametersInfoW,
    UnhookWindowsHookEx, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE,
    WM_COMMAND, WM_HOTKEY, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETTINGCHANGE, WS_CAPTION,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
    WS_THICKFRAME, WindowFromPoint, HWND_BROADCAST, SMTO_ABORTIFHUNG,
};
use windows::core::{BOOL, Interface, PCWSTR, PWSTR, s, w};

use super::*;

impl Win32Shell {
    /// Configures a shell overlay window (Top Menu Bar, Floating Dock, Spotlight, Popovers):
    /// - `WS_EX_TOOLWINDOW` (+ optional `WS_EX_NOACTIVATE`) — excluded from Alt+Tab & Windows Taskbar
    /// - `HWND_TOPMOST` (stays above normal application windows)
    /// - `DWMWA_COLOR_NONE` + `DWMWCP_DONOTROUND` + `DWMSBT_NONE` (zero native rectangular border
    ///   or dark corners around transparent DirectComposition chrome)
    /// - NEVER sets `WDA_EXCLUDEFROMCAPTURE` so Snipping Tool (`Win+Shift+S`), PrintScreen, OBS,
    ///   and screen recorders ALWAYS capture 100% of Zly's UI!
    pub fn configure_shell_overlay_window(hwnd_raw: isize, no_activate: bool) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let mut flags = WS_EX_TOOLWINDOW.0 as i32;
            if no_activate {
                flags |= WS_EX_NOACTIVATE.0 as i32;
            }
            let new_ex = (ex | flags) & !(WS_EX_APPWINDOW.0 as i32);
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex);

            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            Self::apply_frameless_dwm_chrome(hwnd);
        }
    }

    /// Toggles `WS_EX_NOACTIVATE` on an overlay HWND without disturbing Z-order or focus.
    /// Used by `Zly Notifications` so floating banners NEVER steal focus (`no_activate = true`),
    /// while intentionally opening Notification Center allows clean `Esc` / click-outside focus.
    pub fn set_overlay_no_activate(hwnd_raw: isize, no_activate: bool) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let new_ex = if no_activate {
                ex | (WS_EX_NOACTIVATE.0 as i32)
            } else {
                ex & !(WS_EX_NOACTIVATE.0 as i32)
            };
            if new_ex != ex {
                let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    /// Shows a topmost overlay window strictly WITHOUT activating it or stealing OS foreground
    /// focus from Settings sliders, browsers, IDEs, or fullscreen apps (`SW_SHOWNA`).
    pub fn show_window_no_activate(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        crate::Win32Platform::uncloak_window(hwnd_raw);
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNA);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    /// Configures a normal non-topmost Zly app window (e.g. Zly Settings — Z2):
    /// - Uses `HWND_NOTOPMOST` so Chrome, Antigravity, or any other app naturally opens IN FRONT!
    /// - Uses `WS_EX_APPWINDOW` (removing `WS_EX_TOOLWINDOW`) so it appears cleanly in `Alt+Tab`.
    /// - Applies the exact same frameless, shadowless DWM chrome as Zly shell surfaces.
    pub fn configure_normal_app_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let new_ex = (ex | (WS_EX_APPWINDOW.0 as i32))
                & !(WS_EX_TOOLWINDOW.0 as i32)
                & !(WS_EX_NOACTIVATE.0 as i32);
            let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex);

            let _ = SetWindowPos(
                hwnd,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            Self::apply_frameless_dwm_chrome(hwnd);
        }
    }

    unsafe fn apply_frameless_dwm_chrome(hwnd: HWND) {
        unsafe {
            let dark: BOOL = BOOL(1);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );

            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );

            let no_border: u32 = 0xFFFF_FFFE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &no_border as *const _ as *const _,
                std::mem::size_of_val(&no_border) as u32,
            );

            let no_backdrop = DWMSBT_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &no_backdrop as *const _ as *const _,
                std::mem::size_of_val(&no_backdrop) as u32,
            );

            let zero_margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &zero_margins);
        }
    }

    /// Reserves real OS desktop work-area at the top of the monitor (`SHAppBarMessage`)
    /// idempotently (always removes any prior registration for this HWND first so toggling
    /// taskbar settings NEVER stacks a second AppBar or pushes the Top Bar downward!).
    pub fn register_top_appbar(hwnd_raw: isize, mon_x: i32, mon_y: i32, mon_w: u32, bar_h: u32) {
        if hwnd_raw == 0 {
            return;
        }
        Self::unregister_appbar(hwnd_raw);
        let hwnd = HWND(hwnd_raw as *mut _);
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uEdge: ABE_TOP,
            rc: RECT {
                left: mon_x,
                top: mon_y,
                right: mon_x + mon_w as i32,
                bottom: mon_y + bar_h as i32,
            },
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_NEW, &mut abd);
            let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.top = mon_y;
            abd.rc.bottom = mon_y + bar_h as i32;
            let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                mon_x,
                mon_y,
                mon_w as i32,
                bar_h as i32,
                SWP_NOACTIVATE,
            );
        }
    }

    /// Registers or updates in-place a real Win32 `ABE_BOTTOM` AppBar reservation for Zly's Dock so
    /// Windows `explorer.exe` reserves the exact bottom strip WITHOUT unregister/re-register work-area
    /// flip-flopping (ZERO double desktop icon reflow / ZERO bouncing maximized windows!).
    pub fn register_bottom_appbar(
        hwnd_raw: isize,
        mon_x: i32,
        mon_y: i32,
        mon_w: u32,
        mon_h: u32,
        reserve_h: u32,
    ) {
        if hwnd_raw == 0 || reserve_h == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let bottom = mon_y + mon_h as i32;
        let top = (bottom - reserve_h as i32).max(mon_y + 120);
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uEdge: ABE_BOTTOM,
            rc: RECT {
                left: mon_x,
                top,
                right: mon_x + mon_w as i32,
                bottom,
            },
            ..Default::default()
        };
        unsafe {
            // `ABM_NEW` registers on first call and safely returns FALSE (no-op) if already registered,
            // allowing `ABM_QUERYPOS` + `ABM_SETPOS` to update the height strictly in-place!
            let _ = SHAppBarMessage(ABM_NEW, &mut abd);
            let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.bottom = bottom;
            abd.rc.top = top;
            let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
    }

    /// Removes the AppBar reservation so Windows immediately restores full monitor work area.
    pub fn unregister_appbar(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: HWND(hwnd_raw as *mut _),
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
    }

    /// Reads the Windows taskbar's current AppBar state (e.g. `ABS_AUTOHIDE`).
    pub fn get_taskbar_autohide() -> bool {
        let hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default() };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
        (state & ABS_AUTOHIDE) != 0
    }

    /// Reads the persistent Windows 11 Taskbar auto-hide bit (`StuckRects3\Settings[8] & 0x01`).
    pub fn get_stuck_rects_autohide() -> Option<bool> {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return None;
            }
            let mut sz: u32 = 0;
            if RegQueryValueExW(hkey, w!("Settings"), None, None, None, Some(&mut sz)).is_err()
                || sz < 12
                || sz > 4096
            {
                let _ = RegCloseKey(hkey);
                return None;
            }
            let mut buf = vec![0u8; sz as usize];
            let ok = RegQueryValueExW(
                hkey,
                w!("Settings"),
                None,
                None,
                Some(buf.as_mut_ptr()),
                Some(&mut sz),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok && buf.len() > 8 {
                Some((buf[8] & 0x01) != 0)
            } else {
                None
            }
        }
    }

    /// Synchronizes bit 0 (`0x01`) of `HKCU\...\Explorer\StuckRects3\Settings[8]` to match the
    /// exact target `autohide` preference and broadcasts `WM_SETTINGCHANGE("TraySettings")`.
    /// Fixes the Windows 11 24H2 issue where `ABM_SETSTATE(0)` leaves `StuckRects3[8] = 3` stuck!
    pub fn set_stuck_rects_autohide(autohide: bool) -> bool {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3"),
                Some(0),
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let mut sz: u32 = 0;
            if RegQueryValueExW(hkey, w!("Settings"), None, None, None, Some(&mut sz)).is_err()
                || sz < 12
                || sz > 4096
            {
                let _ = RegCloseKey(hkey);
                return false;
            }
            let mut buf = vec![0u8; sz as usize];
            let read_ok = RegQueryValueExW(
                hkey,
                w!("Settings"),
                None,
                None,
                Some(buf.as_mut_ptr()),
                Some(&mut sz),
            )
            .is_ok();
            if !read_ok || buf.len() <= 8 {
                let _ = RegCloseKey(hkey);
                return false;
            }
            let next_byte = apply_stuck_rects_autohide_bit(buf[8], autohide);
            let mut wrote = true;
            if next_byte != buf[8] {
                buf[8] = next_byte;
                wrote = RegSetValueExW(
                    hkey,
                    w!("Settings"),
                    Some(0),
                    REG_BINARY,
                    Some(&buf),
                )
                .is_ok();
            }
            let _ = RegCloseKey(hkey);
            if wrote {
                let _ = SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    WPARAM(0),
                    LPARAM(w!("TraySettings").as_ptr() as isize),
                    SMTO_ABORTIFHUNG,
                    150,
                    None,
                );
            }
            wrote
        }
    }

    /// Sets Windows taskbar's `ABS_AUTOHIDE` state via official `SHAppBarMessage(ABM_SETSTATE)`.
    /// When `autohide = true`, Windows stops reserving the bottom 48px work-area strip permanently
    /// so maximized/snapped apps NEVER jump back to the hidden taskbar boundary!
    pub fn set_taskbar_autohide(autohide: bool) {
        let hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default() };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            lParam: LPARAM(if autohide { ABS_AUTOHIDE as isize } else { 0 }),
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
        }
    }

    /// Canonical Windows 11 Taskbar restoration sequence:
    /// 1. Shows `Shell_TrayWnd` FIRST (never send `ABM_SETSTATE` to a hidden taskbar HWND!)
    /// 2. Restores `SHAppBarMessage(ABM_SETSTATE, orig_autohide)`
    /// 3. Synchronizes `StuckRects3[8]` bit `0x01` + broadcasts `WM_SETTINGCHANGE("TraySettings")`
    /// 4. Re-asserts `SW_SHOW` if `!orig_autohide` so Explorer draws the bar cleanly immediately.
    pub fn restore_native_taskbar_state(orig_autohide: bool) {
        Self::set_native_taskbar_visible(true);
        Self::set_taskbar_autohide(orig_autohide);
        let _ = Self::set_stuck_rects_autohide(orig_autohide);
        if !orig_autohide {
            Self::set_native_taskbar_visible(true);
        }
    }

    /// Persists the user's true pre-Zly Taskbar auto-hide preference to `%LOCALAPPDATA%\Zly\taskbar_state_backup.txt`
    /// so even after a hard kill / crash / power loss, Zly's next launch NEVER mistakes its own
    /// leftover `ABS_AUTOHIDE = true` for the user's original preference!
    pub fn write_taskbar_autohide_backup(orig_autohide: bool) {
        let Some(path) = taskbar_state_backup_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let val = if orig_autohide { "autohide=1\n" } else { "autohide=0\n" };
        let _ = std::fs::write(path, val);
    }

    /// Reads any persisted pre-Zly Taskbar auto-hide backup file (present after an unclean shutdown).
    pub fn read_taskbar_autohide_backup() -> Option<bool> {
        let path = taskbar_state_backup_path()?;
        let content = std::fs::read_to_string(path).ok()?;
        for line in content.lines() {
            if let Some((k, v)) = line.split_once('=')
                && k.trim() == "autohide"
            {
                return Some(v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"));
            }
        }
        None
    }

    /// Removes the crash-recovery Taskbar backup file once native taskbar state is cleanly restored.
    pub fn clear_taskbar_autohide_backup() {
        if let Some(path) = taskbar_state_backup_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Checks whether Zly is registered in the current user's standard Ring-3 Windows Startup (`HKCU\...\Run`).
    pub fn is_launch_at_startup_enabled() -> bool {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let exists = RegQueryValueExW(hkey, w!("ZlyShell"), None, None, None, None).is_ok();
            let _ = RegCloseKey(hkey);
            exists
        }
    }

    /// Enables or disables instant Ring-3 startup at Windows login (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
    /// Requires ZERO Admin privileges and never modifies `Winlogon\Shell`.
    pub fn set_launch_at_startup(enable: bool) -> bool {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let ok = if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\"", exe.display());
                    let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                    let bytes = std::slice::from_raw_parts(
                        wide.as_ptr() as *const u8,
                        wide.len() * 2,
                    );
                    RegSetValueExW(hkey, w!("ZlyShell"), Some(0), REG_SZ, Some(bytes)).is_ok()
                } else {
                    false
                }
            } else {
                let _ = RegDeleteValueW(hkey, w!("ZlyShell"));
                true
            };
            let _ = RegCloseKey(hkey);
            ok
        }
    }

    /// Sets the official Win32 Desktop Work Area (`SPI_SETWORKAREA` + `SPIF_SENDCHANGE`).
    /// This eliminates the invisible bottom gap left behind by a hidden Windows taskbar and
    /// reserves the exact top strip for Zly's Top Menu Bar so maximized apps fill 100% cleanly!
    pub fn set_work_area(left: i32, top: i32, right: i32, bottom: i32) {
        let mut rect = RECT {
            left,
            top,
            right,
            bottom,
        };
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_SETWORKAREA,
                0,
                Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
                SPIF_SENDCHANGE,
            );
        }
    }

    /// Restricts a window's OS hit-test region to an exact rounded rectangle `(x, y, w, h)` in
    /// physical window coordinates. All pixels outside this region pass mouse clicks & hover
    /// STRAIGHT THROUGH to underlying apps (Chrome, Antigravity IDE, Desktop) with zero interference!
    pub fn set_window_round_region(
        hwnd_raw: isize,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius_px: i32,
    ) {
        if hwnd_raw == 0 || w <= 0 || h <= 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let rgn = CreateRoundRectRgn(x, y, x + w, y + h, radius_px * 2, radius_px * 2);
            if !rgn.is_invalid() {
                // Windows takes ownership of `rgn` when SetWindowRgn succeeds (do not DeleteObject).
                let _ = SetWindowRgn(hwnd, Some(rgn), false);
            }
        }
    }

    /// Clears a custom window hit-test region so the full window receives input again.
    pub fn clear_window_region(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowRgn(HWND(hwnd_raw as *mut _), None, false);
        }
    }

    /// Politely asks an external application window to close (`WM_CLOSE`, zero force-kill).
    pub fn close_external_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd_raw as *mut _)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    /// Enforces that `Shell_TrayWnd` stays hidden even when the cursor hits the bottom screen edge
    /// (prevents Windows auto-hide taskbar from peeking up over Zly's Floating Dock!).
    pub fn enforce_native_taskbar_hidden() {
        unsafe {
            for cls in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
                if let Ok(hwnd) = FindWindowW(cls, None)
                    && !hwnd.is_invalid()
                    && IsWindowVisible(hwnd).as_bool()
                {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    /// Reads the master Windows speaker volume (`0.0..=1.0`) and mute state via official Core Audio COM.
    pub fn get_master_volume() -> (f32, bool) {
        unsafe {
            let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return (0.5, false);
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                return (0.5, false);
            };
            let Ok(ep): windows::core::Result<IAudioEndpointVolume> =
                device.Activate(CLSCTX_ALL, None)
            else {
                return (0.5, false);
            };
            let vol = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5).clamp(0.0, 1.0);
            let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            (vol, muted)
        }
    }

    /// Sets the master Windows speaker volume (`0.0..=1.0`) via official Core Audio COM (Zero Admin!).
    pub fn set_master_volume(level: f32) {
        let lvl = level.clamp(0.0, 1.0);
        unsafe {
            if let Ok(enumerator) =
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                && let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)
                && let Ok(ep) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            {
                let _ = ep.SetMasterVolumeLevelScalar(lvl, std::ptr::null());
            }
        }
    }

    /// Toggles master speaker mute via official Core Audio COM.
    pub fn toggle_master_mute() -> bool {
        unsafe {
            if let Ok(enumerator) =
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                && let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)
                && let Ok(ep) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            {
                let cur = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let next = !cur;
                let _ = ep.SetMute(next, std::ptr::null());
                return next;
            }
        }
        false
    }

    /// Safely shows or hides the native Windows 11 taskbar without killing `explorer.exe`.
    /// Always restored on exit/panic by `SafeRecoveryGuard`.
    pub fn set_native_taskbar_visible(visible: bool) {
        let cmd = if visible { SW_SHOW } else { SW_HIDE };
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("Shell_TrayWnd"), None)
                && !hwnd.is_invalid()
            {
                let _ = ShowWindow(hwnd, cmd);
            }
            if let Ok(hwnd2) = FindWindowW(w!("Shell_SecondaryTrayWnd"), None)
                && !hwnd2.is_invalid()
            {
                let _ = ShowWindow(hwnd2, cmd);
            }
        }
    }

    /// Queries the primary monitor bounds and work area (which accounts for the native taskbar).
    pub fn primary_monitor_metrics() -> MonitorMetrics {
        unsafe {
            let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                let r = mi.rcMonitor;
                let w = mi.rcWork;
                return MonitorMetrics {
                    mon_x: r.left,
                    mon_y: r.top,
                    mon_w: (r.right - r.left).max(1) as u32,
                    mon_h: (r.bottom - r.top).max(1) as u32,
                    work_x: w.left,
                    work_y: w.top,
                    work_w: (w.right - w.left).max(1) as u32,
                    work_h: (w.bottom - w.top).max(1) as u32,
                };
            }
        }
        MonitorMetrics {
            mon_x: 0,
            mon_y: 0,
            mon_w: 1920,
            mon_h: 1080,
            work_x: 0,
            work_y: 0,
            work_w: 1920,
            work_h: 1040,
        }
    }

    /// Applies a tight hardware `win32k` hit-test & clip region (`SetWindowRgn(..., FALSE)`)
    /// to a `WS_EX_NOREDIRECTIONBITMAP` DirectComposition overlay window.
    ///
    /// Unlike `WS_EX_TRANSPARENT` (which Windows ignores unless `WS_EX_LAYERED` is also set —
    /// and `WS_EX_LAYERED` is incompatible with `WS_EX_NOREDIRECTIONBITMAP`!), `SetWindowRgn`
    /// gives 100.000% cross-process kernel-level click-through and OLE drag-and-drop pass-through
    /// outside the exact visible Dock capsule! Pass `None` to restore the full window region.
    pub fn set_window_hit_region(hwnd_raw: isize, rect: Option<[i32; 4]>) {
        Self::set_window_round_hit_region(hwnd_raw, rect.map(|r| (r, 0)));
    }

    /// Exact hardware `win32k` rounded hit-test region (`CreateRoundRectRgn` when `radius > 0`,
    /// `CreateRectRgn` when `radius == 0`, `None` for full window). Matches the exact rounded
    /// Liquid Glass Dock pill contour with ZERO visible rectangle or square corner hits!
    pub fn set_window_round_hit_region(hwnd_raw: isize, region: Option<([i32; 4], i32)>) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            match region {
                Some(([l, t, r, b], rad)) => {
                    let hrgn = if rad > 1 {
                        let d = rad * 2;
                        CreateRoundRectRgn(l, t, r + 1, b + 1, d, d)
                    } else {
                        CreateRectRgn(l, t, r, b)
                    };
                    if !hrgn.is_invalid() {
                        let _ = SetWindowRgn(hwnd, Some(hrgn), false);
                    }
                }
                None => {
                    let _ = SetWindowRgn(hwnd, None, false);
                }
            }
        }
    }

    /// Toggles `WS_EX_TRANSPARENT` on a DirectComposition overlay window.
    pub fn set_click_through(hwnd_raw: isize, click_through: bool) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT.0 as i32;
            let new_ex = if click_through { ex | bit } else { ex & !bit };
            if new_ex != ex {
                let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex);
            }
        }
    }

    /// Minimizes an external application window instantaneously with ZERO Windows native
    /// duplicate shrink animation (`DWMWA_TRANSITIONS_FORCEDISABLED = 1` during `SW_MINIMIZE`)
    /// so Zly's 12x24 curved macOS Genie funnel is the ONLY animation on screen!
    /// Waits for one DWM VSync composition pass so newly rendered/uncloaked DirectComposition
    /// overlays are guaranteed visible on screen before hiding the underlying external window.
    pub fn dwm_flush() {
        unsafe {
            let _ = DwmFlush();
        }
    }

    /// Positions a shell overlay window strictly at exact physical screen bounds without activating it.
    pub fn set_overlay_bounds(hwnd_raw: isize, x: i32, y: i32, w: u32, h: u32) {
        if hwnd_raw == 0 || w == 0 || h == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                HWND(hwnd_raw as *mut _),
                Some(HWND_TOPMOST),
                x,
                y,
                w as i32,
                h as i32,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    /// Reads Windows' official minimize/maximize window animation setting (`SPI_GETANIMATION`).
    pub fn get_min_animate() -> bool {
        let mut info = ANIMATIONINFO {
            cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32,
            iMinAnimate: 1,
        };
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETANIMATION,
                info.cbSize,
                Some(&mut info as *mut _ as *mut _),
                windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        info.iMinAnimate != 0
    }

    /// Sets Windows' official minimize/maximize window animation setting (`SPI_SETANIMATION`)
    /// so Windows' native shrink animation NEVER fights Zly's DX12 Quartz Genie.
    /// Always saved & restored automatically by `SafeRecoveryGuard` on exit/panic!
    pub fn set_min_animate(enabled: bool) {
        let mut info = ANIMATIONINFO {
            cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32,
            iMinAnimate: if enabled { 1 } else { 0 },
        };
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_SETANIMATION,
                info.cbSize,
                Some(&mut info as *mut _ as *mut _),
                windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
    }

    /// Reads whether the Windows Desktop Recycle Bin icon is currently hidden via official HKCU override.
    pub fn is_recycle_bin_hidden() -> bool {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let mut val: u32 = 0;
            let mut sz: u32 = std::mem::size_of::<u32>() as u32;
            let ok = RegQueryValueExW(
                hkey,
                w!("{645FF040-5081-101B-9F08-00AA002F954E}"),
                None,
                None,
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut sz),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            ok && val != 0
        }
    }

    /// Hides or shows the Windows Desktop Recycle Bin icon instantaneously via standard-user
    /// HKCU Explorer policy override (ZERO Admin) and live-refreshes the Desktop!
    pub fn set_recycle_bin_hidden(hidden: bool) -> bool {
        let val: u32 = if hidden { 1 } else { 0 };
        let bytes = val.to_le_bytes();
        let mut any_ok = false;
        for subkey in [
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel"),
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu"),
        ] {
            unsafe {
                let mut hkey = windows::Win32::System::Registry::HKEY::default();
                if RegCreateKeyW(HKEY_CURRENT_USER, subkey, &mut hkey).is_ok() {
                    if RegSetValueExW(
                        hkey,
                        w!("{645FF040-5081-101B-9F08-00AA002F954E}"),
                        Some(0),
                        REG_DWORD,
                        Some(&bytes),
                    )
                    .is_ok()
                    {
                        any_ok = true;
                    }
                    let _ = RegCloseKey(hkey);
                }
            }
        }
        if any_ok {
            Self::refresh_desktop();
        }
        any_ok
    }

    /// Reads whether Windows 11's top-of-screen Snap Bar (`EnableSnapBar`) is currently enabled.
    /// NEVER disables `SPI_SETWINARRANGING` (which would freeze dragging maximized windows!).
    pub fn get_win_arranging() -> bool {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return true;
            }
            let mut val: u32 = 1;
            let mut sz: u32 = std::mem::size_of::<u32>() as u32;
            let ok = RegQueryValueExW(
                hkey,
                w!("EnableSnapBar"),
                None,
                None,
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut sz),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok { val != 0 } else { true }
        }
    }

    /// Toggles ONLY Windows 11's top-of-screen Snap Bar flyout (`EnableSnapBar` + `SnapAssist`
    /// top-bar refresh) while keeping `SPI_SETWINARRANGING = 1` intact so maximized-window drag
    /// ALWAYS works! Broadcasts `WM_SETTINGCHANGE(NULL)` + `"WindowMetrics"` + `"Policy"` +
    /// `SPI_SETWINARRANGING(1, SPIF_SENDCHANGE)` so Windows 11 24H2/26H2 `twinui.pcshell.dll`
    /// reloads `EnableSnapBar` immediately without restarting Explorer!
    pub fn set_win_arranging(enabled: bool) {
        use windows::Win32::UI::WindowsAndMessaging::SPI_SETWINARRANGING;
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegCreateKeyW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                &mut hkey,
            )
            .is_ok()
            {
                let v: u32 = if enabled { 1 } else { 0 };
                let _ = RegSetValueExW(
                    hkey,
                    w!("EnableSnapBar"),
                    Some(0),
                    REG_DWORD,
                    Some(&v.to_le_bytes()),
                );
                let _ = RegCloseKey(hkey);
                // Keep `SPI_SETWINARRANGING = TRUE` while firing `SPIF_SENDCHANGE` so Explorer's
                // Snap Layout manager live-reloads `EnableSnapBar` without breaking maximized drag!
                let _ = SystemParametersInfoW(
                    SPI_SETWINARRANGING,
                    1,
                    None,
                    SPIF_SENDCHANGE,
                );
                for param in [
                    LPARAM(0),
                    LPARAM(w!("WindowMetrics").as_ptr() as isize),
                    LPARAM(w!("TraySettings").as_ptr() as isize),
                ] {
                    let _ = SendMessageTimeoutW(
                        HWND_BROADCAST,
                        WM_SETTINGCHANGE,
                        WPARAM(0),
                        param,
                        SMTO_ABORTIFHUNG,
                        120,
                        None,
                    );
                }
            }
        }
    }

    /// Reads whether native Windows 11 bottom-right toast banners are enabled (`NOC_GLOBAL_SETTING_TOASTS_ENABLED`).
    pub fn get_windows_toasts_enabled() -> bool {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return true;
            }
            let mut val: u32 = 1;
            let mut sz: u32 = std::mem::size_of::<u32>() as u32;
            let ok = RegQueryValueExW(
                hkey,
                w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED"),
                None,
                None,
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut sz),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok { val != 0 } else { true }
        }
    }

    /// Enables or silences Windows 11's native bottom-right toast popup banners via official
    /// `HKCU\...\Notifications\Settings\NOC_GLOBAL_SETTING_TOASTS_ENABLED` so Zly's Liquid Glass
    /// Notification Banners replace Windows' popups cleanly WITHOUT duplicate toasts AND without
    /// mutating any DWM attributes! (`SafeRecoveryGuard` restores the original value on exit/panic.)
    pub fn set_windows_toasts_enabled(enabled: bool) {
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegCreateKeyW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings"),
                &mut hkey,
            )
            .is_ok()
            {
                let v: u32 = if enabled { 1 } else { 0 };
                let _ = RegSetValueExW(
                    hkey,
                    w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED"),
                    Some(0),
                    REG_DWORD,
                    Some(&v.to_le_bytes()),
                );
                let _ = RegCloseKey(hkey);
                let _ = SendMessageTimeoutW(
                    HWND_BROADCAST,
                    WM_SETTINGCHANGE,
                    WPARAM(0),
                    LPARAM(w!("Notifications").as_ptr() as isize),
                    SMTO_ABORTIFHUNG,
                    150,
                    None,
                );
            }
        }
    }

    /// Reads real local time and hardware battery telemetry for the Top Menu Bar.
    pub fn system_status() -> SystemStatus {
        let st = unsafe { GetLocalTime() };
        let day = match st.wDayOfWeek {
            0 => "Sun",
            1 => "Mon",
            2 => "Tue",
            3 => "Wed",
            4 => "Thu",
            5 => "Fri",
            _ => "Sat",
        };
        let mon = match st.wMonth {
            1 => "Jan",
            2 => "Feb",
            3 => "Mar",
            4 => "Apr",
            5 => "May",
            6 => "Jun",
            7 => "Jul",
            8 => "Aug",
            9 => "Sep",
            10 => "Oct",
            11 => "Nov",
            _ => "Dec",
        };
        let time_str = format!("{:02}:{:02}", st.wHour, st.wMinute);
        let date_str = format!("{day} {} {mon}", st.wDay);

        let mut pwr = SYSTEM_POWER_STATUS::default();
        let (battery_percent, is_charging) =
            if unsafe { GetSystemPowerStatus(&mut pwr).is_ok() } && pwr.BatteryLifePercent <= 100 {
                (Some(pwr.BatteryLifePercent), pwr.ACLineStatus == 1)
            } else {
                (None, false)
            };

        SystemStatus {
            time_str,
            date_str,
            battery_percent,
            is_charging,
        }
    }
}

/// Sets or clears bit 0 (`0x01`, `ABS_AUTOHIDE`) of `StuckRects3\Settings[8]` while preserving
/// all other taskbar flags (such as bit 1 `0x02` = AlwaysOnTop).
#[inline]
pub(super) fn apply_stuck_rects_autohide_bit(byte8: u8, autohide: bool) -> u8 {
    if autohide {
        byte8 | 0x01
    } else {
        byte8 & !0x01
    }
}

fn taskbar_state_backup_path() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|local| PathBuf::from(local).join("Zly").join("taskbar_state_backup.txt"))
}
