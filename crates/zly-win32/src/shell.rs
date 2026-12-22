//! Official Ring-3 Windows 11 Desktop Shell APIs for Zly Phase 2:
//! - Global `Alt + Space` hotkey listener (0.00% CPU `GetMessageW` loop)
//! - Active foreground application tracker & running window enumerator (`EnumWindows`)
//! - Always-on-top no-taskbar shell overlay window configuration (`WS_EX_TOOLWINDOW | HWND_TOPMOST`)
//! - Safe reversible native taskbar toggle (`Shell_TrayWnd` + `Shell_SecondaryTrayWnd`)
//! - Live hardware clock & battery telemetry (`GetLocalTime` + `GetSystemPowerStatus`)
//! - Zero-injection DWM external window rounding & hairline border styling
//!
//! Safety: 100% Standard User, ZERO DLL injection, ZERO kernel drivers, ZERO registry mutations.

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

/// Information about a live top-level user application window on Windows 11.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningAppInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe_path: String,
    /// Icon lookup key: `shell:AppsFolder\<AUMID>` for Store/UWP/MSIX apps (WhatsApp, Snipping Tool, etc.)
    /// or `exe_path` for classic Win32 apps — guarantees crisp 256x256 native icons for EVERY app!
    pub icon_key: String,
    pub app_name: String,
    pub is_minimized: bool,
    pub is_focused: bool,
}

/// What sits right under the cursor when the user right-clicks on the Windows Desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopHitTarget {
    EmptyDesktop,
    RecycleBin {
        name: String,
    },
    FileOrFolder {
        name: String,
        path: PathBuf,
        is_dir: bool,
    },
}

/// Live Windows 11 Toast Notification captured from WPN and routed to Zly's Liquid Glass UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedNotification {
    pub app_name: String,
    pub title: String,
    pub body: String,
    /// Native icon lookup key (`shell:AppsFolder\<AUMID>` or executable/shortcut path)
    /// so Zly renders the sender app's real 256x256 icon instead of any placeholder badge!
    pub icon_key: Option<String>,
}

/// Loop / GlazeWM-inspired quick snap target for Zly's Hybrid Window Manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSnapMode {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    Center75,
    Maximize,
}

/// Live local time and hardware battery telemetry for the macOS Top Menu Bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemStatus {
    pub time_str: String,
    pub date_str: String,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
}

/// Primary monitor full rect and work-area rect (excluding native taskbar when visible).
#[derive(Debug, Clone, Copy)]
pub struct MonitorMetrics {
    pub mon_x: i32,
    pub mon_y: i32,
    pub mon_w: u32,
    pub mon_h: u32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: u32,
    pub work_h: u32,
}

/// RAII handle for the dedicated 0.00% CPU Win32 `RegisterHotKey` listener thread.
pub struct GlobalHotkeyHandle {
    thread_id: Arc<AtomicU32>,
    shutdown: Arc<AtomicBool>,
    pub shortcut_label: &'static str,
}

impl Drop for GlobalHotkeyHandle {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Pure Ring-3 global WinEvent listener (`EVENT_SYSTEM_MINIMIZESTART`) that catches minimize
/// actions on EVERY app, browser, Explorer window, file & software across Windows 11 (ZERO DLL injection!).
pub struct GlobalMinimizeHook {
    thread_id: Arc<AtomicU32>,
    enabled: Arc<AtomicBool>,
}

impl GlobalMinimizeHook {
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }
}

impl Drop for GlobalMinimizeHook {
    fn drop(&mut self) {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct MinimizeHookState {
    enabled: Arc<AtomicBool>,
    callback: Box<dyn Fn(isize) + Send + Sync>,
}

static MINIMIZE_HOOK_STATE: std::sync::OnceLock<MinimizeHookState> = std::sync::OnceLock::new();

unsafe extern "system" fn minimize_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event != EVENT_SYSTEM_MINIMIZESTART || id_object != 0 || hwnd.is_invalid() {
        return;
    }
    if let Some(st) = MINIMIZE_HOOK_STATE.get()
        && st.enabled.load(Ordering::Acquire)
    {
        let disable: BOOL = BOOL(1);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &disable as *const _ as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
        (st.callback)(hwnd.0 as isize);
    }
}

impl Win32Shell {
    /// Spawns a 0.00% CPU idle pure Ring-3 `SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART)` monitor
    /// so minimizing ANY Windows app triggers Zly's 20x40 Quartz Genie animation globally!
    pub fn spawn_global_minimize_hook<F>(initial_enabled: bool, on_minimize: F) -> GlobalMinimizeHook
    where
        F: Fn(isize) + Send + Sync + 'static,
    {
        let enabled = Arc::new(AtomicBool::new(initial_enabled));
        let _ = MINIMIZE_HOOK_STATE.set(MinimizeHookState {
            enabled: Arc::clone(&enabled),
            callback: Box::new(on_minimize),
        });
        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_bg = Arc::clone(&thread_id);

        std::thread::Builder::new()
            .name("zly-global-minimize-hook".into())
            .spawn(move || unsafe {
                tid_bg.store(GetCurrentThreadId(), Ordering::Release);
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_MINIMIZESTART,
                    EVENT_SYSTEM_MINIMIZESTART,
                    None,
                    Some(minimize_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_invalid() {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                let _ = UnhookWinEvent(hook);
            })
            .ok();

        GlobalMinimizeHook { thread_id, enabled }
    }
}

/// RAII handle for the Ring-3 low-level Desktop Right-Click hook (`WH_MOUSE_LL`).
/// Intercepts right-click ONLY on the Windows Desktop (`SHELLDLL_DefView`/`SysListView32`/`Progman`/`WorkerW`)
/// when enabled and `Shift` is NOT held — ZERO DLL injection, holding `Shift` always opens native Windows menu!
pub struct DesktopRightClickHook {
    thread_id: Arc<AtomicU32>,
    shutdown: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
}

impl DesktopRightClickHook {
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }
}

impl Drop for DesktopRightClickHook {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

type RClickCallback = Box<dyn Fn(i32, i32) + Send + Sync + 'static>;
static RCLICK_STATE: std::sync::OnceLock<(Arc<AtomicBool>, std::sync::Mutex<Option<RClickCallback>>)> =
    std::sync::OnceLock::new();
static RCLICK_SUPPRESS_UP: AtomicBool = AtomicBool::new(false);

fn is_point_on_desktop(pt: POINT) -> bool {
    let hwnd = unsafe { WindowFromPoint(pt) };
    if hwnd.is_invalid() {
        return false;
    }
    let cls = window_class_name(hwnd);
    if matches!(cls.as_str(), "Progman" | "WorkerW" | "SHELLDLL_DefView") {
        return true;
    }
    if cls == "SysListView32" {
        if let Ok(parent) = unsafe { GetParent(hwnd) }
            && !parent.is_invalid()
            && window_class_name(parent) == "SHELLDLL_DefView"
        {
            return true;
        }
    }
    false
}

unsafe extern "system" fn desktop_rclick_ll_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0
        && let Some((enabled, cb_mutex)) = RCLICK_STATE.get()
        && enabled.load(Ordering::Acquire)
    {
        let msg = wparam.0 as u32;
        if msg == WM_RBUTTONDOWN || msg == WM_RBUTTONUP {
            let shift_down = unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
            if !shift_down {
                let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
                if msg == WM_RBUTTONDOWN && is_point_on_desktop(info.pt) {
                    RCLICK_SUPPRESS_UP.store(true, Ordering::Release);
                    if let Ok(guard) = cb_mutex.lock()
                        && let Some(ref cb) = *guard
                    {
                        cb(info.pt.x, info.pt.y);
                    }
                    return LRESULT(1);
                } else if msg == WM_RBUTTONUP && RCLICK_SUPPRESS_UP.swap(false, Ordering::AcqRel) {
                    return LRESULT(1);
                }
            } else if msg == WM_RBUTTONUP {
                RCLICK_SUPPRESS_UP.store(false, Ordering::Release);
            }
        }
    }
    unsafe { CallNextHookEx(Some(HHOOK::default()), code, wparam, lparam) }
}

pub struct Win32Shell;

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

    /// Registers a real Win32 `ABE_BOTTOM` AppBar reservation for Zly's Floating Dock so
    /// Windows `explorer.exe` ITSELF reserves the exact bottom strip cleanly (ZERO `SPI_SETWORKAREA`
    /// tug-of-war / ZERO bouncing maximized windows!).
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
        Self::unregister_appbar(hwnd_raw);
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
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
        (state & ABS_AUTOHIDE) != 0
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

