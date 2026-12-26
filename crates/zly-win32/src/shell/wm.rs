//! Running window enumeration, focus/toggle, BSP tiling, snapping, and zero-injection DWM styling.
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
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, REG_SZ, RegCloseKey,
    RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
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
    FindWindowW, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetParent, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, HHOOK, HWND_TOPMOST, IsIconic, IsWindowVisible, IsZoomed, MSG,
    MSLLHOOKSTRUCT, PostMessageW, PostThreadMessageW, SPI_GETANIMATION, SPI_SETANIMATION,
    SPI_SETWORKAREA, SPIF_SENDCHANGE, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    SW_SHOWNA, SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowLongW, SetWindowPos, SetWindowsHookExW, ShowWindow, SystemParametersInfoW,
    UnhookWindowsHookEx, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE,
    WM_COMMAND, WM_HOTKEY, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETTINGCHANGE, WS_CAPTION,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
    WS_THICKFRAME, WindowFromPoint, HWND_BROADCAST, SMTO_ABORTIFHUNG,
};
use windows::core::{BOOL, Interface, PCWSTR, PWSTR, s, w};

use super::*;

impl Win32Shell {
    /// Returns the friendly display name of the currently active foreground application.
    pub fn foreground_app_name(exclude_hwnds: &[isize]) -> String {
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_invalid() {
            return "Desktop".to_owned();
        }
        let raw = fg.0 as isize;
        if exclude_hwnds.contains(&raw) {
            return "Zly".to_owned();
        }
        let class = window_class_name(fg);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return "Desktop".to_owned();
        }
        if let Some(exe) = query_window_exe_path(fg) {
            return friendly_app_name_from_path(&exe);
        }
        let title = window_title(fg);
        if !title.is_empty() {
            title
        } else {
            "Desktop".to_owned()
        }
    }

    /// Returns `true` when an external user app window is currently maximized (or fills the screen
    /// width down toward the Dock) — drives Zly's optional `Adaptive App Harmony` Dock shelf!
    pub fn is_external_window_maximized(exclude_hwnds: &[isize]) -> bool {
        !Self::bottom_app_harmony_spans(exclude_hwnds).is_empty()
    }

    /// Computes normalized `[x0, x1]` (`0.0..=1.0`) horizontal spans along the bottom edge of the
    /// primary monitor work area whenever visible user windows achieve full coverage — either a
    /// single maximized window (`[[0.0, 1.0]]`) OR snapped side-by-side / multi-column windows
    /// covering >= 88% of the monitor width (`[[0.0, 0.5], [0.5, 1.0]]`, 65/35, thirds, etc.).
    /// Enables pixel-aligned multi-zone Split-Color Adaptive App Harmony behind Zly's Dock!
    pub fn bottom_app_harmony_spans(exclude_hwnds: &[isize]) -> Vec<[f32; 2]> {
        let metrics = Self::primary_monitor_metrics();
        let mon_w = metrics.mon_w.max(1) as f32;
        let wy = metrics.work_y;
        let ww = metrics.work_w as i32;
        let wh = metrics.work_h as i32;
        if ww <= 0 || wh <= 0 {
            return Vec::new();
        }
        let is_shell_or_desktop = |hwnd: HWND| -> bool {
            let cls = window_class_name(hwnd);
            matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "NotifyIconOverflowWindow"
                    | "Windows.UI.Core.CoreWindow"
                    | "ForegroundStaging"
                    | "MultitaskingViewFrame"
            )
        };
        let fg = unsafe { GetForegroundWindow() };
        let mut check_list = Vec::with_capacity(12);
        if !fg.is_invalid()
            && !exclude_hwnds.contains(&(fg.0 as isize))
            && !is_shell_or_desktop(fg)
        {
            check_list.push(fg);
        }
        for app in Self::list_running_apps(exclude_hwnds) {
            if !app.is_minimized {
                let h = HWND(app.hwnd as *mut _);
                if !is_shell_or_desktop(h) && !check_list.contains(&h) {
                    check_list.push(h);
                }
            }
        }

        let mut bottom_rects: Vec<[f32; 2]> = Vec::with_capacity(6);
        for hwnd in check_list {
            if !unsafe { IsWindowVisible(hwnd).as_bool() } {
                continue;
            }
            let mut cloaked: u32 = 0;
            if unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    &mut cloaked as *mut _ as *mut _,
                    std::mem::size_of::<u32>() as u32,
                )
                .is_ok()
            } && cloaked != 0
            {
                continue;
            }
            if unsafe { IsZoomed(hwnd).as_bool() } {
                return vec![[0.0, 1.0]];
            }
            if let Some([ax, ay, aw, ah]) = Self::window_extended_frame_bounds(hwnd.0 as isize) {
                if aw >= (ww * 92) / 100 && ah >= (wh * 82) / 100 {
                    return vec![[0.0, 1.0]];
                }
                // Check if this snapped/tiled window touches the lower work-area band cleanly
                let touches_bottom = (ay + ah) >= wy + (wh * 84) / 100;
                let tall_enough = ah >= (wh * 40) / 100;
                let wide_enough = aw >= (ww * 18) / 100;
                if touches_bottom && tall_enough && wide_enough {
                    let x0 = ((ax - metrics.mon_x) as f32 / mon_w).clamp(0.0, 1.0);
                    let x1 = ((ax + aw - metrics.mon_x) as f32 / mon_w).clamp(0.0, 1.0);
                    if x1 - x0 >= 0.16 {
                        bottom_rects.push([x0, x1]);
                    }
                }
            }
        }

        compute_harmony_coverage_spans(&bottom_rects)
    }

    /// Returns true ONLY when an actual exclusive Direct3D fullscreen game is active
    /// (`SHQueryUserNotificationState == QUNS_RUNNING_D3D_FULL_SCREEN`).
    /// Never false-triggers on Snipping Tool (`Win+Shift+S`), maximized Antigravity IDE, or browsers!
    pub fn is_external_fullscreen_3d(_exclude_hwnds: &[isize]) -> bool {
        unsafe {
            matches!(
                SHQueryUserNotificationState(),
                Ok(state) if state == QUNS_RUNNING_D3D_FULL_SCREEN
            )
        }
    }

    /// Enumerates visible, non-cloaked top-level user application windows grouped cleanly by exe.
    pub fn list_running_apps(exclude_hwnds: &[isize]) -> Vec<RunningAppInfo> {
        struct CollectCtx<'a> {
            exclude: &'a [isize],
            fg: isize,
            out: Vec<RunningAppInfo>,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = unsafe { &mut *(lparam.0 as *mut CollectCtx<'_>) };
            let raw = hwnd.0 as isize;
            if ctx.exclude.contains(&raw) {
                return BOOL(1);
            }
            if !unsafe { IsWindowVisible(hwnd).as_bool() } {
                return BOOL(1);
            }
            let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
            if (ex & WS_EX_TOOLWINDOW.0) != 0 {
                return BOOL(1);
            }
            // Official Windows Taskbar rule (E1): skip owned modal dialogs (e.g. `#32770` File Open/Save
            // dialogs spawned by Chrome/VS Code/Settings) unless they explicitly set `WS_EX_APPWINDOW`.
            let owner = unsafe { GetWindow(hwnd, GW_OWNER) }.unwrap_or_default();
            if !owner.is_invalid() && (ex & WS_EX_APPWINDOW.0) == 0 {
                return BOOL(1);
            }
            // Skip any window belonging to our own Zly process (e.g. `IFileOpenDialog` modal pickers
            // hosted on a Zly COM worker thread) so they NEVER spawn a phantom `zly-shell` Dock icon!
            let mut win_pid: u32 = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut win_pid));
            }
            if win_pid == unsafe { GetCurrentProcessId() } {
                return BOOL(1);
            }
            // Skip DWM-cloaked background UWP / suspended windows
            let mut cloaked: u32 = 0;
            let _ = unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    &mut cloaked as *mut _ as *mut _,
                    std::mem::size_of::<u32>() as u32,
                )
            };
            if cloaked != 0 {
                return BOOL(1);
            }

            let title = window_title(hwnd);
            if title.is_empty() {
                return BOOL(1);
            }
            let class = window_class_name(hwnd);
            if matches!(
                class.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                return BOOL(1);
            }

            let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
            if !is_minimized {
                let mut r = RECT::default();
                if unsafe { GetWindowRect(hwnd, &mut r).is_ok() }
                    && ((r.right - r.left) < 40 || (r.bottom - r.top) < 40)
                {
                    return BOOL(1);
                }
            }

            let Some(exe_path) = query_window_exe_path(hwnd) else {
                return BOOL(1);
            };
            let lower = exe_path.to_ascii_lowercase();
            if lower.ends_with("\\applicationframehost.exe")
                || lower.ends_with("\\textinputhost.exe")
                || lower.ends_with("\\shellexperiencehost.exe")
                || lower.ends_with("\\shellhost.exe")
                || lower.ends_with("\\startmenuexperiencehost.exe")
                || lower.ends_with("\\searchhost.exe")
            {
                return BOOL(1);
            }

            let icon_key = query_window_aumid(hwnd)
                .map(|aumid| format!("shell:AppsFolder\\{aumid}"))
                .unwrap_or_else(|| exe_path.clone());
            let app_name = friendly_app_name_from_path(&exe_path);
            ctx.out.push(RunningAppInfo {
                hwnd: raw,
                title,
                exe_path,
                icon_key,
                app_name,
                is_minimized,
                is_focused: raw == ctx.fg,
            });
            BOOL(1)
        }

        let fg = unsafe { GetForegroundWindow().0 as isize };
        let mut ctx = CollectCtx {
            exclude: exclude_hwnds,
            fg,
            out: Vec::with_capacity(24),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
        }

        // Deduplicate by exe path while preserving stable discovery order & preferring focused window
        let mut by_exe: HashMap<String, usize> = HashMap::new();
        let mut grouped: Vec<RunningAppInfo> = Vec::new();
        for app in ctx.out {
            let key = app.exe_path.to_ascii_lowercase();
            if let Some(&idx) = by_exe.get(&key) {
                if app.is_focused || (grouped[idx].is_minimized && !app.is_minimized) {
                    grouped[idx] = app;
                }
            } else {
                by_exe.insert(key, grouped.len());
                grouped.push(app);
            }
        }
        grouped
    }

    /// Click-to-focus / restore / toggle-minimize an external app window from the Dock.
    /// Properly detects owned child/Electron windows (`GA_ROOTOWNER`) and tracks the last active
    /// external foreground window so clicking an open app on the Dock reliably minimizes it!
    pub fn focus_or_toggle_window(hwnd_raw: isize) {
        Self::focus_or_toggle_window_with_last(hwnd_raw, 0);
    }

    pub fn focus_or_toggle_window_with_last(hwnd_raw: isize, last_external_fg: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
                return;
            }
            let fg = GetForegroundWindow();
            let fg_raw = fg.0 as isize;
            let fg_root = if !fg.is_invalid() {
                GetAncestor(fg, GA_ROOTOWNER).0 as isize
            } else {
                0
            };
            let mut target_pid = 0u32;
            let mut fg_pid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut target_pid));
            if !fg.is_invalid() {
                let _ = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
            let is_currently_active = fg_raw == hwnd_raw
                || fg_root == hwnd_raw
                || (target_pid != 0 && fg_pid == target_pid)
                || (last_external_fg != 0 && last_external_fg == hwnd_raw);

            if is_currently_active {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    /// Returns true ONLY for standard top-level captioned user app windows — STRICTLY excluding
    /// Windows 11 XAML context menus (`Xaml_WindowedPopupClass`), toast notifications
    /// (`Windows.UI.Core.CoreWindow`), popups, tooltips, and shell host overlays so Zly NEVER
    /// draws a stray DWM border box around Windows menus or notifications!
    fn is_styleable_app_window(hwnd: HWND) -> bool {
        if hwnd.is_invalid() {
            return false;
        }
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return false;
            }
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            // Must have a real window caption AND not be a toolwindow / noactivate popup
            if (style & WS_CAPTION.0) != WS_CAPTION.0 {
                return false;
            }
            if (ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)) != 0 {
                return false;
            }
            if (style & WS_POPUP.0) != 0 && (style & WS_THICKFRAME.0) == 0 {
                return false;
            }
        }
        let class = window_class_name(hwnd);
        if matches!(
            class.as_str(),
            "Xaml_WindowedPopupClass"
                | "Windows.UI.Core.CoreWindow"
                | "Windows.UI.Input.InputSite.WindowClass"
                | "TopLevelWindowForOverflowXamlIsland"
                | "PopupHost"
                | "#32768"
                | "NotifyIconOverflowWindow"
                | "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "ForegroundStaging"
                | "ApplicationManager_DesktopShellWindow"
        ) || class.contains("Xaml")
            || class.contains("Popup")
            || class.contains("Tooltip")
        {
            return false;
        }
        if let Some(exe) = query_window_exe_path(hwnd) {
            let lower = exe.to_ascii_lowercase();
            if lower.ends_with("\\shellexperiencehost.exe")
                || lower.ends_with("\\startmenuexperiencehost.exe")
                || lower.ends_with("\\searchhost.exe")
                || lower.ends_with("\\textinputhost.exe")
                || lower.ends_with("\\screenclippinghost.exe")
                || lower.ends_with("\\snippingtool.exe")
                || lower.ends_with("\\lockapp.exe")
                || lower.ends_with("\\applicationframehost.exe")
            {
                return false;
            }
        }
        true
    }

    /// Returns true if `hwnd_raw` is a normal visible non-fullscreen user app window eligible
    /// for Zly's floating macOS Traffic-Light window controls (`● ● ●`).
    pub fn is_chrome_eligible_window(hwnd_raw: isize, exclude_hwnds: &[isize]) -> bool {
        if hwnd_raw == 0 || exclude_hwnds.contains(&hwnd_raw) {
            return false;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        if !Self::is_styleable_app_window(hwnd) {
            return false;
        }
        unsafe {
            if IsIconic(hwnd).as_bool() {
                return false;
            }
        }
        let Some([_, _, w, h]) = Self::window_extended_frame_bounds(hwnd_raw) else {
            return false;
        };
        w >= 320 && h >= 160
    }

    /// Returns the exact visible outer bounds `[x, y, w, h]` of `hwnd_raw` in physical pixels
    /// (`DWMWA_EXTENDED_FRAME_BOUNDS` strips Windows 11's invisible 7px resize shadow margins!).
    pub fn window_extended_frame_bounds(hwnd_raw: isize) -> Option<[i32; 4]> {
        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let mut r = RECT::default();
        let ok = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut r as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok()
                || GetWindowRect(hwnd, &mut r).is_ok()
        };
        if !ok {
            return None;
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0 || h <= 0 {
            return None;
        }
        Some([r.left, r.top, w, h])
    }

    /// Toggles maximize/restore on an external application window (Green macOS traffic light).
    pub fn toggle_maximize_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            if IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    /// Ultra-fast (~15ns) check whether an external HWND is currently minimized (`IsIconic`).
    pub fn is_window_minimized(hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        unsafe { IsIconic(HWND(hwnd_raw as *mut _)).as_bool() }
    }

    pub fn minimize_window_instant(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let disable: BOOL = BOOL(1);
        let enable: BOOL = BOOL(0);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &disable as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            // Wait 1 VSync so DWM commits the instant minimize BEFORE re-enabling transitions!
            let _ = DwmFlush();
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &enable as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
    }

    /// Computes the exact physical pixel rectangle `[x, y, w, h]` for a `WindowSnapMode`
    /// inside `metrics` work area with `gap_px` macOS breathing margins.
    /// Shared single source of truth for BOTH Zly Ghost Preview and actual `snap_window()`!
    pub fn snap_zone_rect(mode: WindowSnapMode, metrics: MonitorMetrics, gap_px: i32) -> [i32; 4] {
        let wx = metrics.work_x;
        let wy = metrics.work_y;
        let ww = metrics.work_w as i32;
        let wh = metrics.work_h as i32;
        let g = gap_px.max(0);
        match mode {
            WindowSnapMode::Maximize => [wx, wy, ww, wh],
            WindowSnapMode::LeftHalf => [wx + g, wy + g, (ww - g * 3) / 2, wh - g * 2],
            WindowSnapMode::RightHalf => {
                let half = (ww - g * 3) / 2;
                [wx + g * 2 + half, wy + g, ww - g * 3 - half, wh - g * 2]
            }
            WindowSnapMode::TopHalf => [wx + g, wy + g, ww - g * 2, (wh - g * 3) / 2],
            WindowSnapMode::BottomHalf => {
                let half = (wh - g * 3) / 2;
                [wx + g, wy + g * 2 + half, ww - g * 2, wh - g * 3 - half]
            }
            WindowSnapMode::Left65 => {
                let left_w = ((ww - g * 3) as f32 * 0.65).round() as i32;
                [wx + g, wy + g, left_w, wh - g * 2]
            }
            WindowSnapMode::Right35 => {
                let left_w = ((ww - g * 3) as f32 * 0.65).round() as i32;
                [wx + g * 2 + left_w, wy + g, ww - g * 3 - left_w, wh - g * 2]
            }
            WindowSnapMode::ThirdLeft => {
                let tw = (ww - g * 4) / 3;
                [wx + g, wy + g, tw, wh - g * 2]
            }
            WindowSnapMode::ThirdCenter => {
                let tw = (ww - g * 4) / 3;
                [wx + g * 2 + tw, wy + g, tw, wh - g * 2]
            }
            WindowSnapMode::ThirdRight => {
                let tw = (ww - g * 4) / 3;
                [wx + g * 3 + tw * 2, wy + g, ww - g * 4 - tw * 2, wh - g * 2]
            }
            WindowSnapMode::TopLeft => {
                let hw = (ww - g * 3) / 2;
                let hh = (wh - g * 3) / 2;
                [wx + g, wy + g, hw, hh]
            }
            WindowSnapMode::TopRight => {
                let hw = (ww - g * 3) / 2;
                let hh = (wh - g * 3) / 2;
                [wx + g * 2 + hw, wy + g, ww - g * 3 - hw, hh]
            }
            WindowSnapMode::BottomLeft => {
                let hw = (ww - g * 3) / 2;
                let hh = (wh - g * 3) / 2;
                [wx + g, wy + g * 2 + hh, hw, wh - g * 3 - hh]
            }
            WindowSnapMode::BottomRight => {
                let hw = (ww - g * 3) / 2;
                let hh = (wh - g * 3) / 2;
                [wx + g * 2 + hw, wy + g * 2 + hh, ww - g * 3 - hw, wh - g * 3 - hh]
            }
            WindowSnapMode::Center75 => {
                let cw = (ww * 3) / 4;
                let ch = (wh * 4) / 5;
                [wx + (ww - cw) / 2, wy + (wh - ch) / 2, cw, ch]
            }
        }
    }

    /// Hybrid Window Manager (GlazeWM / Komorebi / Loop style):
    /// Snaps a single window cleanly inside the live monitor work area with macOS breathing gaps
    /// AND compensates for Windows 11's invisible 7px DWM resize shadow margin so edges align razor-flush!
    pub fn snap_window(hwnd_raw: isize, mode: WindowSnapMode, gap_px: i32) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let m = Self::primary_monitor_metrics();

        unsafe {
            if mode == WindowSnapMode::Maximize {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                let _ = SetForegroundWindow(hwnd);
                return;
            }
            if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let [tx, ty, tw, th] = Self::snap_zone_rect(mode, m, gap_px);
            // Measure invisible DWM resize shadow padding (`GetWindowRect` vs `DWMWA_EXTENDED_FRAME_BOUNDS`)
            let mut wr = RECT::default();
            let mut ef = RECT::default();
            let (pad_l, pad_t, pad_r, pad_b) = if GetWindowRect(hwnd, &mut wr).is_ok()
                && DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut ef as *mut _ as *mut _,
                    std::mem::size_of::<RECT>() as u32,
                )
                .is_ok()
            {
                (
                    (ef.left - wr.left).clamp(0, 16),
                    (ef.top - wr.top).clamp(0, 16),
                    (wr.right - ef.right).clamp(0, 16),
                    (wr.bottom - ef.bottom).clamp(0, 16),
                )
            } else {
                (0, 0, 0, 0)
            };
            let _ = SetWindowPos(
                hwnd,
                None,
                tx - pad_l,
                ty - pad_t,
                (tw + pad_l + pad_r).max(320),
                (th + pad_t + pad_b).max(240),
                SWP_NOZORDER | SWP_FRAMECHANGED,
            );
            let _ = SetForegroundWindow(hwnd);
        }
    }

    /// Cleanly dismisses Windows 11's native Task View (`XamlExplorerHostIslandWindow` / `MultitaskingViewFrame`)
    /// if it popped up concurrently with Zly Mission Control on a 3/4-finger touchpad swipe.
    pub fn dismiss_native_task_view() {
        unsafe {
            for cls in [w!("XamlExplorerHostIslandWindow"), w!("MultitaskingViewFrame")] {
                let mut cur = HWND::default();
                while let Ok(h) = FindWindowExW(None, Some(cur), cls, None) {
                    if h.is_invalid() {
                        break;
                    }
                    cur = h;
                    if IsWindowVisible(h).as_bool() {
                        let _ = ShowWindow(h, SW_HIDE);
                    }
                }
            }
        }
    }

    /// Hybrid BSP Auto-Tiler (GlazeWM / Komorebi master-stack layout):
    /// Cleanly tiles all visible non-minimized user windows inside the monitor work area with
    /// macOS-style `gap_px` spacing (Master 52% left, stacked right 48%).
    pub fn tile_windows_bsp(exclude_hwnds: &[isize], gap_px: i32) -> usize {
        let apps: Vec<RunningAppInfo> = Self::list_running_apps(exclude_hwnds)
            .into_iter()
            .filter(|a| !a.is_minimized)
            .take(5)
            .collect();
        let n = apps.len();
        if n == 0 {
            return 0;
        }
        let m = Self::primary_monitor_metrics();
        let wx = m.work_x;
        let wy = m.work_y;
        let ww = m.work_w as i32;
        let wh = m.work_h as i32;
        let g = gap_px.max(0);

        if n == 1 {
            Self::snap_window(apps[0].hwnd, WindowSnapMode::Center75, g);
            return 1;
        }

        let master_w = ((ww - g * 3) as f32 * 0.52).round() as i32;
        let stack_w = ww - g * 3 - master_w;
        let stack_count = (n - 1) as i32;
        let stack_h = (wh - g * (stack_count + 1)) / stack_count;

        for (i, app) in apps.iter().enumerate() {
            let hwnd = HWND(app.hwnd as *mut _);
            unsafe {
                if IsZoomed(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let (x, y, w, h) = if i == 0 {
                    (wx + g, wy + g, master_w, wh - g * 2)
                } else {
                    let si = (i - 1) as i32;
                    let sy = wy + g + si * (stack_h + g);
                    let sh = if si == stack_count - 1 {
                        (wy + wh - g) - sy
                    } else {
                        stack_h
                    };
                    (wx + g * 2 + master_w, sy, stack_w, sh)
                };
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    w.max(300),
                    h.max(200),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
        n
    }

    /// Gently shifts any visible user app window whose top edge is trapped behind Zly's Top Menu
    /// Bar (`rect.top < work_y`) cleanly down into the active Desktop Work Area!
    /// Prevents already-open maximized or floating windows (Antigravity, Explorer, Chrome) from
    /// ever having their titlebar or `File Edit` menu covered by the Top Bar!
    pub fn clamp_windows_into_work_area(exclude_hwnds: &[isize]) {
        let m = Self::primary_monitor_metrics();
        let wx = m.work_x;
        let wy = m.work_y;
        let ww = m.work_w as i32;
        let wh = m.work_h as i32;
        if ww <= 0 || wh <= 0 {
            return;
        }
        for app in Self::list_running_apps(exclude_hwnds) {
            if app.is_minimized {
                continue;
            }
            let hwnd = HWND(app.hwnd as *mut _);
            let Some([ax, ay, aw, ah]) = Self::window_extended_frame_bounds(app.hwnd) else {
                continue;
            };
            let is_max = unsafe { IsZoomed(hwnd).as_bool() };
            if is_max {
                if ay < wy - 2 || (ay + ah) > (wy + wh + 6) {
                    unsafe {
                        // Re-trigger clean maximize against the updated AppBar work area!
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                    }
                }
            } else if ay < wy {
                let new_y = wy;
                let new_h = ah.min(wh).max(200);
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        ax.max(wx),
                        new_y,
                        aw.min(ww).max(300),
                        new_h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    /// Cleanly minimizes all open user application windows (Show Desktop).
    pub fn minimize_all_user_windows(exclude_hwnds: &[isize]) {
        for app in Self::list_running_apps(exclude_hwnds) {
            if !app.is_minimized {
                Self::minimize_window_instant(app.hwnd);
            }
        }
    }

    /// Restores and focuses an external application window.
    pub fn restore_and_focus_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    /// Returns true if `hwnd_raw` is currently the active focused window (so clicking its Dock
    /// icon should trigger Genie Minimize rather than Focus).
    pub fn is_window_active_for_toggle(hwnd_raw: isize, last_external_fg: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                return false;
            }
            let fg = GetForegroundWindow();
            let fg_raw = fg.0 as isize;
            let fg_root = if !fg.is_invalid() {
                GetAncestor(fg, GA_ROOTOWNER).0 as isize
            } else {
                0
            };
            let mut target_pid = 0u32;
            let mut fg_pid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut target_pid));
            if !fg.is_invalid() {
                let _ = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
            fg_raw == hwnd_raw
                || fg_root == hwnd_raw
                || (target_pid != 0 && fg_pid == target_pid)
                || (last_external_fg != 0 && last_external_fg == hwnd_raw)
        }
    }

    /// Returns the raw foreground HWND (fast 20ns check for instant border styling on focus change).
    pub fn foreground_hwnd_raw() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    /// Applies optional hairline DWM border (`DWMWA_BORDER_COLOR`) to standard captioned apps
    /// while strictly leaving Windows 11's native caption/tab bar (`DWMWA_CAPTION_COLOR`,
    /// `DWMWA_TEXT_COLOR`) and corner preference untouched so Mica/tabbed apps (File Explorer,
    /// Chrome, Terminal, WinUI 3) never suffer black caption-band slicing.
    pub fn apply_dwm_style_to_hwnd(hwnd_raw: isize, _caption_rgb: [u8; 3], border_rgb: [u8; 3]) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        if !Self::is_styleable_app_window(hwnd) {
            return;
        }
        let default_color: u32 = 0xFFFF_FFFF; // DWMWA_COLOR_DEFAULT
        // COLORREF = 0x00BBGGRR
        let border_color: u32 =
            ((border_rgb[2] as u32) << 16) | ((border_rgb[1] as u32) << 8) | (border_rgb[0] as u32);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border_color as *const _ as *const _,
                std::mem::size_of_val(&border_color) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &default_color as *const _ as *const _,
                std::mem::size_of_val(&default_color) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TEXT_COLOR,
                &default_color as *const _ as *const _,
                std::mem::size_of_val(&default_color) as u32,
            );
        }
    }

    /// Safely applies optional hairline DWM border to external top-level app windows
    /// without mutating native Windows 11 caption/titlebar rendering (ZERO DLL injection!).
    pub fn apply_macos_dwm_style_to_apps(
        exclude_hwnds: &[isize],
        caption_rgb: [u8; 3],
        border_rgb: [u8; 3],
    ) {
        let apps = Self::list_running_apps(exclude_hwnds);
        for app in apps {
            if app.is_minimized {
                continue;
            }
            Self::apply_dwm_style_to_hwnd(app.hwnd, caption_rgb, border_rgb);
        }
    }

    /// Restores 100% pure native Windows 11 DWM border, caption, text, and corner attributes
    /// on all external app windows (`DWMWA_COLOR_DEFAULT` + `DWMWCP_DEFAULT`).
    pub fn reset_macos_dwm_style_on_apps(exclude_hwnds: &[isize]) {
        use windows::Win32::Graphics::Dwm::DWMWCP_DEFAULT;
        let default_color: u32 = 0xFFFF_FFFF; // DWMWA_COLOR_DEFAULT
        let default_corner = DWMWCP_DEFAULT;
        let apps = Self::list_running_apps(exclude_hwnds);
        for app in apps {
            let hwnd = HWND(app.hwnd as *mut _);
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &default_corner as *const _ as *const _,
                    std::mem::size_of_val(&default_corner) as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_BORDER_COLOR,
                    &default_color as *const _ as *const _,
                    std::mem::size_of_val(&default_color) as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CAPTION_COLOR,
                    &default_color as *const _ as *const _,
                    std::mem::size_of_val(&default_color) as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_TEXT_COLOR,
                    &default_color as *const _ as *const _,
                    std::mem::size_of_val(&default_color) as u32,
                );
            }
        }
    }

}

