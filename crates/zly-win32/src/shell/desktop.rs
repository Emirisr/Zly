//! Windows Desktop `IFolderView` hit-testing, icon positioning, Recycle Bin, file properties, and Taskband UWP pins.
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
    IFolderView, IShellBrowser, IShellItemArray, IShellWindows, QUNS_RUNNING_D3D_FULL_SCREEN,
    SEE_MASK_INVOKEIDLIST, SHAppBarMessage, SHCNE_ASSOCCHANGED, SHCNE_CREATE, SHCNE_MKDIR,
    SHCNF_FLUSH, SHCNF_IDLIST, SHCNF_PATHW, SHChangeNotify, SHEmptyRecycleBinW, SHELLEXECUTEINFOW,
    SHFILEOPSTRUCTW, SHFileOperationW, SHGetNameFromIDList, SHQueryUserNotificationState,
    SID_STopLevelBrowser, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
    SVGIO_ALLVIEW, SVGIO_SELECTION, SVSI_DESELECTOTHERS, SVSI_ENSUREVISIBLE, SVSI_POSITIONITEM,
    SVSI_SELECT, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellExecuteExW, ShellExecuteW, ShellWindows,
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

            // Query official multi-selection (`SVGIO_SELECTION`) so lasso / Ctrl+Click multi-select
            // on the Windows Desktop works seamlessly for batch Trash / Open / Copy Path!
            let selected_paths = collect_selected_desktop_paths(&fv);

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
                    client_pt.x >= pos.x - 10
                        && client_pt.x <= pos.x + cell_w + 4
                        && client_pt.y >= pos.y - 8
                        && client_pt.y <= pos.y + cell_h + 4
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
                        let fs_lower = fs_path.to_ascii_lowercase();
                        if selected_paths.len() >= 2
                            && selected_paths
                                .iter()
                                .any(|sp| sp.to_string_lossy().to_ascii_lowercase() == fs_lower)
                        {
                            return DesktopHitTarget::MultipleItems {
                                paths: selected_paths,
                            };
                        }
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

    /// Pure read-only snapshot of every Desktop icon's `(DisplayName, x, y)` in ListView coordinates
    /// via official COM `IFolderView::GetItemPosition` (zero mutation; used for measurement diagnostics).
    pub fn snapshot_desktop_icon_positions() -> Vec<(String, i32, i32)> {
        let mut out = Vec::new();
        unsafe {
            let Ok(sw): Result<IShellWindows, _> =
                CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
            else {
                return out;
            };
            let mut desk_hwnd = 0i32;
            let Ok(disp) = sw.FindWindowSW(
                &Default::default(),
                &Default::default(),
                SWC_DESKTOP,
                &mut desk_hwnd,
                SWFO_NEEDDISPATCH,
            ) else {
                return out;
            };
            let Ok(sp): Result<IServiceProvider, _> = disp.cast() else {
                return out;
            };
            let Ok(sb): Result<IShellBrowser, _> = sp.QueryService(&SID_STopLevelBrowser) else {
                return out;
            };
            let Ok(sv) = sb.QueryActiveShellView() else {
                return out;
            };
            let Ok(fv): Result<IFolderView, _> = sv.cast() else {
                return out;
            };
            let Ok(count) = fv.ItemCount(SVGIO_ALLVIEW) else {
                return out;
            };
            out.reserve(count.max(0) as usize);
            for i in 0..count {
                let Ok(pidl) = fv.Item(i) else {
                    continue;
                };
                if pidl.is_null() {
                    continue;
                }
                if let Ok(pos) = fv.GetItemPosition(pidl) {
                    let name = SHGetNameFromIDList(pidl, SIGDN_NORMALDISPLAY)
                        .ok()
                        .and_then(|p| {
                            let s = p.to_string().ok();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        })
                        .unwrap_or_else(|| format!("#{i}"));
                    out.push((name, pos.x, pos.y));
                }
                CoTaskMemFree(Some(pidl as *const _));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Captures every Desktop icon's stable shell key (`SIGDN_DESKTOPABSOLUTEPARSING`, falling back
    /// to `SIGDN_NORMALDISPLAY`) and exact `(x, y)` coordinates in ListView space so Zly can restore
    /// any icons displaced by Windows Explorer when AppBar work areas change on startup/settings/exit.
    pub fn snapshot_desktop_icon_layout() -> Vec<(String, i32, i32)> {
        let mut out = Vec::new();
        unsafe {
            let Ok(sw): Result<IShellWindows, _> =
                CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
            else {
                return out;
            };
            let mut desk_hwnd = 0i32;
            let Ok(disp) = sw.FindWindowSW(
                &Default::default(),
                &Default::default(),
                SWC_DESKTOP,
                &mut desk_hwnd,
                SWFO_NEEDDISPATCH,
            ) else {
                return out;
            };
            let Ok(sp): Result<IServiceProvider, _> = disp.cast() else {
                return out;
            };
            let Ok(sb): Result<IShellBrowser, _> = sp.QueryService(&SID_STopLevelBrowser) else {
                return out;
            };
            let Ok(sv) = sb.QueryActiveShellView() else {
                return out;
            };
            let Ok(fv): Result<IFolderView, _> = sv.cast() else {
                return out;
            };
            let Ok(count) = fv.ItemCount(SVGIO_ALLVIEW) else {
                return out;
            };
            out.reserve(count.max(0) as usize);
            for i in 0..count {
                let Ok(pidl) = fv.Item(i) else {
                    continue;
                };
                if pidl.is_null() {
                    continue;
                }
                if let Ok(pos) = fv.GetItemPosition(pidl) {
                    let key = desktop_pidl_key(pidl);
                    if !key.is_empty() {
                        out.push((key, pos.x, pos.y));
                    }
                }
                CoTaskMemFree(Some(pidl as *const _));
            }
        }
        out
    }

    /// Restores ONLY Desktop icons that actually drifted (`|dx| > 2 || |dy| > 2`) back to their
    /// exact saved `(x, y)` coordinates via official COM `IFolderView::SelectAndPositionItems`
    /// using `SVSI_POSITIONITEM` only (never alters user selection or scrolls view).
    /// Returns the number of icons restored.
    pub fn restore_desktop_icon_layout(saved: &[(String, i32, i32)]) -> usize {
        if saved.is_empty() {
            return 0;
        }
        let target_map: HashMap<&str, (i32, i32)> = saved
            .iter()
            .map(|(k, x, y)| (k.as_str(), (*x, *y)))
            .collect();

        let mut moved = 0usize;
        unsafe {
            let Ok(sw): Result<IShellWindows, _> =
                CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
            else {
                return 0;
            };
            let mut desk_hwnd = 0i32;
            let Ok(disp) = sw.FindWindowSW(
                &Default::default(),
                &Default::default(),
                SWC_DESKTOP,
                &mut desk_hwnd,
                SWFO_NEEDDISPATCH,
            ) else {
                return 0;
            };
            let Ok(sp): Result<IServiceProvider, _> = disp.cast() else {
                return 0;
            };
            let Ok(sb): Result<IShellBrowser, _> = sp.QueryService(&SID_STopLevelBrowser) else {
                return 0;
            };
            let Ok(sv) = sb.QueryActiveShellView() else {
                return 0;
            };
            let Ok(fv): Result<IFolderView, _> = sv.cast() else {
                return 0;
            };
            let Ok(count) = fv.ItemCount(SVGIO_ALLVIEW) else {
                return 0;
            };

            let mut pidls: Vec<*mut windows::Win32::UI::Shell::Common::ITEMIDLIST> = Vec::new();
            let mut pts: Vec<POINT> = Vec::new();

            for i in 0..count {
                let Ok(pidl) = fv.Item(i) else {
                    continue;
                };
                if pidl.is_null() {
                    continue;
                }
                let key = desktop_pidl_key(pidl);
                if let Some(&(tx, ty)) = target_map.get(key.as_str())
                    && let Ok(cur) = fv.GetItemPosition(pidl)
                    && ((cur.x - tx).abs() > 2 || (cur.y - ty).abs() > 2)
                {
                    pidls.push(pidl);
                    pts.push(POINT { x: tx, y: ty });
                } else {
                    CoTaskMemFree(Some(pidl as *const _));
                }
            }

            if !pidls.is_empty() {
                let const_ptrs: Vec<*const windows::Win32::UI::Shell::Common::ITEMIDLIST> =
                    pidls.iter().map(|&p| p as *const _).collect();
                let flags = SVSI_POSITIONITEM.0 as u32;
                if fv
                    .SelectAndPositionItems(
                        const_ptrs.len() as u32,
                        const_ptrs.as_ptr(),
                        Some(pts.as_ptr()),
                        flags,
                    )
                    .is_ok()
                {
                    moved = const_ptrs.len();
                } else {
                    // Fallback: position individually in case one stale item rejects batch call
                    for (&ptr, &pt) in const_ptrs.iter().zip(pts.iter()) {
                        let one_item = [ptr];
                        let one_pt = [pt];
                        if fv
                            .SelectAndPositionItems(
                                1,
                                one_item.as_ptr(),
                                Some(one_pt.as_ptr()),
                                flags,
                            )
                            .is_ok()
                        {
                            moved += 1;
                        }
                    }
                }
                for p in pidls {
                    CoTaskMemFree(Some(p as *const _));
                }
            }
        }
        moved
    }

    /// Quiescence-verified Desktop icon restore for shutdown/crash recovery:
    /// polls Explorer every 45ms up to `max_wait_ms`, restoring any displaced icons until
    /// Explorer reports 3 consecutive zero-drift checks (~135ms of proven stability) rather
    /// than relying on a blind fixed sleep!
    pub fn restore_desktop_icon_layout_settled(
        saved: &[(String, i32, i32)],
        max_wait_ms: u64,
    ) -> (usize, u32) {
        if saved.is_empty() {
            return (0, 0);
        }
        let start = std::time::Instant::now();
        let mut total_restored = 0usize;
        let mut checks = 0u32;
        let mut stable_streak = 0u8;
        loop {
            let moved = Self::restore_desktop_icon_layout(saved);
            checks += 1;
            if moved > 0 {
                total_restored += moved;
                stable_streak = 0;
            } else {
                stable_streak += 1;
                if stable_streak >= 3 {
                    break;
                }
            }
            if start.elapsed().as_millis() as u64 >= max_wait_ms {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(45));
        }
        (total_restored, checks)
    }

    /// Persists a crash-recovery Desktop icon snapshot to `%LOCALAPPDATA%\Zly\desktop_icons_backup.txt`
    /// so even hard process termination (`TerminateProcess`) leaves an exact coordinate backup.
    pub fn write_desktop_icon_backup_file(saved: &[(String, i32, i32)]) {
        let Some(path) = desktop_icon_backup_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut body = String::with_capacity(saved.len() * 64);
        for (k, x, y) in saved {
            body.push_str(&format!("{x}|{y}|{k}\n"));
        }
        let _ = std::fs::write(path, body);
    }

    /// Reads any persisted crash-recovery Desktop icon backup file (if present).
    pub fn read_desktop_icon_backup_file() -> Option<Vec<(String, i32, i32)>> {
        let path = desktop_icon_backup_path()?;
        let content = std::fs::read_to_string(path).ok()?;
        let mut out = Vec::new();
        for line in content.lines() {
            let mut parts = line.splitn(3, '|');
            if let (Some(xs), Some(ys), Some(key)) = (parts.next(), parts.next(), parts.next())
                && let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>())
                && !key.is_empty()
            {
                out.push((key.to_owned(), x, y));
            }
        }
        if out.is_empty() { None } else { Some(out) }
    }

    /// Removes the crash-recovery backup file after a clean verified shutdown.
    pub fn clear_desktop_icon_backup_file() {
        if let Some(path) = desktop_icon_backup_path() {
            let _ = std::fs::remove_file(path);
        }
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

    /// Safely moves a single file or folder to the Windows Recycle Bin (`FO_DELETE | FOF_ALLOWUNDO`).
    pub fn delete_path_to_recycle_bin(path: &Path) -> bool {
        Self::delete_paths_to_recycle_bin(&[path.to_path_buf()])
    }

    /// Atomically moves one or more files/folders to the Windows Recycle Bin in a SINGLE
    /// `SHFileOperationW(FO_DELETE | FOF_ALLOWUNDO)` call so `Ctrl+Z` undoes the entire batch
    /// and Explorer only refreshes once!
    pub fn delete_paths_to_recycle_bin(paths: &[PathBuf]) -> bool {
        let wide = encode_double_null_paths(paths);
        if wide.len() <= 2 {
            return false;
        }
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

}

fn desktop_icon_backup_path() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|local| PathBuf::from(local).join("Zly").join("desktop_icons_backup.txt"))
}

/// Encodes a slice of filesystem paths as a Win32 double-null-terminated UTF-16 list (`pFrom`).
pub(super) fn encode_double_null_paths(paths: &[PathBuf]) -> Vec<u16> {
    let mut wide = Vec::new();
    for p in paths {
        let s = p.as_os_str().to_string_lossy();
        if s.is_empty() {
            continue;
        }
        wide.extend(s.encode_utf16());
        wide.push(0);
    }
    wide.push(0);
    wide
}

/// Reads all currently selected real filesystem items on the Windows Desktop via official
/// `IFolderView::Items::<IShellItemArray>(SVGIO_SELECTION)`. Never mutates OS state.
unsafe fn collect_selected_desktop_paths(fv: &IFolderView) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(sel_count) = (unsafe { fv.ItemCount(SVGIO_SELECTION) }) else {
        return out;
    };
    if sel_count < 2 {
        return out;
    }
    let Ok(arr): Result<IShellItemArray, _> = (unsafe { fv.Items(SVGIO_SELECTION) }) else {
        return out;
    };
    let Ok(n) = (unsafe { arr.GetCount() }) else {
        return out;
    };
    out.reserve(n as usize);
    for i in 0..n {
        let Ok(item) = (unsafe { arr.GetItemAt(i) }) else {
            continue;
        };
        if let Ok(pw) = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) } {
            let s = unsafe { pw.to_string().ok() };
            unsafe {
                CoTaskMemFree(Some(pw.0 as *const _));
            }
            if let Some(path_str) = s
                && !path_str.is_empty()
            {
                out.push(PathBuf::from(path_str));
            }
        }
    }
    out
}

pub(super) fn desktop_pidl_key(
    pidl: *const windows::Win32::UI::Shell::Common::ITEMIDLIST,
) -> String {
    unsafe {
        if let Ok(p) = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING) {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            if !s.is_empty() {
                return s.to_ascii_lowercase();
            }
        }
        if let Ok(p) = SHGetNameFromIDList(pidl, SIGDN_NORMALDISPLAY) {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            if !s.is_empty() {
                return s.to_ascii_lowercase();
            }
        }
    }
    String::new()
}

pub(super) fn find_desktop_listview_hwnd() -> Option<HWND> {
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

pub(super) fn try_position_desktop_item(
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

