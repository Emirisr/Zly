//! Zly — Native GPU macOS Matte Liquid Glass Spotlight, Free File Browser & Quick Look.
//!
//! Architecture & Guarantees:
//! - Genuine Windows 11 Live Acrylic Frosted Glass (`DirectCompositionHost` + `CompositionVisual`)
//!   with safe fallback to `DxgiFromHwnd` (never crashes on any GPU/VM)
//! - Soft macOS Matte Frosted Graphite palette, bordered Search Bar, real traffic-light glyphs
//! - Editable, drag-reorderable, add/removeable Places sidebar persisted to disk
//! - Dedicated Settings page with crisp rounded-square toggles (zero sidebar/footer telemetry clutter)
//! - Real Native Windows 64x64 App & File Icons + Live Quick Look Preview + Instant Math Calculator

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_popover;
mod audit_render;
mod backdrop;
mod cli;
mod clipboard_popover;
mod context_menu;
mod control_center;
mod diag;
mod dock;
mod fps_popover;
mod handlers;
mod health_popover;
mod icons;
mod network_popover;
mod notifications;
mod overflow_popover;
mod power_menu;
mod preview;
mod settings_window;
mod snap_overlay;
mod spotlight;
mod storage;
mod switcher;
mod topbar;
mod ui_kit;
mod window_chrome;
mod window_host;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;
use zly_core::spring::{Spring, SpringParams};
use zly_index::{load_snapshot, save_snapshot, scan_roots_parallel};
use zly_pal::FsIndexBackend;
use zly_win32::{
    AsyncWpnWatcher, ChordHookEvent, ClipboardHistory, DesktopRightClickHook, DwmThumbnailHost,
    FpsMonitor, GlobalChordEngine, GlobalMinimizeHook, HotkeyBinding, NvmlSampler, PingMonitor,
    SafeRecoveryGuard, ScreenRecorder, SingleInstanceLock, SystemHealthSampler,
    TouchpadGestureWatcher, Win32Extras, Win32Platform, Win32Shell, WindowDragHook,
};

use crate::audio_popover::AudioPopoverState;
use crate::audit_render::try_run_screenshot_audit;
use crate::cli::CliOptions;
use crate::clipboard_popover::ClipboardPopoverState;
use crate::context_menu::DesktopContextMenuState;
use crate::control_center::ControlCenterState;
use crate::dock::{DockMenuState, DockState, dock_window_height_log};
use crate::fps_popover::FpsPopoverState;
use crate::health_popover::HealthPopoverState;
use crate::network_popover::NetworkPopoverState;
use crate::notifications::NotificationState;
use crate::overflow_popover::TopBarOverflowState;
use crate::power_menu::PowerMenuState;
use crate::settings_window::SettingsWindowState;
use crate::snap_overlay::{SnapAssistState, SnapOverlayState};
use crate::spotlight::{AppState, ViewMode};
use crate::storage::{
    CustomAppSlot, SettingsSaveScheduler, load_app_slots, load_hotkeys, load_places, load_settings,
};
use crate::switcher::SwitcherState;
use crate::topbar::TopBarState;
use crate::window_chrome::WindowChromeState;
use crate::window_host::{ActiveExternalGenie, SharedGpuCore, WindowSurface, ZlyUserEvent};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn snapshot_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Zly").join("zly_index.bin")
    } else {
        std::env::temp_dir().join("zly_index.bin")
    }
}

pub(crate) struct PendingIconRestore {
    pub next_check: Instant,
    pub deadline: Instant,
    pub stable_streak: u8,
    pub snapshot: Vec<(String, i32, i32)>,
}

impl PendingIconRestore {
    pub fn start(snapshot: Vec<(String, i32, i32)>) -> Self {
        let now = Instant::now();
        Self {
            next_check: now + Duration::from_millis(85),
            deadline: now + Duration::from_millis(1200),
            stable_streak: 0,
            snapshot,
        }
    }
}

