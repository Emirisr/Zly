//! Crash-safe Windows 11 `explorer.exe` (`twinui.dll`) policy backup, sync, and controlled
//! shell restart preserving open File Explorer folder windows via official `IShellWindows` COM.
//!
//! Why this exists:
//! - On Windows 11 24H2/26H2, `twinui.dll` (hosted inside `explorer.exe`) caches
//!   `EnableSnapBar`, `ThreeFingerSlideEnabled`, and `FourFingerSlideEnabled` at shell startup
//!   and ignores standard `WM_SETTINGCHANGE` broadcasts.
//! - Before Zly takes over, we snapshot the user's true original values to BOTH RAM and disk
//!   (`%LOCALAPPDATA%\Zly\os_shell_policy_backup.txt`), write Zly's active policy, and perform
//!   a controlled `explorer.exe` restart while preserving any open folder windows.
//! - On Zly exit (normal quit, panic, or `SafeRecoveryGuard` drop), we restore the exact
//!   original values (deleting keys that did not exist originally) and restart `explorer.exe`
//!   once so Windows returns identically to its pre-Zly configuration.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD, RegCloseKey, RegCreateKeyW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, ShellExecuteW, ShellWindows};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, PostMessageW, SPI_SETWINARRANGING, SPIF_SENDCHANGE,
    SW_SHOWNORMAL, SystemParametersInfoW,
};
use windows::core::{Interface, PCWSTR, w};

use super::Win32Shell;

const WM_EXPLORER_EXIT_SHELL: u32 = 0x05B4;

/// Snapshot of user's original HKCU Windows 11 Snap Bar & Precision Touchpad slide policy.
/// `None` means the registry value did not exist originally and will be deleted on restore.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OsShellPolicyBackup {
    pub enable_snap_bar: Option<u32>,
    pub three_finger_slide: Option<u32>,
    pub four_finger_slide: Option<u32>,
}

/// Telemetry from a controlled `explorer.exe` restart.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExplorerRestartReport {
    pub restarted: bool,
    pub saved_folders: usize,
    pub reopened_folders: usize,
    pub elapsed_ms: u64,
}

impl Win32Shell {
    /// Reads the current live HKCU values for `EnableSnapBar`, `ThreeFingerSlideEnabled`, and
    /// `FourFingerSlideEnabled`.
    pub fn read_live_os_shell_policy() -> OsShellPolicyBackup {
        OsShellPolicyBackup {
            enable_snap_bar: read_hkcu_dword(
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                w!("EnableSnapBar"),
            ),
            three_finger_slide: read_hkcu_dword(
                w!(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad"),
                w!("ThreeFingerSlideEnabled"),
            ),
            four_finger_slide: read_hkcu_dword(
                w!(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad"),
                w!("FourFingerSlideEnabled"),
            ),
        }
    }

    /// Reads crash-recovery disk backup `%LOCALAPPDATA%\Zly\os_shell_policy_backup.txt` if present.
    pub fn read_os_shell_policy_backup_file() -> Option<OsShellPolicyBackup> {
        let path = os_policy_backup_path()?;
        let text = std::fs::read_to_string(path).ok()?;
        parse_os_policy_backup(&text)
    }

    /// Persists original pre-Zly policy values to `%LOCALAPPDATA%\Zly\os_shell_policy_backup.txt`
    /// so even a hard power loss or Task Manager kill never loses the true pre-Zly Windows state.
    pub fn write_os_shell_policy_backup_file(backup: OsShellPolicyBackup) {
        if let Some(path) = os_policy_backup_path() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, format_os_policy_backup(backup));
        }
    }