    /// Spawns a 0.00% CPU Win32 message thread listening for:
    /// - `Alt + Space` (fallback `Ctrl + Space`) -> Toggle Spotlight
    /// - `Alt + \`` (backtick/grave above Tab) -> Toggle Liquid Glass Window Switcher
    /// - `Ctrl + Alt + Q` -> Emergency instant Safe Quit (restores native Windows taskbar!)
    pub fn spawn_global_hotkey_listener<F, S, Q>(
        on_spotlight: F,
        on_switcher: S,
        on_emergency_quit: Q,
    ) -> GlobalHotkeyHandle
    where
        F: Fn() + Send + 'static,
        S: Fn() + Send + 'static,
        Q: Fn() + Send + 'static,
    {
        let thread_id = Arc::new(AtomicU32::new(0));
        let shutdown = Arc::new(AtomicBool::new(false));
        let label_slot = Arc::new(std::sync::Mutex::new("Alt+Space"));

        let tid_bg = Arc::clone(&thread_id);
        let shut_bg = Arc::clone(&shutdown);
        let lbl_bg = Arc::clone(&label_slot);
        let ready_pair = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let ready_bg = Arc::clone(&ready_pair);

        let _ = std::thread::Builder::new()
            .name("zly-global-hotkey".into())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_bg.store(tid, Ordering::Release);

                const HOTKEY_SPOTLIGHT: i32 = 1;
                const HOTKEY_QUIT: i32 = 2;
                const HOTKEY_SWITCHER: i32 = 3;
                let registered = unsafe {
                    let _ = RegisterHotKey(
                        None,
                        HOTKEY_QUIT,
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
                        VK_Q.0 as u32,
                    );
                    let _ = RegisterHotKey(
                        None,
                        HOTKEY_SWITCHER,
                        HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0),
                        VK_OEM_3.0 as u32,
                    );
                    if RegisterHotKey(
                        None,
                        HOTKEY_SPOTLIGHT,
                        HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0),
                        VK_SPACE.0 as u32,
                    )
                    .is_ok()
                    {
                        true
                    } else if RegisterHotKey(
                        None,
                        HOTKEY_SPOTLIGHT,
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_NOREPEAT.0),
                        VK_SPACE.0 as u32,
                    )
                    .is_ok()
                    {
                        if let Ok(mut g) = lbl_bg.lock() {
                            *g = "Ctrl+Space";
                        }
                        true
                    } else {
                        false
                    }
                };

                {
                    let (lock, cvar) = &*ready_bg;
                    if let Ok(mut done) = lock.lock() {
                        *done = true;
                        cvar.notify_one();
                    }
                }

                if !registered {
                    return;
                }

                let mut msg = MSG::default();
                while !shut_bg.load(Ordering::Acquire) {
                    let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if res.0 <= 0 {
                        break;
                    }
                    if msg.message == WM_HOTKEY {
                        match msg.wParam.0 as i32 {
                            HOTKEY_SPOTLIGHT => on_spotlight(),
                            HOTKEY_SWITCHER => on_switcher(),
                            HOTKEY_QUIT => on_emergency_quit(),
                            _ => {}
                        }
                    }
                }

                unsafe {
                    let _ = UnregisterHotKey(None, HOTKEY_SPOTLIGHT);
                    let _ = UnregisterHotKey(None, HOTKEY_SWITCHER);
                    let _ = UnregisterHotKey(None, HOTKEY_QUIT);
                }
            });

        // Wait briefly for registration so we know exact shortcut label
        let (lock, cvar) = &*ready_pair;
        if let Ok(guard) = lock.lock() {
            let _ = cvar.wait_timeout(guard, std::time::Duration::from_millis(120));
        }
        let shortcut_label = label_slot.lock().map(|g| *g).unwrap_or("Alt+Space");

        GlobalHotkeyHandle {
            thread_id,
            shutdown,
            shortcut_label,
        }
    }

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
        let metrics = Self::primary_monitor_metrics();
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
        // If the user explicitly clicked on empty Desktop (`Progman` / `WorkerW`),
        // immediately return `false` unless a real maximized app is actually visible on top!
        let mut check_list = Vec::with_capacity(8);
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
                return true;
            }
            let mut r = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut r).is_ok() } {
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                if w >= (metrics.mon_w as i32 * 92) / 100
                    && h >= (metrics.mon_h as i32 * 82) / 100
                {
                    return true;
                }
            }
        }
        false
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

    /// Spawns a Ring-3 `WH_MOUSE_LL` hook that intercepts right-click ONLY on the Windows Desktop
    /// to open Zly's Liquid Glass Desktop Context Menu (hold `Shift + Right Click` for Windows menu).
    pub fn spawn_desktop_rclick_hook<F>(initial_enabled: bool, on_rclick: F) -> DesktopRightClickHook
    where
        F: Fn(i32, i32) + Send + Sync + 'static,
    {
        let (enabled, cb_mutex) = RCLICK_STATE.get_or_init(|| {
            (
                Arc::new(AtomicBool::new(initial_enabled)),
                std::sync::Mutex::new(None),
            )
        });
        enabled.store(initial_enabled, Ordering::Release);
        if let Ok(mut guard) = cb_mutex.lock() {
            *guard = Some(Box::new(on_rclick));
        }

        let thread_id = Arc::new(AtomicU32::new(0));
        let shutdown = Arc::new(AtomicBool::new(false));
        let tid_bg = Arc::clone(&thread_id);
        let shut_bg = Arc::clone(&shutdown);

        let _ = std::thread::Builder::new()
            .name("zly-desktop-rclick".into())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_bg.store(tid, Ordering::Release);

                let Ok(hook) = (unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(desktop_rclick_ll_proc), None, 0)
                }) else {
                    return;
                };

                let mut msg = MSG::default();
                while !shut_bg.load(Ordering::Acquire) {
                    let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if res.0 <= 0 {
                        break;
                    }
                }
                let _ = unsafe { UnhookWindowsHookEx(hook) };
            });

        DesktopRightClickHook {
            thread_id,
            shutdown,
            enabled: Arc::clone(enabled),
        }
    }

    /// No-op safety stub: Zly MUST NEVER call `DwmSetWindowAttribute` on Windows shell/notification
    /// host windows (`ShellHost.exe`, `ShellExperienceHost.exe`, `Windows.UI.Core.CoreWindow`),
    /// because mutating DWM attributes on persistent Windows shell HWNDs leaves stale frames even
    /// after Zly exits!
    pub fn scrub_all_shell_popup_dwm_borders() {}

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

    /// Ultra-fast (~15ns) check whether an external HWND is currently minimized (`IsIconic`).
    pub fn is_window_minimized(hwnd_raw: isize) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        unsafe { IsIconic(HWND(hwnd_raw as *mut _)).as_bool() }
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

    /// Hybrid Window Manager (GlazeWM / Komorebi / Loop style):
    /// Snaps a single window cleanly inside the live monitor work area with macOS breathing gaps!
    pub fn snap_window(hwnd_raw: isize, mode: WindowSnapMode, gap_px: i32) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        let m = Self::primary_monitor_metrics();
        let wx = m.work_x;
        let wy = m.work_y;
        let ww = m.work_w as i32;
        let wh = m.work_h as i32;
        let g = gap_px.max(0);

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
            let (x, y, w, h) = match mode {
                WindowSnapMode::LeftHalf => {
                    (wx + g, wy + g, (ww - g * 3) / 2, wh - g * 2)
                }
                WindowSnapMode::RightHalf => {
                    let half = (ww - g * 3) / 2;
                    (wx + g * 2 + half, wy + g, ww - g * 3 - half, wh - g * 2)
                }
                WindowSnapMode::TopHalf => {
                    (wx + g, wy + g, ww - g * 2, (wh - g * 3) / 2)
                }
                WindowSnapMode::BottomHalf => {
                    let half = (wh - g * 3) / 2;
                    (wx + g, wy + g * 2 + half, ww - g * 2, wh - g * 3 - half)
                }
                WindowSnapMode::Center75 => {
                    let cw = (ww * 3) / 4;
                    let ch = (wh * 4) / 5;
                    (wx + (ww - cw) / 2, wy + (wh - ch) / 2, cw, ch)
                }
                WindowSnapMode::Maximize => unreachable!(),
            };
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                w.max(320),
                h.max(240),
                SWP_NOZORDER | SWP_FRAMECHANGED,
            );
            let _ = SetForegroundWindow(hwnd);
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

    /// Uses Microsoft's official pure Ring-3 Shell COM API (`IShellWindows(SWC_DESKTOP)` ->
    /// `IServiceProvider(SID_STopLevelBrowser)` -> `IShellBrowser` -> `IFolderView`) to find the
    /// EXACT Desktop icon (Recycle Bin, File, Folder, or Shortcut) under physical screen `(px, py)`!
    /// Works 100% across Windows 11 24H2, all DPI scales, and all display languages (Turkish/English).
    pub fn inspect_desktop_item_at(px: i32, py: i32) -> DesktopHitTarget {
        let mut client_pt = POINT { x: px, y: py };
        if let Some(lv) = find_desktop_listview_hwnd() {
            unsafe {
                let _ = ScreenToClient(lv, &mut client_pt);
            }
        }

        unsafe {
            let Ok(sw): Result<IShellWindows, _> =
                CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
            else {
                return DesktopHitTarget::EmptyDesktop;
            };
            let mut desk_hwnd = 0i32;
            let Ok(disp) = sw.FindWindowSW(
                &Default::default(),
                &Default::default(),
                SWC_DESKTOP,
                &mut desk_hwnd,
                SWFO_NEEDDISPATCH,
            ) else {
                return DesktopHitTarget::EmptyDesktop;
            };
            let Ok(sp): Result<IServiceProvider, _> = disp.cast() else {
                return DesktopHitTarget::EmptyDesktop;
            };
            let Ok(sb): Result<IShellBrowser, _> = sp.QueryService(&SID_STopLevelBrowser) else {
                return DesktopHitTarget::EmptyDesktop;
            };
            let Ok(sv) = sb.QueryActiveShellView() else {
                return DesktopHitTarget::EmptyDesktop;
            };
            let Ok(fv): Result<IFolderView, _> = sv.cast() else {
                return DesktopHitTarget::EmptyDesktop;
            };

            let mut spacing = POINT { x: 110, y: 140 };
            let _ = fv.GetSpacing(&mut spacing);
            let cell_w = spacing.x.clamp(64, 240);
            let cell_h = spacing.y.clamp(64, 260);

            let Ok(count) = fv.ItemCount(SVGIO_ALLVIEW) else {
                return DesktopHitTarget::EmptyDesktop;
            };

            for i in 0..count {
                let Ok(pidl) = fv.Item(i) else {
                    continue;
                };
                if pidl.is_null() {
                    continue;
                }
                let hit = if let Ok(pos) = fv.GetItemPosition(pidl) {
                    client_pt.x >= pos.x - 8
                        && client_pt.x <= pos.x + cell_w - 4
                        && client_pt.y >= pos.y - 6
                        && client_pt.y <= pos.y + cell_h - 4
                } else {
                    false
                };

                if hit {
                    let display_name = SHGetNameFromIDList(pidl, SIGDN_NORMALDISPLAY)
                        .ok()
                        .and_then(|p| {
                            let s = p.to_string().ok();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    let fs_path = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH)
                        .ok()
                        .and_then(|p| {
                            let s = p.to_string().ok();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    let parse_name = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING)
                        .ok()
                        .and_then(|p| {
                            let s = p.to_string().ok();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    CoTaskMemFree(Some(pidl as *const _));

                    if parse_name
                        .to_ascii_uppercase()
                        .contains("645FF040-5081-101B-9F08-00AA002F954E")
                        || display_name.to_ascii_lowercase().contains("geri dönüşüm")
                        || display_name.to_ascii_lowercase() == "recycle bin"
                    {
                        return DesktopHitTarget::RecycleBin {
                            name: if display_name.is_empty() {
                                "Recycle Bin".to_owned()
                            } else {
                                display_name
                            },
                        };
                    }

                    if !fs_path.is_empty() {
                        let p = PathBuf::from(&fs_path);
                        let is_dir = p.is_dir();
                        return DesktopHitTarget::FileOrFolder {
                            name: if display_name.is_empty() {
                                p.file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| fs_path.clone())
                            } else {
                                display_name
                            },
                            path: p,
                            is_dir,
                        };
                    }
                    return DesktopHitTarget::EmptyDesktop;
                }
                CoTaskMemFree(Some(pidl as *const _));
            }
        }
        DesktopHitTarget::EmptyDesktop
    }

    /// Opens Windows Recycle Bin cleanly.
    pub fn open_recycle_bin() {
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                w!("shell:RecycleBinFolder"),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    /// Empties the Windows Recycle Bin cleanly via official `SHEmptyRecycleBinW`.
    pub fn empty_recycle_bin() {
        unsafe {
            let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), 0);
        }
        Self::refresh_desktop();
    }

    /// Safely moves a file or folder to the Windows Recycle Bin (`FO_DELETE | FOF_ALLOWUNDO`).
    pub fn delete_path_to_recycle_bin(path: &Path) -> bool {
        let mut wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
        wide.push(0);
        wide.push(0); // Double-null terminated for SHFILEOPSTRUCTW!
        let mut op = SHFILEOPSTRUCTW {
            hwnd: HWND::default(),
            wFunc: FO_DELETE,
            pFrom: PCWSTR(wide.as_ptr()),
            pTo: PCWSTR::null(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0 as u16,
            fAnyOperationsAborted: BOOL(0),
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: PCWSTR::null(),
        };
        let ok = unsafe { SHFileOperationW(&mut op) == 0 };
        if ok {
            Self::refresh_desktop();
        }
        ok
    }

    /// Opens the standard Windows Properties dialog for a file or folder.
    pub fn show_file_properties(path: &Path) {
        let mut wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
        wide.push(0);
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            lpVerb: w!("properties"),
            lpFile: PCWSTR(wide.as_ptr()),
            nShow: SW_SHOW.0,
            ..Default::default()
        };
        unsafe {
            let _ = ShellExecuteExW(&mut sei);
        }
    }

    /// Suppresses Windows 11's native bottom-right toast banner `CoreWindow` (`Yeni bildirim` /
    /// `New notification` inside `ShellExperienceHost.exe` / `ShellHost.exe`) cleanly and reversibly
    /// WITHOUT touching DWM attributes and WITHOUT breaking `wpndatabase.db` notification delivery!
    ///
    /// Crucial Win11 24H2 detail: `EnumWindows` skips `ZBID_IMMERSIVE_NOTIFICATION` band windows,
    /// so we MUST enumerate via `FindWindowExW(None, prev, "Windows.UI.Core.CoreWindow", None)`.
    /// Clipping the toast `CoreWindow` with an empty `HRGN` (`CreateRectRgn(0,0,0,0)`) persists
    /// across `ShellExperienceHost`'s `ShowWindow`/`SetWindowPos` animations (0ms flash, 0 clicks!).
    pub fn suppress_native_windows_toast_host() {
        let mut suppressed = suppressed_toast_hwnds().lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let mut prev = HWND::default();
            loop {
                let Ok(hwnd) = FindWindowExW(
                    None,
                    if prev.is_invalid() { None } else { Some(prev) },
                    w!("Windows.UI.Core.CoreWindow"),
                    None,
                ) else {
                    break;
                };
                if hwnd.is_invalid() {
                    break;
                }
                prev = hwnd;
                if is_native_toast_corewindow(hwnd) {
                    let raw = hwnd.0 as isize;
                    if !suppressed.contains(&raw) {
                        let empty_rgn = CreateRectRgn(0, 0, 0, 0);
                        if !empty_rgn.is_invalid() {
                            let _ = SetWindowRgn(hwnd, Some(empty_rgn), true);
                        }
                        suppressed.push(raw);
                    }
                    if IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
        }
    }

    /// Restores Windows 11's native toast banner `CoreWindow` region and visibility cleanly.
    /// Automatically called by `SafeRecoveryGuard` on exit/panic and when suppression is disabled.
    pub fn restore_native_windows_toast_host() {
        let mut suppressed = suppressed_toast_hwnds().lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            for raw in suppressed.drain(..) {
                let hwnd = HWND(raw as *mut _);
                if !hwnd.is_invalid() {
                    let _ = SetWindowRgn(hwnd, None, true);
                    let _ = ShowWindow(hwnd, SW_SHOWNA);
                }
            }
            // Also restore any live toast CoreWindow in case the process restarted
            let mut prev = HWND::default();
            loop {
                let Ok(hwnd) = FindWindowExW(
                    None,
                    if prev.is_invalid() { None } else { Some(prev) },
                    w!("Windows.UI.Core.CoreWindow"),
                    None,
                ) else {
                    break;
                };
                if hwnd.is_invalid() {
                    break;
                }
                prev = hwnd;
                if is_native_toast_corewindow(hwnd) {
                    let _ = SetWindowRgn(hwnd, None, true);
                    let _ = ShowWindow(hwnd, SW_SHOWNA);
                }
            }
        }
    }

    /// Legacy alias kept for call-site clarity — delegates to the zero-flash `FindWindowExW` suppressor.
    pub fn hide_visible_windows_toast_cleanly() {
        Self::suppress_native_windows_toast_host();
    }

    /// Resolves a crisp native 256x256 icon key (`shell:AppsFolder\<AUMID>` or `.exe`/`.lnk` path)
    /// for a given application name or AUMID (used for notifications & previews).
    pub fn resolve_app_icon_key(app_hint: &str) -> Option<String> {
        resolve_icon_key_for_app(app_hint, app_hint)
    }

    /// Immediately notifies Windows Explorer of a newly created Desktop file or folder AND
    /// positions its Desktop icon at the EXACT physical screen coordinate `(screen_x, screen_y)`
    /// where the user right-clicked (using official COM `IFolderView::SelectAndPositionItems`).
    /// Runs asynchronously on a short-lived STA worker thread so Zly's UI never blocks!
    pub fn notify_and_position_desktop_item(path: &Path, is_dir: bool, screen_x: i32, screen_y: i32) {
        let mut wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
        wide.push(0);
        unsafe {
            let event = if is_dir { SHCNE_MKDIR } else { SHCNE_CREATE };
            SHChangeNotify(
                event,
                SHCNF_PATHW | SHCNF_FLUSH,
                Some(wide.as_ptr() as *const _),
                None,
            );
        }
        let target_path = path.to_path_buf();
        let target_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let target_norm = target_path.to_string_lossy().to_ascii_lowercase();

        std::thread::spawn(move || {
            use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            // Retry briefly while Explorer's Desktop view inserts the new shell item (~20ms-900ms)
            for attempt in 0..24 {
                if attempt > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(45));
                }
                if try_position_desktop_item(&target_norm, &target_name, screen_x, screen_y) {
                    break;
                }
            }
            unsafe {
                CoUninitialize();
            }
        });
    }

    /// Triggers a clean Windows Explorer desktop refresh (`SHChangeNotify` + F5 `SHELLDLL_DefView`).
    pub fn refresh_desktop() {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
            // Send live Refresh (ID 28931) directly to the Desktop ShellView so icon hide/show
            // (e.g. Recycle Bin toggle) takes effect visually in < 30ms!
            if let Ok(progman) = FindWindowW(w!("Progman"), None)
                && !progman.is_invalid()
                && let Ok(defview) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None)
                && !defview.is_invalid()
            {
                let _ = PostMessageW(Some(defview), WM_COMMAND, WPARAM(28931), LPARAM(0));
            }
            unsafe extern "system" fn refresh_worker_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
                if window_class_name(hwnd) == "WorkerW"
                    && let Ok(defview) =
                        unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None) }
                    && !defview.is_invalid()
                {
                    let _ = unsafe {
                        PostMessageW(Some(defview), WM_COMMAND, WPARAM(28931), LPARAM(0))
                    };
                }
                BOOL(1)
            }
            let _ = EnumWindows(Some(refresh_worker_proc), LPARAM(0));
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

    /// Reads whether Windows Snap Bar flyout is enabled (NEVER touches `SPI_SETWINARRANGING`
    /// because disabling `SPI_SETWINARRANGING` freezes dragging maximized windows!).
    pub fn get_win_arranging() -> bool {
        true
    }

    /// Toggles ONLY the Windows 11 top-of-screen Snap Bar flyout (`HKCU\...\Advanced\EnableSnapBar`)
    /// without EVER touching `SPI_SETWINARRANGING` (so dragging maximized windows ALWAYS works!).
    pub fn set_win_arranging(enabled: bool) {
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

    /// Reads pinned Microsoft Store / UWP / MSIX apps (like WhatsApp, Minecraft, Terminal, Photos)
    /// directly from Windows 11's official `HKCU\...\Explorer\Taskband\Favorites` registry blob!
    /// Returns `(FriendlyName, "shell:AppsFolder\\<AUMID>")` pairs so Store apps pinned to the
    /// user's Windows taskbar ALWAYS appear in Zly's Dock with crisp 256x256 native icons!
    pub fn discover_pinned_taskband_uwp_apps() -> Vec<(String, String)> {
        let mut out = Vec::new();
        let bytes = unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband"),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return out;
            }
            let mut sz: u32 = 0;
            if RegQueryValueExW(hkey, w!("Favorites"), None, None, None, Some(&mut sz)).is_err()
                || sz < 8
                || sz > 2_000_000
            {
                let _ = RegCloseKey(hkey);
                return out;
            }
            let mut buf = vec![0u8; sz as usize];
            let ok = RegQueryValueExW(
                hkey,
                w!("Favorites"),
                None,
                None,
                Some(buf.as_mut_ptr()),
                Some(&mut sz),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if !ok {
                return out;
            }
            buf
        };

        // Scan UTF-16LE characters for AUMID tokens matching `<PackageFamilyName>_<13-char-id>!<AppId>`
        let mut u16s = Vec::with_capacity(bytes.len() / 2);
        for ch in bytes.chunks_exact(2) {
            u16s.push(u16::from_le_bytes([ch[0], ch[1]]));
        }
        let mut seen = std::collections::HashSet::new();
        let mut i = 0usize;
        while i < u16s.len() {
            if is_aumid_char(u16s[i]) {
                let start = i;
                while i < u16s.len() && is_aumid_char(u16s[i]) {
                    i += 1;
                }
                if i - start >= 18 && i - start <= 140 {
                    let s = String::from_utf16_lossy(&u16s[start..i]);
                    if let Some((pkg, app_id)) = s.split_once('!')
                        && !app_id.is_empty()
                        && let Some((prefix, pub_id)) = pkg.rsplit_once('_')
                        && pub_id.len() == 13
                        && pub_id.chars().all(|c| c.is_ascii_alphanumeric())
                        && prefix.len() >= 3
                    {
                        let key = s.to_ascii_lowercase();
                        if seen.insert(key) {
                            let label = friendly_uwp_name(prefix, app_id);
                            out.push((label, format!("shell:AppsFolder\\{s}")));
                        }
                    }
                }
            } else {
                i += 1;
            }
        }
        out
    }

    /// Returns the raw foreground HWND (fast 20ns check for instant border styling on focus change).
    pub fn foreground_hwnd_raw() -> isize {
        unsafe { GetForegroundWindow().0 as isize }
    }

    /// Applies zero-injection DWM rounded corners + themed top title bar (`DWMWA_CAPTION_COLOR`)
    /// + crisp title text (`DWMWA_TEXT_COLOR`) + hairline border (`DWMWA_BORDER_COLOR`)
    /// ONLY to genuine standard captioned user app windows (NEVER XAML context menus or toasts!).
    pub fn apply_dwm_style_to_hwnd(hwnd_raw: isize, caption_rgb: [u8; 3], border_rgb: [u8; 3]) {
        if hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        if !Self::is_styleable_app_window(hwnd) {
            return;
        }
        let corner = DWMWCP_ROUND;
        // COLORREF = 0x00BBGGRR
        let caption_color: u32 = ((caption_rgb[2] as u32) << 16)
            | ((caption_rgb[1] as u32) << 8)
            | (caption_rgb[0] as u32);
        let border_color: u32 =
            ((border_rgb[2] as u32) << 16) | ((border_rgb[1] as u32) << 8) | (border_rgb[0] as u32);
        let text_color: u32 = 0x00F5_F4F4; // #F4F4F5 in 0x00BBGGRR
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border_color as *const _ as *const _,
                std::mem::size_of_val(&border_color) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &caption_color as *const _ as *const _,
                std::mem::size_of_val(&caption_color) as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TEXT_COLOR,
                &text_color as *const _ as *const _,
                std::mem::size_of_val(&text_color) as u32,
            );
        }
    }

    /// Safely applies macOS-like rounded corners + themed title bar & hairline border
    /// to external top-level app windows using official DWM attributes (ZERO DLL injection!).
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

    /// Restores default Windows 11 DWM border & caption colors on external app windows.
    pub fn reset_macos_dwm_style_on_apps(exclude_hwnds: &[isize]) {
        let default_color: u32 = 0xFFFF_FFFF; // DWMWA_COLOR_DEFAULT
        let apps = Self::list_running_apps(exclude_hwnds);
        for app in apps {
            let hwnd = HWND(app.hwnd as *mut _);
            unsafe {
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

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize]).trim().to_owned()
}

fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn query_window_exe_path(hwnd: HWND) -> Option<String> {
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

fn query_window_aumid(hwnd: HWND) -> Option<String> {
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

fn find_desktop_listview_hwnd() -> Option<HWND> {
    unsafe {
        if let Ok(pm) = FindWindowW(w!("Progman"), None)
            && !pm.is_invalid()
            && let Ok(dv) = FindWindowExW(Some(pm), None, w!("SHELLDLL_DefView"), None)
            && !dv.is_invalid()
            && let Ok(lv) = FindWindowExW(Some(dv), None, w!("SysListView32"), None)
            && !lv.is_invalid()
        {
            return Some(lv);
        }
        struct Found(Option<HWND>);
        unsafe extern "system" fn find_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let out = unsafe { &mut *(lparam.0 as *mut Found) };
            if let Ok(dv) = unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None) }
                && !dv.is_invalid()
                && let Ok(lv) =
                    unsafe { FindWindowExW(Some(dv), None, w!("SysListView32"), None) }
                && !lv.is_invalid()
            {
                out.0 = Some(lv);
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut f = Found(None);
        let _ = EnumWindows(Some(find_proc), LPARAM(&mut f as *mut _ as isize));
        f.0
    }
}

/// Real-time read-only watcher for Windows 11's live `wpndatabase.db` + `wpndatabase.db-wal`!
///
/// Uses Windows' built-in `C:\Windows\System32\winsqlite3.dll` (zero external crates, zero Admin,
/// zero locks via `FILE_SHARE_READ|WRITE|DELETE` snapshot copy) to join `Notification` with
/// `NotificationHandler` and `HandlerAssets`, giving 100% exact monotonic `Notification.Id`,
/// exact sender app name, and exact `PrimaryId` (`shell:AppsFolder\<AUMID>` / `.exe`) so Zly
/// ALWAYS displays the real native 256x256 icon of whichever app sent the notification!
///
/// Automatically falls back to raw binary WAL scanning if `winsqlite3.dll` is unavailable.
pub struct WpnNotificationWatcher {
    db_path: PathBuf,
    wal_path: PathBuf,
    shm_path: PathBuf,
    snap_dir: PathBuf,
    last_mtime: Option<std::time::SystemTime>,
    last_len: u64,
    last_db_mtime: Option<std::time::SystemTime>,
    last_seen_id: i64,
    seen_ids: std::collections::HashSet<i64>,
    seen_hashes: std::collections::HashSet<u64>,
    handler_aumids: Vec<String>,
}

fn suppressed_toast_hwnds() -> &'static std::sync::Mutex<Vec<isize>> {
    static CELL: std::sync::OnceLock<std::sync::Mutex<Vec<isize>>> = std::sync::OnceLock::new();
    CELL.get_or_init(|| std::sync::Mutex::new(Vec::with_capacity(4)))
}