pub(crate) struct ZlyApp {
    pub(crate) event_proxy: EventLoopProxy<ZlyUserEvent>,
    pub(crate) state: AppState,
    pub(crate) settings_saver: SettingsSaveScheduler,
    pub(crate) guard: SafeRecoveryGuard,
    pub(crate) chord_engine: GlobalChordEngine,
    pub(crate) hotkeys: Vec<HotkeyBinding>,
    pub(crate) minimize_hook: GlobalMinimizeHook,
    pub(crate) desktop_rclick_hook: DesktopRightClickHook,
    pub(crate) window_drag_hook: WindowDragHook,
    pub(crate) touchpad_watcher: TouchpadGestureWatcher,
    pub(crate) nvml: Option<NvmlSampler>,
    pub(crate) fps_monitor: FpsMonitor,
    pub(crate) ping_monitor: PingMonitor,
    pub(crate) recorder: ScreenRecorder,
    pub(crate) clipboard_history: ClipboardHistory,
    pub(crate) app_slots: Vec<CustomAppSlot>,
    pub(crate) focus_running: bool,
    pub(crate) focus_remaining_secs: u64,
    pub(crate) last_focus_tick: Instant,
    pub(crate) last_clip_poll: Instant,
    pub(crate) color_picking_active: bool,
    pub(crate) color_picker_drag_started: bool,
    pub(crate) color_picker_was_down: bool,
    pub(crate) color_picker_start_pos: [i32; 2],
    pub(crate) last_monitor_frame: Option<(u32, u32, Vec<u8>)>,
    pub(crate) prev_monitor_frame: Option<(u32, u32, Vec<u8>)>,
    pub(crate) last_window_rects: HashMap<isize, [i32; 4]>,
    pub(crate) last_genie_hwnd: (isize, Instant),
    pub(crate) gpu_core: Option<SharedGpuCore>,
    pub(crate) spotlight: Option<WindowSurface>,
    pub(crate) topbar: Option<WindowSurface>,
    pub(crate) topbar_state: TopBarState,
    pub(crate) topbar_dirty: bool,
    pub(crate) dock: Option<WindowSurface>,
    pub(crate) dock_state: DockState,
    pub(crate) dock_dirty: bool,
    pub(crate) dock_menu: Option<WindowSurface>,
    pub(crate) dock_menu_state: DockMenuState,
    pub(crate) dock_menu_dirty: bool,
    pub(crate) cc: Option<WindowSurface>,
    pub(crate) cc_state: ControlCenterState,
    pub(crate) cc_scale: Spring,
    pub(crate) cc_opacity: Spring,
    pub(crate) cc_dirty: bool,
    pub(crate) switcher: Option<WindowSurface>,
    pub(crate) switcher_state: SwitcherState,
    pub(crate) switcher_thumbs: DwmThumbnailHost,
    pub(crate) switcher_dirty: bool,
    pub(crate) snap_overlay: Option<WindowSurface>,
    pub(crate) snap_overlay_state: SnapOverlayState,
    pub(crate) snap_overlay_dirty: bool,
    pub(crate) snap_assist: Option<WindowSurface>,
    pub(crate) snap_assist_state: SnapAssistState,
    pub(crate) snap_assist_thumbs: DwmThumbnailHost,
    pub(crate) snap_assist_scale: Spring,
    pub(crate) snap_assist_opacity: Spring,
    pub(crate) snap_assist_dirty: bool,
    pub(crate) desktop_menu: Option<WindowSurface>,
    pub(crate) desktop_menu_state: DesktopContextMenuState,
    pub(crate) desktop_menu_scale: Spring,
    pub(crate) desktop_menu_opacity: Spring,
    pub(crate) desktop_menu_dirty: bool,
    pub(crate) win_chrome: Option<WindowSurface>,
    pub(crate) win_chrome_state: WindowChromeState,
    pub(crate) win_chrome_dirty: bool,
    pub(crate) genie_overlay: Option<WindowSurface>,
    pub(crate) active_genie: Option<ActiveExternalGenie>,
    pub(crate) genie_capturer: Option<zly_win32::LiveBackdropCapturer>,
    pub(crate) notif: Option<WindowSurface>,
    pub(crate) notif_state: NotificationState,
    pub(crate) notif_dirty: bool,
    pub(crate) settings_win: Option<WindowSurface>,
    pub(crate) settings_win_state: SettingsWindowState,
    pub(crate) settings_win_scale: Spring,
    pub(crate) settings_win_opacity: Spring,
    pub(crate) settings_win_dirty: bool,
    pub(crate) net_pop: Option<WindowSurface>,
    pub(crate) net_pop_state: NetworkPopoverState,
    pub(crate) net_pop_scale: Spring,
    pub(crate) net_pop_opacity: Spring,
    pub(crate) net_pop_dirty: bool,
    pub(crate) audio_pop: Option<WindowSurface>,
    pub(crate) audio_pop_state: AudioPopoverState,
    pub(crate) audio_pop_scale: Spring,
    pub(crate) audio_pop_opacity: Spring,
    pub(crate) audio_pop_dirty: bool,
    pub(crate) health_pop: Option<WindowSurface>,
    pub(crate) health_pop_state: HealthPopoverState,
    pub(crate) health_pop_scale: Spring,
    pub(crate) health_pop_opacity: Spring,
    pub(crate) health_pop_dirty: bool,
    pub(crate) power_menu: Option<WindowSurface>,
    pub(crate) power_menu_state: PowerMenuState,
    pub(crate) power_menu_scale: Spring,
    pub(crate) power_menu_opacity: Spring,
    pub(crate) power_menu_dirty: bool,
    pub(crate) fps_pop: Option<WindowSurface>,
    pub(crate) fps_pop_state: FpsPopoverState,
    pub(crate) fps_pop_scale: Spring,
    pub(crate) fps_pop_opacity: Spring,
    pub(crate) fps_pop_dirty: bool,
    pub(crate) clip_pop: Option<WindowSurface>,
    pub(crate) clip_pop_state: ClipboardPopoverState,
    pub(crate) clip_pop_scale: Spring,
    pub(crate) clip_pop_opacity: Spring,
    pub(crate) clip_pop_dirty: bool,
    pub(crate) overflow_pop: Option<WindowSurface>,
    pub(crate) overflow_pop_state: TopBarOverflowState,
    pub(crate) overflow_pop_scale: Spring,
    pub(crate) overflow_pop_opacity: Spring,
    pub(crate) overflow_pop_dirty: bool,
    pub(crate) health_sampler: SystemHealthSampler,
    pub(crate) last_health_poll: Instant,
    pub(crate) last_desktop_rclick_phys: [i32; 2],
    pub(crate) wpn_watcher: AsyncWpnWatcher,
    pub(crate) notif_hit_region: Option<Option<[i32; 4]>>,
    pub(crate) bottom_appbar_reserve: u32,
    pub(crate) pending_work_area_sync: bool,
    pub(crate) startup_desktop_icons: Vec<(String, i32, i32)>,
    pub(crate) pending_icon_restore: Option<PendingIconRestore>,
    pub(crate) last_indexed_count: usize,
    pub(crate) last_fg_hwnd: isize,
    pub(crate) last_external_fg_hwnd: isize,
    pub(crate) last_external_fg_was_iconic: bool,
    pub(crate) dock_hit_region: Option<Option<([i32; 4], i32)>>,
    pub(crate) external_drag_lock: bool,
    pub(crate) last_shell_poll: Instant,
    pub(crate) last_taskbar_guard: Instant,
    pub(crate) last_dock_frame: Instant,
    pub(crate) game_yield_active: bool,
    pub(crate) is_quitting: bool,
    pub(crate) start_with_spotlight_open: bool,
    pub(crate) start_with_settings_open: bool,
    pub(crate) bench_notifs_target: u32,
    pub(crate) bench_notifs_sent: u32,
    pub(crate) bench_started_at: Option<Instant>,
    pub(crate) bench_last_push: Instant,
    pub(crate) bench_last_loop_tick: Instant,
    pub(crate) bench_max_loop_gap_ms: f64,
    pub(crate) bench_rgn_calls: u32,
    pub(crate) bench_swapchain_resizes: u32,
    pub(crate) bench_focus_steals: u32,
}

