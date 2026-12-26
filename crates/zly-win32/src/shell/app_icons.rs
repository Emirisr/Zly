//! App AUMID, Start Menu `.lnk`, and friendly app display-name resolution.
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
    /// Resolves a crisp native 256x256 icon key (`shell:AppsFolder\<AUMID>` or `.exe`/`.lnk` path)
    /// for a given application name or AUMID (cached in-memory so bursts take 0.001ms, never 10ms!).
    pub fn resolve_app_icon_key(app_hint: &str) -> Option<String> {
        static CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, Option<String>>>> =
            std::sync::OnceLock::new();
        let key = app_hint.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        let cache = CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::with_capacity(32)));
        if let Ok(guard) = cache.lock()
            && let Some(hit) = guard.get(&key)
        {
            return hit.clone();
        }
        let resolved = resolve_icon_key_for_app(app_hint, app_hint);
        if let Ok(mut guard) = cache.lock() {
            if guard.len() > 256 {
                guard.clear();
            }
            guard.insert(key, resolved.clone());
        }
        resolved
    }

}

pub(super) fn expand_known_folder_primary_id(primary_id: &str) -> Option<String> {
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

pub(super) fn friendly_app_name_from_primary_id(primary_id: &str) -> String {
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

pub(super) fn find_start_menu_shortcut(app_hint: &str) -> Option<String> {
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

pub(super) fn resolve_icon_key_for_app(primary_id: &str, app_name: &str) -> Option<String> {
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

pub(super) fn is_aumid_char(u: u16) -> bool {
    if u > 127 {
        return false;
    }
    let c = u as u8 as char;
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '!')
}

pub(super) fn friendly_uwp_name(prefix: &str, app_id: &str) -> String {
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

pub(super) fn friendly_app_name_from_path(exe_path: &str) -> String {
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