    /// Removes `%LOCALAPPDATA%\Zly\os_shell_policy_backup.txt` after a clean restore.
    pub fn clear_os_shell_policy_backup_file() {
        if let Some(path) = os_policy_backup_path() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Applies Zly's desired Snap Bar & Precision Touchpad slide policy to HKCU Registry.
    /// Returns `true` if at least one registry value actually changed from its live state.
    /// Always keeps `SPI_SETWINARRANGING = 1` intact so dragging maximized windows never freezes.
    pub fn apply_os_shell_policy(
        disable_snap_bar: bool,
        disable_touchpad_slides: bool,
        orig: OsShellPolicyBackup,
    ) -> bool {
        let desired = OsShellPolicyBackup {
            enable_snap_bar: if disable_snap_bar {
                Some(0)
            } else {
                orig.enable_snap_bar
            },
            three_finger_slide: if disable_touchpad_slides {
                Some(0)
            } else {
                orig.three_finger_slide
            },
            four_finger_slide: if disable_touchpad_slides {
                Some(0)
            } else {
                orig.four_finger_slide
            },
        };
        Self::write_os_shell_policy_diff(desired)
    }

    /// Restores the exact original pre-Zly Snap Bar & Precision Touchpad slide values to HKCU.
    /// Returns `true` if at least one registry value actually changed back from its live state.
    pub fn restore_os_shell_policy(orig: OsShellPolicyBackup) -> bool {
        Self::write_os_shell_policy_diff(orig)
    }

    fn write_os_shell_policy_diff(desired: OsShellPolicyBackup) -> bool {
        let cur = Self::read_live_os_shell_policy();
        let mut changed = false;

        if cur.enable_snap_bar != desired.enable_snap_bar {
            write_hkcu_opt_dword(
                w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
                w!("EnableSnapBar"),
                desired.enable_snap_bar,
            );
            changed = true;
        }
        if cur.three_finger_slide != desired.three_finger_slide {
            write_hkcu_opt_dword(
                w!(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad"),
                w!("ThreeFingerSlideEnabled"),
                desired.three_finger_slide,
            );
            changed = true;
        }
        if cur.four_finger_slide != desired.four_finger_slide {
            write_hkcu_opt_dword(
                w!(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad"),
                w!("FourFingerSlideEnabled"),
                desired.four_finger_slide,
            );
            changed = true;
        }

        if changed {
            unsafe {
                // Guarantee `SPI_SETWINARRANGING` stays TRUE so maximized window dragging never freezes.
                let _ = SystemParametersInfoW(SPI_SETWINARRANGING, 1, None, SPIF_SENDCHANGE);
            }
        }
        changed
    }

    /// Captures all currently open local File Explorer folder paths via official `IShellWindows` COM.
    pub fn snapshot_open_explorer_folders() -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let should_uninit = hr.is_ok();

            if let Ok(shell_windows) =
                CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL)
                && let Ok(count) = shell_windows.Count()
            {
                for i in 0..count.clamp(0, 64) {
                    let idx = VARIANT::from(i);
                    let Ok(disp) = shell_windows.Item(&idx) else {
                        continue;
                    };
                    let Ok(browser) = disp.cast::<IWebBrowserApp>() else {
                        continue;
                    };
                    let Ok(url_bstr) = browser.LocationURL() else {
                        continue;
                    };
                    let url = url_bstr.to_string();
                    if let Some(local_path) = parse_file_url_to_path(&url)
                        && Path::new(&local_path).is_dir()
                    {
                        let key = local_path.to_ascii_lowercase();
                        if seen.insert(key) {
                            out.push(local_path);
                            if out.len() >= 16 {
                                break;
                            }
                        }
                    }
                }
            }

            if should_uninit {
                CoUninitialize();
            }
        }
        out
    }

    /// Performs a clean, controlled `explorer.exe` restart so `twinui.dll` reloads updated HKCU
    /// Snap Bar & Precision Touchpad values immediately, while preserving open Explorer folders.
    pub fn restart_explorer_preserving_folders() -> ExplorerRestartReport {
        let t0 = Instant::now();
        let folders = Self::snapshot_open_explorer_folders();
        let saved_folders = folders.len();

        let (old_hwnd, old_pid) = current_shell_tray_pid();
        let mut used_force_terminate = false;

        if old_pid != 0 {
            unsafe {
                let proc_handle =
                    OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, old_pid).ok();

                // 1. Ask Explorer shell to exit gracefully (flushes StuckRects3 + desktop icons).
                let _ = PostMessageW(
                    Some(old_hwnd),
                    WM_EXPLORER_EXIT_SHELL,
                    WPARAM(0),
                    LPARAM(0),
                );

                let exited_cleanly = if let Some(h) = proc_handle {
                    WaitForSingleObject(h, 900) == WAIT_OBJECT_0
                } else {
                    std::thread::sleep(Duration::from_millis(350));
                    current_shell_tray_pid().1 != old_pid
                };

                // 2. Fallback termination only if graceful shutdown timed out.
                if !exited_cleanly
                    && let Some(h) = proc_handle
                {
                    used_force_terminate = true;
                    let _ = TerminateProcess(h, 1);
                    let _ = WaitForSingleObject(h, 900);
                }

                if let Some(h) = proc_handle {
                    let _ = CloseHandle(h);
                }
            }
        }

