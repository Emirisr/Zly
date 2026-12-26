//! Window event handlers for Top Menu Bar, Floating Dock, Dock Context Menu, and Window Chrome.

#[allow(unused_imports)]
use std::fs;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::{Duration, Instant};

#[allow(unused_imports)]
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
#[allow(unused_imports)]
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
#[allow(unused_imports)]
use winit::event_loop::ActiveEventLoop;
#[allow(unused_imports)]
use winit::keyboard::{Key, NamedKey, PhysicalKey};
#[allow(unused_imports)]
use winit::platform::windows::WindowAttributesExtWindows;
#[allow(unused_imports)]
use winit::window::Window;
#[allow(unused_imports)]
use zly_gpu::{FULL_CLIP, GlassRenderer, UiSprite};
#[allow(unused_imports)]
use zly_pal::FsIndexBackend;
#[allow(unused_imports)]
use zly_win32::{
    CapturedNotification, GlobalChordEngine, HotkeyActionId, KeyChord, MonitorMetrics, Win32Extras,
    Win32Platform, Win32Shell, WindowSnapMode, local_ipv4_address, pick_color_under_cursor,
    sample_system_disk,
};

#[allow(unused_imports)]
use crate::audio_popover::{AUDIO_H_LOGICAL, AUDIO_W_LOGICAL, AudioAction, AudioDragTarget, AudioPopoverState};
#[allow(unused_imports)]
use crate::audit_render::load_desktop_wallpaper_rgba;
#[allow(unused_imports)]
use crate::clipboard_popover::{CLIP_H_LOGICAL, CLIP_W_LOGICAL, ClipboardAction, ClipboardPopoverState};
#[allow(unused_imports)]
use crate::context_menu::{CTX_MENU_H_LOGICAL, CTX_MENU_W_LOGICAL, DesktopMenuAction};
#[allow(unused_imports)]
use crate::control_center::{CC_H_LOGICAL, CC_W_LOGICAL, CcDragSlider, ControlCenterAction, ControlCenterState};
#[allow(unused_imports)]
use crate::dock::{DOCK_MENU_H_LOGICAL, DOCK_MENU_W_LOGICAL, DockItemKind, DockMenuAction, dock_window_height_log};
#[allow(unused_imports)]
use crate::fps_popover::{FPS_H_LOGICAL, FPS_W_LOGICAL, FpsAction};
#[allow(unused_imports)]
use crate::health_popover::{HEALTH_H_LOGICAL, HEALTH_W_LOGICAL, HealthAction};
#[allow(unused_imports)]
use crate::network_popover::{NET_H_LOGICAL, NET_W_LOGICAL, NetworkAction};
#[allow(unused_imports)]
use crate::notifications::{NOTIF_H_LOGICAL, NOTIF_W_LOGICAL};
#[allow(unused_imports)]
use crate::power_menu::{POWER_MENU_H_LOGICAL, POWER_MENU_W_LOGICAL, PowerMenuAction};
#[allow(unused_imports)]
use crate::settings_window::{
    ModuleSubPage, SETTINGS_H_LOGICAL, SETTINGS_W_LOGICAL, SettingsSection, SettingsSliderKind,
    SettingsWinAction, SettingsWindowState,
};
#[allow(unused_imports)]
use crate::spotlight::{
    DEFAULT_H, DEFAULT_W, FOOTER_H, HEADER_H, HitAction, LIST_PAD_Y, MIN_H, MIN_W, PREVIEW_W,
    PendingWindowOp, ROW_H, SIDEBAR_W, SettingsDragSlider, ViewMode,
};
#[allow(unused_imports)]
use crate::storage::{
    PlaceKind, SurfaceTheme, cycle_app_slot_preset, default_hotkeys, default_places,
    save_app_slots, save_hotkeys, save_places, save_settings,
};
#[allow(unused_imports)]
use crate::switcher::{SWITCHER_H_LOGICAL, SWITCHER_W_LOGICAL, SwitcherAction};
#[allow(unused_imports)]
use crate::topbar::{TOPBAR_H_LOGICAL, TopBarAction};
#[allow(unused_imports)]
use crate::window_chrome::{CHROME_H_LOGICAL, CHROME_W_LOGICAL, ChromeAction};
#[allow(unused_imports)]
use crate::window_host::{
    ActiveExternalGenie, SharedGpuCore, WindowSlot, WindowSurface, ZlyUserEvent,
    create_window_surface, extract_hwnd, keycode_to_win32_vk, select_surface_format,
};
use crate::ZlyApp;

