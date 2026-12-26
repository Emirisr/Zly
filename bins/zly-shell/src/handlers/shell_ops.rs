//! ZlyApp shell lifecycle, overlay toggles, AppBar work area, and taskbar policy.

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
    CapturedNotification, HotkeyActionId, KeyChord, MonitorMetrics, Win32Extras, Win32Platform,
    Win32Shell, WindowSnapMode, local_ipv4_address, pick_color_under_cursor, sample_system_disk,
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
    ActiveExternalGenie, SharedGpuCore, WindowSlot, WindowSurface, ZlyUserEvent, align_up_4,
    create_window_surface, extract_hwnd, keycode_to_win32_vk, select_surface_format,
};
use crate::ZlyApp;

impl ZlyApp {
    pub(crate) fn shell_mode_active(&self) -> bool {
        self.state.settings.show_topbar || self.state.settings.show_dock
    }

    pub(crate) fn all_zly_hwnds(&self) -> Vec<isize> {
        let mut out = Vec::with_capacity(16);
        for opt in [
            &self.spotlight,
            &self.topbar,
            &self.dock,
            &self.dock_menu,
            &self.cc,
            &self.switcher,
            &self.desktop_menu,
            &self.win_chrome,
            &self.genie_overlay,
            &self.notif,
            &self.settings_win,
            &self.net_pop,
            &self.audio_pop,
            &self.health_pop,
            &self.power_menu,
            &self.fps_pop,
            &self.clip_pop,
            &self.overflow_pop,
            &self.snap_overlay,
            &self.snap_assist,
        ] {
            if let Some(w) = opt {
                out.push(w.hwnd_raw);
            }
        }
        out
    }

    pub(crate) fn mark_all_dirty(&mut self) {
        self.state.dirty = true;
        self.topbar_dirty = true;
        self.dock_dirty = true;
        self.dock_menu_dirty = true;
        self.cc_dirty = true;
        self.switcher_dirty = true;
        self.desktop_menu_dirty = true;
        self.win_chrome_dirty = true;
        self.notif_dirty = true;
        self.settings_win_dirty = true;
        self.net_pop_dirty = true;
        self.audio_pop_dirty = true;
        self.health_pop_dirty = true;
        self.power_menu_dirty = true;
        self.fps_pop_dirty = true;
        self.clip_pop_dirty = true;
        self.overflow_pop_dirty = true;
        self.snap_overlay_dirty = true;
        self.snap_assist_dirty = true;
        for opt in [
            &self.spotlight,
            &self.topbar,
            &self.dock,
            &self.dock_menu,
            &self.cc,
            &self.switcher,
            &self.desktop_menu,
            &self.notif,
            &self.settings_win,
            &self.net_pop,
            &self.audio_pop,
            &self.health_pop,
            &self.power_menu,
            &self.fps_pop,
            &self.clip_pop,
            &self.overflow_pop,
            &self.snap_overlay,
            &self.snap_assist,
        ] {
            if let Some(w) = opt
                && w.visible
            {
                w.window.request_redraw();
            }
        }
    }

    /// Applies ONE universal Theme Color instantaneously across EVERY Zly window, Top Bar, Dock,
    /// Popovers, Notifications, Context Menus, AND external captioned Windows apps!
    pub(crate) fn apply_unified_theme(&mut self, theme: SurfaceTheme) {
        self.state.settings.surface_theme = theme;
        self.state.settings.dock_theme = theme;
        save_settings(&self.state.settings);
        if self.state.settings.style_external_windows {
            let hwnds = self.all_zly_hwnds();
            let pal = self.state.settings.palette();
            Win32Shell::apply_macos_dwm_style_to_apps(&hwnds, pal.surface, pal.border);
        }
        self.mark_all_dirty();
    }

    pub(crate) fn close_all_top_popovers(&mut self) {
        if let Some(w) = &mut self.cc {
            w.set_shown(false);
        }
        self.cc_state.dragging_slider = None;
        if let Some(w) = &mut self.net_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.audio_pop {
            w.set_shown(false);
        }
        self.audio_pop_state.dragging = None;
        if let Some(w) = &mut self.health_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.power_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.fps_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.clip_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.overflow_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.snap_assist {
            w.set_shown(false);
        }
        self.snap_assist_thumbs.clear();
        if self.topbar_state.overflow_open {
            self.topbar_state.overflow_open = false;
            self.topbar_dirty = true;
        }
        if self.notif_state.drawer_open {
            self.notif_state.close_drawer();
            if let Some(nw) = &mut self.notif {
                Win32Shell::set_overlay_no_activate(nw.hwnd_raw, true);
                if !self.notif_state.should_be_visible() {
                    nw.set_shown_no_activate(false);
                }
            }
            self.sync_notif_hit_region();
        }
    }

