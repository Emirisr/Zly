//! Universal Pure Ring-3 Arbitrary Multi-Key Chord Hotkey Engine (`WH_KEYBOARD_LL`).
//!
//! Unlike Win32 `RegisterHotKey` (which is restricted to 1 key + generic modifiers), this engine:
//! - Supports ANY arbitrary multi-key chord of 1 to 8 keys (e.g. `Shift + Z`, `Ctrl + Shift + Z`,
//!   `Alt + LShift + RShift + Enter`, `Ctrl + Alt + F9`, etc.)
//! - Distinguishes Left vs Right modifiers (`LShift` vs `RShift`, `LCtrl` vs `RCtrl`, `LAlt` vs `RAlt`)
//! - Provides instant live Conflict Detection against BOTH other Zly shortcuts AND OS/Browser combos
//! - Runs on a 0.00% CPU idle `GetMessageW` pump with ZERO DLL injection and ZERO Admin!

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_W,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyChord {
    /// Sorted unique Win32 virtual key codes (`VK_*`, preserving `VK_LSHIFT` vs `VK_RSHIFT`!).
    pub vks: Vec<u16>,
}

impl KeyChord {
    pub fn new(mut vks: Vec<u16>) -> Self {
        vks.sort_unstable();
        vks.dedup();
        Self { vks }
    }

    pub fn is_empty(&self) -> bool {
        self.vks.is_empty()
    }

    pub fn format_human(&self) -> String {
        if self.vks.is_empty() {
            return "Unassigned".to_owned();
        }
        // Order modifiers first, then regular keys for clean Apple/Linear readability!
        let mut sorted = self.vks.clone();
        sorted.sort_by_key(|&vk| (vk_sort_rank(vk), vk));
        sorted
            .into_iter()
            .map(vk_name)
            .collect::<Vec<_>>()
            .join(" + ")
    }

