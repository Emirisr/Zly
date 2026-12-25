//! Global Win32 hooks (`SetWinEventHook` minimize, `WH_MOUSE_LL` desktop right-click, legacy hotkeys).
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

use super::*;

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

impl Win32Shell {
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

}
