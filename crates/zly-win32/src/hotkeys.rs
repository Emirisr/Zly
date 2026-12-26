//! Universal Pure Ring-3 Arbitrary Multi-Key Chord Hotkey Engine (`WH_KEYBOARD_LL`).
//!
//! Rock-solid Windows 11 architecture:
//! - Supports ANY arbitrary multi-key chord of 1 to 8 keys (including modifier-only chords like
//!   `LCtrl + LAlt` or `LShift + RShift`, and complex chords like `LAlt + LShift + RShift + Enter`!)
//! - Distinguishes Left vs Right modifiers (`LShift`/`RShift`, `LCtrl`/`RCtrl`, `LAlt`/`RAlt`)
//! - Ignores synthetic `LLKHF_INJECTED` events and prunes held keys against live `GetAsyncKeyState`
//!   on EVERY hook event -> ZERO stuck keys, ZERO desynced modifiers, 100% reliable triggering!
//! - Never swallows modifier key-up events so Windows' keyboard state table stays 100% synchronized.
//! - Emits real-time `RecordingPreview(KeyChord)` while recording, NEVER auto-commits on key-up,
//!   and locks in the recorded chord the instant the user RIGHT-CLICKS anywhere (strictly excluding
//!   right-click from the saved chord and swallowing the click so no stray menu pops up; `Esc` cancels!).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_LEFT, VK_RIGHT, VK_W,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
    WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const LLKHF_INJECTED_FLAG: u32 = 0x10;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyChord {
    /// Sorted unique Win32 virtual key codes (`VK_*`, preserving `VK_LSHIFT` vs `VK_RSHIFT`!).
    pub vks: Vec<u16>,
}

impl KeyChord {
    pub fn new(mut vks: Vec<u16>) -> Self {
        vks.sort_unstable();
        vks.dedup();
        if vks.len() > 8 {
            vks.truncate(8);
        }
        Self { vks }
    }

    pub fn is_empty(&self) -> bool {
        self.vks.is_empty()
    }

    pub fn format_human(&self) -> String {
        if self.vks.is_empty() {
            return "Unassigned".to_owned();
        }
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
    // Shell & Core
    ToggleSpotlight,
    OpenSettings,
    ToggleSwitcher,
    EmergencyQuit,
    // Hardware & FPS Telemetry
    ToggleSystemMonitor,
    OpenTaskManager,
    ToggleFpsPopover,
    ToggleFpsHud,
    ResetFpsStats,
    // Network & Ping
    ToggleNetworkPopover,
    CopyLocalIp,
    // Media & Audio
    ToggleAudioPopover,
    MediaPlayPause,
    MediaNextTrack,
    MediaPrevTrack,
    MediaSeekBack,
    MediaSeekForward,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    // Capture Studio
    TakeScreenshot,
    ToggleScreenRecord,
    OpenRecordingsFolder,
    // Developer & Analyst Utilities
    ToggleClipboardHistory,
    PickScreenColor,
    ToggleFocusTimer,
    ToggleKeepAwake,
    ToggleDoNotDisturb,
    // Window Management
    CloseActiveTab,
    CloseActiveWindow,
    MinimizeAllWindows,
    SnapWindowLeft,
    SnapWindowRight,
    SnapWindowMax,
    // Unlimited Custom Shortcut Modules (`0`-indexed: `LaunchAppSlot(0)` = Slot 1, etc.)
    LaunchAppSlot(u16),
}

impl HotkeyActionId {
    pub const ALL: [HotkeyActionId; 40] = [
        Self::ToggleSpotlight,
        Self::OpenSettings,
        Self::ToggleSwitcher,
        Self::EmergencyQuit,
        Self::ToggleSystemMonitor,
        Self::OpenTaskManager,
        Self::ToggleFpsPopover,
        Self::ToggleFpsHud,
        Self::ResetFpsStats,
        Self::ToggleNetworkPopover,
        Self::CopyLocalIp,
        Self::ToggleAudioPopover,
        Self::MediaPlayPause,
        Self::MediaNextTrack,
        Self::MediaPrevTrack,
        Self::MediaSeekBack,
        Self::MediaSeekForward,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::VolumeMute,
        Self::TakeScreenshot,
        Self::ToggleScreenRecord,
        Self::OpenRecordingsFolder,
        Self::ToggleClipboardHistory,
        Self::PickScreenColor,
        Self::ToggleFocusTimer,
        Self::ToggleKeepAwake,
        Self::ToggleDoNotDisturb,
        Self::CloseActiveTab,
        Self::CloseActiveWindow,
        Self::MinimizeAllWindows,
        Self::SnapWindowLeft,
        Self::SnapWindowRight,
        Self::SnapWindowMax,
        Self::LaunchAppSlot(0),
        Self::LaunchAppSlot(1),
        Self::LaunchAppSlot(2),
        Self::LaunchAppSlot(3),
        Self::LaunchAppSlot(4),
        Self::LaunchAppSlot(5),
    ];