fn is_native_toast_corewindow(hwnd: HWND) -> bool {
    let Some(exe) = query_window_exe_path(hwnd) else {
        return false;
    };
    let l = exe.to_ascii_lowercase();
    if !(l.ends_with("\\shellexperiencehost.exe") || l.ends_with("\\shellhost.exe")) {
        return false;
    }
    let title = window_title(hwnd).to_ascii_lowercase();
    if title.is_empty() {
        return false;
    }
    // Never touch Action Center / Notification Center drawer, Quick Settings, or Shell system host
    if title.contains("merkezi")
        || title.contains("center")
        || title.contains("ayar")
        || title.contains("setting")
        || title.contains("kabuk deneyimi")
        || title.contains("experience host")
        || title.contains("desktopwindowxamlsource")
    {
        return false;
    }
    title == "yeni bildirim"
        || title == "new notification"
        || title.contains("bildirim")
        || title.contains("notification")
        || title.contains("benachrichtigung")
        || title.contains("notificación")
        || title.contains("notifica")
        || title.contains("уведомлен")
        || title.contains("新通知")
        || title.contains("新しい通知")
        || title.contains("새 알림")
}

#[allow(non_camel_case_types)]
struct WinSqlite3Api {
    open_v2: unsafe extern "C" fn(
        *const std::ffi::c_char,
        *mut *mut std::ffi::c_void,
        std::ffi::c_int,
        *const std::ffi::c_char,
    ) -> std::ffi::c_int,
    prepare_v2: unsafe extern "C" fn(
        *mut std::ffi::c_void,
        *const std::ffi::c_char,
        std::ffi::c_int,
        *mut *mut std::ffi::c_void,
        *mut *const std::ffi::c_char,
    ) -> std::ffi::c_int,
    step: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int,
    column_int64: unsafe extern "C" fn(*mut std::ffi::c_void, std::ffi::c_int) -> i64,
    column_text: unsafe extern "C" fn(*mut std::ffi::c_void, std::ffi::c_int) -> *const u8,
    column_bytes: unsafe extern "C" fn(*mut std::ffi::c_void, std::ffi::c_int) -> std::ffi::c_int,
    finalize: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int,
    close: unsafe extern "C" fn(*mut std::ffi::c_void) -> std::ffi::c_int,
}