    pub fn serialize(&self) -> String {
        self.vks
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn deserialize(s: &str) -> Self {
        let vks = s
            .split(',')
            .filter_map(|p| p.trim().parse::<u16>().ok())
            .filter(|&v| v > 0 && v < 255)
            .collect();
        Self::new(vks)
    }

    /// Checks whether this chord conflicts with critical OS / browser system shortcuts.
    pub fn os_conflict_warning(&self) -> Option<&'static str> {
        let has_ctrl = self.vks.iter().any(|&v| matches!(v, 0x11 | 0xA2 | 0xA3));
        let has_alt = self.vks.iter().any(|&v| matches!(v, 0x12 | 0xA4 | 0xA5));
        let has_win = self.vks.iter().any(|&v| matches!(v, 0x5B | 0x5C));
        let non_mod: Vec<u16> = self
            .vks
            .iter()
            .copied()
            .filter(|&v| !is_modifier_vk(v))
            .collect();

        if self.vks.len() == 2 && has_ctrl && non_mod.len() == 1 {
            return match non_mod[0] {
                0x43 => Some("Conflicts with System Copy (Ctrl + C)"),
                0x56 => Some("Conflicts with System Paste (Ctrl + V)"),
                0x58 => Some("Conflicts with System Cut (Ctrl + X)"),
                0x5A => Some("Conflicts with System Undo (Ctrl + Z)"),
                0x41 => Some("Conflicts with Select All (Ctrl + A)"),
                0x53 => Some("Conflicts with Save (Ctrl + S)"),
                _ => None,
            };
        }
        if self.vks.len() == 2 && has_alt && non_mod == [0x09] {
            return Some("Conflicts with Windows Task Switch (Alt + Tab)");
        }
        if self.vks.len() == 2 && has_alt && non_mod == [0x73] {
            return Some("Conflicts with Close Window (Alt + F4)");
        }
        if self.vks.len() == 2 && has_win && matches!(non_mod.as_slice(), [0x4C] | [0x44]) {
            return Some("Conflicts with Windows Lock / Show Desktop");
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyActionId {
    ToggleSpotlight = 0,
    OpenSettings = 1,
    TakeScreenshot = 2,
    ToggleScreenRecord = 3,
    ToggleKeepAwake = 4,
    OpenTerminal = 5,
    OpenCmd = 6,
    ToggleSwitcher = 7,
    ToggleSystemMonitor = 8,
    ToggleNetworkPopover = 9,
    ToggleAudioPopover = 10,
    CloseActiveTab = 11,
    CloseActiveWindow = 12,
    MinimizeAllWindows = 13,
    EmergencyQuit = 14,
}

impl HotkeyActionId {
    pub const ALL: [HotkeyActionId; 15] = [
        Self::ToggleSpotlight,
        Self::OpenSettings,
        Self::TakeScreenshot,
        Self::ToggleScreenRecord,
        Self::ToggleKeepAwake,
        Self::OpenTerminal,
        Self::OpenCmd,
        Self::ToggleSwitcher,
        Self::ToggleSystemMonitor,
        Self::ToggleNetworkPopover,
        Self::ToggleAudioPopover,
        Self::CloseActiveTab,
        Self::CloseActiveWindow,
        Self::MinimizeAllWindows,
        Self::EmergencyQuit,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ToggleSpotlight => "Spotlight Search",
            Self::OpenSettings => "Zly Settings",
            Self::TakeScreenshot => "Take Screenshot",
            Self::ToggleScreenRecord => "Screen Recorder",
            Self::ToggleKeepAwake => "Keep Screen Awake",
            Self::OpenTerminal => "Terminal (PowerShell)",
            Self::OpenCmd => "Command Prompt (CMD)",
            Self::ToggleSwitcher => "Window Switcher",
            Self::ToggleSystemMonitor => "System Monitor",
            Self::ToggleNetworkPopover => "Network & Ping Panel",
            Self::ToggleAudioPopover => "Sound & Volume Mixer",
            Self::CloseActiveTab => "Close Active Tab",
            Self::CloseActiveWindow => "Close Active Window",
            Self::MinimizeAllWindows => "Minimize All Windows",
            Self::EmergencyQuit => "Emergency Safe Quit",
        }
    }

    pub fn key_name(self) -> &'static str {
        match self {
            Self::ToggleSpotlight => "spotlight",
            Self::OpenSettings => "settings",
            Self::TakeScreenshot => "screenshot",
            Self::ToggleScreenRecord => "screen_record",
            Self::ToggleKeepAwake => "keep_awake",
            Self::OpenTerminal => "terminal",
            Self::OpenCmd => "cmd",
            Self::ToggleSwitcher => "switcher",
            Self::ToggleSystemMonitor => "sys_monitor",
            Self::ToggleNetworkPopover => "network",
            Self::ToggleAudioPopover => "audio",
            Self::CloseActiveTab => "close_tab",
            Self::CloseActiveWindow => "close_window",
            Self::MinimizeAllWindows => "minimize_all",
            Self::EmergencyQuit => "emergency_quit",
        }
    }

    pub fn default_chord(self) -> KeyChord {
        match self {
            // Left Alt + Space
            Self::ToggleSpotlight => KeyChord::new(vec![0xA4, 0x20]),
            // Left Ctrl + Left Alt + Comma
            Self::OpenSettings => KeyChord::new(vec![0xA2, 0xA4, 0xBC]),
            // Left Alt + Backquote
            Self::ToggleSwitcher => KeyChord::new(vec![0xA4, 0xC0]),
            // Left Ctrl + Left Alt + Q
            Self::EmergencyQuit => KeyChord::new(vec![0xA2, 0xA4, 0x51]),
            _ => KeyChord::new(Vec::new()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HotkeyBinding {
    pub action: HotkeyActionId,
    pub chord: KeyChord,
}

#[derive(Debug, Clone)]
pub enum ChordHookEvent {
    Triggered(HotkeyActionId),
    Recorded(KeyChord),
}

struct SharedChordState {
    bindings: Mutex<Vec<HotkeyBinding>>,
    pressed: Mutex<BTreeSet<u16>>,
    recording: AtomicBool,
    record_peak: Mutex<BTreeSet<u16>>,
    last_fired: Mutex<Option<HotkeyActionId>>,
    callback: Box<dyn Fn(ChordHookEvent) + Send + Sync>,
}

static CHORD_STATE: OnceLock<Arc<SharedChordState>> = OnceLock::new();

pub struct GlobalChordEngine {
    thread_id: Arc<AtomicU32>,
    state: Arc<SharedChordState>,
}

impl GlobalChordEngine {
    pub fn spawn<F>(initial_bindings: Vec<HotkeyBinding>, on_event: F) -> Self
    where
        F: Fn(ChordHookEvent) + Send + Sync + 'static,
    {
        let state = Arc::new(SharedChordState {
            bindings: Mutex::new(initial_bindings),
            pressed: Mutex::new(BTreeSet::new()),
            recording: AtomicBool::new(false),
            record_peak: Mutex::new(BTreeSet::new()),
            last_fired: Mutex::new(None),
            callback: Box::new(on_event),
        });
        let _ = CHORD_STATE.set(Arc::clone(&state));
        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_bg = Arc::clone(&thread_id);

        std::thread::Builder::new()
            .name("zly-chord-hotkeys".into())
            .spawn(move || unsafe {
                tid_bg.store(GetCurrentThreadId(), Ordering::Release);
                let hook: HHOOK = match SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(chord_ll_proc),
                    None,
                    0,
                ) {
                    Ok(h) => h,
                    Err(_) => return,
                };
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                let _ = UnhookWindowsHookEx(hook);
            })
            .ok();

        Self { thread_id, state }
    }

    pub fn update_bindings(&self, bindings: Vec<HotkeyBinding>) {
        if let Ok(mut g) = self.state.bindings.lock() {
            *g = bindings;
        }
    }

    pub fn set_recording(&self, active: bool) {
        if let Ok(mut p) = self.state.record_peak.lock() {
            p.clear();
        }
        if let Ok(mut p) = self.state.pressed.lock() {
            p.clear();
        }
        self.state.recording.store(active, Ordering::Release);
    }

    /// Sends `Ctrl + W` cleanly to close the active browser/editor tab!
    pub fn send_close_active_tab() {
        let down = |vk| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        };
        let up = |vk| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        };
        let seq = [down(VK_CONTROL), down(VK_W), up(VK_W), up(VK_CONTROL)];
        unsafe {
            let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

impl Drop for GlobalChordEngine {
    fn drop(&mut self) {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe extern "system" fn chord_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0
        && let Some(st) = CHORD_STATE.get()
    {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let vk = kb.vkCode as u16;
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if st.recording.load(Ordering::Acquire) {
            if is_down {
                if vk == 0x1B {
                    // Escape cancels recording
                    st.recording.store(false, Ordering::Release);
                    if let Ok(mut p) = st.record_peak.lock() {
                        p.clear();
                    }
                    (st.callback)(ChordHookEvent::Recorded(KeyChord::new(Vec::new())));
                    return LRESULT(1);
                }
                if let Ok(mut pr) = st.pressed.lock() {
                    pr.insert(vk);
                    if let Ok(mut peak) = st.record_peak.lock() {
                        peak.insert(vk);
                    }
                }
                return LRESULT(1);
            } else if is_up {
                let finish = if let Ok(mut pr) = st.pressed.lock() {
                    pr.remove(&vk);
                    pr.is_empty()
                } else {
                    false
                };
                if finish {
                    let recorded = st
                        .record_peak
                        .lock()
                        .map(|g| g.iter().copied().collect::<Vec<_>>())
                        .unwrap_or_default();
                    if !recorded.is_empty() {
                        st.recording.store(false, Ordering::Release);
                        (st.callback)(ChordHookEvent::Recorded(KeyChord::new(recorded)));
                    }
                }
                return LRESULT(1);
            }
        } else if is_down {
            let mut matched: Option<HotkeyActionId> = None;
            if let Ok(mut pr) = st.pressed.lock() {
                pr.insert(vk);
                if let Ok(bindings) = st.bindings.lock() {
                    for b in bindings.iter() {
                        if !b.chord.is_empty() && chord_matches_exact(&b.chord.vks, &pr) {
                            matched = Some(b.action);
                            break;
                        }
                    }
                }
            }
            if let Some(act) = matched {
                let mut fire = false;
                if let Ok(mut lf) = st.last_fired.lock()
                    && *lf != Some(act)
                {
                    *lf = Some(act);
                    fire = true;
                }
                if fire {
                    (st.callback)(ChordHookEvent::Triggered(act));
                    return LRESULT(1);
                }
            }
        } else if is_up {
            if let Ok(mut pr) = st.pressed.lock() {
                pr.remove(&vk);
            }
            if let Ok(mut lf) = st.last_fired.lock() {
                *lf = None;
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn chord_matches_exact(target: &[u16], pressed: &BTreeSet<u16>) -> bool {
    if target.len() != pressed.len() {
        return false;
    }
    target.iter().all(|v| pressed.contains(v))
}

fn is_modifier_vk(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

fn vk_sort_rank(vk: u16) -> u8 {
    match vk {
        0x11 | 0xA2 | 0xA3 => 0, // Ctrl
        0x12 | 0xA4 | 0xA5 => 1, // Alt
        0x10 | 0xA0 | 0xA1 => 2, // Shift
        0x5B | 0x5C => 3,        // Win
        _ => 4,
    }
}

pub fn vk_name(vk: u16) -> String {
    match vk {
        0xA0 => "LShift".into(),
        0xA1 => "RShift".into(),
        0x10 => "Shift".into(),
        0xA2 => "LCtrl".into(),
        0xA3 => "RCtrl".into(),
        0x11 => "Ctrl".into(),
        0xA4 => "LAlt".into(),
        0xA5 => "RAlt".into(),
        0x12 => "Alt".into(),
        0x5B => "LWin".into(),
        0x5C => "RWin".into(),
        0x0D => "Enter".into(),
        0x20 => "Space".into(),
        0x09 => "Tab".into(),
        0x08 => "Backspace".into(),
        0x1B => "Esc".into(),
        0x2E => "Del".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0xC0 => "`".into(),
        0xBC => ",".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xBD => "-".into(),
        0xBB => "=".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        other => format!("VK{other:02X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arbitrary_multi_key_chord_preserves_left_right_modifiers() {
        // Alt + LShift + RShift + Enter (4-key chord with distinct LShift & RShift!)
        let chord = KeyChord::new(vec![0x0D, 0xA1, 0xA4, 0xA0]);
        assert_eq!(chord.format_human(), "LAlt + LShift + RShift + Enter");
        let ser = chord.serialize();
        assert_eq!(KeyChord::deserialize(&ser), chord);
    }

    #[test]
    fn os_conflict_warning_detects_reserved_combos() {
        assert!(KeyChord::new(vec![0xA2, 0x43]).os_conflict_warning().is_some()); // LCtrl+C
        assert!(KeyChord::new(vec![0xA4, 0x73]).os_conflict_warning().is_some()); // LAlt+F4
        assert!(KeyChord::new(vec![0xA4, 0x09]).os_conflict_warning().is_some()); // LAlt+Tab
        assert!(KeyChord::new(vec![0xA0, 0x5A]).os_conflict_warning().is_none()); // LShift+Z
        assert!(KeyChord::new(vec![0xA2, 0xA0, 0x5A]).os_conflict_warning().is_none()); // LCtrl+LShift+Z
    }
}