pub(super) fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize]).trim().to_owned()
}

pub(super) fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

pub(super) fn query_window_exe_path(hwnd: HWND) -> Option<String> {
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if ok && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

pub(super) fn query_window_aumid(hwnd: HWND) -> Option<String> {
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut len: u32 = 256;
        let mut buf = [0u16; 256];
        let rc = GetApplicationUserModelId(handle, &mut len, Some(PWSTR(buf.as_mut_ptr())));
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if rc.0 == 0 && len > 1 {
            let s = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}

/// Computes non-overlapping, left-to-right horizontal spans `[x0, x1]` (`0.0..=1.0`) from
/// front-to-back Z-ordered bottom-touching windows whenever their union covers >= 88% of width.
pub(crate) fn compute_harmony_coverage_spans(z_ordered: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut visible: Vec<[f32; 2]> = Vec::with_capacity(6);
    for &[a0, a1] in z_ordered {
        let mut rem = vec![[a0.clamp(0.0, 1.0), a1.clamp(0.0, 1.0)]];
        for &[c0, c1] in &visible {
            let mut next = Vec::with_capacity(rem.len() + 1);
            for [r0, r1] in rem {
                if r1 <= c0 || r0 >= c1 {
                    next.push([r0, r1]);
                } else {
                    if r0 < c0 {
                        next.push([r0, c0]);
                    }
                    if r1 > c1 {
                        next.push([c1, r1]);
                    }
                }
            }
            rem = next;
        }
        for seg in rem {
            if seg[1] - seg[0] >= 0.08 {
                visible.push(seg);
            }
        }
    }
    if visible.is_empty() {
        return Vec::new();
    }
    visible.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let total_cov: f32 = visible.iter().map(|s| s[1] - s[0]).sum();
    if total_cov < 0.88 {
        return Vec::new();
    }
    // Snap tiny edge/seam gaps (< 3%) so split-screen Dock harmony meets razor-flush with zero slit!
    if let Some(first) = visible.first_mut()
        && first[0] < 0.03
    {
        first[0] = 0.0;
    }
    if let Some(last) = visible.last_mut()
        && last[1] > 0.97
    {
        last[1] = 1.0;
    }
    for i in 0..visible.len().saturating_sub(1) {
        let gap = visible[i + 1][0] - visible[i][1];
        if gap > 0.0 && gap < 0.03 {
            let mid = (visible[i][1] + visible[i + 1][0]) * 0.5;
            visible[i][1] = mid;
            visible[i + 1][0] = mid;
        }
    }
    visible.truncate(4);
    visible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harmony_spans_detects_split_and_thirds_layouts() {
        assert_eq!(
            compute_harmony_coverage_spans(&[[0.0, 0.5], [0.5, 1.0]]),
            vec![[0.0, 0.5], [0.5, 1.0]]
        );
        assert_eq!(
            compute_harmony_coverage_spans(&[[0.0, 0.65], [0.65, 1.0]]),
            vec![[0.0, 0.65], [0.65, 1.0]]
        );
        assert_eq!(
            compute_harmony_coverage_spans(&[[0.0, 0.333], [0.333, 0.667], [0.667, 1.0]]),
            vec![[0.0, 0.333], [0.333, 0.667], [0.667, 1.0]]
        );
        // Single floating window covering 50% must NOT trigger App Harmony
        assert!(compute_harmony_coverage_spans(&[[0.25, 0.75]]).is_empty());
    }
}