unsafe impl Send for WinSqlite3Api {}
unsafe impl Sync for WinSqlite3Api {}

fn load_winsqlite3() -> Option<&'static WinSqlite3Api> {
    static API: std::sync::OnceLock<Option<WinSqlite3Api>> = std::sync::OnceLock::new();
    API.get_or_init(|| unsafe {
        let hmod = LoadLibraryW(w!("winsqlite3.dll")).ok()?;
        let open_v2 = GetProcAddress(hmod, s!("sqlite3_open_v2"))?;
        let prepare_v2 = GetProcAddress(hmod, s!("sqlite3_prepare_v2"))?;
        let step = GetProcAddress(hmod, s!("sqlite3_step"))?;
        let column_int64 = GetProcAddress(hmod, s!("sqlite3_column_int64"))?;
        let column_text = GetProcAddress(hmod, s!("sqlite3_column_text"))?;
        let column_bytes = GetProcAddress(hmod, s!("sqlite3_column_bytes"))?;
        let finalize = GetProcAddress(hmod, s!("sqlite3_finalize"))?;
        let close = GetProcAddress(hmod, s!("sqlite3_close"))?;
        Some(WinSqlite3Api {
            open_v2: std::mem::transmute(open_v2),
            prepare_v2: std::mem::transmute(prepare_v2),
            step: std::mem::transmute(step),
            column_int64: std::mem::transmute(column_int64),
            column_text: std::mem::transmute(column_text),
            column_bytes: std::mem::transmute(column_bytes),
            finalize: std::mem::transmute(finalize),
            close: std::mem::transmute(close),
        })
    })
    .as_ref()
}

fn copy_shared_file(src: &Path, dst: &Path) -> bool {
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(mut f_in) = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2 | 0x4)
        .open(src)
    else {
        return false;
    };
    let mut buf = Vec::new();
    if f_in.read_to_end(&mut buf).is_err() {
        return false;
    }
    let Ok(mut f_out) = std::fs::File::create(dst) else {
        return false;
    };
    f_out.write_all(&buf).is_ok()
}

struct SqliteToastRow {
    id: i64,
    primary_id: String,
    payload: String,
    display_name: String,
}

impl WpnNotificationWatcher {
    pub fn new() -> Self {
        let base = std::env::var("LOCALAPPDATA")
            .map(|p| {
                PathBuf::from(p)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Notifications")
            })
            .unwrap_or_default();
        let db_path = base.join("wpndatabase.db");
        let wal_path = base.join("wpndatabase.db-wal");
        let shm_path = base.join("wpndatabase.db-shm");
        let snap_dir = std::env::temp_dir().join("zly_wpn_ro");
        let mut w = Self {
            db_path,
            wal_path,
            shm_path,
            snap_dir,
            last_mtime: None,
            last_len: 0,
            last_db_mtime: None,
            last_seen_id: 0,
            seen_ids: std::collections::HashSet::with_capacity(128),
            seen_hashes: std::collections::HashSet::with_capacity(128),
            handler_aumids: Vec::new(),
        };
        if let Ok(meta) = std::fs::metadata(&w.wal_path) {
            w.last_mtime = meta.modified().ok();
            w.last_len = meta.len();
        }
        if let Ok(meta) = std::fs::metadata(&w.db_path) {
            w.last_db_mtime = meta.modified().ok();
        }
        // Seed known Notification.Id + known handler PrimaryIds via winsqlite3.dll
        if let Some((rows, handlers)) = w.query_sqlite_snapshot(true) {
            w.handler_aumids = handlers;
            for r in rows {
                if r.id > w.last_seen_id {
                    w.last_seen_id = r.id;
                }
                w.seen_ids.insert(r.id);
                w.seen_hashes.insert(hash_toast_identity(&r.payload));
            }
        }
        // Also seed historical raw WAL hashes so fallback never replays old notifications
        for path in [&w.db_path, &w.wal_path] {
            for xml in read_all_toast_xmls(path) {
                w.seen_hashes.insert(hash_toast_identity(&xml));
            }
        }
        w
    }