    pub fn label(self) -> Cow<'static, str> {
        match self {
            Self::ToggleSpotlight => Cow::Borrowed("Spotlight Search"),
            Self::OpenSettings => Cow::Borrowed("Zly Settings"),
            Self::ToggleSwitcher => Cow::Borrowed("Window Switcher"),
            Self::EmergencyQuit => Cow::Borrowed("Emergency Safe Quit"),
            Self::ToggleSystemMonitor => Cow::Borrowed("Hardware Monitor"),
            Self::OpenTaskManager => Cow::Borrowed("Task Manager"),
            Self::ToggleFpsPopover => Cow::Borrowed("FPS & Frame Telemetry"),
            Self::ToggleFpsHud => Cow::Borrowed("Floating FPS HUD"),
            Self::ResetFpsStats => Cow::Borrowed("Reset FPS 1%/0.1%"),
            Self::ToggleNetworkPopover => Cow::Borrowed("Network & Ping Panel"),
            Self::CopyLocalIp => Cow::Borrowed("Copy Local IP"),
            Self::ToggleAudioPopover => Cow::Borrowed("Audio & Volume Mixer"),
            Self::MediaPlayPause => Cow::Borrowed("Media Play / Pause"),
            Self::MediaNextTrack => Cow::Borrowed("Media Next Track"),
            Self::MediaPrevTrack => Cow::Borrowed("Media Previous Track"),
            Self::MediaSeekBack => Cow::Borrowed("Media Rewind Step"),
            Self::MediaSeekForward => Cow::Borrowed("Media Forward Step"),
            Self::VolumeUp => Cow::Borrowed("Volume Up Step"),
            Self::VolumeDown => Cow::Borrowed("Volume Down Step"),
            Self::VolumeMute => Cow::Borrowed("Mute / Unmute Audio"),
            Self::TakeScreenshot => Cow::Borrowed("Take Screenshot"),
            Self::ToggleScreenRecord => Cow::Borrowed("Screen Recorder"),
            Self::OpenRecordingsFolder => Cow::Borrowed("Open Recordings Dir"),
            Self::ToggleClipboardHistory => Cow::Borrowed("Clipboard History"),
            Self::PickScreenColor => Cow::Borrowed("Color Picker (HEX)"),
            Self::ToggleFocusTimer => Cow::Borrowed("Focus Timer Start/Pause"),
            Self::ToggleKeepAwake => Cow::Borrowed("Keep Screen Awake"),
            Self::ToggleDoNotDisturb => Cow::Borrowed("Do Not Disturb"),
            Self::CloseActiveTab => Cow::Borrowed("Close Active Tab"),
            Self::CloseActiveWindow => Cow::Borrowed("Close Active Window"),
            Self::MinimizeAllWindows => Cow::Borrowed("Minimize All Windows"),
            Self::SnapWindowLeft => Cow::Borrowed("Tile Window Left"),
            Self::SnapWindowRight => Cow::Borrowed("Tile Window Right"),
            Self::SnapWindowMax => Cow::Borrowed("Maximize Window"),
            Self::LaunchAppSlot(idx) => Cow::Owned(format!("Shortcut Slot {}", idx as usize + 1)),
        }
    }