    pub(crate) fn show_settings_window(&mut self) {
        self.close_all_top_popovers();
        self.settings_win_state.sync_os_flags(
            Win32Shell::is_recycle_bin_hidden(),
            Win32Shell::is_launch_at_startup_enabled(),
        );
        let was_visible = self.settings_win.as_ref().is_some_and(|w| w.visible);
        if !was_visible {
            self.settings_win_scale.snap_to(0.95);
            self.settings_win_scale.set_target(1.0);
            self.settings_win_opacity.snap_to(0.0);
            self.settings_win_opacity.set_target(1.0);
        }
        self.settings_win_dirty = true;
        if let Some(sw) = &mut self.settings_win {
            sw.set_shown(true);
            Win32Shell::restore_and_focus_window(sw.hwnd_raw);
            sw.window.focus_window();
            sw.window.request_redraw();
            self.dock_state.settings_running = Some((sw.hwnd_raw, true));
        }
        self.sync_settings_dock_presence();
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn toggle_settings_window(&mut self) {
        let vis = self.settings_win.as_ref().is_some_and(|w| w.visible);
        let sw_hwnd = self.settings_win.as_ref().map(|w| w.hwnd_raw).unwrap_or(0);
        if vis {
            // Z2: If Settings is open behind Chrome/another app, bring it to the foreground
            // instead of hiding it! Only close when it is already the active foreground window.
            let is_fg = Win32Shell::foreground_hwnd_raw() == sw_hwnd
                || self.last_fg_hwnd == sw_hwnd;
            if !is_fg {
                self.show_settings_window();
                return;
            }
            self.settings_win_state.recording_hotkey = None;
            self.chord_engine.set_recording(false);
            if let Some(sw) = &mut self.settings_win {
                sw.set_shown(false);
            }
            self.settings_win_state.dragging_slider = None;
            self.settings_win_state.dragging_window_offset = None;
            self.dock_state.settings_running = None;
            self.sync_settings_dock_presence();
            self.sync_backdrop_exclude_rects();
        } else {
            self.show_settings_window();
        }
    }

    /// Refreshes Dock running items immediately when Zly Settings opens/closes so the Dock
    /// triggers its smooth D1 enter/exit animation without waiting 450ms!
    pub(crate) fn sync_settings_dock_presence(&mut self) {
        if self.state.settings.show_dock && !self.dock_state.is_dragging() {
            let hwnds = self.all_zly_hwnds();
            let running = Win32Shell::list_running_apps(&hwnds);
            self.dock_state
                .sync_running_apps(&running, &self.state.settings);
            self.dock_dirty = true;
            if let Some(dk) = &self.dock
                && dk.visible
            {
                dk.window.request_redraw();
            }
        }
    }

    /// Dynamically sizes AND positions a Top Bar popover directly below the Top Bar,
    /// clamped safely inside live monitor dimensions for any resolution (1080p/1440p/1600p/4K)
    /// and any Windows DPI scale (100%–200%).
    pub(crate) fn sync_popover_bounds(
        core: &Option<SharedGpuCore>,
        surf: &mut Option<WindowSurface>,
        w_log: f32,
        h_log: f32,
        right_inset_log: Option<f32>,
    ) {
        if let (Some(core), Some(w)) = (core, surf) {
            let sf = (w.window.scale_factor() as f32).max(1.0);
            let metrics = Win32Shell::primary_monitor_metrics();
            let mon_w_log = metrics.mon_w as f32 / sf;
            let mon_h_log = metrics.mon_h as f32 / sf;
            let max_h_log = (mon_h_log - TOPBAR_H_LOGICAL - 18.0).max(120.0);
            let clamped_h = h_log.clamp(80.0, max_h_log);
            let clamped_w = w_log.min((mon_w_log - 16.0).max(180.0));

            let want_w = align_up_4((clamped_w * sf).round().max(120.0) as u32);
            let want_h = align_up_4((clamped_h * sf).round().max(80.0) as u32);
            if w.size_phys[0] != want_w || w.size_phys[1] != want_h {
                if let Some(actual) = w
                    .window
                    .request_inner_size(PhysicalSize::new(want_w, want_h))
                {
                    w.handle_resize(core, actual);
                } else {
                    w.handle_resize(core, PhysicalSize::new(want_w, want_h));
                }
            }
            if let Some(inset_r) = right_inset_log {
                let tb_h_phys = (TOPBAR_H_LOGICAL * sf).round() as i32;
                let gap_phys = (6.0 * sf).round() as i32;
                let pad_edge = (8.0 * sf).round() as i32;
                let raw_x = metrics.mon_x + metrics.mon_w as i32
                    - want_w as i32
                    - (inset_r * sf).round() as i32;
                let max_x = (metrics.mon_x + metrics.mon_w as i32 - want_w as i32 - pad_edge)
                    .max(metrics.mon_x + pad_edge);
                let px = raw_x.clamp(metrics.mon_x + pad_edge, max_x);
                let py = metrics.mon_y + tb_h_phys + gap_phys;
                if w.pos_phys != [px, py] {
                    w.window.set_outer_position(PhysicalPosition::new(px, py));
                    w.pos_phys = [px, py];
                }
            }
        }
    }

    pub(crate) fn toggle_network_popover(&mut self) {
        let was_open = self.net_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            self.net_pop_state.refresh();
            self.net_pop_state.ping = self.ping_monitor.latest();
            self.net_pop_state.net_down_kbps = self.topbar_state.health.net_down_kbps;
            self.net_pop_state.net_up_kbps = self.topbar_state.health.net_up_kbps;
            let want_h = self.net_pop_state.preferred_height_log(&self.state.settings);
            Self::sync_popover_bounds(&self.gpu_core, &mut self.net_pop, NET_W_LOGICAL, want_h, Some(120.0));
            self.net_pop_scale.snap_to(0.95);
            self.net_pop_scale.set_target(1.0);
            self.net_pop_opacity.snap_to(0.0);
            self.net_pop_opacity.set_target(1.0);
            self.net_pop_dirty = true;
            if let Some(np) = &mut self.net_pop {
                np.set_shown(true);
                np.window.focus_window();
                np.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn toggle_audio_popover(&mut self) {
        let was_open = self.audio_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            self.audio_pop_state.refresh();
            let want_h = self.audio_pop_state.preferred_height_log();
            Self::sync_popover_bounds(&self.gpu_core, &mut self.audio_pop, AUDIO_W_LOGICAL, want_h, Some(84.0));
            self.audio_pop_scale.snap_to(0.95);
            self.audio_pop_scale.set_target(1.0);
            self.audio_pop_opacity.snap_to(0.0);
            self.audio_pop_opacity.set_target(1.0);
            self.audio_pop_dirty = true;
            if let Some(ap) = &mut self.audio_pop {
                ap.set_shown(true);
                ap.window.focus_window();
                ap.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn toggle_health_popover(&mut self) {
        let was_open = self.health_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let m = self.health_sampler.sample();
            let gpu = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
            self.health_pop_state.metrics = m;
            self.health_pop_state.gpu = gpu.clone();
            self.health_pop_state.disk = sample_system_disk();
            self.topbar_state.health = m;
            self.topbar_state.gpu = gpu;
            let want_h = self.health_pop_state.preferred_height_log(&self.state.settings);
            Self::sync_popover_bounds(&self.gpu_core, &mut self.health_pop, HEALTH_W_LOGICAL, want_h, Some(210.0));
            self.health_pop_scale.snap_to(0.95);
            self.health_pop_scale.set_target(1.0);
            self.health_pop_opacity.snap_to(0.0);
            self.health_pop_opacity.set_target(1.0);
            self.health_pop_dirty = true;
            if let Some(hp) = &mut self.health_pop {
                hp.set_shown(true);
                hp.window.focus_window();
                hp.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn toggle_fps_popover(&mut self) {
        let was_open = self.fps_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            self.fps_pop_state.fps = self.fps_monitor.latest();
            self.fps_pop_state.health = self.topbar_state.health;
            self.fps_pop_state.gpu = self.topbar_state.gpu.clone();
            self.fps_pop_state.ping = self.ping_monitor.latest();
            let want_h = self.fps_pop_state.preferred_height_log(&self.state.settings);
            Self::sync_popover_bounds(&self.gpu_core, &mut self.fps_pop, FPS_W_LOGICAL, want_h, Some(260.0));
            self.fps_pop_scale.snap_to(0.95);
            self.fps_pop_scale.set_target(1.0);
            self.fps_pop_opacity.snap_to(0.0);
            self.fps_pop_opacity.set_target(1.0);
            self.fps_pop_dirty = true;
            if let Some(fp) = &mut self.fps_pop {
                fp.set_shown(true);
                fp.window.focus_window();
                fp.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn toggle_clipboard_popover(&mut self) {
        let was_open = self.clip_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let _ = self.clipboard_history.poll();
            let want_h = ClipboardPopoverState::preferred_height_log(self.clipboard_history.entries.len());
            Self::sync_popover_bounds(&self.gpu_core, &mut self.clip_pop, CLIP_W_LOGICAL, want_h, Some(170.0));
            self.clip_pop_scale.snap_to(0.95);
            self.clip_pop_scale.set_target(1.0);
            self.clip_pop_opacity.snap_to(0.0);
            self.clip_pop_opacity.set_target(1.0);
            self.clip_pop_dirty = true;
            if let Some(cp) = &mut self.clip_pop {
                cp.set_shown(true);
                cp.window.focus_window();
                cp.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn begin_color_picker(&mut self, from_mouse_press: bool) {
        self.close_all_top_popovers();
        let start = Win32Platform::cursor_screen_pos().unwrap_or((0, 0));
        self.color_picking_active = true;
        self.color_picker_drag_started = from_mouse_press;
        self.color_picker_was_down = from_mouse_press;
        self.color_picker_start_pos = [start.0, start.1];
        self.topbar_state.color_picker_active = true;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
    }

    pub(crate) fn finish_color_picker(&mut self, commit: bool) {
        self.color_picking_active = false;
        self.color_picker_drag_started = false;
        self.color_picker_was_down = false;
        self.topbar_state.color_picker_active = false;
        self.topbar_state.live_picked_rgb = None;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
        if commit && let Some(col) = pick_color_under_cursor() {
            let _ = Win32Platform::copy_text_to_clipboard(&col.hex);
            let _ = self.clipboard_history.poll();
            self.push_zly_notification(CapturedNotification::local(
                "Color Picker",
                format!("Copied {}", col.hex),
                format!("{}  ·  {}", col.rgb_str, col.hsl_str),
                None,
                None,
            ));
        }
    }

    pub(crate) fn toggle_focus_timer(&mut self) {
        if self.focus_remaining_secs == 0 {
            self.focus_remaining_secs = self.state.settings.focus_timer_minutes as u64 * 60;
        }
        self.focus_running = !self.focus_running;
        self.last_focus_tick = Instant::now();
        self.topbar_state.focus_running = self.focus_running;
        self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
    }

    pub(crate) fn reset_focus_timer(&mut self) {
        self.focus_running = false;
        self.focus_remaining_secs = self.state.settings.focus_timer_minutes as u64 * 60;
        self.topbar_state.focus_running = false;
        self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
    }

    pub(crate) fn launch_app_slot(&mut self, idx: usize) {
        let Some(slot) = self.app_slots.get(idx) else {
            return;
        };
        let raw_cmd = slot.command.trim().to_owned();
        if raw_cmd.is_empty() {
            return;
        }
        let launch_target = crate::storage::detect_web_url(&raw_cmd).unwrap_or(raw_cmd);
        std::thread::spawn(move || {
            Win32Platform::init_com_thread();
            if Win32Platform.open_path(Path::new(&launch_target)).is_err() {
                let _ = std::process::Command::new(&launch_target).spawn().or_else(|_| {
                    std::process::Command::new("cmd.exe")
                        .args(["/C", "start", "", &launch_target])
                        .spawn()
                });
            }
        });
    }

    pub(crate) fn adjust_volume_step(&mut self, delta_sign: i8) {
        let (vol, _) = Win32Shell::get_master_volume();
        let step = (self.state.settings.audio_volume_step as f32 / 100.0).clamp(0.01, 0.25);
        let next = (vol + step * delta_sign as f32).clamp(0.0, 1.0);
        Win32Shell::set_master_volume(next);
        self.topbar_state.volume_pct = (next * 100.0).round() as u8;
        self.topbar_state.volume_muted = false;
        self.audio_pop_state.master_vol = next;
        self.audio_pop_state.master_muted = false;
        self.mark_all_dirty();
    }

    pub(crate) fn toggle_keep_awake(&mut self) {
        self.state.settings.keep_awake_enabled = !self.state.settings.keep_awake_enabled;
        Win32Extras::set_caffeine(self.state.settings.keep_awake_enabled);
        save_settings(&self.state.settings);
        self.mark_all_dirty();
    }

    pub(crate) fn take_screenshot_action(&mut self) {
        self.close_all_top_popovers();
        Win32Extras::open_snipping_tool();
    }

    pub(crate) fn toggle_screen_recorder(&mut self) {
        let (active, status, saved_path) = self.recorder.toggle_with_config(
            self.state.settings.recorder_fps,
            self.state.settings.recorder_quality,
            self.state.settings.recorder_cursor,
        );
        self.topbar_state.recording_active = active;
        self.topbar_state.recording_secs = self.recorder.elapsed_secs();
        self.topbar_dirty = true;
        if let Some(tb) = &self.topbar
            && tb.visible
        {
            tb.window.request_redraw();
        }
        if self.state.settings.enable_zly_notifications {
            let launch_arg = saved_path.map(|p| p.to_string_lossy().into_owned());
            self.push_zly_notification(CapturedNotification::local(
                "Zly Recorder",
                if active {
                    "Screen Recording Started"
                } else {
                    "Screen Recording Saved"
                },
                status,
                None,
                launch_arg,
            ));
        }
    }

    pub(crate) fn open_terminal_action() {
        let _ = std::process::Command::new("wt.exe")
            .spawn()
            .or_else(|_| std::process::Command::new("powershell.exe").spawn());
    }

    /// Crops a window rectangle `[wx, wy, ww, wh]` in 0ms from the already-captured monitor frame
    /// so global `EVENT_SYSTEM_MINIMIZESTART` Genie animations work even after Windows hides the HWND!
    pub(crate) fn toggle_power_menu(&mut self, anchor_x_log: f32) {
        let was_open = self.power_menu.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let want_h = crate::power_menu::PowerMenuState::preferred_height_log();
            Self::sync_popover_bounds(&self.gpu_core, &mut self.power_menu, POWER_MENU_W_LOGICAL, want_h, None);
            let metrics = Win32Shell::primary_monitor_metrics();
            if let Some(pm) = &mut self.power_menu {
                let sf = (pm.window.scale_factor() as f32).max(1.0);
                let tb_h = (TOPBAR_H_LOGICAL * sf).round() as i32;
                let pw = pm.size_phys[0] as i32;
                let edge_pad = (8.0 * sf).round() as i32;
                let px = (metrics.mon_x + (anchor_x_log * sf).round() as i32)
                    .clamp(metrics.mon_x + edge_pad, (metrics.mon_x + metrics.mon_w as i32 - pw - edge_pad).max(metrics.mon_x + edge_pad));
                let py = metrics.mon_y + tb_h + (6.0 * sf).round() as i32;
                pm.window.set_outer_position(PhysicalPosition::new(px, py));
                pm.pos_phys = [px, py];
                self.power_menu_scale.snap_to(0.95);
                self.power_menu_scale.set_target(1.0);
                self.power_menu_opacity.snap_to(0.0);
                self.power_menu_opacity.set_target(1.0);
                self.power_menu_dirty = true;
                pm.set_shown(true);
                pm.window.focus_window();
                pm.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn toggle_overflow_popover(&mut self, anchor_x_log: f32) {
        let was_open = self.overflow_pop.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open && !self.topbar_state.overflow_items.is_empty() {
            self.overflow_pop_state.items = self.topbar_state.overflow_items.clone();
            let (want_w, want_h) = self
                .overflow_pop_state
                .preferred_size_log(self.state.settings.topbar_overflow_style);
            Self::sync_popover_bounds(&self.gpu_core, &mut self.overflow_pop, want_w, want_h, None);
            let metrics = Win32Shell::primary_monitor_metrics();
            if let Some(ov) = &mut self.overflow_pop {
                let sf = (ov.window.scale_factor() as f32).max(1.0);
                let tb_h = (TOPBAR_H_LOGICAL * sf).round() as i32;
                let ow = ov.size_phys[0] as i32;
                let edge_pad = (8.0 * sf).round() as i32;
                // Center popover cleanly under the `⌄` chevron button!
                let anchor_center_px =
                    metrics.mon_x + ((anchor_x_log + 13.0) * sf).round() as i32;
                let max_x = (metrics.mon_x + metrics.mon_w as i32 - ow - edge_pad)
                    .max(metrics.mon_x + edge_pad);
                let px = (anchor_center_px - ow / 2).clamp(metrics.mon_x + edge_pad, max_x);
                let py = metrics.mon_y + tb_h + (6.0 * sf).round() as i32;
                ov.window.set_outer_position(PhysicalPosition::new(px, py));
                ov.pos_phys = [px, py];
                self.overflow_pop_scale.snap_to(0.94);
                self.overflow_pop_scale.set_target(1.0);
                self.overflow_pop_opacity.snap_to(0.0);
                self.overflow_pop_opacity.set_target(1.0);
                self.overflow_pop_dirty = true;
                self.topbar_state.overflow_open = true;
                self.topbar_dirty = true;
                ov.set_shown(true);
                ov.window.focus_window();
                ov.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    /// Publishes all visible Zly window rectangles to `LiveBackdropWorker` so it cleanly
    /// inpaints them from surrounding live screen + wallpaper (ZERO mirror feedback AND
    /// ZERO `WDA_EXCLUDEFROMCAPTURE`, keeping Zly 100% visible in screenshots & recordings!).
    pub(crate) fn sync_backdrop_exclude_rects(&self) {
        let mut rects = Vec::with_capacity(17);
        for opt in [
            &self.spotlight,
            &self.topbar,
            &self.dock_menu,
            &self.cc,
            &self.switcher,
            &self.desktop_menu,
            &self.win_chrome,
            &self.notif,
            &self.settings_win,
            &self.net_pop,
            &self.audio_pop,
            &self.health_pop,
            &self.power_menu,
            &self.fps_pop,
            &self.clip_pop,
            &self.overflow_pop,
        ] {
            if let Some(w) = opt
                && w.visible
            {
                rects.push([
                    w.pos_phys[0],
                    w.pos_phys[1],
                    w.size_phys[0] as i32,
                    w.size_phys[1] as i32,
                ]);
            }
        }
        // Only exclude the actually visible Dock capsule / harmony strip (never the empty transparent
        // side gutters of the permanent full-width Dock window!) so live desktop/app pixels stay sharp.
        if let Some(dk) = &self.dock
            && dk.visible
        {
            let sf = dk.window.scale_factor() as f32;
            let ([l, t, r, b], _) = self.dock_state.idle_hit_region_phys(sf, &self.state.settings);
            let rw = (r - l).max(1);
            let rh = (b - t).max(1);
            rects.push([dk.pos_phys[0] + l, dk.pos_phys[1] + t, rw, rh]);
        }
        self.state.backdrop_worker.update_exclude_rects(rects);
    }

    /// Synchronizes the permanent full-width Dock window whenever height (capsule/icon/gap),
    /// monitor resolution, or DPI scale changes. Width stays locked to `metrics.mon_w` (1A) so
    /// minimize/restore and Adaptive App Harmony NEVER resize the swapchain or desync `SetWindowRgn`!
    pub(crate) fn sync_dock_window_bounds(&mut self) {
        let mut resized_now = false;
        {
            let Some(core) = &self.gpu_core else {
                return;
            };
            let Some(dk) = &mut self.dock else {
                return;
            };
            let sf = dk.window.scale_factor() as f32;
            let metrics = Win32Shell::primary_monitor_metrics();
            let (_, want_h_log) = self
                .dock_state
                .preferred_window_size_log(&self.state.settings, metrics.mon_w as f32 / sf);
            let want_w_phys = metrics.mon_w.max(360);
            let want_h_phys = align_up_4((want_h_log * sf).round().max(80.0) as u32);
            if want_w_phys != dk.size_phys[0] || want_h_phys != dk.size_phys[1] {
                let old_pos = dk.pos_phys;
                let old_sz = dk.size_phys;
                let x = metrics.mon_x;
                let y = if self.state.settings.hide_native_taskbar {
                    metrics.mon_y + metrics.mon_h as i32 - want_h_phys as i32
                } else {
                    metrics.work_y + metrics.work_h as i32 - want_h_phys as i32
                };
                // Clear stale Win32 HRGN BEFORE resizing so no frame can ever clip to old bounds!
                Win32Shell::set_window_round_hit_region(dk.hwnd_raw, None);
                self.dock_hit_region = Some(None);
                let req_ret = dk
                    .window
                    .request_inner_size(PhysicalSize::new(want_w_phys, want_h_phys));
                dk.window.set_outer_position(PhysicalPosition::new(x, y));
                dk.pos_phys = [x, y];
                dk.size_phys = [want_w_phys, want_h_phys];
                dk.config.width = want_w_phys;
                dk.config.height = want_h_phys;
                dk.surface.configure(&core.device, &dk.config);
                self.dock_state.width_log = want_w_phys as f32 / sf;
                self.dock_state.height_log = want_h_phys as f32 / sf;
                resized_now = true;
                if crate::diag::is_enabled() {
                    crate::diag::log(
                        "DOCK_SYNC_BOUNDS",
                        &format!(
                            "old_pos={old_pos:?} old_sz={old_sz:?} -> new_pos=({x},{y}) new_sz=({want_w_phys},{want_h_phys}) req_ret={req_ret:?} h_act={} h_mix={:.3} rgn={:?} genie={}",
                            self.dock_state.app_harmony_active,
                            self.dock_state.app_harmony_mix,
                            self.dock_hit_region,
                            self.active_genie.is_some()
                        ),
                    );
                }
            }
            self.dock_dirty = true;
            dk.window.request_redraw();
        }
        if resized_now {
            self.present_dock_now();
            self.dock_hit_region = None;
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn open_dock_context_menu(&mut self, item_idx: usize) {
        let Some(item) = self.dock_state.items.get(item_idx).cloned() else {
            return;
        };
        let icon_cx_log = self.dock_state.icon_center_x(item_idx);
        let pill_top_log = self.dock_state.pill_rect_log[1];
        let (dk_pos, sf) = match &self.dock {
            Some(dk) => (dk.pos_phys, dk.window.scale_factor() as f32),
            None => return,
        };
        self.dock_menu_state.open_for(item_idx, item);
        self.dock_menu_dirty = true;

        if let Some(dm) = &mut self.dock_menu {
            let metrics = Win32Shell::primary_monitor_metrics();
            let mw_phys = dm.size_phys[0] as i32;
            let mh_phys = dm.size_phys[1] as i32;
            // Anchor bottom of the visible glass menu EXACTLY 8px above the visible Dock pill top!
            // (Account for `DOCK_MENU_PAD_BOT = 20.0` transparent drop-shadow padding at bottom of dm window.)
            let raw_x = dk_pos[0] + (icon_cx_log * sf).round() as i32 - mw_phys / 2;
            let mx = raw_x.clamp(
                metrics.mon_x + 4,
                metrics.mon_x + metrics.mon_w as i32 - mw_phys - 4,
            );
            let visible_pill_top_phys = dk_pos[1] + (pill_top_log * sf).round() as i32;
            let pad_bot_phys = (20.0 * sf).round() as i32;
            let my = (visible_pill_top_phys - (mh_phys - pad_bot_phys) - (8.0 * sf).round() as i32)
                .max(metrics.mon_y + 34);
            dm.window.set_outer_position(PhysicalPosition::new(mx, my));
            dm.pos_phys = [mx, my];
            dm.set_shown(true);
            dm.window.focus_window();
            dm.window.request_redraw();
        }
        self.sync_backdrop_exclude_rects();
    }

    /// Opens Zly's Context-Aware Liquid Glass Desktop Right-Click Menu right at `(px, py)`!
    /// Automatically detects Empty Desktop vs Recycle Bin vs File/Folder via pure Ring-3 UIA!
    pub(crate) fn open_desktop_context_menu(&mut self, px: i32, py: i32) {
        self.last_desktop_rclick_phys = [px, py];
        let target = Win32Shell::inspect_desktop_item_at(px, py);
        self.desktop_menu_state.set_target(target);
        let want_h_log = self
            .desktop_menu_state
            .preferred_height_log(&self.state.settings);
        Self::sync_popover_bounds(
            &self.gpu_core,
            &mut self.desktop_menu,
            CTX_MENU_W_LOGICAL,
            want_h_log,
            None,
        );

        let metrics = Win32Shell::primary_monitor_metrics();
        if let Some(dm) = &mut self.desktop_menu {
            let sf = dm.window.scale_factor() as f32;
            let pad_x = (22.0 * sf).round() as i32;
            let pad_y = (20.0 * sf).round() as i32;
            let mw = dm.size_phys[0] as i32;
            let mh = dm.size_phys[1] as i32;
            let mut x = px - pad_x;
            let mut y = py - pad_y;
            let max_x = metrics.mon_x + metrics.mon_w as i32 - mw + pad_x - 6;
            let max_y = metrics.mon_y + metrics.mon_h as i32 - mh + pad_y - 6;
            if x > max_x {
                x = (px - mw + pad_x).max(metrics.mon_x - pad_x + 6);
            }
            if y > max_y {
                y = (py - mh + pad_y).max(metrics.mon_y + (TOPBAR_H_LOGICAL * sf) as i32 - pad_y);
            }
            dm.window.set_outer_position(PhysicalPosition::new(x, y));
            dm.pos_phys = [x, y];
            self.desktop_menu_scale.snap_to(0.93);
            self.desktop_menu_scale.set_target(1.0);
            self.desktop_menu_opacity.snap_to(0.0);
            self.desktop_menu_opacity.set_target(1.0);
            self.desktop_menu_state.hovered = false;
            self.desktop_menu_dirty = true;
            dm.set_shown(true);
            dm.window.focus_window();
            dm.window.request_redraw();
        }
        self.sync_backdrop_exclude_rects();
    }

    /// State-cached `SetWindowRgn` update for `Zly Notifications` (N1):
    /// Only invokes Win32 `SetWindowRgn` when the bounding box ACTUALLY changes (drops ~107 calls/s -> ~1-3 total!).
    pub(crate) fn sync_notif_hit_region(&mut self) {
        let Some(nw) = &self.notif else {
            return;
        };
        let sf = nw.window.scale_factor() as f32;
        let desired = self.notif_state.hit_region_phys(sf, &self.state.settings);
        if self.notif_hit_region != Some(desired) {
            Win32Shell::set_window_hit_region(nw.hwnd_raw, desired);
            self.notif_hit_region = Some(desired);
            self.bench_rgn_calls += 1;
        }
    }

    pub(crate) fn push_zly_notification(&mut self, notif: CapturedNotification) {
        let t_push = Instant::now();
        let fg_before = if crate::diag::is_enabled() {
            Win32Shell::foreground_hwnd_raw()
        } else {
            0
        };
        let old_notif_sz = self.notif.as_ref().map(|n| n.size_phys);
        let time_label = if self.topbar_state.status.time_str.is_empty() {
            Win32Shell::system_status().time_str
        } else {
            self.topbar_state.status.time_str.clone()
        };
        let resolved_icon = notif
            .icon_key
            .clone()
            .or_else(|| Win32Shell::resolve_app_icon_key(&notif.app_name));
        if self
            .notif_state
            .push(notif, &self.state.settings, time_label, resolved_icon)
        {
            self.topbar_state.unread_notifs = self.notif_state.unread_count;
            self.topbar_dirty = true;
            self.notif_dirty = true;
            // N1: Fixed full-ceiling swapchain -> ZERO swapchain resizes, ZERO focus steals!
            self.sync_notif_hit_region();
            let resized = self.notif.as_ref().map(|n| n.size_phys) != old_notif_sz;
            if resized {
                self.bench_swapchain_resizes += 1;
            }
            if let Some(nw) = &mut self.notif {
                if self.notif_state.drawer_open {
                    nw.set_shown(true);
                } else {
                    Win32Shell::set_overlay_no_activate(nw.hwnd_raw, true);
                    nw.set_shown_no_activate(true);
                }
                nw.window.request_redraw();
            }
            if crate::diag::is_enabled() {
                let fg_after = Win32Shell::foreground_hwnd_raw();
                let notif_hwnd = self.notif.as_ref().map(|n| n.hwnd_raw).unwrap_or(0);
                let focus_stolen = fg_after != fg_before && fg_after == notif_hwnd;
                if focus_stolen {
                    self.bench_focus_steals += 1;
                }
                crate::diag::log(
                    "NOTIF_T2_PUSH",
                    &format!(
                        "push_ms={:.3} resized={resized} fg_before={fg_before} fg_after={fg_after} notif_hwnd={notif_hwnd} focus_stolen={focus_stolen} active_banners={}",
                        t_push.elapsed().as_secs_f64() * 1000.0,
                        self.notif_state.items.len()
                    ),
                );
            }
        } else {
            self.topbar_state.unread_notifs = self.notif_state.unread_count;
            self.topbar_dirty = true;
        }
    }

    pub(crate) fn toggle_notification_center(&mut self) {
        let was_open = self.notif_state.drawer_open;
        self.close_all_top_popovers();
        if was_open {
            self.notif_dirty = true;
            if let Some(nw) = &mut self.notif {
                Win32Shell::set_overlay_no_activate(nw.hwnd_raw, true);
                if !self.notif_state.should_be_visible() {
                    nw.set_shown_no_activate(false);
                } else {
                    nw.window.request_redraw();
                }
            }
            self.sync_notif_hit_region();
        } else {
            self.notif_state.open_drawer();
            self.topbar_state.unread_notifs = 0;
            self.topbar_dirty = true;
            self.notif_dirty = true;
            self.sync_notif_hit_region();
            if let Some(nw) = &mut self.notif {
                // Intentionally allow focus ONLY while Notification Center drawer is open
                // so Esc and click-outside (`Focused(false)`) dismiss cleanly!
                Win32Shell::set_overlay_no_activate(nw.hwnd_raw, false);
                nw.set_shown(true);
                nw.window.focus_window();
                nw.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn sync_window_chrome(&mut self) {
        if let Some(wc) = &mut self.win_chrome
            && wc.visible
        {
            wc.set_shown(false);
        }
        self.win_chrome_state.target_hwnd = 0;
    }

    pub(crate) fn toggle_control_center(&mut self) {
        let was_open = self.cc.as_ref().is_some_and(|w| w.visible);
        self.close_all_top_popovers();
        if !was_open {
            let want_h = ControlCenterState::preferred_height_log(&self.state.settings);
            Self::sync_popover_bounds(&self.gpu_core, &mut self.cc, CC_W_LOGICAL, want_h, Some(10.0));
            self.cc_scale.snap_to(0.94);
            self.cc_scale.set_target(1.0);
            self.cc_opacity.snap_to(0.0);
            self.cc_opacity.set_target(1.0);
            self.cc_dirty = true;
            if let Some(cc) = &mut self.cc {
                cc.set_shown(true);
                cc.window.focus_window();
                cc.window.request_redraw();
            }
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn close_switcher(&mut self) {
        self.switcher_thumbs.clear();
        if let Some(sw) = &mut self.switcher {
            sw.set_shown(false);
        }
        self.sync_backdrop_exclude_rects();
    }

    /// Resizes and centers Mission Control (`Switcher`) dynamically for `LivePreview` vs `IconCards`.
    pub(crate) fn layout_switcher_window(&mut self) {
        let Some(core) = &self.gpu_core else {
            return;
        };
        let Some(sw) = &mut self.switcher else {
            return;
        };
        let sf = (sw.window.scale_factor() as f32).max(1.0);
        let metrics = Win32Shell::primary_monitor_metrics();
        let mon_w_log = metrics.mon_w as f32 / sf;
        let mon_h_log = metrics.mon_h as f32 / sf;
        let (want_w_log, want_h_log) = self.switcher_state.preferred_size_log(
            self.state.settings.mission_control_style,
            mon_w_log,
            mon_h_log,
        );
        let want_w = align_up_4((want_w_log * sf).round().max(480.0) as u32);
        let want_h = align_up_4((want_h_log * sf).round().max(180.0) as u32);
        if sw.size_phys[0] != want_w || sw.size_phys[1] != want_h {
            if let Some(actual) = sw
                .window
                .request_inner_size(PhysicalSize::new(want_w, want_h))
            {
                sw.handle_resize(core, actual);
            } else {
                sw.handle_resize(core, PhysicalSize::new(want_w, want_h));
            }
        }
        let px = metrics.mon_x + ((metrics.mon_w as i32 - sw.size_phys[0] as i32) / 2);
        let py = metrics.mon_y + ((metrics.mon_h as i32 - sw.size_phys[1] as i32) / 2);
        if sw.pos_phys != [px, py] {
            sw.window.set_outer_position(PhysicalPosition::new(px, py));
            sw.pos_phys = [px, py];
        }
        self.switcher_state.width_log = sw.size_phys[0] as f32 / sf;
        self.switcher_state.height_log = sw.size_phys[1] as f32 / sf;
    }

    pub(crate) fn toggle_switcher(&mut self) {
        let was_open = self.switcher.as_ref().is_some_and(|w| w.visible);
        if was_open {
            self.close_switcher();
        } else {
            self.close_all_top_popovers();
            let hwnds = self.all_zly_hwnds();
            let running = Win32Shell::list_running_apps(&hwnds);
            self.switcher_state.refresh(running);
            if self.switcher_state.apps.len() > 1 {
                self.switcher_state.selected = 1;
            }
            self.layout_switcher_window();
            self.switcher_dirty = true;
            if let Some(sw) = &mut self.switcher {
                sw.set_shown(true);
                sw.window.focus_window();
                sw.window.request_redraw();
            }
            self.sync_backdrop_exclude_rects();
        }
    }

    /// Opens Zly's Quick Second-Window Picker (Snap Assist) cleanly inside `companion_zone`
    /// right after the user drops a dragged window into a TopBar Snap Layout zone!
    pub(crate) fn open_snap_assist(&mut self, companion_zone: WindowSnapMode, snapped_hwnd: isize) {
        if !self.state.settings.enable_snap_assist {
            return;
        }
        let hwnds = self.all_zly_hwnds();
        let candidates: Vec<_> = Win32Shell::list_running_apps(&hwnds)
            .into_iter()
            .filter(|a| a.hwnd != snapped_hwnd)
            .collect();
        if candidates.is_empty() {
            return;
        }
        let metrics = Win32Shell::primary_monitor_metrics();
        let (core, sa) = match (&self.gpu_core, &mut self.snap_assist) {
            (Some(c), Some(w)) => (c, w),
            _ => return,
        };
        let sf = (sa.window.scale_factor() as f32).max(1.0);
        let [zx, zy, zw, zh] = Win32Shell::snap_zone_rect(companion_zone, metrics, 0);
        let max_w_log = (zw as f32 / sf - 24.0).clamp(320.0, 660.0);
        let max_h_log = (zh as f32 / sf - 24.0).clamp(240.0, 560.0);
        let want_w = align_up_4((max_w_log * sf).round() as u32);
        let want_h = align_up_4((max_h_log * sf).round() as u32);
        if sa.size_phys[0] != want_w || sa.size_phys[1] != want_h {
            if let Some(actual) = sa
                .window
                .request_inner_size(PhysicalSize::new(want_w, want_h))
            {
                sa.handle_resize(core, actual);
            } else {
                sa.handle_resize(core, PhysicalSize::new(want_w, want_h));
            }
        }
        let px = zx + ((zw - sa.size_phys[0] as i32) / 2);
        let py = zy + ((zh - sa.size_phys[1] as i32) / 2);
        sa.window.set_outer_position(PhysicalPosition::new(px, py));
        sa.pos_phys = [px, py];

        self.snap_assist_state.open_for(
            companion_zone,
            candidates,
            sa.size_phys[0] as f32 / sf,
            sa.size_phys[1] as f32 / sf,
        );
        self.snap_assist_scale.snap_to(0.95);
        self.snap_assist_scale.set_target(1.0);
        self.snap_assist_opacity.snap_to(0.0);
        self.snap_assist_opacity.set_target(1.0);
        self.snap_assist_dirty = true;
        sa.set_shown(true);
        sa.window.focus_window();
        sa.window.request_redraw();
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn close_snap_assist(&mut self) {
        self.snap_assist_thumbs.clear();
        if let Some(sa) = &mut self.snap_assist {
            sa.set_shown(false);
        }
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn quit_shell(&mut self, event_loop: &ActiveEventLoop) {
        if self.is_quitting {
            return;
        }
        self.is_quitting = true;
        // 3A: Capture & raise freeze-frame curtain BEFORE hiding Zly or restarting Explorer so
        // shutdown transitions back into Windows 11 with ZERO taskbar blink or black flash!
        let quit_curtain = if self.guard.has_modified_os_shell_policy() {
            zly_win32::DesktopTransitionCurtain::capture_and_show()
        } else {
            None
        };
        crate::diag::log_desktop_checkpoint("QUIT_BEFORE_CLEANUP");
        // 2A: Always restore the TRUE pre-Zly `startup_desktop_icons` baseline (NOT the
        // work-area-shifted positions while Zly's TopBar/Bottom AppBar were active!).
        let _ = self.pending_icon_restore.take();
        let quit_desktop_icons = self.startup_desktop_icons.clone();
        self.guard
            .save_desktop_icon_layout(quit_desktop_icons.clone());
        self.settings_saver.flush_now(&self.state.settings);
        if let Some(w) = &mut self.spotlight {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.topbar {
            Win32Shell::unregister_appbar(w.hwnd_raw);
            self.guard.track_appbar(0);
            w.set_shown(false);
        }
        if let Some(w) = &mut self.dock {
            Win32Shell::unregister_appbar(w.hwnd_raw);
            self.guard.track_bottom_appbar(0);
            w.set_shown(false);
        }
        crate::diag::log_desktop_checkpoint("QUIT_AFTER_UNREGISTER_APPBAR");
        if let Some(w) = &mut self.dock_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.cc {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.switcher {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.desktop_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.win_chrome {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.genie_overlay {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.notif {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.settings_win {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.net_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.audio_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.health_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.power_menu {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.fps_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.clip_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.overflow_pop {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.snap_overlay {
            w.set_shown(false);
        }
        if let Some(w) = &mut self.snap_assist {
            w.set_shown(false);
        }
        self.switcher_thumbs.clear();
        self.snap_assist_thumbs.clear();
        if self.topbar_state.overflow_open {
            self.topbar_state.overflow_open = false;
            self.topbar_dirty = true;
        }
        Win32Extras::set_caffeine(false);
        let hwnds = self.all_zly_hwnds();
        Win32Shell::reset_macos_dwm_style_on_apps(&hwnds);
        // Restore work area BEFORE native taskbar so Explorer's `SW_SHOW -> ABM_SETSTATE -> StuckRects3`
        // sequence owns the final authoritative work area matching the user's true taskbar preference!
        self.guard.restore_work_area_now();
        crate::diag::log_desktop_checkpoint("QUIT_AFTER_RESTORE_WORKAREA");
        self.guard.restore_taskbar_now();
        crate::diag::log_desktop_checkpoint("QUIT_AFTER_RESTORE_TASKBAR");
        self.guard.restore_windows_toasts_now();
        self.guard.restore_min_animate_now();
        // 2A: Quiescence-verified restore (waits until Explorer proves 3 consecutive 0-drift checks, max 650ms).
        if !quit_desktop_icons.is_empty() {
            let (total_restored, checks) =
                Win32Shell::restore_desktop_icon_layout_settled(&quit_desktop_icons, 650);
            if crate::diag::is_enabled() {
                crate::diag::log(
                    "ICON_RESTORE_QUIT",
                    &format!("total_restored={total_restored} checks={checks}"),
                );
                crate::diag::log_desktop_checkpoint("QUIT_AFTER_ICON_RESTORE");
            }
        }
        self.guard.clear_saved_desktop_icons();
        // Restore original Windows 11 Snap Bar & Precision Touchpad registry values LAST and
        // refresh explorer.exe once so twinui.dll reloads the exact pre-Zly configuration!
        if let Some(rep) = self.guard.restore_os_shell_policy_now(true)
            && crate::diag::is_enabled()
        {
            crate::diag::log(
                "EXPLORER_SYNC_QUIT",
                &format!(
                    "restarted={} saved_folders={} reopened={} elapsed_ms={}",
                    rep.restarted, rep.saved_folders, rep.reopened_folders, rep.elapsed_ms
                ),
            );
        }
        if let Some(curtain) = quit_curtain {
            curtain.fade_out_and_close(130);
        }
        event_loop.exit();
    }

    /// Applies updated Snap Bar & Precision Touchpad policy live when toggled inside Settings
    /// and re-asserts Zly's taskbar hiding & AppBar reservations if `explorer.exe` restarted.
    pub(crate) fn sync_os_shell_policy_live(&mut self) {
        let disable_snap = self.state.settings.block_windows_snap_bar;
        let disable_tp = self.state.settings.enable_touchpad_gestures;
        if !self
            .guard
            .prepare_os_shell_policy_change(disable_snap, disable_tp)
        {
            return;
        }
        let curtain = zly_win32::DesktopTransitionCurtain::capture_and_show();
        let rep = Win32Shell::restart_explorer_preserving_folders();
        if crate::diag::is_enabled() {
            crate::diag::log(
                "EXPLORER_SYNC_TOGGLE",
                &format!(
                    "restarted={} saved_folders={} reopened={} elapsed_ms={}",
                    rep.restarted, rep.saved_folders, rep.reopened_folders, rep.elapsed_ms
                ),
            );
        }
        if rep.restarted {
            // Re-assert Zly shell takeover against the freshly spawned Shell_TrayWnd!
            if self.state.settings.hide_native_taskbar {
                Win32Shell::set_taskbar_autohide(true);
                Win32Shell::set_native_taskbar_visible(false);
            }
            let metrics = Win32Shell::primary_monitor_metrics();
            if self.state.settings.show_topbar
                && let Some(tb) = &mut self.topbar
            {
                Win32Shell::register_top_appbar(
                    tb.hwnd_raw,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    tb.size_phys[1],
                );
                tb.window
                    .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
                tb.pos_phys = [metrics.mon_x, metrics.mon_y];
            }
            if self.state.settings.show_dock
                && self.bottom_appbar_reserve > 0
                && let Some(dk) = &mut self.dock
            {
                Win32Shell::register_bottom_appbar(
                    dk.hwnd_raw,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    metrics.mon_h,
                    self.bottom_appbar_reserve,
                );
            }
        }
        if let Some(c) = curtain {
            c.fade_out_and_close(130);
        }
    }

    pub(crate) fn dismiss_spotlight(&mut self, event_loop: &ActiveEventLoop) {
        if self.shell_mode_active() {
            self.state.pending_op = PendingWindowOp::None;
            self.state.dragging_window_offset = None;
            if let Some(w) = &mut self.spotlight {
                w.set_shown(false);
            }
            self.state.sync_backdrop_worker();
            self.sync_backdrop_exclude_rects();
        } else {
            self.quit_shell(event_loop);
        }
    }

    pub(crate) fn show_spotlight(&mut self, open_settings: bool) {
        if open_settings {
            self.state.navigate_to(ViewMode::Settings, false);
        } else if self.state.mode == ViewMode::Settings {
            self.state.navigate_to(ViewMode::Spotlight, false);
        }
        self.state.pending_op = PendingWindowOp::None;
        self.state.is_minimized = false;
        self.state.win_genie.snap_to(0.0);
        self.state.win_scale.snap_to(0.94);
        self.state.win_scale.set_target(1.0);
        self.state.win_opacity.snap_to(0.0);
        self.state.win_opacity.set_target(1.0);
        self.state.window_ready_at = Some(Instant::now());
        self.state.dirty = true;

        if let Some(w) = &mut self.spotlight {
            w.set_shown(true);
            w.window.set_minimized(false);
            w.window.focus_window();
            w.window.request_redraw();
        }
        self.state.sync_backdrop_worker();
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn toggle_spotlight(&mut self) {
        let visible = self.spotlight.as_ref().is_some_and(|w| w.visible);
        if visible && !self.state.is_minimized {
            self.state.start_macos_close();
        } else {
            self.show_spotlight(false);
        }
    }

    /// Synchronizes the official Windows Desktop Work Area (`SPI_SETWORKAREA`) with Zly's shell:
    /// - Top edge reserved cleanly for Zly's 28px Top Menu Bar (when visible)
    /// - Bottom edge reclaimed 100% all the way to the monitor bottom when native taskbar is hidden
    ///   (eliminating the invisible 48px Windows taskbar dead zone so maximized apps fill the screen!)
    /// Synchronizes Windows Desktop Work Area cleanly using official Win32 `ABE_BOTTOM` AppBar
    /// registration (ZERO `SPI_SETWORKAREA` polling loop -> ZERO bouncing maximized windows!).
    pub(crate) fn sync_desktop_work_area(&mut self) {
        if self.game_yield_active {
            return;
        }
        let metrics = Win32Shell::primary_monitor_metrics();
        let Some(dk) = &self.dock else {
            return;
        };
        let sf = dk.window.scale_factor() as f32;
        let should_reserve_bottom = self.state.settings.hide_native_taskbar
            && self.state.settings.show_dock
            && (self.state.settings.dock_style.is_full_width()
                || self.state.settings.reserve_dock_work_area);
        let want_reserve: u32 = if should_reserve_bottom {
            let extra_log = crate::dock::dock_bottom_margin_log(&self.state.settings);
            ((self.state.settings.dock_capsule_height as f32 + extra_log) * sf)
                .round()
                .max(36.0) as u32
        } else {
            0
        };

        if want_reserve == self.bottom_appbar_reserve {
            return;
        }
        crate::diag::log_desktop_checkpoint(&format!(
            "WORKAREA_BEFORE_BOT_APPBAR(prev={}->want={want_reserve})",
            self.bottom_appbar_reserve
        ));
        let icon_snap = self
            .pending_icon_restore
            .take()
            .map(|p| p.snapshot)
            .unwrap_or_else(Win32Shell::snapshot_desktop_icon_layout);
        self.guard.save_desktop_icon_layout(icon_snap.clone());
        let dock_hwnd = dk.hwnd_raw;
        if want_reserve > 0 {
            Win32Shell::register_bottom_appbar(
                dock_hwnd,
                metrics.mon_x,
                metrics.mon_y,
                metrics.mon_w,
                metrics.mon_h,
                want_reserve,
            );
            self.guard.track_bottom_appbar(dock_hwnd);
        } else {
            Win32Shell::unregister_appbar(dock_hwnd);
            self.guard.track_bottom_appbar(0);
        }
        self.bottom_appbar_reserve = want_reserve;
        if !icon_snap.is_empty() {
            let restored = Win32Shell::restore_desktop_icon_layout(&icon_snap);
            if crate::diag::is_enabled() {
                crate::diag::log("ICON_RESTORE_WORKAREA", &format!("restored={restored}"));
            }
            self.pending_icon_restore = Some(crate::PendingIconRestore::start(icon_snap));
        }
        crate::diag::log_desktop_checkpoint(&format!(
            "WORKAREA_AFTER_BOT_APPBAR(want={want_reserve})"
        ));
        // Keep Dock anchored flush at the monitor bottom after AppBar registration!
        self.reposition_dock();
    }

    pub(crate) fn sync_shell_visibility(&mut self) {
        let show_tb = self.state.settings.show_topbar && !self.game_yield_active;
        let show_dk = self.state.settings.show_dock && !self.game_yield_active;
        let metrics = Win32Shell::primary_monitor_metrics();
        if let Some(tb) = &mut self.topbar {
            let was_vis = tb.visible;
            tb.set_shown(show_tb);
            if !self.game_yield_active {
                if self.state.settings.show_topbar && !was_vis {
                    Win32Shell::register_top_appbar(
                        tb.hwnd_raw,
                        metrics.mon_x,
                        metrics.mon_y,
                        metrics.mon_w,
                        tb.size_phys[1],
                    );
                    self.guard.track_appbar(tb.hwnd_raw);
                } else if !self.state.settings.show_topbar && was_vis {
                    Win32Shell::unregister_appbar(tb.hwnd_raw);
                    self.guard.track_appbar(0);
                }
            }
            if show_tb {
                self.topbar_dirty = true;
            }
        }
        if let Some(dk) = &mut self.dock {
            dk.set_shown(show_dk);
            if show_dk {
                self.dock_dirty = true;
            }
        }
        if !show_dk && let Some(dm) = &mut self.dock_menu {
            dm.set_shown(false);
        }
        self.sync_desktop_work_area();
        self.sync_backdrop_exclude_rects();
    }

    pub(crate) fn reposition_dock(&mut self) {
        let metrics = Win32Shell::primary_monitor_metrics();
        if let Some(dk) = &mut self.dock {
            let dock_w = dk.size_phys[0] as i32;
            let dock_h = dk.size_phys[1] as i32;
            let x = metrics.mon_x + ((metrics.mon_w as i32 - dock_w) / 2);
            let y = if self.state.settings.hide_native_taskbar {
                metrics.mon_y + metrics.mon_h as i32 - dock_h
            } else {
                metrics.work_y + metrics.work_h as i32 - dock_h
            };
            dk.window.set_outer_position(PhysicalPosition::new(x, y));
            dk.pos_phys = [x, y];
            self.dock_dirty = true;
            dk.window.request_redraw();
        }
    }

    pub(crate) fn apply_taskbar_setting(&mut self) {
        let icon_snap = self
            .pending_icon_restore
            .take()
            .map(|p| p.snapshot)
            .unwrap_or_else(Win32Shell::snapshot_desktop_icon_layout);
        self.guard.save_desktop_icon_layout(icon_snap.clone());
        let metrics = Win32Shell::primary_monitor_metrics();
        if self.state.settings.hide_native_taskbar {
            self.guard.arm();
            // Mark native taskbar ABS_AUTOHIDE first so win32k NEVER re-reserves the 48px bottom gap!
            Win32Shell::set_taskbar_autohide(true);
            Win32Shell::set_native_taskbar_visible(false);
            if self.state.settings.show_topbar
                && let Some(tb) = &mut self.topbar
            {
                Win32Shell::register_top_appbar(
                    tb.hwnd_raw,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    tb.size_phys[1],
                );
                tb.window
                    .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
                tb.pos_phys = [metrics.mon_x, metrics.mon_y];
                self.guard.track_appbar(tb.hwnd_raw);
                self.topbar_dirty = true;
            }
            self.sync_desktop_work_area();
        } else {
            self.guard.restore_work_area_now();
            self.guard.restore_taskbar_now();
            if self.state.settings.show_topbar
                && let Some(tb) = &mut self.topbar
            {
                Win32Shell::register_top_appbar(
                    tb.hwnd_raw,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    tb.size_phys[1],
                );
                tb.window
                    .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
                tb.pos_phys = [metrics.mon_x, metrics.mon_y];
                self.guard.track_appbar(tb.hwnd_raw);
                self.topbar_dirty = true;
            }
        }
        if !icon_snap.is_empty() {
            let _ = Win32Shell::restore_desktop_icon_layout(&icon_snap);
            self.pending_icon_restore = Some(crate::PendingIconRestore::start(icon_snap));
        }
        self.reposition_dock();
    }

    pub(crate) fn win_rect_norm_for(pos: [i32; 2], size: [u32; 2], metrics: MonitorMetrics) -> [f32; 4] {
        let mw = metrics.mon_w.max(1) as f32;
        let mh = metrics.mon_h.max(1) as f32;
        [
            (pos[0] - metrics.mon_x) as f32 / mw,
            (pos[1] - metrics.mon_y) as f32 / mh,
            size[0].max(1) as f32 / mw,
            size[1].max(1) as f32 / mh,
        ]
    }
}