impl ApplicationHandler<ZlyUserEvent> for ZlyApp {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: ZlyUserEvent) {
        self.handle_user_event(event_loop, event);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_resumed(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_about_to_wait(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.is_quitting || event_loop.exiting() {
            return;
        }
        if self.notif.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_notif_event(event);
            return;
        }
        if self.settings_win.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_settings_win_event(event_loop, event);
            return;
        }
        if self.net_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_net_pop_event(event);
            return;
        }
        if self.audio_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_audio_pop_event(event);
            return;
        }
        if self.health_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_health_pop_event(event);
            return;
        }
        if self.fps_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_fps_pop_event(event);
            return;
        }
        if self.clip_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_clip_pop_event(event);
            return;
        }
        if self.overflow_pop.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_overflow_pop_event(event_loop, event);
            return;
        }
        if self.power_menu.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_power_menu_event(event_loop, event);
            return;
        }
        if self.genie_overlay.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_genie_overlay_event(event);
            return;
        }
        if self.desktop_menu.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_desktop_menu_event(event);
            return;
        }
        if self.win_chrome.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_win_chrome_event(event);
            return;
        }
        if self.cc.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_cc_event(event);
            return;
        }
        if self.switcher.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_switcher_event(event);
            return;
        }
        if self.snap_overlay.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_snap_overlay_event(event);
            return;
        }
        if self.snap_assist.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_snap_assist_event(event);
            return;
        }
        if self.topbar.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_topbar_event(event_loop, event);
            return;
        }
        if self.dock_menu.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_dock_menu_event(event);
            return;
        }
        if self.dock.as_ref().is_some_and(|w| w.window.id() == id) {
            self.handle_dock_event(event);
            return;
        }
        self.handle_spotlight_event(event_loop, event);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opts = CliOptions::parse(&args);
    diag::init(opts.diag_trace);

    Win32Platform::init_com_thread();
    let mut settings = load_settings();
    opts.apply_overrides(&mut settings);
    let places = load_places();
    let platform = Win32Platform;
    let roots = platform.default_user_roots();
    let snap = snapshot_path();

    if try_run_screenshot_audit(&opts, settings.clone(), places.clone(), &roots, &snap) {
        return;
    }

    // Enforce strictly ONE live Zly shell instance per Windows session so launching a second copy
    // NEVER corrupts AppBar work areas or shows a ghost "Zly" entry in the Dock.
    let Some(_single_instance_lock) = SingleInstanceLock::try_acquire() else {
        return;
    };

    let guard = SafeRecoveryGuard::new(false);

    let initial_table = load_snapshot(&snap).unwrap_or_default();
    let table = Arc::new(Mutex::new(initial_table));
    let indexing_done = Arc::new(std::sync::atomic::AtomicBool::new(false));

    {
        let table_bg = Arc::clone(&table);
        let done_bg = Arc::clone(&indexing_done);
        std::thread::spawn(move || {
            let fresh = scan_roots_parallel(&roots, 8);
            let _ = save_snapshot(&fresh, &snap);
            if let Ok(mut guard) = table_bg.lock() {
                *guard = fresh;
            }
            done_bg.store(true, std::sync::atomic::Ordering::Release);
        });
    }

    let start_with_spotlight_open = opts.browse_folder.is_some() || opts.initial_query.is_some();
    let start_with_settings_open = opts.open_settings || opts.bench_notifs > 0;
    let bench_notifs_target = opts.bench_notifs;

    let mut state = AppState::new(table, indexing_done, settings, places);
    if let Some(dir) = opts.browse_folder {
        state.navigate_to(ViewMode::Folder(dir), false);
    }
    if let Some(q) = opts.initial_query {
        state.query = q;
        state.refresh_items();
    }

    let event_loop = EventLoop::<ZlyUserEvent>::with_user_event()
        .build()
        .expect("create event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let hotkeys = load_hotkeys();
    let app_slots = load_app_slots();
    let init_focus_secs = state.settings.focus_timer_minutes as u64 * 60;
    let init_ping_target = state.settings.ping_target_idx;
    let proxy_chord = event_loop.create_proxy();
    let proxy_min = event_loop.create_proxy();
    let proxy_rclick = event_loop.create_proxy();
    let chord_engine = GlobalChordEngine::spawn(hotkeys.clone(), move |ev| match ev {
        ChordHookEvent::Triggered(act) => {
            let _ = proxy_chord.send_event(ZlyUserEvent::ChordAction(act));
        }
        ChordHookEvent::RecordingPreview(chord) => {
            let _ = proxy_chord.send_event(ZlyUserEvent::ChordPreview(chord));
        }
        ChordHookEvent::Recorded(chord) => {
            let _ = proxy_chord.send_event(ZlyUserEvent::ChordRecorded(chord));
        }
    });
    let minimize_hook = Win32Shell::spawn_global_minimize_hook(
        state.settings.enable_genie_animation,
        move |hwnd| {
            let _ = proxy_min.send_event(ZlyUserEvent::ExternalMinimizeStarted(hwnd));
        },
    );
    let desktop_rclick_hook = Win32Shell::spawn_desktop_rclick_hook(
        state.settings.enable_desktop_context_menu,
        move |x, y| {
            let _ = proxy_rclick.send_event(ZlyUserEvent::DesktopRightClick(x, y));
        },
    );
    let proxy_drag = event_loop.create_proxy();
    let window_drag_hook = Win32Shell::spawn_window_drag_hook(
        state.settings.enable_topbar_snap_zone,
        move |ev| {
            let _ = proxy_drag.send_event(ZlyUserEvent::ExternalDrag(ev));
        },
    );
    let proxy_tp = event_loop.create_proxy();
    let touchpad_watcher = Win32Shell::spawn_touchpad_gesture_watcher(
        state.settings.enable_touchpad_gestures,
        move |g| {
            let _ = proxy_tp.send_event(ZlyUserEvent::Touchpad(g));
        },
    );

    if state.settings.keep_awake_enabled {
        Win32Extras::set_caffeine(true);
    }

    let proxy_wpn = event_loop.create_proxy();
    let wpn_watcher = AsyncWpnWatcher::spawn(
        state.settings.enable_zly_notifications,
        state.settings.suppress_windows_native_toasts,
        move |captured| {
            let _ = proxy_wpn.send_event(ZlyUserEvent::CapturedNotification(captured));
        },
    );

    let event_proxy = event_loop.create_proxy();
    let init_dock_h = dock_window_height_log(&state.settings);
    let mut app = ZlyApp {
        event_proxy,
        state,
        settings_saver: SettingsSaveScheduler::new(Duration::from_millis(250)),
        guard,
        chord_engine,
        hotkeys,
        minimize_hook,
        desktop_rclick_hook,
        window_drag_hook,
        touchpad_watcher,
        nvml: NvmlSampler::try_new(),
        fps_monitor: FpsMonitor::spawn(),
        ping_monitor: PingMonitor::spawn(init_ping_target),
        recorder: ScreenRecorder::new(),
        clipboard_history: ClipboardHistory::new(),
        app_slots,
        focus_running: false,
        focus_remaining_secs: init_focus_secs,
        last_focus_tick: Instant::now(),
        last_clip_poll: Instant::now(),
        color_picking_active: false,
        color_picker_drag_started: false,
        color_picker_was_down: false,
        color_picker_start_pos: [0, 0],
        last_monitor_frame: None,
        prev_monitor_frame: None,
        last_window_rects: HashMap::with_capacity(32),
        last_genie_hwnd: (0, Instant::now() - Duration::from_secs(5)),
        gpu_core: None,
        spotlight: None,
        topbar: None,
        topbar_state: TopBarState::new(1920.0),
        topbar_dirty: true,
        dock: None,
        dock_state: DockState::new(720.0, init_dock_h),
        dock_dirty: true,
        dock_menu: None,
        dock_menu_state: DockMenuState::new(),
        dock_menu_dirty: true,
        cc: None,
        cc_state: ControlCenterState::new(),
        cc_scale: Spring::new(1.0, SpringParams::FLUID),
        cc_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        cc_dirty: true,
        switcher: None,
        switcher_state: SwitcherState::new(),
        switcher_thumbs: DwmThumbnailHost::new(0),
        switcher_dirty: true,
        snap_overlay: None,
        snap_overlay_state: SnapOverlayState::new(),
        snap_overlay_dirty: false,
        snap_assist: None,
        snap_assist_state: SnapAssistState::new(),
        snap_assist_thumbs: DwmThumbnailHost::new(0),
        snap_assist_scale: Spring::new(1.0, SpringParams::FLUID),
        snap_assist_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        snap_assist_dirty: false,
        desktop_menu: None,
        desktop_menu_state: DesktopContextMenuState::new(),
        desktop_menu_scale: Spring::new(1.0, SpringParams::FLUID),
        desktop_menu_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        desktop_menu_dirty: true,
        win_chrome: None,
        win_chrome_state: WindowChromeState::new(),
        win_chrome_dirty: true,
        genie_overlay: None,
        active_genie: None,
        genie_capturer: None,
        notif: None,
        notif_state: NotificationState::new(),
        notif_dirty: false,
        settings_win: None,
        settings_win_state: SettingsWindowState::new(),
        settings_win_scale: Spring::new(1.0, SpringParams::FLUID),
        settings_win_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        settings_win_dirty: true,
        net_pop: None,
        net_pop_state: NetworkPopoverState::new(),
        net_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        net_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        net_pop_dirty: true,
        audio_pop: None,
        audio_pop_state: AudioPopoverState::new(),
        audio_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        audio_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        audio_pop_dirty: true,
        health_pop: None,
        health_pop_state: HealthPopoverState::new(),
        health_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        health_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        health_pop_dirty: true,
        power_menu: None,
        power_menu_state: PowerMenuState::new(),
        power_menu_scale: Spring::new(1.0, SpringParams::FLUID),
        power_menu_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        power_menu_dirty: true,
        fps_pop: None,
        fps_pop_state: FpsPopoverState::new(),
        fps_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        fps_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        fps_pop_dirty: true,
        clip_pop: None,
        clip_pop_state: ClipboardPopoverState::new(),
        clip_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        clip_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        clip_pop_dirty: true,
        overflow_pop: None,
        overflow_pop_state: TopBarOverflowState::new(),
        overflow_pop_scale: Spring::new(1.0, SpringParams::FLUID),
        overflow_pop_opacity: Spring::new(1.0, SpringParams::SNAPPY),
        overflow_pop_dirty: true,
        health_sampler: SystemHealthSampler::new(),
        last_health_poll: Instant::now(),
        last_desktop_rclick_phys: [240, 240],
        wpn_watcher,
        notif_hit_region: None,
        bottom_appbar_reserve: 0,
        pending_work_area_sync: false,
        startup_desktop_icons: Vec::new(),
        pending_icon_restore: None,
        last_indexed_count: 0,
        last_fg_hwnd: 0,
        last_external_fg_hwnd: 0,
        last_external_fg_was_iconic: false,
        dock_hit_region: None,
        external_drag_lock: false,
        last_shell_poll: Instant::now(),
        last_taskbar_guard: Instant::now(),
        last_dock_frame: Instant::now(),
        game_yield_active: false,
        is_quitting: false,
        start_with_spotlight_open,
        start_with_settings_open,
        bench_notifs_target,
        bench_notifs_sent: 0,
        bench_started_at: None,
        bench_last_push: Instant::now(),
        bench_last_loop_tick: Instant::now(),
        bench_max_loop_gap_ms: 0.0,
        bench_rgn_calls: 0,
        bench_swapchain_resizes: 0,
        bench_focus_steals: 0,
    };
    let _ = event_loop.run_app(&mut app);
}