    pub fn key_name(self) -> Cow<'static, str> {
        match self {
            Self::ToggleSpotlight => Cow::Borrowed("spotlight"),
            Self::OpenSettings => Cow::Borrowed("settings"),
            Self::ToggleSwitcher => Cow::Borrowed("switcher"),
            Self::EmergencyQuit => Cow::Borrowed("emergency_quit"),
            Self::ToggleSystemMonitor => Cow::Borrowed("system_monitor"),
            Self::OpenTaskManager => Cow::Borrowed("task_manager"),
            Self::ToggleFpsPopover => Cow::Borrowed("fps_popover"),
            Self::ToggleFpsHud => Cow::Borrowed("fps_hud"),
            Self::ResetFpsStats => Cow::Borrowed("fps_reset"),
            Self::ToggleNetworkPopover => Cow::Borrowed("network_popover"),
            Self::CopyLocalIp => Cow::Borrowed("copy_ip"),
            Self::ToggleAudioPopover => Cow::Borrowed("audio_popover"),
            Self::MediaPlayPause => Cow::Borrowed("media_play"),
            Self::MediaNextTrack => Cow::Borrowed("media_next"),
            Self::MediaPrevTrack => Cow::Borrowed("media_prev"),
            Self::MediaSeekBack => Cow::Borrowed("media_seek_back"),
            Self::MediaSeekForward => Cow::Borrowed("media_seek_fwd"),
            Self::VolumeUp => Cow::Borrowed("vol_up"),
            Self::VolumeDown => Cow::Borrowed("vol_down"),
            Self::VolumeMute => Cow::Borrowed("vol_mute"),
            Self::TakeScreenshot => Cow::Borrowed("screenshot"),
            Self::ToggleScreenRecord => Cow::Borrowed("screen_record"),
            Self::OpenRecordingsFolder => Cow::Borrowed("open_recordings"),
            Self::ToggleClipboardHistory => Cow::Borrowed("clipboard"),
            Self::PickScreenColor => Cow::Borrowed("color_picker"),
            Self::ToggleFocusTimer => Cow::Borrowed("focus_timer"),
            Self::ToggleKeepAwake => Cow::Borrowed("keep_awake"),
            Self::ToggleDoNotDisturb => Cow::Borrowed("dnd"),
            Self::CloseActiveTab => Cow::Borrowed("close_tab"),
            Self::CloseActiveWindow => Cow::Borrowed("close_window"),
            Self::MinimizeAllWindows => Cow::Borrowed("minimize_all"),
            Self::SnapWindowLeft => Cow::Borrowed("snap_left"),
            Self::SnapWindowRight => Cow::Borrowed("snap_right"),
            Self::SnapWindowMax => Cow::Borrowed("snap_max"),
            Self::LaunchAppSlot(idx) => Cow::Owned(format!("app_slot_{}", idx as usize + 1)),
        }
    }

    pub fn from_key_name(key: &str) -> Option<Self> {
        if let Some(num) = key.strip_prefix("app_slot_")
            && let Ok(one_based) = num.parse::<u16>()
            && one_based >= 1
        {
            return Some(Self::LaunchAppSlot(one_based - 1));
        }
        Self::ALL.into_iter().find(|a| a.key_name().as_ref() == key)
    }

    pub fn default_chord(self) -> KeyChord {
        match self {
            Self::ToggleSpotlight => KeyChord::new(vec![0xA4, 0x20]), // LAlt + Space
            Self::OpenSettings => KeyChord::new(vec![0xA2, 0xA4, 0x53]), // LCtrl + LAlt + S
            Self::ToggleSwitcher => KeyChord::new(vec![0xA4, 0xC0]),  // LAlt + `
            Self::EmergencyQuit => KeyChord::new(vec![0xA2, 0xA4, 0x51]), // LCtrl + LAlt + Q
            Self::ToggleClipboardHistory => KeyChord::new(vec![0xA2, 0xA4, 0x56]), // LCtrl + LAlt + V
            Self::PickScreenColor => KeyChord::new(vec![0xA2, 0xA4, 0x43]), // LCtrl + LAlt + C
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
    RecordingPreview(KeyChord),
    Recorded(KeyChord),
}

struct SharedChordState {
    bindings: Mutex<Vec<HotkeyBinding>>,
    pressed: Mutex<BTreeMap<u16, Instant>>,
    recording: AtomicBool,
    suppress_next_rbutton_up: AtomicBool,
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
            pressed: Mutex::new(BTreeMap::new()),
            recording: AtomicBool::new(false),
            suppress_next_rbutton_up: AtomicBool::new(false),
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
                let hmod = GetModuleHandleW(None).ok().map(Into::into);
                let kb_hook: HHOOK = match SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(chord_ll_proc),
                    hmod,
                    0,
                ) {
                    Ok(h) => h,
                    Err(_) => return,
                };
                let mouse_hook = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(chord_mouse_ll_proc),
                    hmod,
                    0,
                )
                .ok();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                if let Some(mh) = mouse_hook {
                    let _ = UnhookWindowsHookEx(mh);
                }
                let _ = UnhookWindowsHookEx(kb_hook);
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
        if let Ok(mut lf) = self.state.last_fired.lock() {
            *lf = None;
        }
        if !active {
            self.state
                .suppress_next_rbutton_up
                .store(false, Ordering::Release);
        }
        self.state.recording.store(active, Ordering::Release);
    }

    /// Records a Win32 virtual key directly into `record_peak` (used by `winit` KeyboardInput
    /// alongside `WH_KEYBOARD_LL` so recording ALWAYS captures keys even if hooks are filtered!).
    pub fn push_recorded_vk(&self, vk: u16) -> Option<KeyChord> {
        if vk <= 0x07 || vk == 0xE7 || vk >= 0xFF || !self.state.recording.load(Ordering::Acquire) {
            return None;
        }
        let mut g = self.state.record_peak.lock().ok()?;
        if g.len() < 8 {
            g.insert(vk);
        }
        Some(KeyChord::new(g.iter().copied().collect()))
    }

    /// Commits whatever keys are currently buffered in `record_peak` (if user clicks to save).
    pub fn commit_current_recording(&self) -> Option<KeyChord> {
        if !self.state.recording.swap(false, Ordering::AcqRel) {
            return None;
        }
        let vks = self
            .state
            .record_peak
            .lock()
            .map(|mut g| {
                let out = g.iter().copied().collect::<Vec<_>>();
                g.clear();
                out
            })
            .unwrap_or_default();
        if let Ok(mut p) = self.state.pressed.lock() {
            p.clear();
        }
        if vks.is_empty() {
            None
        } else {
            Some(KeyChord::new(vks))
        }
    }

    /// Sends `Ctrl + W` cleanly to close the active browser/editor tab!
    pub fn send_close_active_tab() {
        send_key_combo(&[VK_CONTROL, VK_W]);
    }

    /// Sends configurable seek backward/forward pulses (`Left` / `Right` arrows, 5s per tap on YouTube/VLC/players).
    pub fn send_media_seek(forward: bool, seconds: u8) {
        let taps = ((seconds as usize).clamp(5, 60) + 2) / 5;
        let vk = if forward { VK_RIGHT } else { VK_LEFT };
        for _ in 0..taps.max(1) {
            send_key_combo(&[vk]);
        }
    }
}