impl ZlyApp {
    pub(crate) fn handle_win_chrome_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(wc) = &self.win_chrome {
                    let sf = wc.window.scale_factor() as f32;
                    self.win_chrome_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.win_chrome_state.hovered = true;
                    self.win_chrome_dirty = true;
                    wc.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.win_chrome_state.hovered = false;
                self.win_chrome_dirty = true;
                if let Some(wc) = &self.win_chrome {
                    wc.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let target = self.win_chrome_state.target_hwnd;
                let [lx, ly] = self.win_chrome_state.cursor_log;
                if target != 0
                    && let Some(act) = self.win_chrome_state.hit_test(lx, ly)
                {
                    match act {
                        ChromeAction::Close => {
                            if let Some(wc) = &mut self.win_chrome {
                                wc.set_shown(false);
                            }
                            Win32Shell::close_external_window(target);
                        }
                        ChromeAction::MinimizeGenie => {
                            self.trigger_external_genie_minimize(target, None);
                        }
                        ChromeAction::MaximizeToggle => {
                            Win32Shell::toggle_maximize_window(target);
                        }
                    }
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(wc)) = (&self.gpu_core, &mut self.win_chrome) {
                    if wc.handle_resize(core, new_size) {
                        self.win_chrome_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(core), Some(wc)) = (&self.gpu_core, &mut self.win_chrome) {
                    let sz = wc.window.inner_size();
                    wc.handle_resize(core, sz);
                    self.win_chrome_dirty = true;
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(wc)) = (&mut self.gpu_core, &mut self.win_chrome) {
                    let sf = wc.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(wc.pos_phys, wc.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.win_chrome_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        &mut wc.scene,
                    );
                    wc.render_and_present(core);
                    self.win_chrome_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_topbar_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(tb) = &self.topbar {
                    let sf = tb.window.scale_factor() as f32;
                    self.topbar_state.cursor_log = [position.x as f32 / sf, position.y as f32 / sf];
                    self.topbar_state.hovered = true;
                    self.topbar_dirty = true;
                    tb.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.topbar_state.hovered = false;
                self.topbar_dirty = true;
                if let Some(tb) = &self.topbar {
                    tb.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let [lx, ly] = self.topbar_state.cursor_log;
                if let Some(act) = self.topbar_state.hit_test(lx, ly) {
                    match act {
                        TopBarAction::TogglePowerMenu(_) | TopBarAction::OpenSettings => {
                            self.toggle_power_menu(lx);
                        }
                        TopBarAction::ToggleAudioPopover => {
                            let m = Win32Shell::toggle_master_mute();
                            self.topbar_state.volume_muted = m;
                            self.audio_pop_state.master_muted = m;
                            self.mark_all_dirty();
                        }
                        TopBarAction::ToggleFocusTimer => {
                            self.reset_focus_timer();
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.topbar_state.cursor_log;
                if let Some(act) = self.topbar_state.hit_test(lx, ly) {
                    match act {
                        TopBarAction::TogglePowerMenu(ax) => self.toggle_power_menu(ax),
                        TopBarAction::OpenSettings => self.toggle_settings_window(),
                        TopBarAction::ToggleSpotlight => self.toggle_spotlight(),
                        TopBarAction::ToggleControlCenter => self.toggle_control_center(),
                        TopBarAction::ToggleNotificationCenter => {
                            self.toggle_notification_center()
                        }
                        TopBarAction::ToggleNetworkPopover => self.toggle_network_popover(),
                        TopBarAction::ToggleAudioPopover => self.toggle_audio_popover(),
                        TopBarAction::ToggleHealthPopover => self.toggle_health_popover(),
                        TopBarAction::ToggleFpsPopover => self.toggle_fps_popover(),
                        TopBarAction::ToggleClipboardPopover => self.toggle_clipboard_popover(),
                        TopBarAction::PickScreenColor => self.begin_color_picker(true),
                        TopBarAction::ToggleFocusTimer => self.toggle_focus_timer(),
                        TopBarAction::ToggleSwitcher => self.toggle_switcher(),
                        TopBarAction::TakeScreenshot => self.take_screenshot_action(),
                        TopBarAction::ToggleScreenRecord => self.toggle_screen_recorder(),
                        TopBarAction::ToggleKeepAwake => self.toggle_keep_awake(),
                        TopBarAction::OpenTerminal => Self::open_terminal_action(),
                        TopBarAction::MediaPrev => Win32Extras::send_media_key(0),
                        TopBarAction::MediaSeekBack => GlobalChordEngine::send_media_seek(
                            false,
                            self.state.settings.media_seek_seconds,
                        ),
                        TopBarAction::MediaPlayPause => Win32Extras::send_media_key(1),
                        TopBarAction::MediaSeekForward => GlobalChordEngine::send_media_seek(
                            true,
                            self.state.settings.media_seek_seconds,
                        ),
                        TopBarAction::MediaNext => Win32Extras::send_media_key(2),
                        TopBarAction::LaunchAppSlot(idx) => self.launch_app_slot(idx),
                        TopBarAction::ToggleDock => {
                            self.state.settings.show_dock = !self.state.settings.show_dock;
                            save_settings(&self.state.settings);
                            self.sync_shell_visibility();
                        }
                        TopBarAction::QuitShell => self.quit_shell(event_loop),
                    }
                }
            }
            WindowEvent::Moved(pos) => {
                // Windows shifts top-level windows down by `bar_h` when `ABM_SETPOS` updates
                // the desktop work area — immediately snap TopBar right back to `(mon_x, mon_y)`!
                let metrics = Win32Shell::primary_monitor_metrics();
                if (pos.x != metrics.mon_x || pos.y != metrics.mon_y)
                    && let Some(tb) = &mut self.topbar
                {
                    tb.window
                        .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
                    tb.pos_phys = [metrics.mon_x, metrics.mon_y];
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(tb)) = (&self.gpu_core, &mut self.topbar) {
                    if tb.handle_resize(core, new_size) {
                        let sf = tb.window.scale_factor() as f32;
                        self.topbar_state.width_log = new_size.width as f32 / sf;
                        self.topbar_dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(core), Some(tb)) = (&self.gpu_core, &mut self.topbar) {
                    let sf = tb.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let want_h = crate::window_host::align_up_4(
                        (TOPBAR_H_LOGICAL * sf).round().max(26.0) as u32,
                    );
                    let _ = tb.window.request_inner_size(PhysicalSize::new(metrics.mon_w, want_h));
                    tb.handle_resize(core, PhysicalSize::new(metrics.mon_w, want_h));
                    self.topbar_state.width_log = metrics.mon_w as f32 / sf;
                    self.topbar_dirty = true;
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(tb)) = (&mut self.gpu_core, &mut self.topbar) {
                    let sf = tb.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(tb.pos_phys, tb.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.topbar_state.build_scene(
                        &core.renderer,
                        &mut self.state.icon_loader,
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        &mut tb.scene,
                    );
                    tb.render_and_present(core);
                    self.topbar_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_dock_menu_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(dm) = &mut self.dock_menu {
                    dm.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(dm) = &self.dock_menu {
                    let sf = dm.window.scale_factor() as f32;
                    self.dock_menu_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.dock_menu_state.hovered = true;
                    self.dock_menu_dirty = true;
                    dm.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.dock_menu_state.hovered = false;
                self.dock_menu_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.dock_menu_state.cursor_log;
                let act = self.dock_menu_state.hit_test(lx, ly);
                if let Some(dm) = &mut self.dock_menu {
                    dm.set_shown(false);
                }
                if let Some(menu_act) = act {
                    match menu_act {
                        DockMenuAction::OpenOrFocus(idx) => {
                            if let Some(item) = self.dock_state.items.get(idx).cloned() {
                                match item.kind {
                                    DockItemKind::Spotlight => self.toggle_spotlight(),
                                    DockItemKind::Settings => self.show_settings_window(),
                                    DockItemKind::PinnedApp { exe_path } => {
                                        if let Some(hwnd) = item.running_hwnd {
                                            Win32Shell::focus_or_toggle_window(hwnd);
                                        } else {
                                            let _ = self
                                                .state
                                                .platform
                                                .open_path(Path::new(&exe_path));
                                        }
                                    }
                                    DockItemKind::RunningApp { hwnd, .. } => {
                                        Win32Shell::focus_or_toggle_window(hwnd);
                                    }
                                }
                            }
                        }
                        DockMenuAction::CloseRunning(hwnd) => {
                            Win32Shell::close_external_window(hwnd);
                        }
                        DockMenuAction::RevealPath(path) => {
                            let _ = self
                                .state
                                .platform
                                .reveal_in_file_manager(Path::new(&path));
                        }
                        DockMenuAction::RemoveFromDock(idx) => {
                            if let Some(item) = self.dock_state.items.get(idx).cloned() {
                                match item.kind {
                                    DockItemKind::Spotlight => {
                                        self.state.settings.show_dock_spotlight = false;
                                    }
                                    DockItemKind::Settings => {
                                        self.state.settings.show_dock_settings = false;
                                    }
                                    DockItemKind::PinnedApp { exe_path } => {
                                        let key = exe_path.to_ascii_lowercase();
                                        if !self.state.settings.hidden_pinned_apps.contains(&key) {
                                            self.state.settings.hidden_pinned_apps.push(key);
                                        }
                                    }
                                    DockItemKind::RunningApp { .. } => {}
                                }
                                save_settings(&self.state.settings);
                                let hwnds = self.all_zly_hwnds();
                                let running = Win32Shell::list_running_apps(&hwnds);
                                self.dock_state
                                    .sync_running_apps(&running, &self.state.settings);
                                self.sync_dock_window_bounds();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                if let Some(dm) = &mut self.dock_menu {
                    dm.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(dm)) = (&self.gpu_core, &mut self.dock_menu) {
                    if dm.handle_resize(core, new_size) {
                        self.dock_menu_dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(dm)) = (&mut self.gpu_core, &mut self.dock_menu) {
                    let sf = dm.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(dm.pos_phys, dm.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.dock_menu_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        &mut dm.scene,
                    );
                    dm.render_and_present(core);
                    self.dock_menu_dirty = false;
                }
            }
            _ => {}
        }
    }

    /// Immediately renders and presents the Dock swapchain without waiting for low-priority `WM_PAINT`.
    pub(crate) fn present_dock_now(&mut self) {
        if let (Some(core), Some(dk)) = (&mut self.gpu_core, &mut self.dock)
            && dk.visible
        {
            let t0 = Instant::now();
            let sf = dk.window.scale_factor() as f32;
            let metrics = Win32Shell::primary_monitor_metrics();
            let norm = Self::win_rect_norm_for(dk.pos_phys, dk.size_phys, metrics);
            let t = self.state.start_time.elapsed().as_secs_f32();
            self.dock_state.build_scene(
                &core.renderer,
                &mut self.state.icon_loader,
                sf,
                &self.state.settings,
                norm,
                core.dcomp_supported,
                t,
                &mut dk.scene,
            );
            dk.render_and_present(core);
            self.dock_dirty = false;
            if crate::diag::is_enabled() {
                let dt_ms = t0.elapsed().as_secs_f64() * 1000.0;
                crate::diag::log(
                    "DOCK_PRESENT",
                    &format!(
                        "render={dt_ms:.2}ms dk_pos={:?} dk_sz={:?} w_log={:.1} h_log={:.1} gap={} pill={:?} h_act={} h_mix={:.3} rgn={:?}",
                        dk.pos_phys,
                        dk.size_phys,
                        self.dock_state.width_log,
                        self.dock_state.height_log,
                        self.state.settings.dock_bottom_gap,
                        self.dock_state.pill_rect_log,
                        self.dock_state.app_harmony_active,
                        self.dock_state.app_harmony_mix,
                        self.dock_hit_region
                    ),
                );
            }
        }
    }

    pub(crate) fn handle_dock_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(dk) = &self.dock {
                    let sf = dk.window.scale_factor() as f32;
                    let lx = position.x as f32 / sf;
                    let ly = position.y as f32 / sf;
                    self.dock_state.cursor_log = [lx, ly];
                    self.dock_state.hovered = true;
                    if self.dock_state.is_pressing_or_dragging() {
                        self.dock_state.update_drag(lx, &self.state.settings);
                    }
                    self.dock_dirty = true;
                    dk.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                // Hover leave is driven cleanly by live OS cursor bounds in `about_to_wait`
                // so dynamic `WS_EX_TRANSPARENT` toggling never causes hover flicker!
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let [lx, ly] = self.dock_state.cursor_log;
                if let Some(idx) = self.dock_state.hit_test(lx, ly) {
                    if matches!(
                        self.dock_state.items.get(idx).map(|i| &i.kind),
                        Some(DockItemKind::Settings)
                    ) {
                        let anchor = self
                            .dock
                            .as_ref()
                            .map(|dk| {
                                let sf = dk.window.scale_factor() as f32;
                                dk.pos_phys[0] as f32 / sf + self.dock_state.icon_center_x(idx)
                            })
                            .unwrap_or(100.0);
                        self.toggle_power_menu(anchor);
                    } else {
                        self.open_dock_context_menu(idx);
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(dm) = &mut self.dock_menu {
                    dm.set_shown(false);
                }
                let [lx, ly] = self.dock_state.cursor_log;
                if let Some(idx) = self.dock_state.hit_test(lx, ly)
                    && idx < self.dock_state.items.len()
                {
                    // 2B Phase 1: Instant tactile press-down squish + arm drag-to-reorder origin!
                    self.dock_state.begin_press(idx, lx, ly);
                    self.dock_dirty = true;
                    self.present_dock_now();
                    self.last_dock_frame = Instant::now();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                // If user dragged to reorder Dock icons, finalize & persist without launching!
                let (was_drag, order_changed) =
                    self.dock_state.finish_drag(&mut self.state.settings);
                if was_drag {
                    if order_changed {
                        save_settings(&self.state.settings);
                    }
                    self.dock_dirty = true;
                    self.present_dock_now();
                    self.last_dock_frame = Instant::now();
                    return;
                }
                let Some(pressed_idx) = self.dock_state.release_press() else {
                    return;
                };
                let [lx, ly] = self.dock_state.cursor_log;
                // Real macOS Dock drag-off cancel: releasing outside the pressed icon cancels launch cleanly!
                if self.dock_state.hit_test(lx, ly) != Some(pressed_idx) {
                    self.dock_dirty = true;
                    self.present_dock_now();
                    self.last_dock_frame = Instant::now();
                    return;
                }
                if let Some(item) = self.dock_state.items.get(pressed_idx).cloned() {
                    // 2B Phase 2: Spring upward IMMEDIATELY and present Frame 0 BEFORE any OS call!
                    match &item.kind {
                        DockItemKind::PinnedApp { .. } if item.running_hwnd.is_none() => {
                            self.dock_state.trigger_launch_bounce(pressed_idx);
                        }
                        DockItemKind::PinnedApp { .. } | DockItemKind::RunningApp { .. } => {
                            let is_active = item.running_hwnd.is_some_and(|h| {
                                Win32Shell::is_window_active_for_toggle(
                                    h,
                                    self.last_external_fg_hwnd,
                                )
                            });
                            if !is_active {
                                self.dock_state.trigger_focus_bounce(pressed_idx);
                            }
                        }
                        DockItemKind::Spotlight | DockItemKind::Settings => {
                            self.dock_state.trigger_focus_bounce(pressed_idx);
                        }
                    }
                    self.dock_dirty = true;
                    self.present_dock_now();
                    self.last_dock_frame = Instant::now();

                    // Dispatch OS action AFTER Frame 0 is already presented (and spawn ShellExecuteW async!)
                    if crate::diag::is_enabled() {
                        crate::diag::log(
                            "DOCK_CLICK_RELEASE",
                            &format!(
                                "idx={pressed_idx} label={} hwnd={:?} last_ext_fg={} h_act={} h_mix={:.3}",
                                item.label,
                                item.running_hwnd,
                                self.last_external_fg_hwnd,
                                self.dock_state.app_harmony_active,
                                self.dock_state.app_harmony_mix
                            ),
                        );
                    }
                    match item.kind {
                        DockItemKind::Spotlight => self.toggle_spotlight(),
                        DockItemKind::Settings => self.toggle_settings_window(),
                        DockItemKind::PinnedApp { exe_path } => {
                            if let Some(hwnd) = item.running_hwnd {
                                if Win32Shell::is_window_active_for_toggle(
                                    hwnd,
                                    self.last_external_fg_hwnd,
                                ) {
                                    self.trigger_external_genie_minimize(hwnd, Some(pressed_idx));
                                } else {
                                    Win32Shell::restore_and_focus_window(hwnd);
                                    self.last_external_fg_hwnd = hwnd;
                                    self.last_external_fg_was_iconic = false;
                                }
                            } else {
                                // Non-blocking launch: eliminates 200-600ms ShellExecuteW UI-thread freeze!
                                std::thread::spawn(move || {
                                    Win32Platform::init_com_thread();
                                    let _ = Win32Platform.open_path(Path::new(&exe_path));
                                });
                            }
                        }
                        DockItemKind::RunningApp { hwnd, .. } => {
                            if Win32Shell::is_window_active_for_toggle(
                                hwnd,
                                self.last_external_fg_hwnd,
                            ) {
                                self.trigger_external_genie_minimize(hwnd, Some(pressed_idx));
                            } else {
                                Win32Shell::restore_and_focus_window(hwnd);
                                self.last_external_fg_hwnd = hwnd;
                                self.last_external_fg_was_iconic = false;
                            }
                        }
                    }
                }
            }
            WindowEvent::Moved(pos) => {
                // Ignore minimized/offscreen Win32 sentinel coordinates (`-32000, -32000`)
                // so `Win+D` or OS minimize never triggers a tight `SetWindowPos` spin loop.
                if pos.x <= -10000 || pos.y <= -10000 {
                    return;
                }
                if crate::diag::is_enabled() {
                    crate::diag::log(
                        "DOCK_WM_MOVED",
                        &format!("reported=({},{}) tracked={:?}", pos.x, pos.y, self.dock.as_ref().map(|d| d.pos_phys)),
                    );
                }
                // Windows shifts top-level windows upward when `ABE_BOTTOM` AppBar reserves
                // the bottom work area — immediately snap Dock right back to monitor bottom!
                let metrics = Win32Shell::primary_monitor_metrics();
                if let Some(dk) = &mut self.dock {
                    let want_x =
                        metrics.mon_x + ((metrics.mon_w as i32 - dk.size_phys[0] as i32) / 2);
                    let want_y = if self.state.settings.hide_native_taskbar {
                        metrics.mon_y + metrics.mon_h as i32 - dk.size_phys[1] as i32
                    } else {
                        metrics.work_y + metrics.work_h as i32 - dk.size_phys[1] as i32
                    };
                    if pos.x != want_x || pos.y != want_y {
                        dk.window
                            .set_outer_position(PhysicalPosition::new(want_x, want_y));
                        dk.pos_phys = [want_x, want_y];
                    }
                }
            }
            WindowEvent::Resized(new_size) => {
                if crate::diag::is_enabled() {
                    crate::diag::log(
                        "DOCK_WM_RESIZED",
                        &format!(
                            "reported={}x{} tracked={:?} w_log_before={:.1} pill={:?}",
                            new_size.width,
                            new_size.height,
                            self.dock.as_ref().map(|d| d.size_phys),
                            self.dock_state.width_log,
                            self.dock_state.pill_rect_log
                        ),
                    );
                }
                if let (Some(core), Some(dk)) = (&self.gpu_core, &mut self.dock) {
                    if dk.handle_resize(core, new_size) {
                        let sf = dk.window.scale_factor() as f32;
                        self.dock_state.width_log = new_size.width as f32 / sf;
                        self.dock_state.height_log = new_size.height as f32 / sf;
                        self.dock_dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.sync_dock_window_bounds();
            }
            WindowEvent::RedrawRequested => {
                self.present_dock_now();
            }
            _ => {}
        }
    }

}
