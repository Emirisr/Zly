//! Event-loop tick scheduler: global hooks, telemetry polling, springs, and backdrop sync.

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
use winit::event_loop::{ActiveEventLoop, ControlFlow};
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
    CapturedNotification, GlobalChordEngine, HotkeyActionId, KeyChord, MonitorMetrics,
    ScreenRecorder, Win32Extras, Win32Platform, Win32Shell, WindowSnapMode, local_ipv4_address,
    pick_color_under_cursor, sample_system_disk,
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
    pub(crate) fn handle_user_event(&mut self, event_loop: &ActiveEventLoop, event: ZlyUserEvent) {
        if self.is_quitting || event_loop.exiting() {
            return;
        }
        match event {
            ZlyUserEvent::ChordAction(act) => match act {
                HotkeyActionId::ToggleSpotlight => self.toggle_spotlight(),
                HotkeyActionId::OpenSettings => self.toggle_settings_window(),
                HotkeyActionId::ToggleSwitcher => self.toggle_switcher(),
                HotkeyActionId::EmergencyQuit => self.quit_shell(event_loop),
                HotkeyActionId::ToggleSystemMonitor => self.toggle_health_popover(),
                HotkeyActionId::OpenTaskManager => Win32Extras::open_task_manager(),
                HotkeyActionId::ToggleFpsPopover | HotkeyActionId::ToggleFpsHud => {
                    self.toggle_fps_popover()
                }
                HotkeyActionId::ResetFpsStats => {
                    self.fps_monitor.reset_stats();
                    self.fps_pop_dirty = true;
                }
                HotkeyActionId::ToggleNetworkPopover => self.toggle_network_popover(),
                HotkeyActionId::CopyLocalIp => {
                    let ip = local_ipv4_address();
                    let _ = Win32Platform::copy_text_to_clipboard(&ip);
                    self.push_zly_notification(CapturedNotification::local(
                        "Zly Network",
                        format!("Copied Local IP: {ip}"),
                        "LAN IPv4 address copied to clipboard.",
                        None,
                        None,
                    ));
                }
                HotkeyActionId::ToggleAudioPopover => self.toggle_audio_popover(),
                HotkeyActionId::MediaPlayPause => Win32Extras::send_media_key(1),
                HotkeyActionId::MediaNextTrack => Win32Extras::send_media_key(2),
                HotkeyActionId::MediaPrevTrack => Win32Extras::send_media_key(0),
                HotkeyActionId::MediaSeekBack => {
                    GlobalChordEngine::send_media_seek(false, self.state.settings.media_seek_seconds)
                }
                HotkeyActionId::MediaSeekForward => {
                    GlobalChordEngine::send_media_seek(true, self.state.settings.media_seek_seconds)
                }
                HotkeyActionId::VolumeUp => self.adjust_volume_step(1),
                HotkeyActionId::VolumeDown => self.adjust_volume_step(-1),
                HotkeyActionId::VolumeMute => {
                    let m = Win32Shell::toggle_master_mute();
                    self.topbar_state.volume_muted = m;
                    self.audio_pop_state.master_muted = m;
                    self.mark_all_dirty();
                }
                HotkeyActionId::TakeScreenshot => self.take_screenshot_action(),
                HotkeyActionId::ToggleScreenRecord => self.toggle_screen_recorder(),
                HotkeyActionId::OpenRecordingsFolder => ScreenRecorder::open_recordings_folder(),
                HotkeyActionId::ToggleClipboardHistory => self.toggle_clipboard_popover(),
                HotkeyActionId::PickScreenColor => self.begin_color_picker(false),
                HotkeyActionId::ToggleFocusTimer => self.toggle_focus_timer(),
                HotkeyActionId::ToggleKeepAwake => self.toggle_keep_awake(),
                HotkeyActionId::ToggleDoNotDisturb => {
                    self.notif_state.do_not_disturb = !self.notif_state.do_not_disturb;
                    self.mark_all_dirty();
                }
                HotkeyActionId::CloseActiveTab => GlobalChordEngine::send_close_active_tab(),
                HotkeyActionId::CloseActiveWindow => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::close_external_window(self.last_external_fg_hwnd);
                    }
                }
                HotkeyActionId::MinimizeAllWindows => {
                    let hwnds = self.all_zly_hwnds();
                    Win32Shell::minimize_all_user_windows(&hwnds);
                }
                HotkeyActionId::SnapWindowLeft => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::snap_window(self.last_external_fg_hwnd, WindowSnapMode::LeftHalf, 0);
                    }
                }
                HotkeyActionId::SnapWindowRight => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::snap_window(self.last_external_fg_hwnd, WindowSnapMode::RightHalf, 0);
                    }
                }
                HotkeyActionId::SnapWindowMax => {
                    if self.last_external_fg_hwnd != 0 {
                        Win32Shell::snap_window(self.last_external_fg_hwnd, WindowSnapMode::Maximize, 0);
                    }
                }
                HotkeyActionId::LaunchAppSlot(idx) => self.launch_app_slot(idx as usize),
            },
            ZlyUserEvent::ChordPreview(chord) => {
                if self.settings_win_state.recording_hotkey.is_some() {
                    self.settings_win_state.recording_preview = Some(chord);
                    self.settings_win_dirty = true;
                    if let Some(sw) = &self.settings_win
                        && sw.visible
                    {
                        sw.window.request_redraw();
                    }
                }
            }
            ZlyUserEvent::ChordRecorded(chord) => {
                let Some(target_action) = self.settings_win_state.recording_hotkey.take() else {
                    return;
                };
                self.commit_recorded_hotkey(target_action, chord);
            }
            ZlyUserEvent::ExternalMinimizeStarted(hwnd_raw) => {
                self.trigger_global_minimize_genie(hwnd_raw);
            }
            ZlyUserEvent::DesktopRightClick(px, py) => {
                if self.state.settings.enable_desktop_context_menu && !self.game_yield_active {
                    self.open_desktop_context_menu(px, py);
                }
            }
            ZlyUserEvent::FilePicked { target, path } => {
                use crate::window_host::FilePickerTarget;
                let auto_label = path
                    .file_stem()
                    .or_else(|| path.file_name())
                    .map(|s| s.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Shortcut".to_owned());
                let path_str = path.to_string_lossy().into_owned();
                match target {
                    FilePickerTarget::DesktopMenuCustomItem => {
                        let scope = if path.is_dir() {
                            crate::storage::ContextMenuScope::EmptyDesktop
                        } else {
                            crate::storage::ContextMenuScope::Both
                        };
                        self.state.settings.desktop_menu.custom_items.push(
                            crate::storage::CustomContextMenuItem {
                                label: auto_label,
                                command: path_str,
                                args: String::new(),
                                scope,
                            },
                        );
                        crate::storage::save_desktop_menu_config(
                            &self.state.settings.desktop_menu,
                        );
                        self.mark_all_dirty();
                    }
                    FilePickerTarget::AddAppSlotFile | FilePickerTarget::AddAppSlotFolder => {
                        self.state.icon_loader.request_icon(&path_str);
                        self.app_slots.push(crate::storage::CustomAppSlot {
                            show_in_topbar: true,
                            label: auto_label,
                            command: path_str,
                            custom_icon: None,
                            icon_only: None,
                        });
                        save_app_slots(&self.app_slots);
                        self.topbar_state.app_slots = self.app_slots.clone();
                        self.settings_win_state.app_slots_scroll =
                            self.app_slots.len().saturating_sub(6);
                        self.mark_all_dirty();
                    }
                    FilePickerTarget::ReplaceAppSlotTarget(idx) => {
                        if let Some(sl) = self.app_slots.get_mut(idx) {
                            sl.command = path_str.clone();
                            sl.label = auto_label;
                            if let Some(key) = sl.effective_icon_key() {
                                self.state.icon_loader.invalidate_icon(&key);
                                self.state.icon_loader.request_icon(&key);
                            }
                            save_app_slots(&self.app_slots);
                            self.topbar_state.app_slots = self.app_slots.clone();
                            self.mark_all_dirty();
                        }
                    }
                    FilePickerTarget::PickAppSlotCustomLogo(idx) => {
                        if let Some(sl) = self.app_slots.get_mut(idx) {
                            self.state.icon_loader.invalidate_icon(&path_str);
                            self.state.icon_loader.request_icon(&path_str);
                            sl.custom_icon = Some(path_str);
                            save_app_slots(&self.app_slots);
                            self.topbar_state.app_slots = self.app_slots.clone();
                            self.mark_all_dirty();
                        }
                    }
                    FilePickerTarget::AddSpotlightPlace => {
                        self.state.add_place_folder(path);
                        if let Some(spot) = &self.spotlight
                            && spot.visible
                        {
                            spot.window.focus_window();
                            spot.window.request_redraw();
                        }
                    }
                }
            }
            ZlyUserEvent::CapturedNotification(captured) => {
                if !self.game_yield_active && self.state.settings.enable_zly_notifications {
                    self.push_zly_notification(captured);
                }
            }
            ZlyUserEvent::ExternalDrag(ev) => {
                use zly_win32::WindowDragEvent;
                if self.game_yield_active || !self.state.settings.enable_topbar_snap_zone {
                    return;
                }
                match ev {
                    WindowDragEvent::Started(hwnd) => {
                        let zly_hwnds = self.all_zly_hwnds();
                        if zly_hwnds.contains(&hwnd) {
                            return;
                        }
                        if !Win32Shell::is_chrome_eligible_window(hwnd, &zly_hwnds) {
                            return;
                        }
                        self.close_snap_assist();
                        let metrics = Win32Shell::primary_monitor_metrics();
                        let sf = self
                            .snap_overlay
                            .as_ref()
                            .map(|w| w.window.scale_factor() as f32)
                            .unwrap_or(1.0)
                            .max(1.0);
                        let mon_w_log = metrics.mon_w as f32 / sf;
                        let cx_log = Win32Platform::cursor_screen_pos()
                            .map(|(x, _)| (x - metrics.mon_x) as f32 / sf)
                            .unwrap_or(mon_w_log * 0.5);
                        self.snap_overlay_state.begin_drag(hwnd, cx_log, mon_w_log);
                        self.snap_overlay_dirty = true;
                    }
                    WindowDragEvent::Ended(hwnd) => {
                        if self.snap_overlay_state.active_drag_hwnd != 0
                            && (self.snap_overlay_state.active_drag_hwnd == hwnd || hwnd == 0)
                        {
                            let (drag_hwnd, chosen_zone) = self.snap_overlay_state.finish_drag();
                            if let Some(so) = &mut self.snap_overlay {
                                so.set_shown_no_activate(false);
                            }
                            if self.topbar_state.snap_drop_active {
                                self.topbar_state.snap_drop_active = false;
                                self.topbar_dirty = true;
                                if let Some(tb) = &self.topbar {
                                    tb.window.request_redraw();
                                }
                            }
                            if let Some(zone) = chosen_zone {
                                Win32Shell::snap_window(drag_hwnd, zone, 0);
                                if let Some(companion) = zone.companion_zone() {
                                    self.open_snap_assist(companion, drag_hwnd);
                                }
                                self.recheck_dock_harmony_now(None);
                            }
                        }
                    }
                }
            }
            ZlyUserEvent::Touchpad(gesture) => {
                use zly_win32::TouchpadGesture;
                if self.game_yield_active || !self.state.settings.enable_touchpad_gestures {
                    return;
                }
                match gesture {
                    TouchpadGesture::SwipeUp(_) => {
                        Win32Shell::dismiss_native_task_view();
                        self.toggle_switcher();
                    }
                    TouchpadGesture::SwipeDown(_) => {
                        if self.switcher.as_ref().is_some_and(|w| w.visible) {
                            self.close_switcher();
                        } else {
                            let hwnds = self.all_zly_hwnds();
                            Win32Shell::minimize_all_user_windows(&hwnds);
                        }
                    }
                    TouchpadGesture::SwipeLeft(_) | TouchpadGesture::SwipeRight(_) => {
                        let hwnds = self.all_zly_hwnds();
                        let apps = Win32Shell::list_running_apps(&hwnds);
                        if apps.len() >= 2 {
                            let cur_idx = apps
                                .iter()
                                .position(|a| a.hwnd == self.last_external_fg_hwnd || a.is_focused)
                                .unwrap_or(0);
                            let delta: isize = match gesture {
                                TouchpadGesture::SwipeRight(_) => 1,
                                _ => -1,
                            };
                            let next_idx =
                                ((cur_idx as isize + delta).rem_euclid(apps.len() as isize)) as usize;
                            Win32Shell::restore_and_focus_window(apps[next_idx].hwnd);
                        }
                    }
                }
            }
        }
    }

    /// 1A: Event-driven immediate Adaptive App Harmony check (ZERO 450ms poll wait!).
    /// Called immediately on foreground window change (app close/switch) and minimize start.
    pub(crate) fn recheck_dock_harmony_now(&mut self, exclude_extra_hwnd: Option<isize>) {
        if !self.state.settings.show_dock || !self.state.settings.dock_app_harmony {
            return;
        }
        let mut hwnds = self.all_zly_hwnds();
        if let Some(extra) = exclude_extra_hwnd
            && extra != 0
        {
            hwnds.push(extra);
        }
        let spans = Win32Shell::bottom_app_harmony_spans(&hwnds);
        let any_max = !spans.is_empty();
        self.state.backdrop_worker.update_harmony_spans(spans);
        let toggled = self.dock_state.set_app_harmony_active(any_max);
        if toggled {
            if crate::diag::is_enabled() {
                crate::diag::log(
                    "HARMONY_TOGGLE",
                    &format!(
                        "any_max={any_max} exclude={exclude_extra_hwnd:?} h_mix={:.3} dk_sz={:?} dk_pos={:?}",
                        self.dock_state.app_harmony_mix,
                        self.dock.as_ref().map(|d| d.size_phys),
                        self.dock.as_ref().map(|d| d.pos_phys)
                    ),
                );
            }
            // 1A: Dock window is permanently full monitor width — zero resize/reconfigure needed!
            self.dock_hit_region = None;
            self.dock_dirty = true;
            if let Some(dk) = &self.dock
                && dk.visible
            {
                dk.window.request_redraw();
            }
            self.sync_backdrop_exclude_rects();
        }
    }

    pub(crate) fn handle_about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Hard shutdown barrier: winit 0.30 dispatches one final `about_to_wait` after
        // `event_loop.exit()` — NEVER let the 65ms taskbar-hide guard, toast suppressor,
        // or DWM styler re-hide the just-restored Windows Taskbar!
        if self.is_quitting || event_loop.exiting() {
            return;
        }
        // 0.0 Non-blocking quiescence-verified Desktop Icon Restore pass:
        //     Polls Explorer every 85ms (up to 1200ms) until 3 consecutive 0-drift checks confirm
        //     Explorer has truly finished reflowing desktop icons (never relies on a blind sleep!).
        if let Some(pending) = &mut self.pending_icon_restore {
            let now = Instant::now();
            if now >= pending.next_check {
                let restored = Win32Shell::restore_desktop_icon_layout(&pending.snapshot);
                if restored > 0 {
                    pending.stable_streak = 0;
                    pending.next_check = now + Duration::from_millis(85);
                    if crate::diag::is_enabled() {
                        crate::diag::log(
                            "ICON_RESTORE_QUIESCE",
                            &format!("restored={restored} streak=0"),
                        );
                    }
                } else {
                    pending.stable_streak += 1;
                    pending.next_check = now + Duration::from_millis(85);
                }
                if pending.stable_streak >= 3 || now >= pending.deadline {
                    let streak = pending.stable_streak;
                    self.pending_icon_restore = None;
                    if crate::diag::is_enabled() {
                        crate::diag::log(
                            "ICON_RESTORE_SETTLED",
                            &format!("stable_streak={streak}"),
                        );
                        crate::diag::log_desktop_checkpoint("AFTER_SETTLED_ICON_RESTORE");
                    }
                }
            }
        }
        // Safety release guard: if user dragged a Dock slider outside Settings and released mouse outside
        if self.settings_win_state.dragging_slider.is_some() && !Win32Platform::is_left_mouse_down()
        {
            self.settings_win_state.dragging_slider = None;
            self.settings_saver.flush_now(&self.state.settings);
            if self.pending_work_area_sync {
                self.pending_work_area_sync = false;
                self.sync_desktop_work_area();
            }
        }

        // 0. Fast 65ms Anti-Peek Guard: prevents Windows auto-hide taskbar from EVER popping up
        //    when moving cursor to bottom-right or bottom edge of the monitor!
        if self.state.settings.hide_native_taskbar
            && !self.game_yield_active
            && self.last_taskbar_guard.elapsed() >= Duration::from_millis(65)
        {
            self.last_taskbar_guard = Instant::now();
            Win32Shell::enforce_native_taskbar_hidden();
        }

        // 0b. Instant (~20ns) Foreground Focus Tracker:
        //     - Remembers `last_external_fg_hwnd` so clicking an open app in the Dock reliably minimizes it!
        //     - Applies themed DWM border ONLY to genuine captioned user apps (never XAML popups/toasts!).
        if !self.game_yield_active {
            let fg = Win32Shell::foreground_hwnd_raw();
            if fg != self.last_fg_hwnd {
                self.last_fg_hwnd = fg;
                if fg == 0 {
                    self.recheck_dock_harmony_now(None);
                } else {
                    let hwnds = self.all_zly_hwnds();
                    if !hwnds.contains(&fg) {
                        self.last_external_fg_hwnd = fg;
                        self.last_external_fg_was_iconic = Win32Shell::is_window_minimized(fg);
                        if !self.last_external_fg_was_iconic
                            && let Some(r) = Win32Shell::window_extended_frame_bounds(fg)
                        {
                            self.last_window_rects.insert(fg, r);
                        }
                        if self.state.settings.style_external_windows {
                            let pal = self.state.settings.palette();
                            Win32Shell::apply_dwm_style_to_hwnd(fg, pal.surface, pal.border);
                        }
                        self.recheck_dock_harmony_now(None);
                    }
                }
            }

            // 0b2. Universal 125Hz `IsIconic` Minimize Detector (works 100% even when
            //      `SPI_SETANIMATION` is disabled and Windows skips `EVENT_SYSTEM_MINIMIZESTART`!):
            //      Catches `-` button, `Win+Down`, `Win+D`, and Electron/Chrome minimizes in <8ms!
            if self.state.settings.enable_genie_animation
                && self.last_external_fg_hwnd != 0
                && self.active_genie.is_none()
            {
                let target = self.last_external_fg_hwnd;
                let now_iconic = Win32Shell::is_window_minimized(target);
                if now_iconic && !self.last_external_fg_was_iconic {
                    self.last_external_fg_was_iconic = true;
                    self.trigger_global_minimize_genie(target);
                } else if !now_iconic {
                    self.last_external_fg_was_iconic = false;
                    if let Some(r) = Win32Shell::window_extended_frame_bounds(target) {
                        self.last_window_rects.insert(target, r);
                    }
                }
            }
        }

        // 0c. Live OS Cursor Dock Hover & Hardware Kernel `SetWindowRgn` Click/Drag-Through:
        //     - Directly tracks OS cursor (`GetCursorPos`) so hover magnification works 100% reliably
        //       even when another app has focus!
        //     - Restricts the Dock HWND's Win32 hit-test region (`SetWindowRgn(..., FALSE)`) strictly
        //       to the visible Dock pill when idle (and `[0,0,0,0]` during external drags!), so EVERY
        //       single transparent pixel above/beside the Dock literally DOES NOT EXIST to Windows
        //       `win32k` — clicks on Save buttons, app bottom bars, and Desktop->App file drops pass
        //       100.000% straight through with ZERO interference!
        if !self.game_yield_active
            && let Some(dk) = &self.dock
            && dk.visible
            && let Some((cx, cy)) = Win32Platform::cursor_screen_pos()
        {
            let sf = dk.window.scale_factor() as f32;
            let lx = (cx - dk.pos_phys[0]) as f32 / sf;
            let ly = (cy - dk.pos_phys[1]) as f32 / sf;
            let left_down = Win32Platform::is_left_mouse_down();
            let on_dock = self.dock_state.is_cursor_over_visible_dock(lx, ly);

            let is_dock_dragging = self.dock_state.is_dragging();
            if !left_down {
                self.external_drag_lock = false;
                if is_dock_dragging {
                    // User released mouse button outside Dock window while reordering -> finalize cleanly!
                    let (_, order_changed) = self.dock_state.finish_drag(&mut self.state.settings);
                    if order_changed {
                        save_settings(&self.state.settings);
                    }
                    self.dock_dirty = true;
                } else if !on_dock && self.dock_state.pressed_idx.take().is_some() {
                    // Only clear `pressed_idx` if the user dragged OFF the Dock and released outside
                    // (never while `on_dock`, where `WindowEvent::MouseInput::Released` is in flight!).
                    self.dock_dirty = true;
                }
            } else if self.dock_state.is_pressing_or_dragging() {
                // Keep horizontal drag-to-reorder alive even if cursor drifts vertically outside pill!
                self.external_drag_lock = false;
                if self.dock_state.update_drag(lx, &self.state.settings) {
                    self.dock_dirty = true;
                }
            } else if !on_dock && !self.dock_state.hovered {
                // User pressed mouse button OUTSIDE Dock (e.g. dragging a file from Desktop to Antigravity)
                // -> collapse Dock hit region to 0x0 until mouse button is released!
                self.external_drag_lock = true;
            }

            if (on_dock || self.dock_state.is_dragging()) && !self.external_drag_lock {
                let moved = (lx - self.dock_state.cursor_log[0]).abs() > 0.25
                    || (ly - self.dock_state.cursor_log[1]).abs() > 0.25;
                self.dock_state.cursor_log = [lx, ly];
                if !self.dock_state.hovered || moved {
                    self.dock_state.hovered = true;
                    self.dock_dirty = true;
                }
            } else if self.dock_state.hovered {
                self.dock_state.hovered = false;
                self.dock_dirty = true;
            }

            // Compute desired kernel hit-test region (ONLY updates `SetWindowRgn` when it changes!).
            // CRITICAL: NEVER set `[0, 0, 0, 0]` during `external_drag_lock` because `SetWindowRgn`
            // also clips visuals — keeping `idle_hit_region_phys` keeps the Dock 100% visible while
            // every single pixel above/beside the pill remains 100% click-through & drag-through!
            let scales_active = self.dock_state.is_dragging()
                || self.dock_state.scales.iter().any(|&v| v > 0.002)
                || self.dock_state.bounce_timers.iter().any(|&v| v > 0.001)
                || self.dock_state.press_depths.iter().any(|&v| v > 0.003)
                || self.dock_state.press_pops.iter().any(|&v| v > 0.001)
                || self.dock_state.visual_offset_x.iter().any(|&v| v.abs() > 0.12)
                || self.dock_state.is_presence_animating()
                || self.dock_state.preview_timer > 0.001;
            let desired_rgn: Option<([i32; 4], i32)> = if !self.external_drag_lock
                && (self.dock_state.hovered || scales_active)
            {
                None
            } else {
                Some(self.dock_state.idle_hit_region_phys(sf, &self.state.settings))
            };
            if self.dock_hit_region != Some(desired_rgn) {
                if crate::diag::is_enabled() {
                    crate::diag::log(
                        "DOCK_RGN_SET",
                        &format!(
                            "desired={desired_rgn:?} hovered={} scales_active={scales_active} dk_pos={:?} dk_sz={:?} pill={:?}",
                            self.dock_state.hovered, dk.pos_phys, dk.size_phys, self.dock_state.pill_rect_log
                        ),
                    );
                }
                Win32Shell::set_window_round_hit_region(dk.hwnd_raw, desired_rgn);
                self.dock_hit_region = Some(desired_rgn);
            }
        }

        // 0e. N1 Asynchronous Notification Engine:
        //     WPN database watching, SQLite JOINs, and native toast suppression all run 100% on
        //     `AsyncWpnWatcher`'s dedicated `ReadDirectoryChangesW` background thread ->
        //     0.00ms main UI thread I/O, 0.00% idle CPU, zero slider drag stalls!
        if self.settings_win_state.dragging_slider.is_some()
            && !Win32Platform::is_left_mouse_down()
        {
            self.settings_win_state.dragging_slider = None;
            self.settings_saver.flush_now(&self.state.settings);
            if self.pending_work_area_sync {
                self.pending_work_area_sync = false;
                self.sync_desktop_work_area();
            }
        }

        // Pure read-only bombardment benchmark driver (`--bench-notifs N`)
        if self.bench_notifs_target > 0 {
            let now_tick = Instant::now();
            let gap_ms = (now_tick - self.bench_last_loop_tick).as_secs_f64() * 1000.0;
            self.bench_last_loop_tick = now_tick;
            if self.bench_started_at.is_none() {
                if self.state.start_time.elapsed() >= Duration::from_millis(900) {
                    self.bench_started_at = Some(now_tick);
                    self.bench_last_push = now_tick - Duration::from_secs(1);
                    self.bench_max_loop_gap_ms = 0.0;
                    crate::diag::log_desktop_checkpoint("BENCH_BEFORE");
                    if let Some(sw) = &self.settings_win {
                        Win32Shell::restore_and_focus_window(sw.hwnd_raw);
                        sw.window.focus_window();
                        crate::diag::log(
                            "BENCH_START",
                            &format!(
                                "target={} settings_hwnd={} fg_now={}",
                                self.bench_notifs_target,
                                sw.hwnd_raw,
                                Win32Shell::foreground_hwnd_raw()
                            ),
                        );
                    }
                }
            } else if let Some(t_start) = self.bench_started_at {
                if gap_ms > self.bench_max_loop_gap_ms {
                    self.bench_max_loop_gap_ms = gap_ms;
                }
                if self.bench_notifs_sent < self.bench_notifs_target
                    && self.bench_last_push.elapsed() >= Duration::from_millis(120)
                {
                    self.bench_notifs_sent += 1;
                    self.bench_last_push = Instant::now();
                    let n = self.bench_notifs_sent;
                    self.push_zly_notification(CapturedNotification::local(
                        if n % 2 == 0 {
                            "WhatsApp"
                        } else {
                            "Snipping Tool"
                        },
                        format!("Bombardment Message #{n}"),
                        format!("Stress test burst payload #{n} — measuring main UI stall & focus."),
                        None,
                        None,
                    ));
                } else if self.bench_notifs_sent >= self.bench_notifs_target
                    && t_start.elapsed() >= Duration::from_millis((self.bench_notifs_target as u64) * 120 + 1800)
                {
                    crate::diag::log(
                        "BENCH_SUMMARY",
                        &format!(
                            "sent={} elapsed_ms={:.1} max_loop_gap_ms={:.2} rgn_calls={} swapchain_resizes={} focus_steals={} final_fg={}",
                            self.bench_notifs_sent,
                            t_start.elapsed().as_secs_f64() * 1000.0,
                            self.bench_max_loop_gap_ms,
                            self.bench_rgn_calls,
                            self.bench_swapchain_resizes,
                            self.bench_focus_steals,
                            Win32Shell::foreground_hwnd_raw()
                        ),
                    );
                    crate::diag::log_desktop_checkpoint("BENCH_AFTER");
                    self.bench_notifs_target = 0;
                    self.quit_shell(event_loop);
                    return;
                }
            }
        }
        // 0f. Live Hardware, FPS, Ping, Recorder & Focus Timer Telemetry Sampler
        let poll_ms = self.state.settings.telemetry_poll_ms.clamp(500, 2000) as u64;
        if !self.game_yield_active && self.last_health_poll.elapsed() >= Duration::from_millis(poll_ms) {
            self.last_health_poll = Instant::now();
            let m = self.health_sampler.sample();
            let gpu = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
            let fps = self.fps_monitor.latest();
            let ping = self.ping_monitor.latest();
            let rec_on = self.recorder.is_recording();
            let rec_secs = self.recorder.elapsed_secs();

            self.topbar_state.health = m;
            self.topbar_state.gpu = gpu.clone();
            self.topbar_state.fps = fps.clone();
            self.topbar_state.ping = ping.clone();
            self.topbar_state.recording_active = rec_on;
            self.topbar_state.recording_secs = rec_secs;

            self.health_pop_state.metrics = m;
            self.health_pop_state.gpu = gpu.clone();
            self.health_pop_state.disk = sample_system_disk();

            self.fps_pop_state.fps = fps;
            self.fps_pop_state.health = m;
            self.fps_pop_state.gpu = gpu;
            self.fps_pop_state.ping = ping.clone();

            self.net_pop_state.ping = ping;
            self.net_pop_state.net_down_kbps = m.net_down_kbps;
            self.net_pop_state.net_up_kbps = m.net_up_kbps;

            if self.state.settings.show_topbar_health
                || self.state.settings.show_topbar_fps
                || self.state.settings.show_topbar_net
                || self.state.settings.show_topbar_net_speed
                || self.state.settings.clock_show_seconds
                || rec_on
            {
                self.topbar_dirty = true;
            }
            if self.health_pop.as_ref().is_some_and(|w| w.visible) {
                self.health_pop_dirty = true;
            }
            if self.fps_pop.as_ref().is_some_and(|w| w.visible) {
                self.fps_pop_dirty = true;
            }
            if self.net_pop.as_ref().is_some_and(|w| w.visible) {
                self.net_pop_dirty = true;
            }
        }
        // 0f2. Pure Ring-3 Clipboard History watcher (350ms lightweight sequence-number check!)
        if self.last_clip_poll.elapsed() >= Duration::from_millis(350) {
            self.last_clip_poll = Instant::now();
            if self.clipboard_history.poll() && self.clip_pop.as_ref().is_some_and(|w| w.visible) {
                self.clip_pop_dirty = true;
            }
        }
        // 0f3. Focus / Pomodoro Timer 1-second tick
        if self.focus_running && self.last_focus_tick.elapsed() >= Duration::from_secs(1) {
            self.last_focus_tick = Instant::now();
            if self.focus_remaining_secs > 0 {
                self.focus_remaining_secs -= 1;
            }
            self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
            self.topbar_dirty = true;
            if self.focus_remaining_secs == 0 {
                self.focus_running = false;
                self.topbar_state.focus_running = false;
                self.push_zly_notification(CapturedNotification::local(
                    "Focus Timer",
                    "Focus Session Complete!",
                    format!(
                        "{} minutes finished. Time for a short break.",
                        self.state.settings.focus_timer_minutes
                    ),
                    None,
                    None,
                ));
            }
        }
        // 0f4. Interactive Drag-to-Pick & Click-to-Pick Live Eyedropper Color Picker
        if self.color_picking_active {
            if let Some(col) = pick_color_under_cursor() {
                let rgb = [col.r, col.g, col.b];
                if self.topbar_state.live_picked_rgb != Some(rgb) {
                    self.topbar_state.live_picked_rgb = Some(rgb);
                    self.topbar_dirty = true;
                }
            }
            let left_down = Win32Platform::is_left_mouse_down();
            let pos = Win32Platform::cursor_screen_pos().unwrap_or((0, 0));
            let moved_far = (pos.0 - self.color_picker_start_pos[0]).abs() > 14
                || (pos.1 - self.color_picker_start_pos[1]).abs() > 14;
            if self.color_picker_drag_started {
                if !left_down {
                    if moved_far {
                        // Dragged away from Top Bar & released -> pick THAT exact pixel!
                        self.finish_color_picker(true);
                    } else {
                        // Simple click on Top Bar icon -> stay armed so next click anywhere picks!
                        self.color_picker_drag_started = false;
                        self.color_picker_was_down = false;
                    }
                }
            } else if left_down && !self.color_picker_was_down {
                // Armed click-to-pick -> user clicked their target pixel!
                self.finish_color_picker(true);
            } else {
                self.color_picker_was_down = left_down;
            }
        }
        // 0g. 144Hz Smooth Drag for Standalone Zly Settings Window
        if let Some((ox, oy)) = self.settings_win_state.dragging_window_offset {
            if !Win32Platform::is_left_mouse_down() {
                self.settings_win_state.dragging_window_offset = None;
            } else if let Some((cx, cy)) = Win32Platform::cursor_screen_pos()
                && let Some(sw) = &mut self.settings_win
            {
                let nx = cx - ox;
                let ny = cy - oy;
                if nx != sw.pos_phys[0] || ny != sw.pos_phys[1] {
                    sw.window.set_outer_position(PhysicalPosition::new(nx, ny));
                    sw.pos_phys = [nx, ny];
                    self.settings_win_dirty = true;
                    sw.window.request_redraw();
                }
            }
        }
        // 0d. Synchronize floating macOS Traffic-Light window controls onto the active external app!
        self.sync_window_chrome();

        // 1. Non-modal 144Hz/240Hz custom Spotlight drag -> 0.00ms Liquid Glass tracking!
        if let Some((ox, oy)) = self.state.dragging_window_offset {
            if !Win32Platform::is_left_mouse_down() {
                self.state.dragging_window_offset = None;
            } else if let Some((cx, cy)) = Win32Platform::cursor_screen_pos() {
                let nx = cx - ox;
                let ny = cy - oy;
                if nx != self.state.win_pos_phys[0] || ny != self.state.win_pos_phys[1] {
                    self.state.win_pos_phys = [nx, ny];
                    if let Some(spot) = &mut self.spotlight {
                        spot.window.set_outer_position(PhysicalPosition::new(nx, ny));
                        spot.pos_phys = [nx, ny];
                        self.state.update_monitor_bounds(&spot.window);
                        self.state.sync_backdrop_worker();
                        spot.window.request_redraw();
                    }
                    self.state.dirty = true;
                }
            }
        }

        // 2. Refresh Spotlight index count if background scanner finished
        let count = self
            .state
            .table
            .lock()
            .map(|g| g.len())
            .unwrap_or(self.last_indexed_count);
        if count != self.last_indexed_count {
            self.last_indexed_count = count;
            if matches!(self.state.mode, ViewMode::Spotlight | ViewMode::Apps) {
                self.state.refresh_items();
            }
        }

        // 3. Periodic lightweight OS Shell sync (~450ms) — paused during active window drags or
        //    minimize/open animations so window motion stays locked at silky 60-240Hz with ZERO stutter!
        let busy_animating = self.state.dragging_window_offset.is_some()
            || self.state.dragging_settings_slider.is_some()
            || self.settings_win_state.dragging_window_offset.is_some()
            || self.settings_win_state.dragging_slider.is_some()
            || self.state.pending_op != PendingWindowOp::None
            || self.active_genie.is_some();
        if !busy_animating && self.last_shell_poll.elapsed() >= Duration::from_millis(450) {
            self.last_shell_poll = Instant::now();
            // Hot-detect monitor resolution / display scale changes (1080p <-> 1440p <-> 1600p <-> 4K)
            let mon = Win32Shell::primary_monitor_metrics();
            if [mon.mon_x, mon.mon_y] != self.state.mon_pos_phys
                || [mon.mon_w, mon.mon_h] != self.state.mon_size_phys
            {
                self.state.mon_pos_phys = [mon.mon_x, mon.mon_y];
                self.state.mon_size_phys = [mon.mon_w, mon.mon_h];
                self.state.sync_backdrop_worker();
                if let (Some(core), Some(tb)) = (&self.gpu_core, &mut self.topbar) {
                    let sf = (tb.window.scale_factor() as f32).max(1.0);
                    let tb_h = (TOPBAR_H_LOGICAL * sf).round().max(26.0) as u32;
                    let _ = tb.window.request_inner_size(PhysicalSize::new(mon.mon_w, tb_h));
                    tb.handle_resize(core, PhysicalSize::new(mon.mon_w, tb_h));
                    tb.window.set_outer_position(PhysicalPosition::new(mon.mon_x, mon.mon_y));
                    tb.pos_phys = [mon.mon_x, mon.mon_y];
                    if self.state.settings.show_topbar {
                        Win32Shell::register_top_appbar(tb.hwnd_raw, mon.mon_x, mon.mon_y, mon.mon_w, tb_h);
                    }
                    self.topbar_state.width_log = mon.mon_w as f32 / sf;
                    self.topbar_dirty = true;
                }
                if let (Some(core), Some(go)) = (&self.gpu_core, &mut self.genie_overlay) {
                    Win32Shell::set_overlay_bounds(go.hwnd_raw, mon.mon_x, mon.mon_y, mon.mon_w, mon.mon_h);
                    go.handle_resize(core, PhysicalSize::new(mon.mon_w, mon.mon_h));
                    go.pos_phys = [mon.mon_x, mon.mon_y];
                }
                self.sync_dock_window_bounds();
                self.bottom_appbar_reserve = 0;
                self.sync_desktop_work_area();
                self.reposition_dock();
                self.dock_hit_region = None;
            }
            let hwnds = self.all_zly_hwnds();

            let fs_game = Win32Shell::is_external_fullscreen_3d(&hwnds);
            if fs_game != self.game_yield_active {
                self.game_yield_active = fs_game;
                self.wpn_watcher
                    .set_enabled(!self.game_yield_active && self.state.settings.enable_zly_notifications);
                self.sync_shell_visibility();
            }

            if !self.game_yield_active {
                let fg_name = Win32Shell::foreground_app_name(&hwnds);
                let sys_st = Win32Shell::system_status();
                let (vol, muted) = Win32Shell::get_master_volume();
                let vol_pct = (vol * 100.0).round() as u8;
                if fg_name != self.topbar_state.active_app
                    || sys_st != self.topbar_state.status
                    || vol_pct != self.topbar_state.volume_pct
                    || muted != self.topbar_state.volume_muted
                {
                    let now_sec = self.state.start_time.elapsed().as_secs_f32();
                    self.topbar_state.set_active_app(fg_name, now_sec);
                    self.topbar_state.status = sys_st;
                    self.topbar_state.volume_pct = vol_pct;
                    self.topbar_state.volume_muted = muted;
                    self.topbar_dirty = true;
                }

                let running = Win32Shell::list_running_apps(&hwnds);
                for app in &running {
                    if !app.is_minimized
                        && let Some(r) = Win32Shell::window_extended_frame_bounds(app.hwnd)
                    {
                        self.last_window_rects.insert(app.hwnd, r);
                    }
                }
                if self.state.settings.show_dock && !self.dock_state.is_dragging() {
                    let fg_now = Win32Shell::foreground_hwnd_raw();
                    self.dock_state.settings_running = self
                        .settings_win
                        .as_ref()
                        .filter(|sw| sw.visible)
                        .map(|sw| (sw.hwnd_raw, fg_now == sw.hwnd_raw));
                    let prev_len = self.dock_state.items.len();
                    self.dock_state
                        .sync_running_apps(&running, &self.state.settings);
                    let spans = if self.state.settings.dock_app_harmony {
                        Win32Shell::bottom_app_harmony_spans(&hwnds)
                    } else {
                        Vec::new()
                    };
                    let any_max = !spans.is_empty();
                    self.state.backdrop_worker.update_harmony_spans(spans);
                    let harmony_toggled = self.dock_state.set_app_harmony_active(any_max);
                    if self.dock_state.items.len() != prev_len || harmony_toggled {
                        self.dock_hit_region = None;
                        self.sync_backdrop_exclude_rects();
                    }
                    self.dock_dirty = true;
                }

                // Continuously ensure Windows 11 Toast Notifications / XAML popups keep `DWMWA_COLOR_NONE`
                // so zero stray gray outer rectangle ever appears around newly spawned notifications!

                if self.state.settings.style_external_windows {
                    let pal = self.state.settings.palette();
                    Win32Shell::apply_macos_dwm_style_to_apps(&hwnds, pal.surface, pal.border);
                }
            }
        }

        // 4. Pump newly extracted icons + live full-monitor backdrop ONCE into the shared `GlassRenderer`!
        //    Paused during active Quartz Genie so the GPU queue stays 100% dedicated to 144Hz Genie!
        let mut uploaded_icons = false;
        let mut uploaded_backdrop = false;
        if self.active_genie.is_none()
            && let Some(core) = &mut self.gpu_core
        {
            uploaded_icons = self.state.pump_icons(&mut core.renderer, &core.queue);
            if uploaded_icons {
                self.dock_dirty = true;
                self.topbar_dirty = true;
                self.settings_win_dirty = true;
                self.switcher_dirty = true;
                self.audio_pop_dirty = true;
                self.notif_dirty = true;
            }

            let need_backdrop_capture = self.state.settings.any_live_glass()
                || self.state.settings.dock_app_harmony
                || self.state.settings.enable_genie_animation;
            let any_glass_visible = need_backdrop_capture
                && (self.spotlight.as_ref().is_some_and(|w| w.visible && !self.state.is_minimized)
                    || self.topbar.as_ref().is_some_and(|w| w.visible)
                    || self.dock.as_ref().is_some_and(|w| w.visible)
                    || self.dock_menu.as_ref().is_some_and(|w| w.visible)
                    || self.cc.as_ref().is_some_and(|w| w.visible)
                    || self.switcher.as_ref().is_some_and(|w| w.visible)
                    || self.desktop_menu.as_ref().is_some_and(|w| w.visible)
                    || self.settings_win.as_ref().is_some_and(|w| w.visible)
                    || self.net_pop.as_ref().is_some_and(|w| w.visible)
                    || self.audio_pop.as_ref().is_some_and(|w| w.visible)
                    || self.health_pop.as_ref().is_some_and(|w| w.visible)
                    || self.power_menu.as_ref().is_some_and(|w| w.visible)
                    || self.fps_pop.as_ref().is_some_and(|w| w.visible)
                    || self.clip_pop.as_ref().is_some_and(|w| w.visible));

            if any_glass_visible
                && let Some(frame) = self.state.backdrop_worker.take_latest()
            {
                self.dock_state.set_app_harmony_color(frame.bottom_app_rgb);
                self.dock_state
                    .set_app_harmony_segments(frame.bottom_span_colors);
                core.renderer.upload_backdrop_and_blur(
                    &core.device,
                    &core.queue,
                    frame.width,
                    frame.height,
                    &frame.rgba,
                );
                // Keep a 2-slot pre-minimize frame ring (`prev_monitor_frame` ~45ms older than
                // `last_monitor_frame`) so global `-` minimize NEVER captures already-hidden desktop!
                if self.active_genie.is_none() {
                    self.prev_monitor_frame = self.last_monitor_frame.take();
                    self.last_monitor_frame = Some((frame.width, frame.height, frame.rgba));
                }
                self.mark_all_dirty();
                uploaded_backdrop = true;
            }
        }

        // 5. Advance spring physics (Spotlight + Dock Gaussian magnification wave)
        let spot_visible = self.spotlight.as_ref().is_some_and(|w| w.visible);
        let springs_active = if spot_visible {
            self.state.tick_springs()
        } else {
            false
        };

        let now = Instant::now();
        let dock_dt = (now - self.last_dock_frame).as_secs_f32().clamp(0.0, 0.05);
        self.last_dock_frame = now;
        let was_harmony_shelf = self.state.settings.dock_app_harmony
            && (self.dock_state.app_harmony_active || self.dock_state.app_harmony_mix > 0.01);
        let dock_animating = if self.dock.as_ref().is_some_and(|w| w.visible) {
            self.dock_state.tick_animation(dock_dt, &self.state.settings)
        } else {
            false
        };
        let now_harmony_shelf = self.state.settings.dock_app_harmony
            && (self.dock_state.app_harmony_active || self.dock_state.app_harmony_mix > 0.01);
        let harmony_just_finished = was_harmony_shelf && !now_harmony_shelf;
        if harmony_just_finished {
            if crate::diag::is_enabled() {
                crate::diag::log(
                    "HARMONY_FADEOUT_DONE",
                    &format!(
                        "genie_active={} dk_sz={:?} dk_pos={:?} pill={:?}",
                        self.active_genie.is_some(),
                        self.dock.as_ref().map(|d| d.size_phys),
                        self.dock.as_ref().map(|d| d.pos_phys),
                        self.dock_state.pill_rect_log
                    ),
                );
            }
            // 1A: Dock window stays full width (zero resize/clip!), just tighten click-through HRGN!
            self.dock_hit_region = None;
            self.sync_backdrop_exclude_rects();
        }
        if dock_animating {
            self.dock_dirty = true;
        }
        let cc_animating = if self.cc.as_ref().is_some_and(|w| w.visible) {
            let a1 = self.cc_scale.step(dock_dt);
            let a2 = self.cc_opacity.step(dock_dt);
            if a1 || a2 {
                self.cc_dirty = true;
                true
            } else {
                false
            }
        } else {
            false
        };
        let desktop_menu_animating = if self.desktop_menu.as_ref().is_some_and(|w| w.visible) {
            let a1 = self.desktop_menu_scale.step(dock_dt);
            let a2 = self.desktop_menu_opacity.step(dock_dt);
            if a1 || a2 {
                self.desktop_menu_dirty = true;
                true
            } else {
                false
            }
        } else {
            false
        };

        let notif_animating = if self.notif.as_ref().is_some_and(|w| w.visible) {
            let changed = self.notif_state.tick(dock_dt);
            if !self.notif_state.should_be_visible() {
                if let Some(nw) = &mut self.notif {
                    Win32Shell::set_overlay_no_activate(nw.hwnd_raw, true);
                    nw.set_shown_no_activate(false);
                }
                self.notif_hit_region = None;
                false
            } else {
                if changed {
                    self.sync_notif_hit_region();
                    self.notif_dirty = true;
                }
                changed
            }
        } else {
            false
        };

        // 5a. Live 144Hz Liquid TopBar Morph Snap Bar & Ghost Preview while dragging an external window!
        let mut snap_overlay_animating = false;
        if self.snap_overlay_state.active_drag_hwnd != 0 {
            if !Win32Platform::is_left_mouse_down() {
                // Safety fallback if `EVENT_SYSTEM_MOVESIZEEND` was missed (e.g. target app hung/closed)
                let (drag_hwnd, chosen_zone) = self.snap_overlay_state.finish_drag();
                if let Some(so) = &mut self.snap_overlay {
                    so.set_shown_no_activate(false);
                }
                if self.topbar_state.snap_drop_active {
                    self.topbar_state.snap_drop_active = false;
                    self.topbar_dirty = true;
                    if let Some(tb) = &self.topbar {
                        tb.window.request_redraw();
                    }
                }
                if let Some(zone) = chosen_zone {
                    Win32Shell::snap_window(drag_hwnd, zone, 0);
                    if let Some(companion) = zone.companion_zone() {
                        self.open_snap_assist(companion, drag_hwnd);
                    }
                    self.recheck_dock_harmony_now(None);
                }
            } else if let Some((cx, cy)) = Win32Platform::cursor_screen_pos() {
                let metrics = Win32Shell::primary_monitor_metrics();
                let sf = self
                    .snap_overlay
                    .as_ref()
                    .map(|w| w.window.scale_factor() as f32)
                    .unwrap_or(1.0)
                    .max(1.0);
                let mon_w_log = metrics.mon_w as f32 / sf;
                let lx = (cx - metrics.mon_x) as f32 / sf;
                let ly = (cy - metrics.mon_y) as f32 / sf;
                let changed = self
                    .snap_overlay_state
                    .update_cursor(lx, ly, mon_w_log, metrics, sf);
                let stepped = self.snap_overlay_state.tick(dock_dt);
                let want_vis = self.snap_overlay_state.should_be_visible();
                // Sync exact physical TopBar height so droplet top edge starts on the EXACT pixel
                // right below TopBar at every DPI scaling (0px gap, 0px overlap)!
                if let Some(tb) = &self.topbar {
                    self.snap_overlay_state.topbar_h_log = tb.size_phys[1] as f32 / sf;
                }
                // Toggle TopBar hairline SYNCHRONOUSLY ONCE on open / ONCE on close (never starved
                // by `WM_PAINT` during modal drag, and ZERO TopBar redraws during horizontal glide!).
                if self.topbar_state.snap_drop_active != want_vis {
                    self.topbar_state.snap_drop_active = want_vis;
                    if let (Some(core), Some(tb)) = (&mut self.gpu_core, &mut self.topbar)
                        && tb.visible
                    {
                        let tb_sf = tb.window.scale_factor() as f32;
                        let tb_norm = Self::win_rect_norm_for(tb.pos_phys, tb.size_phys, metrics);
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.topbar_state.build_scene(
                            &core.renderer,
                            &mut self.state.icon_loader,
                            tb_sf,
                            &self.state.settings,
                            tb_norm,
                            core.dcomp_supported,
                            t,
                            &mut tb.scene,
                        );
                        tb.render_and_present(core);
                        self.topbar_dirty = false;
                    }
                }
                if let (Some(core), Some(so)) = (&mut self.gpu_core, &mut self.snap_overlay) {
                    if want_vis != so.visible {
                        so.set_shown_no_activate(want_vis);
                    }
                    // Present SnapOverlay DIRECTLY locked 1:1 to DX12 Fifo VSync (just like 144Hz
                    // Quartz Genie!) so Windows' modal drag loop NEVER starves `WM_PAINT`!
                    if want_vis && (changed || stepped || self.snap_overlay_dirty) {
                        let mon_h_log = so.size_phys[1] as f32 / sf;
                        let t = self.state.start_time.elapsed().as_secs_f32();
                        self.snap_overlay_state.build_scene(
                            mon_w_log,
                            mon_h_log,
                            sf,
                            &self.state.settings,
                            core.dcomp_supported,
                            t,
                            &mut so.scene,
                        );
                        so.render_and_present(core);
                        self.snap_overlay_dirty = false;
                    }
                }
                snap_overlay_animating = true;
            }
        }

        // 5b. Advance & PRESENT live 20x40 curved Pour-Into-Dock Quartz Genie DIRECTLY here!
        //     NEVER rely on low-priority Win32 `WM_PAINT` (`request_redraw()`), which gets starved
        //     by `ControlFlow::Poll` and Dock hover redraws and causes mid-air frame freezes!
        //     Direct `go.render_and_present(core)` locks 1:1 to DX12 Fifo VSync -> silky 144Hz!
        let mut genie_animating = false;
        if let Some(g) = &mut self.active_genie {
            g.progress += dock_dt * 2.55; // ~390ms authentic curved macOS Quartz Genie pour into Dock!
            if g.progress >= 1.0 {
                if crate::diag::is_enabled() {
                    crate::diag::log("GENIE_END", &format!("final_dt={:.2}ms", dock_dt * 1000.0));
                }
                self.active_genie = None;
                if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
                    // Clear swapchain to 100% transparent BEFORE hiding so the next Genie
                    // NEVER briefly flashes a stale frame from this window!
                    go.scene.genie_sprite = None;
                    go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
                    go.render_and_present(core);
                    go.set_shown(false);
                }
            } else {
                genie_animating = true;
                let progress = g.progress;
                let win_rect = g.win_rect_phys;
                let target_dock_x_norm = g.target_dock_x_norm;
                if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
                    let sf = go.window.scale_factor() as f32;
                    go.scene.quads.clear();
                    go.scene.icon_sprites.clear();
                    go.scene.preview_sprite = None;
                    go.scene.texts.clear();
                    go.scene.caret = None;
                    go.scene.scale_factor = sf;
                    go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
                    let opacity = (1.0 - progress * progress * 0.22).clamp(0.0, 1.0);
                    go.scene.win_anim = [1.0, opacity, progress, target_dock_x_norm];
                    go.scene.genie_sprite = Some(UiSprite {
                        rect: win_rect,
                        uv_rect: [0.0, 0.0, 1.0, 1.0],
                        clip_rect: FULL_CLIP,
                        params: [10.0 * sf, 1.0, 1.0, 0.0],
                    });
                    go.render_and_present(core);
                    if crate::diag::is_enabled() {
                        crate::diag::log(
                            "GENIE_FRAME",
                            &format!(
                                "prog={progress:.3} dt={:.2}ms dock_dirty={} h_act={} h_mix={:.3} harm_done={harmony_just_finished}",
                                dock_dt * 1000.0,
                                self.dock_dirty,
                                self.dock_state.app_harmony_active,
                                self.dock_state.app_harmony_mix
                            ),
                        );
                    }
                }
            }
        }
        // While Genie is actively pouring, also smoothly present Dock if Adaptive Harmony is fading
        // out (1A: ~150ms smooth dissolve right alongside Genie instead of freezing 400-520ms!).
        if genie_animating {
            if self.dock_dirty
                && (harmony_just_finished
                    || (!self.dock_state.app_harmony_active && self.dock_state.app_harmony_mix > 0.001))
            {
                self.present_dock_now();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }

        // 6. Execute pending Spotlight Genie Minimize / Smooth Close
        match self.state.pending_op {
            PendingWindowOp::Minimize if self.state.win_genie.value >= 0.90 => {
                self.state.pending_op = PendingWindowOp::None;
                self.state.is_minimized = false;
                self.state.win_genie.snap_to(0.0);
                if let Some(spot) = &mut self.spotlight {
                    spot.set_shown(false);
                }
                self.state.sync_backdrop_worker();
                self.sync_backdrop_exclude_rects();
            }
            PendingWindowOp::Close if self.state.win_opacity.value <= 0.06 => {
                self.dismiss_spotlight(event_loop);
                return;
            }
            _ => {}
        }

        // 7. Request redraws ONLY for dirty visible windows
        if (self.state.dirty || springs_active || uploaded_icons)
            && let Some(spot) = &self.spotlight
            && spot.visible
        {
            spot.window.request_redraw();
        }
        if self.topbar_dirty
            && let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
        if self.dock_dirty
            && let Some(dk) = &self.dock
            && dk.visible
        {
            dk.window.request_redraw();
        }
        if self.dock_menu_dirty
            && let Some(dm) = &self.dock_menu
            && dm.visible
        {
            dm.window.request_redraw();
        }
        if self.cc_dirty
            && let Some(cc) = &self.cc
            && cc.visible
        {
            cc.window.request_redraw();
        }
        if self.switcher_dirty
            && let Some(sw) = &self.switcher
            && sw.visible
        {
            sw.window.request_redraw();
        }
        if self.desktop_menu_dirty
            && let Some(dm) = &self.desktop_menu
            && dm.visible
        {
            dm.window.request_redraw();
        }
        if self.win_chrome_dirty
            && let Some(wc) = &self.win_chrome
            && wc.visible
        {
            wc.window.request_redraw();
        }
        if self.notif_dirty
            && let Some(nw) = &self.notif
            && nw.visible
        {
            nw.window.request_redraw();
        }
        // Step springs & request redraws for new standalone Settings & dedicated Top Bar popovers
        let mut extra_anim = false;
        if self.settings_win.as_ref().is_some_and(|w| w.visible) {
            if self.settings_win_scale.step(dock_dt) | self.settings_win_opacity.step(dock_dt) {
                self.settings_win_dirty = true;
                extra_anim = true;
            }
            if self.settings_win_dirty
                && let Some(w) = &self.settings_win
            {
                w.window.request_redraw();
            }
        }
        if self.net_pop.as_ref().is_some_and(|w| w.visible) {
            if self.net_pop_scale.step(dock_dt) | self.net_pop_opacity.step(dock_dt) {
                self.net_pop_dirty = true;
                extra_anim = true;
            }
            if self.net_pop_dirty
                && let Some(w) = &self.net_pop
            {
                w.window.request_redraw();
            }
        }
        if self.audio_pop.as_ref().is_some_and(|w| w.visible) {
            if self.audio_pop_scale.step(dock_dt) | self.audio_pop_opacity.step(dock_dt) {
                self.audio_pop_dirty = true;
                extra_anim = true;
            }
            if self.audio_pop_dirty
                && let Some(w) = &self.audio_pop
            {
                w.window.request_redraw();
            }
        }
        if self.health_pop.as_ref().is_some_and(|w| w.visible) {
            if self.health_pop_scale.step(dock_dt) | self.health_pop_opacity.step(dock_dt) {
                self.health_pop_dirty = true;
                extra_anim = true;
            }
            if self.health_pop_dirty
                && let Some(w) = &self.health_pop
            {
                w.window.request_redraw();
            }
        }
        if self.power_menu.as_ref().is_some_and(|w| w.visible) {
            if self.power_menu_scale.step(dock_dt) | self.power_menu_opacity.step(dock_dt) {
                self.power_menu_dirty = true;
                extra_anim = true;
            }
            if self.power_menu_dirty
                && let Some(w) = &self.power_menu
            {
                w.window.request_redraw();
            }
        }
        if self.fps_pop.as_ref().is_some_and(|w| w.visible) {
            if self.fps_pop_scale.step(dock_dt) | self.fps_pop_opacity.step(dock_dt) {
                self.fps_pop_dirty = true;
                extra_anim = true;
            }
            if self.fps_pop_dirty
                && let Some(w) = &self.fps_pop
            {
                w.window.request_redraw();
            }
        }
        if self.clip_pop.as_ref().is_some_and(|w| w.visible) {
            if self.clip_pop_scale.step(dock_dt) | self.clip_pop_opacity.step(dock_dt) {
                self.clip_pop_dirty = true;
                extra_anim = true;
            }
            if self.clip_pop_dirty
                && let Some(w) = &self.clip_pop
            {
                w.window.request_redraw();
            }
        }
        if self.overflow_pop.as_ref().is_some_and(|w| w.visible) {
            if self.overflow_pop_scale.step(dock_dt) | self.overflow_pop_opacity.step(dock_dt) {
                self.overflow_pop_dirty = true;
                extra_anim = true;
            }
            if uploaded_icons {
                self.overflow_pop_dirty = true;
            }
            if self.overflow_pop_dirty
                && let Some(w) = &self.overflow_pop
            {
                w.window.request_redraw();
            }
        }
        if self.snap_assist.as_ref().is_some_and(|w| w.visible) {
            if self.snap_assist_scale.step(dock_dt) | self.snap_assist_opacity.step(dock_dt) {
                self.snap_assist_dirty = true;
                extra_anim = true;
            }
            if uploaded_icons {
                self.snap_assist_dirty = true;
            }
            if self.snap_assist_dirty
                && let Some(w) = &self.snap_assist
            {
                w.window.request_redraw();
            }
        }
        let now_sec_tb = self.state.start_time.elapsed().as_secs_f32();
        if self.topbar.as_ref().is_some_and(|w| w.visible)
            && self.topbar_state.is_animating(now_sec_tb)
        {
            self.topbar_dirty = true;
            extra_anim = true;
            if let Some(tb) = &self.topbar {
                tb.window.request_redraw();
            }
        }
        let live_glass_running = self.state.settings.any_live_glass()
            && (spot_visible
                || self.topbar.as_ref().is_some_and(|w| w.visible)
                || self.dock.as_ref().is_some_and(|w| w.visible)
                || self.dock_menu.as_ref().is_some_and(|w| w.visible)
                || self.cc.as_ref().is_some_and(|w| w.visible)
                || self.switcher.as_ref().is_some_and(|w| w.visible)
                || self.desktop_menu.as_ref().is_some_and(|w| w.visible)
                || self.notif.as_ref().is_some_and(|w| w.visible)
                || self.settings_win.as_ref().is_some_and(|w| w.visible)
                || self.net_pop.as_ref().is_some_and(|w| w.visible)
                || self.audio_pop.as_ref().is_some_and(|w| w.visible)
                || self.health_pop.as_ref().is_some_and(|w| w.visible)
                || self.power_menu.as_ref().is_some_and(|w| w.visible)
                || self.fps_pop.as_ref().is_some_and(|w| w.visible)
                || self.clip_pop.as_ref().is_some_and(|w| w.visible)
                || self.overflow_pop.as_ref().is_some_and(|w| w.visible));
        let is_dragging = self.state.dragging_window_offset.is_some()
            || self.state.dragging_settings_slider.is_some()
            || self.cc_state.dragging_slider.is_some()
            || self.settings_win_state.dragging_slider.is_some()
            || self.settings_win_state.dragging_window_offset.is_some()
            || self.audio_pop_state.dragging.is_some();

        self.settings_saver.flush_if_due(&self.state.settings);

        if springs_active
            || dock_animating
            || self.dock_state.hovered
            || cc_animating
            || desktop_menu_animating
            || notif_animating
            || snap_overlay_animating
            || genie_animating
            || extra_anim
            || self.color_picking_active
            || uploaded_icons
            || is_dragging
        {
            event_loop.set_control_flow(ControlFlow::Poll);
        } else if self.dock.as_ref().is_some_and(|w| w.visible) {
            // Crisp 4ms (240Hz-ready) low-overhead OS cursor check so hovering onto Dock has 0ms lag
            // on 60Hz, 75Hz, 144Hz, 165Hz, and 240Hz+ monitors alike!
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(4),
            ));
        } else if live_glass_running || uploaded_backdrop {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(30),
            ));
        } else if self.state.settings.hide_native_taskbar {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(65),
            ));
        } else if self.shell_mode_active() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(450),
            ));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

}