        // 3. Only wait briefly for winlogon auto-respawn if we had to force-terminate!
        //    Graceful `WM_EXPLORER_EXIT_SHELL` exits with code 0 (winlogon does NOT auto-respawn),
        //    so skipping the old 350ms wait saves 350ms immediately on every startup & exit!
        let mut new_pid = 0u32;
        if used_force_terminate {
            for _ in 0..8 {
                let (_, pid) = current_shell_tray_pid();
                if pid != 0 && pid != old_pid {
                    new_pid = pid;
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        // 4. Deterministically spawn explorer.exe in shell mode immediately if not yet running.
        if new_pid == 0 {
            let explorer_exe = explorer_exe_path();
            let _ = std::process::Command::new(explorer_exe).spawn();
        }

        // 5. Tight 15ms poll until fresh Shell_TrayWnd is alive (max 3000ms).
        let wait_start = Instant::now();
        while wait_start.elapsed() < Duration::from_millis(3000) {
            let (_, pid) = current_shell_tray_pid();
            if pid != 0 && pid != old_pid {
                new_pid = pid;
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        // Minimal 80ms settle so twinui.dll finishes reading HKCU policy on the new shell process.
        if new_pid != 0 {
            std::thread::sleep(Duration::from_millis(80));
        }

        // 6. Reopen any File Explorer folders asynchronously so Zly startup never blocks on them!
        let reopened_folders = folders.len();
        if !folders.is_empty() {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(120));
                for folder in folders {
                    let wide: Vec<u16> = folder.encode_utf16().chain(std::iter::once(0)).collect();
                    unsafe {
                        let _ = ShellExecuteW(
                            None,
                            w!("open"),
                            PCWSTR(wide.as_ptr()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                }
            });
        }

        ExplorerRestartReport {
            restarted: new_pid != 0 && new_pid != old_pid,
            saved_folders,
            reopened_folders,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        }
    }
}

fn current_shell_tray_pid() -> (windows::Win32::Foundation::HWND, u32) {
    unsafe {
        let Ok(hwnd) = FindWindowW(w!("Shell_TrayWnd"), None) else {
            return (windows::Win32::Foundation::HWND::default(), 0);
        };
        if hwnd.is_invalid() {
            return (hwnd, 0);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (hwnd, pid)
    }
}

fn explorer_exe_path() -> PathBuf {
    if let Ok(windir) = std::env::var("WINDIR") {
        let p = PathBuf::from(windir).join("explorer.exe");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(r"C:\Windows\explorer.exe")
}

fn read_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_QUERY_VALUE, &mut hkey).is_err() {
            return None;
        }
        let mut val: u32 = 0;
        let mut sz: u32 = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            value_name,
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok { Some(val) } else { None }
    }
}

fn write_hkcu_opt_dword(subkey: PCWSTR, value_name: PCWSTR, value: Option<u32>) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyW(HKEY_CURRENT_USER, subkey, &mut hkey).is_err() {
            return;
        }
        match value {
            Some(v) => {
                let bytes = v.to_le_bytes();
                let _ = RegSetValueExW(hkey, value_name, Some(0), REG_DWORD, Some(&bytes));
            }
            None => {
                let _ = RegDeleteValueW(hkey, value_name);
            }
        }
        let _ = RegCloseKey(hkey);
    }
}

fn os_policy_backup_path() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|local| PathBuf::from(local).join("Zly").join("os_shell_policy_backup.txt"))
}

fn format_opt_u32(v: Option<u32>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "none".to_owned(),
    }
}

fn parse_opt_u32(s: &str) -> Option<Option<u32>> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("none") {
        Some(None)
    } else {
        t.parse::<u32>().ok().map(Some)
    }
}

fn format_os_policy_backup(b: OsShellPolicyBackup) -> String {
    format!(
        "enable_snap_bar={}\nthree_finger_slide={}\nfour_finger_slide={}\n",
        format_opt_u32(b.enable_snap_bar),
        format_opt_u32(b.three_finger_slide),
        format_opt_u32(b.four_finger_slide),
    )
}

fn parse_os_policy_backup(text: &str) -> Option<OsShellPolicyBackup> {
    let mut out = OsShellPolicyBackup::default();
    let mut matched = 0usize;
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let Some(parsed) = parse_opt_u32(v) else {
            continue;
        };
        match k.trim() {
            "enable_snap_bar" => {
                out.enable_snap_bar = parsed;
                matched += 1;
            }
            "three_finger_slide" => {
                out.three_finger_slide = parsed;
                matched += 1;
            }
            "four_finger_slide" => {
                out.four_finger_slide = parsed;
                matched += 1;
            }
            _ => {}
        }
    }
    if matched == 3 { Some(out) } else { None }
}

/// Converts a Windows Shell `file:///C:/Users/...` URI into a clean local Windows path.
pub(crate) fn parse_file_url_to_path(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("file:///")
        .or_else(|| url.strip_prefix("FILE:///"))?;
    let mut bytes = Vec::with_capacity(rest.len());
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && i + 2 < raw.len()
            && let (Some(hi), Some(lo)) = (hex_val(raw[i + 1]), hex_val(raw[i + 2]))
        {
            bytes.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    let win_path = decoded.replace('/', "\\");
    if win_path.len() >= 2 && win_path.as_bytes()[1] == b':' {
        Some(win_path)
    } else {
        None
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_policy_backup_roundtrip_preserves_none_and_some() {
        let orig = OsShellPolicyBackup {
            enable_snap_bar: Some(1),
            three_finger_slide: None,
            four_finger_slide: Some(2),
        };
        let txt = format_os_policy_backup(orig);
        let parsed = parse_os_policy_backup(&txt).expect("valid policy backup");
        assert_eq!(parsed, orig);
    }

    #[test]
    fn file_url_decoder_handles_spaces_and_turkish_utf8() {
        assert_eq!(
            parse_file_url_to_path("file:///C:/antigravityKod/Zly/target/release"),
            Some(r"C:\antigravityKod\Zly\target\release".to_owned())
        );
        assert_eq!(
            parse_file_url_to_path("file:///C:/Users/emiri/Masa%C3%BCst%C3%BC/My%20Folder"),
            Some(r"C:\Users\emiri\Masaüstü\My Folder".to_owned())
        );
        assert_eq!(parse_file_url_to_path("https://example.com"), None);
    }
}
