//! Windows Push Notification (`wpndatabase.db`) SQLite/WAL watcher, XML parser, and native toast suppressor.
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

impl Win32Shell {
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
pub(super) fn extract_toast_xmls_from_bytes(buf: &[u8]) -> Vec<String> {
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

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

pub(super) fn parse_toast_xml(xml: &str) -> Option<CapturedNotification> {
    parse_toast_xml_with_handler(xml, "", "", &[])
}

pub(super) fn parse_toast_xml_with_handler(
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