fn send_key_combo(vks: &[VIRTUAL_KEY]) {
    let mut seq = Vec::with_capacity(vks.len() * 2);
    for &vk in vks {
        seq.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        });
    }
    for &vk in vks.iter().rev() {
        seq.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        });
    }
    unsafe {
        let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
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

/// Global `WH_MOUSE_LL` companion hook: when recording a shortcut, RIGHT-CLICKING anywhere
/// commits the recorded keyboard chord immediately (strictly EXCLUDING right-click from the chord!)
/// and swallows the right-click so no stray Windows/Zly context menu pops up!
unsafe extern "system" fn chord_mouse_ll_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0
        && let Some(st) = CHORD_STATE.get()
    {
        let msg = wparam.0 as u32;
        if msg == WM_RBUTTONDOWN && st.recording.load(Ordering::Acquire) {
            st.recording.store(false, Ordering::Release);
            st.suppress_next_rbutton_up.store(true, Ordering::Release);
            let recorded: Vec<u16> = st
                .record_peak
                .lock()
                .map(|mut g| {
                    let out = g
                        .iter()
                        .copied()
                        .filter(|&v| v > 0x07 && v < 0xFF)
                        .collect::<Vec<_>>();
                    g.clear();
                    out
                })
                .unwrap_or_default();
            if let Ok(mut pr) = st.pressed.lock() {
                pr.clear();
            }
            (st.callback)(ChordHookEvent::Recorded(KeyChord::new(recorded)));
            return LRESULT(1);
        } else if msg == WM_RBUTTONUP
            && st.suppress_next_rbutton_up.swap(false, Ordering::AcqRel)
        {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn chord_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0
        && let Some(st) = CHORD_STATE.get()
    {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Ignore our own `SendInput` synthetic keys & any mouse/packet virtual keys!
        if (kb.flags.0 & LLKHF_INJECTED_FLAG) != 0 {
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        }
        let vk = kb.vkCode as u16;
        if vk <= 0x07 || vk == 0xE7 || vk >= 0xFF {
            return unsafe { CallNextHookEx(None, code, wparam, lparam) };
        }
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let now = Instant::now();
        let stale_limit = Duration::from_secs(6);

        if st.recording.load(Ordering::Acquire) {
            if is_down {
                if vk == 0x1B {
                    // Escape cancels recording immediately without saving
                    st.recording.store(false, Ordering::Release);
                    if let Ok(mut p) = st.record_peak.lock() {
                        p.clear();
                    }
                    if let Ok(mut p) = st.pressed.lock() {
                        p.clear();
                    }
                    (st.callback)(ChordHookEvent::Recorded(KeyChord::new(Vec::new())));
                    return LRESULT(1);
                }
                let preview = if let Ok(mut pr) = st.pressed.lock() {
                    pr.retain(|&k, t| {
                        k == vk
                            || (now.duration_since(*t) < stale_limit
                                && unsafe { (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0 })
                    });
                    pr.insert(vk, now);
                    if let Ok(mut peak) = st.record_peak.lock() {
                        if peak.len() < 8 {
                            peak.insert(vk);
                        }
                        Some(KeyChord::new(peak.iter().copied().collect()))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(ch) = preview {
                    (st.callback)(ChordHookEvent::RecordingPreview(ch));
                }
                // Swallow non-modifier keys & Windows keys while recording so Start Menu / shortcuts
                // don't steal focus before the user right-clicks to confirm!
                if !is_modifier_vk(vk) || matches!(vk, 0x5B | 0x5C) {
                    return LRESULT(1);
                }
            } else if is_up {
                // Keep `record_peak` intact after key-up — ONLY Right-Click commits and saves!
                if let Ok(mut pr) = st.pressed.lock() {
                    pr.remove(&vk);
                    pr.retain(|&k, t| {
                        now.duration_since(*t) < stale_limit
                            && unsafe { (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0 }
                    });
                }
            }
        } else if is_down {
            let mut matched: Option<(HotkeyActionId, bool)> = None;
            if let Ok(mut pr) = st.pressed.lock() {
                pr.retain(|&k, t| {
                    k == vk
                        || (now.duration_since(*t) < stale_limit
                            && unsafe { (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0 })
                });
                pr.insert(vk, now);
                let held_set: BTreeSet<u16> = pr.keys().copied().collect();
                if let Ok(bindings) = st.bindings.lock() {
                    let mut best_len = 0usize;
                    for b in bindings.iter() {
                        if !b.chord.is_empty()
                            && b.chord.vks.len() > best_len
                            && chord_matches_exact(&b.chord.vks, &held_set)
                        {
                            best_len = b.chord.vks.len();
                            let all_mods = b.chord.vks.iter().all(|&v| is_modifier_vk(v));
                            matched = Some((b.action, all_mods));
                        }
                    }
                }
            }
            if let Some((act, all_mods)) = matched {
                let mut fire = false;
                if let Ok(mut lf) = st.last_fired.lock()
                    && *lf != Some(act)
                {
                    *lf = Some(act);
                    fire = true;
                }
                if fire {
                    (st.callback)(ChordHookEvent::Triggered(act));
                    if !all_mods && !is_modifier_vk(vk) {
                        return LRESULT(1);
                    }
                }
            }
        } else if is_up {
            if let Ok(mut pr) = st.pressed.lock() {
                pr.remove(&vk);
                pr.retain(|&k, t| {
                    now.duration_since(*t) < stale_limit
                        && unsafe { (GetAsyncKeyState(k as i32) as u16 & 0x8000) != 0 }
                });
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
        let chord = KeyChord::new(vec![0x0D, 0xA1, 0xA4, 0xA0]);
        assert_eq!(chord.format_human(), "LAlt + LShift + RShift + Enter");
        let ser = chord.serialize();
        assert_eq!(KeyChord::deserialize(&ser), chord);
    }

    #[test]
    fn modifier_only_chord_supported_cleanly() {
        let chord = KeyChord::new(vec![0xA2, 0xA4]);
        assert_eq!(chord.format_human(), "LCtrl + LAlt");
        assert!(chord.os_conflict_warning().is_none());
        let mut pr = BTreeSet::new();
        pr.insert(0xA2);
        pr.insert(0xA4);
        assert!(chord_matches_exact(&chord.vks, &pr));
    }

    #[test]
    fn os_conflict_warning_detects_reserved_combos() {
        assert!(KeyChord::new(vec![0xA2, 0x43]).os_conflict_warning().is_some());
        assert!(KeyChord::new(vec![0xA4, 0x73]).os_conflict_warning().is_some());
        assert!(KeyChord::new(vec![0xA4, 0x09]).os_conflict_warning().is_some());
        assert!(KeyChord::new(vec![0xA0, 0x5A]).os_conflict_warning().is_none());
        assert!(KeyChord::new(vec![0xA2, 0xA0, 0x5A]).os_conflict_warning().is_none());
    }

    #[test]
    fn dynamic_unlimited_app_slot_hotkeys_roundtrip() {
        let act = HotkeyActionId::LaunchAppSlot(14);
        assert_eq!(act.key_name().as_ref(), "app_slot_15");
        assert_eq!(HotkeyActionId::from_key_name("app_slot_15"), Some(act));
        assert_eq!(
            HotkeyActionId::from_key_name("app_slot_1"),
            Some(HotkeyActionId::LaunchAppSlot(0))
        );
    }
}