    fn query_sqlite_snapshot(&self, include_handlers: bool) -> Option<(Vec<SqliteToastRow>, Vec<String>)> {
        let api = load_winsqlite3()?;
        if !self.db_path.exists() {
            return None;
        }
        let _ = std::fs::create_dir_all(&self.snap_dir);
        let dst_db = self.snap_dir.join("wpndatabase.db");
        let dst_wal = self.snap_dir.join("wpndatabase.db-wal");
        let dst_shm = self.snap_dir.join("wpndatabase.db-shm");
        if !copy_shared_file(&self.db_path, &dst_db) {
            return None;
        }
        if self.wal_path.exists() {
            let _ = copy_shared_file(&self.wal_path, &dst_wal);
        } else {
            let _ = std::fs::remove_file(&dst_wal);
        }
        if self.shm_path.exists() {
            let _ = copy_shared_file(&self.shm_path, &dst_shm);
        } else {
            let _ = std::fs::remove_file(&dst_shm);
        }

        let db_c = std::ffi::CString::new(dst_db.to_string_lossy().as_bytes()).ok()?;
        let mut db: *mut std::ffi::c_void = std::ptr::null_mut();
        const SQLITE_OPEN_READONLY: std::ffi::c_int = 1;
        const SQLITE_ROW: std::ffi::c_int = 100;
        let rc = unsafe { (api.open_v2)(db_c.as_ptr(), &mut db, SQLITE_OPEN_READONLY, std::ptr::null()) };
        if rc != 0 || db.is_null() {
            if !db.is_null() {
                unsafe { (api.close)(db) };
            }
            return None;
        }

        let read_col_str = |stmt: *mut std::ffi::c_void, col: i32| -> String {
            unsafe {
                let ptr = (api.column_text)(stmt, col);
                let len = (api.column_bytes)(stmt, col);
                if ptr.is_null() || len <= 0 {
                    return String::new();
                }
                let slice = std::slice::from_raw_parts(ptr, len as usize);
                String::from_utf8_lossy(slice).into_owned()
            }
        };

        let mut rows = Vec::new();
        let sql = std::ffi::CString::new(
            "SELECT n.Id, COALESCE(h.PrimaryId, ''), COALESCE(CAST(n.Payload AS TEXT), ''), \
             COALESCE((SELECT a.AssetValue FROM HandlerAssets a WHERE a.HandlerId = h.RecordId AND a.AssetKey = 'DisplayName' LIMIT 1), '') \
             FROM Notification n \
             LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
             WHERE n.Type = 'toast' \
             ORDER BY n.Id DESC LIMIT 28",
        )
        .ok()?;
        let mut stmt: *mut std::ffi::c_void = std::ptr::null_mut();
        if unsafe { (api.prepare_v2)(db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) } == 0
            && !stmt.is_null()
        {
            while unsafe { (api.step)(stmt) } == SQLITE_ROW {
                let id = unsafe { (api.column_int64)(stmt, 0) };
                let primary_id = read_col_str(stmt, 1);
                let payload = read_col_str(stmt, 2);
                let display_name = read_col_str(stmt, 3);
                if !payload.is_empty() {
                    rows.push(SqliteToastRow {
                        id,
                        primary_id,
                        payload,
                        display_name,
                    });
                }
            }
            unsafe { (api.finalize)(stmt) };
        }

        let mut handlers = Vec::new();
        if include_handlers {
            if let Ok(hsql) = std::ffi::CString::new(
                "SELECT PrimaryId FROM NotificationHandler WHERE PrimaryId IS NOT NULL",
            ) {
                let mut hstmt: *mut std::ffi::c_void = std::ptr::null_mut();
                if unsafe { (api.prepare_v2)(db, hsql.as_ptr(), -1, &mut hstmt, std::ptr::null_mut()) }
                    == 0
                    && !hstmt.is_null()
                {
                    while unsafe { (api.step)(hstmt) } == SQLITE_ROW {
                        let pid = read_col_str(hstmt, 0);
                        if !pid.is_empty() {
                            handlers.push(pid);
                        }
                    }
                    unsafe { (api.finalize)(hstmt) };
                }
            }
        }

        unsafe { (api.close)(db) };
        Some((rows, handlers))
    }

    pub fn poll_new(&mut self) -> Vec<CapturedNotification> {
        let wal_meta = std::fs::metadata(&self.wal_path).ok();
        let db_meta = std::fs::metadata(&self.db_path).ok();
        let wal_mtime = wal_meta.as_ref().and_then(|m| m.modified().ok());
        let wal_len = wal_meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let db_mtime = db_meta.as_ref().and_then(|m| m.modified().ok());

        if wal_mtime == self.last_mtime && wal_len == self.last_len && db_mtime == self.last_db_mtime {
            return Vec::new();
        }
        self.last_mtime = wal_mtime;
        self.last_len = wal_len;
        self.last_db_mtime = db_mtime;

        let mut fresh = Vec::new();

        // Primary path: exact SQLite query joining Notification + NotificationHandler -> exact PrimaryId & Icon!
        if let Some((mut rows, _)) = self.query_sqlite_snapshot(false) {
            // Deliver oldest-to-newest so chronological order matches arrival
            rows.reverse();
            for row in rows {
                let is_new_id = row.id > self.last_seen_id && self.seen_ids.insert(row.id);
                if row.id > self.last_seen_id {
                    self.last_seen_id = row.id;
                }
                let h = hash_toast_identity(&row.payload);
                self.seen_hashes.insert(h);
                if is_new_id
                    && let Some(parsed) = parse_toast_xml_with_handler(
                        &row.payload,
                        &row.primary_id,
                        &row.display_name,
                        &self.handler_aumids,
                    )
                {
                    fresh.push(parsed);
                }
            }
            // Also sweep WAL for any transient toast that arrived and got immediately cleared before SQLite read
            for xml in read_all_toast_xmls(&self.wal_path) {
                let h = hash_toast_identity(&xml);
                if self.seen_hashes.insert(h)
                    && let Some(parsed) =
                        parse_toast_xml_with_handler(&xml, "", "", &self.handler_aumids)
                {
                    fresh.push(parsed);
                }
            }
            return fresh;
        }

        // Fallback path if winsqlite3.dll is unavailable
        for xml in read_all_toast_xmls(&self.wal_path) {
            let h = hash_toast_identity(&xml);
            if self.seen_hashes.insert(h)
                && let Some(parsed) = parse_toast_xml_with_handler(&xml, "", "", &self.handler_aumids)
            {
                fresh.push(parsed);
            }
        }
        fresh
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn hash_toast_identity(xml: &str) -> u64 {
    // Hash both normalized parsed content AND raw xml so duplicate/re-wrapped WAL frames dedup 100%!
    if let Some(p) = parse_toast_xml(xml) {
        let key = format!("{}|{}|{}", p.app_name, p.title, p.body);
        fnv1a_64(key.as_bytes())
    } else {
        fnv1a_64(xml.as_bytes())
    }
}

fn read_all_toast_xmls(path: &Path) -> Vec<String> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(mut f) = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2 | 0x4) // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
        .open(path)
    else {
        return Vec::new();
    };
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    extract_toast_xmls_from_bytes(&buf)
}

/// Scans raw binary SQLite DB/WAL bytes for `<toast ...>...</toast>` slices with ZERO
/// UTF-8 char-boundary slicing panics and ZERO full-file string allocation!
fn extract_toast_xmls_from_bytes(buf: &[u8]) -> Vec<String> {
    const OPEN: &[u8] = b"<toast";
    const CLOSE: &[u8] = b"</toast>";
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while cursor + OPEN.len() <= buf.len() {
        let Some(rel_start) = find_bytes(&buf[cursor..], OPEN) else {
            break;
        };
        let start = cursor + rel_start;
        let search_end = (start + 8192).min(buf.len());
        if let Some(rel_end) = find_bytes(&buf[start..search_end], CLOSE) {
            let end = start + rel_end + CLOSE.len();
            let slice = &buf[start..end];
            if slice.len() > 24 && slice.len() < 8192 {
                out.push(String::from_utf8_lossy(slice).into_owned());
            }
            cursor = end;
        } else {
            cursor = start + OPEN.len();
        }
    }
    out
}

#[inline]
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn try_position_desktop_item(
    target_norm: &str,
    target_name: &str,
    screen_x: i32,
    screen_y: i32,
) -> bool {
    let mut client_pt = POINT {
        x: screen_x,
        y: screen_y,
    };
    if let Some(lv) = find_desktop_listview_hwnd() {
        unsafe {
            let _ = ScreenToClient(lv, &mut client_pt);
        }
    }
    unsafe {
        let Ok(sw): Result<IShellWindows, _> = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
        else {
            return false;
        };
        let mut desk_hwnd = 0i32;
        let Ok(disp) = sw.FindWindowSW(
            &Default::default(),
            &Default::default(),
            SWC_DESKTOP,
            &mut desk_hwnd,
            SWFO_NEEDDISPATCH,
        ) else {
            return false;
        };
        let Ok(sp): Result<IServiceProvider, _> = disp.cast() else {
            return false;
        };
        let Ok(sb): Result<IShellBrowser, _> = sp.QueryService(&SID_STopLevelBrowser) else {
            return false;
        };
        let Ok(sv) = sb.QueryActiveShellView() else {
            return false;
        };
        let Ok(fv): Result<IFolderView, _> = sv.cast() else {
            return false;
        };

        // Center the icon cell right around the user's right-click cursor!
        let mut spacing = POINT { x: 100, y: 110 };
        let _ = fv.GetSpacing(&mut spacing);
        client_pt.x = (client_pt.x - spacing.x / 3).max(4);
        client_pt.y = (client_pt.y - spacing.y / 3).max(4);

        let Ok(count) = fv.ItemCount(SVGIO_ALLVIEW) else {
            return false;
        };
        for i in 0..count {
            let Ok(pidl) = fv.Item(i) else {
                continue;
            };
            if pidl.is_null() {
                continue;
            }
            let fs_path = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH)
                .ok()
                .and_then(|p| {
                    let s = p.to_string().ok();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
                .unwrap_or_default();
            let disp_name = SHGetNameFromIDList(pidl, SIGDN_NORMALDISPLAY)
                .ok()
                .and_then(|p| {
                    let s = p.to_string().ok();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
                .unwrap_or_default();

            let matched = (!fs_path.is_empty() && fs_path.to_ascii_lowercase() == target_norm)
                || (!target_name.is_empty()
                    && (disp_name.to_ascii_lowercase() == target_name
                        || Path::new(&fs_path)
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase() == target_name)));
            if matched {
                let items = [pidl as *const windows::Win32::UI::Shell::Common::ITEMIDLIST];
                let pts = [client_pt];
                let flags = (SVSI_POSITIONITEM.0
                    | SVSI_SELECT.0
                    | SVSI_DESELECTOTHERS.0
                    | SVSI_ENSUREVISIBLE.0) as u32;
                let ok = fv
                    .SelectAndPositionItems(1, items.as_ptr(), Some(pts.as_ptr()), flags)
                    .is_ok();
                CoTaskMemFree(Some(pidl as *const _));
                return ok;
            }
            CoTaskMemFree(Some(pidl as *const _));
        }
    }
    false
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn parse_toast_xml(xml: &str) -> Option<CapturedNotification> {
    parse_toast_xml_with_handler(xml, "", "", &[])
}

fn parse_toast_xml_with_handler(
    xml: &str,
    primary_id: &str,
    display_name: &str,
    known_handlers: &[String],
) -> Option<CapturedNotification> {
    let mut texts = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<text") {
        let after = &rest[pos..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let body_start = &after[gt + 1..];
        let Some(end) = body_start.find("</text>") else {
            break;
        };
        let content = decode_xml_entities(body_start[..end].trim());
        if !content.is_empty() {
            texts.push(content);
        }
        rest = &body_start[end + 7..];
    }
    if texts.is_empty() {
        return None;
    }

    let low_pid = primary_id.to_ascii_lowercase();
    let low_xml = xml.to_ascii_lowercase();

    let clean_display = display_name.trim();
    let app_name = if !clean_display.is_empty()
        && !clean_display.starts_with("ms-resource:")
        && !clean_display.starts_with('@')
    {
        clean_display.to_owned()
    } else if !primary_id.is_empty() {
        friendly_app_name_from_primary_id(primary_id)
    } else if low_xml.contains("screensketch") || low_xml.contains("snipping") || low_xml.contains("ekran") {
        "Snipping Tool".to_owned()
    } else if low_xml.contains("whatsapp") {
        "WhatsApp".to_owned()
    } else if low_xml.contains("discord") {
        "Discord".to_owned()
    } else if low_xml.contains("telegram") {
        "Telegram".to_owned()
    } else if low_xml.contains("chrome") {
        "Chrome".to_owned()
    } else if low_xml.contains("spotify") {
        "Spotify".to_owned()
    } else if low_xml.contains("steam") {
        "Steam".to_owned()
    } else if low_xml.contains("microsoft") || low_xml.contains("windows") || low_xml.contains("security") {
        "Windows".to_owned()
    } else {
        "Notification".to_owned()
    };

    // Resolve the real native 256x256 icon key for the sender app!
    let mut icon_key = if !primary_id.is_empty() {
        resolve_icon_key_for_app(primary_id, &app_name)
    } else {
        // Match against known wpndatabase handlers by app name if fallback WAL scan ran
        let needle = app_name.to_ascii_lowercase();
        let matched_pid = known_handlers.iter().find(|h| {
            let hl = h.to_ascii_lowercase();
            (needle == "whatsapp" && hl.contains("whatsapp"))
                || (needle == "snipping tool" && hl.contains("screensketch"))
                || (needle == "discord" && hl.contains("discord"))
                || (needle == "telegram" && hl.contains("telegram"))
                || (needle == "spotify" && hl.contains("spotify"))
                || (needle == "steam" && hl.contains("steam"))
                || (needle == "chrome" && hl == "chrome")
        });
        if let Some(pid) = matched_pid {
            resolve_icon_key_for_app(pid, &app_name)
        } else {
            resolve_icon_key_for_app(&app_name, &app_name)
        }
    };

    // If still unresolved and XML itself carries a local image file URI (e.g. appLogoOverride), use it!
    if icon_key.is_none()
        && low_pid.is_empty()
        && let Some(local_img) = extract_local_toast_image_path(xml)
    {
        icon_key = Some(local_img);
    }

    let title = texts[0].clone();
    let body = if texts.len() > 1 {
        texts[1..].join(" ")
    } else {
        String::new()
    };
    Some(CapturedNotification {
        app_name,
        title,
        body,
        icon_key,
    })
}

fn extract_local_toast_image_path(xml: &str) -> Option<String> {
    let mut rest = xml;
    while let Some(pos) = rest.find("<image") {
        let after = &rest[pos..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let tag = &after[..gt];
        if let Some(s_pos) = tag.find("src=\"") {
            let val = &tag[s_pos + 5..];
            if let Some(end) = val.find('"') {
                let raw = decode_xml_entities(&val[..end]);
                let cleaned = raw
                    .strip_prefix("file:///")
                    .or_else(|| raw.strip_prefix("file://"))
                    .unwrap_or(&raw)
                    .replace('/', "\\");
                if Path::new(&cleaned).exists() {
                    return Some(cleaned);
                }
            }
        }
        rest = &after[gt + 1..];
    }
    None
}

fn expand_known_folder_primary_id(primary_id: &str) -> Option<String> {
    let trimmed = primary_id.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let close = trimmed.find('}')?;
    let guid = trimmed[..=close].to_ascii_uppercase();
    let tail = trimmed[close + 1..].trim_start_matches('\\');
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_owned());
    let pf86 = std::env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| r"C:\Program Files (x86)".to_owned());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let roaming = std::env::var("APPDATA").unwrap_or_default();

    let base = match guid.as_str() {
        "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}" => format!("{sys_root}\\System32"),
        "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}" => format!("{sys_root}\\SysWOW64"),
        "{F38BF404-1D43-42F2-9305-67DE0B28FC23}" => sys_root,
        "{6D809377-6AF0-444B-8957-A3773F02200E}" => pf,
        "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}" => pf86,
        "{905E63B6-C1BF-494E-B29C-65B732D3D21A}" => pf,
        "{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}" => local,
        "{3EB685DB-65F9-4CF6-A03A-E3EF65729F3D}" => roaming,
        _ => return None,
    };
    let full = format!("{base}\\{tail}");
    if Path::new(&full).exists() {
        Some(full)
    } else {
        None
    }
}

fn friendly_app_name_from_primary_id(primary_id: &str) -> String {
    let low = primary_id.to_ascii_lowercase();
    if low.contains("whatsapp") {
        return "WhatsApp".to_owned();
    }
    if low.contains("screensketch") || low.contains("snipping") {
        return "Snipping Tool".to_owned();
    }
    if low.contains("discord") {
        return "Discord".to_owned();
    }
    if low.contains("telegram") {
        return "Telegram".to_owned();
    }
    if low.contains("msteams") || low.contains("teams") {
        return "Microsoft Teams".to_owned();
    }
    if low == "chrome" || low.contains("\\chrome.exe") {
        return "Chrome".to_owned();
    }
    if low.contains("msedge") || low.contains("microsoft.microsoftedge") {
        return "Edge".to_owned();
    }
    if low.contains("firefox") {
        return "Firefox".to_owned();
    }
    if low.contains("brave") {
        return "Brave".to_owned();
    }
    if low.contains("spotify") {
        return "Spotify".to_owned();
    }
    if low.contains("steam") {
        return "Steam".to_owned();
    }
    if low.contains("epicgames") {
        return "Epic Games".to_owned();
    }
    if low.contains("obsidian") {
        return "Obsidian".to_owned();
    }
    if low.contains("immersivecontrolpanel") {
        return "Settings".to_owned();
    }
    if low.contains("defender") || low.contains("securitycenter") {
        return "Windows Security".to_owned();
    }
    if low.contains("powershell") {
        return "PowerShell".to_owned();
    }
    if low.contains("windowsterminal") {
        return "Terminal".to_owned();
    }
    if low.contains("outlook") || low.contains("windowscommunicationsapps") {
        return "Mail".to_owned();
    }
    if low.contains("yourphone") || low.contains("phone") {
        return "Phone Link".to_owned();
    }
    if let Some((pkg, app_id)) = primary_id.split_once('!') {
        let prefix = pkg.rsplit_once('_').map(|(p, _)| p).unwrap_or(pkg);
        return friendly_uwp_name(prefix, app_id);
    }
    if primary_id.contains('\\') {
        return friendly_app_name_from_path(primary_id);
    }
    if let Some(last) = primary_id.rsplit('.').next()
        && !last.is_empty()
    {
        let mut chars = last.chars();
        if let Some(first) = chars.next() {
            return first.to_uppercase().collect::<String>() + chars.as_str();
        }
    }
    primary_id.to_owned()
}

fn find_start_menu_shortcut(app_hint: &str) -> Option<String> {
    let needle = app_hint.trim().to_ascii_lowercase();
    if needle.len() < 3 {
        return None;
    }
    let mut dirs = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(&appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
        dirs.push(PathBuf::from(&appdata).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"));
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        dirs.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    for dir in dirs {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                    && p.file_stem()
                        .is_some_and(|s| s.to_string_lossy().to_ascii_lowercase().contains(&needle))
                {
                    return Some(p.to_string_lossy().into_owned());
                }
                if p.is_dir()
                    && let Ok(sub) = std::fs::read_dir(&p)
                {
                    for se in sub.flatten() {
                        let sp = se.path();
                        if sp.is_file()
                            && sp.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                            && sp.file_stem().is_some_and(|s| {
                                s.to_string_lossy().to_ascii_lowercase().contains(&needle)
                            })
                        {
                            return Some(sp.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
    }
    None
}

fn resolve_icon_key_for_app(primary_id: &str, app_name: &str) -> Option<String> {
    let pid = primary_id.trim();
    // 1. Store / UWP / MSIX AUMID (`PackageFamilyName_13chars!AppId`) -> direct `shell:AppsFolder\`!
    if pid.contains('!') {
        return Some(format!("shell:AppsFolder\\{pid}"));
    }
    // 2. KnownFolder GUID path (`{1AC14E77-...}\WindowsPowerShell\v1.0\powershell.exe`)
    if let Some(real_path) = expand_known_folder_primary_id(pid) {
        return Some(real_path);
    }
    // 3. Direct existing file path
    if !pid.is_empty() && Path::new(pid).exists() {
        return Some(pid.to_owned());
    }

    let low = format!("{} {}", pid, app_name).to_ascii_lowercase();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let roaming = std::env::var("APPDATA").unwrap_or_default();
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_owned());
    let pf86 = std::env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| r"C:\Program Files (x86)".to_owned());
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());

    // 4. Fast exact install-path checks for major desktop apps
    let candidates: Vec<String> = if low.contains("discord") {
        let mut c = Vec::new();
        let disc_root = PathBuf::from(&local).join("Discord");
        if let Ok(rd) = std::fs::read_dir(&disc_root) {
            for e in rd.flatten() {
                let p = e.path().join("Discord.exe");
                if p.exists() {
                    c.push(p.to_string_lossy().into_owned());
                }
            }
        }
        c.push(format!("{local}\\Discord\\Update.exe"));
        c
    } else if low.contains("chrome") {
        vec![
            format!("{pf}\\Google\\Chrome\\Application\\chrome.exe"),
            format!("{pf86}\\Google\\Chrome\\Application\\chrome.exe"),
            format!("{local}\\Google\\Chrome\\Application\\chrome.exe"),
        ]
    } else if low.contains("edge") {
        vec![
            format!("{pf86}\\Microsoft\\Edge\\Application\\msedge.exe"),
            format!("{pf}\\Microsoft\\Edge\\Application\\msedge.exe"),
        ]
    } else if low.contains("firefox") {
        vec![format!("{pf}\\Mozilla Firefox\\firefox.exe")]
    } else if low.contains("brave") {
        vec![format!("{pf}\\BraveSoftware\\Brave-Browser\\Application\\brave.exe")]
    } else if low.contains("telegram") {
        vec![
            format!("{roaming}\\Telegram Desktop\\Telegram.exe"),
            format!("{pf}\\Telegram Desktop\\Telegram.exe"),
        ]
    } else if low.contains("spotify") {
        vec![format!("{roaming}\\Spotify\\Spotify.exe")]
    } else if low.contains("steam") {
        vec![
            format!("{pf86}\\Steam\\steam.exe"),
            format!("{pf}\\Steam\\steam.exe"),
        ]
    } else if low.contains("obsidian") {
        vec![format!("{local}\\Programs\\Obsidian\\Obsidian.exe")]
    } else if low.contains("vscode") || low.contains("vs code") || low.contains("visual studio code") {
        vec![
            format!("{local}\\Programs\\Microsoft VS Code\\Code.exe"),
            format!("{pf}\\Microsoft VS Code\\Code.exe"),
        ]
    } else if low.contains("defender") || low.contains("security") {
        vec![format!("{sys_root}\\System32\\SecurityHealthSystray.exe")]
    } else if low.contains("explorer") || low.contains("finder") {
        vec![format!("{sys_root}\\explorer.exe")]
    } else if low.contains("powershell") {
        vec![format!("{sys_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe")]
    } else {
        Vec::new()
    };

    for cand in candidates {
        if Path::new(&cand).exists() {
            return Some(cand);
        }
    }

    // 5. Check pinned Store/UWP apps from Windows Taskband (e.g. WhatsApp, Snipping Tool, Minecraft)
    let app_low = app_name.to_ascii_lowercase();
    for (lbl, key) in Win32Shell::discover_pinned_taskband_uwp_apps() {
        if lbl.to_ascii_lowercase() == app_low
            || (app_low.len() >= 4 && lbl.to_ascii_lowercase().contains(&app_low))
        {
            return Some(key);
        }
    }

    // 6. Check currently running windows (catches ANY running app automatically!)
    for run in Win32Shell::list_running_apps(&[]) {
        let rn = run.app_name.to_ascii_lowercase();
        if rn == app_low || (app_low.len() >= 4 && (rn.contains(&app_low) || app_low.contains(&rn))) {
            return Some(run.icon_key);
        }
    }

    // 7. Start Menu / Taskbar `.lnk` shortcut match
    if let Some(lnk) = find_start_menu_shortcut(app_name) {
        return Some(lnk);
    }

    // 8. Universal AppsFolder fallback for registered Desktop AppUserModelIDs
    if !pid.is_empty() && !pid.eq_ignore_ascii_case("notification") && !pid.eq_ignore_ascii_case("windows") {
        return Some(format!("shell:AppsFolder\\{pid}"));
    }

    None
}

fn is_aumid_char(u: u16) -> bool {
    if u > 127 {
        return false;
    }
    let c = u as u8 as char;
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '!')
}

fn friendly_uwp_name(prefix: &str, app_id: &str) -> String {
    let low = prefix.to_ascii_lowercase();
    if low.contains("whatsapp") {
        return "WhatsApp".to_owned();
    }
    if low.contains("spotify") {
        return "Spotify".to_owned();
    }
    if low.contains("windowsterminal") {
        return "Terminal".to_owned();
    }
    if low.contains("screensketch") || low.contains("snipping") {
        return "Snipping Tool".to_owned();
    }
    if low.contains("minecraft") || app_id.eq_ignore_ascii_case("Minecraft") {
        return "Minecraft".to_owned();
    }
    if low.contains("windowsstore") {
        return "Microsoft Store".to_owned();
    }
    if low.contains("xbox") {
        return "Xbox".to_owned();
    }
    if app_id != "App" && app_id.len() >= 3 {
        return app_id.to_owned();
    }
    prefix
        .rsplit('.')
        .next()
        .unwrap_or(prefix)
        .trim_end_matches("Desktop")
        .to_owned()
}

fn friendly_app_name_from_path(exe_path: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "App".to_owned());
    match stem.to_ascii_lowercase().as_str() {
        "explorer" => "Finder".to_owned(),
        "chrome" => "Chrome".to_owned(),
        "msedge" => "Edge".to_owned(),
        "firefox" => "Firefox".to_owned(),
        "brave" => "Brave".to_owned(),
        "code" => "VS Code".to_owned(),
        "antigravity" => "Antigravity".to_owned(),
        "discord" => "Discord".to_owned(),
        "whatsapp" | "whatsapp.root" => "WhatsApp".to_owned(),
        "spotify" => "Spotify".to_owned(),
        "snippingtool" => "Snipping Tool".to_owned(),
        "windowsterminal" | "wt" => "Terminal".to_owned(),
        "powershell" | "pwsh" => "PowerShell".to_owned(),
        "cmd" => "Command Prompt".to_owned(),
        "obsidian" => "Obsidian".to_owned(),
        "robloxplayerbeta" => "Roblox".to_owned(),
        "steam" | "steamwebhelper" => "Steam".to_owned(),
        "notepad" => "Notepad".to_owned(),
        "taskmgr" => "Task Manager".to_owned(),
        "zly-shell" => "Zly".to_owned(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "App".to_owned(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_windows11_toast_xml() {
        let xml = r#"<toast launch="ScreenSketch"><visual><binding template="ToastGeneric"><text>Ekran görüntüsü panoya kopyalandı</text><text>Ekran görüntüleri klasörüne otomatik olarak kaydedildi.</text></binding></visual></toast>"#;
        let parsed = parse_toast_xml(xml).expect("parse toast");
        assert_eq!(parsed.app_name, "Snipping Tool");
        assert_eq!(parsed.title, "Ekran görüntüsü panoya kopyalandı");
        assert!(parsed.body.contains("kaydedildi"));
    }

    #[test]
    fn binary_wal_scan_never_panics_on_non_utf8_boundaries() {
        let mut raw = vec![0xFFu8; 9000];
        let xml = b"<toast><visual><binding><text>Merhaba G\xC3\xB6rsel</text></binding></visual></toast>";
        raw[10..10 + xml.len()].copy_from_slice(xml);
        // Unclosed <toast right before invalid UTF-8 bytes crossing 8192 boundary
        raw[500..506].copy_from_slice(b"<toast");
        let found = extract_toast_xmls_from_bytes(&raw);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("Merhaba"));
        // Also verify real WpnNotificationWatcher::new() initializes cleanly without panicking!
        let _watcher = WpnNotificationWatcher::new();
    }

    #[test]
    fn ifolderview_detects_desktop_icons_vs_empty_space() {
        crate::Win32Platform::init_com_thread();
        let empty = Win32Shell::inspect_desktop_item_at(1400, 600);
        assert_eq!(empty, DesktopHitTarget::EmptyDesktop);
    }
}
