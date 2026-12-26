//! Window event handlers for Notification Center, Control Center, Switcher, Power Menu, and Top Bar popovers.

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
    pub(crate) fn handle_notif_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if self.notif_state.drawer_open {
                    self.notif_state.close_drawer();
                    self.notif_dirty = true;
                    if let Some(nw) = &mut self.notif {
                        Win32Shell::set_overlay_no_activate(nw.hwnd_raw, true);
                        if !self.notif_state.should_be_visible() {
                            nw.set_shown_no_activate(false);
                        }
                    }
                    self.sync_notif_hit_region();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(nw) = &self.notif {
                    let sf = nw.window.scale_factor() as f32;
                    self.notif_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.notif_state.hovered = true;
                    self.notif_dirty = true;
                    nw.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.notif_state.hovered = false;
                self.notif_dirty = true;
                if let Some(nw) = &self.notif {
                    nw.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.notif_state.cursor_log;
                if let Some(act) = self.notif_state.hit_test(lx, ly) {
                    use crate::notifications::NotifAction;
                    let activate_target = match act {
                        NotifAction::ActivateBanner(id) => {
                            self.notif_state.activation_target_for_banner(id)
                        }
                        NotifAction::ActivateHistory(id) => {
                            let target = self.notif_state.activation_target_for_history(id);
                            self.notif_state.close_drawer();
                            if let Some(nw) = &self.notif {
                                Win32Shell::set_overlay_no_activate(nw.hwnd_raw, true);
                            }
                            target
                        }
                        _ => None,
                    };
                    self.notif_state.handle_action(act);
                    self.topbar_state.unread_notifs = self.notif_state.unread_count;
                    self.topbar_dirty = true;
                    self.notif_dirty = true;
                    self.sync_notif_hit_region();
                    if let Some(nw) = &mut self.notif {
                        if !self.notif_state.should_be_visible() {
                            Win32Shell::set_overlay_no_activate(nw.hwnd_raw, true);
                            nw.set_shown_no_activate(false);
                            self.notif_hit_region = None;
                        } else {
                            nw.window.request_redraw();
                        }
                    }
                    // I1: Launch target app / Snipping Tool Editor / WhatsApp deep-link off-thread!
                    if let Some(t) = activate_target {
                        let exclude = self.all_zly_hwnds();
                        Win32Shell::activate_notification(
                            t.app_name,
                            t.primary_id,
                            t.launch_arg,
                            t.is_protocol_launch,
                            t.icon_key,
                            exclude,
                        );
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
                if self.notif_state.drawer_open {
                    self.toggle_notification_center();
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(nw)) = (&self.gpu_core, &mut self.notif) {
                    if nw.handle_resize(core, new_size) {
                        self.notif_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                Self::sync_popover_bounds(&self.gpu_core, &mut self.notif, NOTIF_W_LOGICAL, NOTIF_H_LOGICAL, Some(0.0));
                self.notif_hit_region = None;
                self.sync_notif_hit_region();
                self.notif_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(nw)) = (&mut self.gpu_core, &mut self.notif) {
                    let sf = nw.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(nw.pos_phys, nw.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.notif_state.build_scene(
                        &core.renderer,
                        &mut self.state.icon_loader,
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        &mut nw.scene,
                    );
                    nw.render_and_present(core);
                    self.notif_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_net_pop_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(w) = &mut self.net_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(np) = &self.net_pop {
                    let sf = np.window.scale_factor() as f32;
                    self.net_pop_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.net_pop_state.hovered = true;
                    self.net_pop_dirty = true;
                    np.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.net_pop_state.hovered = false;
                self.net_pop_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.net_pop_state.cursor_log;
                if let Some(act) = self.net_pop_state.hit_test(lx, ly) {
                    match act {
                        NetworkAction::ScanWifi => {
                            Win32Extras::trigger_wifi_scan();
                            self.net_pop_state.refresh();
                            self.net_pop_dirty = true;
                        }
                        NetworkAction::ConnectWifi(idx) => {
                            if let Some(net) = self.net_pop_state.snapshot.networks.get(idx).cloned() {
                                if !Win32Extras::connect_wifi_network(&net) {
                                    // Needs first-time passphrase -> open Windows Wi-Fi panel cleanly
                                    Win32Extras::open_windows_settings("network-wifi");
                                } else {
                                    self.net_pop_state.refresh();
                                    self.net_pop_dirty = true;
                                }
                            }
                        }
                        NetworkAction::DisconnectWifi => {
                            if let Some(guid) = self.net_pop_state.snapshot.wifi_interface {
                                Win32Extras::disconnect_wifi(guid);
                                self.net_pop_state.refresh();
                                self.net_pop_dirty = true;
                            }
                        }
                        NetworkAction::CopyLocalIp => {
                            let ip = self.net_pop_state.local_ip.clone();
                            let _ = Win32Platform::copy_text_to_clipboard(&ip);
                            self.push_zly_notification(CapturedNotification::local(
                                "Zly Network",
                                format!("Copied Local IP: {ip}"),
                                "LAN IPv4 address copied to clipboard.",
                                None,
                                None,
                            ));
                        }
                        NetworkAction::CyclePingTarget => {
                            self.state.settings.ping_target_idx =
                                (self.state.settings.ping_target_idx + 1) % 3;
                            self.ping_monitor
                                .set_target(self.state.settings.ping_target_idx);
                            save_settings(&self.state.settings);
                            self.net_pop_dirty = true;
                        }
                        NetworkAction::OpenWindowsWifi => {
                            if let Some(w) = &mut self.net_pop {
                                w.set_shown(false);
                            }
                            Win32Extras::open_windows_settings("network-wifi");
                        }
                        NetworkAction::OpenWindowsBluetooth => {
                            if let Some(w) = &mut self.net_pop {
                                w.set_shown(false);
                            }
                            Win32Extras::open_windows_settings("bluetooth");
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                if let Some(w) = &mut self.net_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.net_pop) {
                    if w.handle_resize(core, new_size) {
                        self.net_pop_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let want_h = self.net_pop_state.preferred_height_log(&self.state.settings);
                Self::sync_popover_bounds(&self.gpu_core, &mut self.net_pop, NET_W_LOGICAL, want_h, Some(120.0));
                self.net_pop_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(np)) = (&mut self.gpu_core, &mut self.net_pop) {
                    let sf = np.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(np.pos_phys, np.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.net_pop_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.net_pop_scale.value,
                        self.net_pop_opacity.value,
                        &mut np.scene,
                    );
                    np.render_and_present(core);
                    self.net_pop_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_audio_pop_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                self.audio_pop_state.dragging = None;
                if let Some(w) = &mut self.audio_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(ap) = &self.audio_pop {
                    let sf = ap.window.scale_factor() as f32;
                    let lx = position.x as f32 / sf;
                    let ly = position.y as f32 / sf;
                    self.audio_pop_state.cursor_log = [lx, ly];
                    self.audio_pop_state.hovered = true;
                    if let Some(drag) = self.audio_pop_state.dragging {
                        match drag {
                            AudioDragTarget::Master => {
                                let f = AudioPopoverState::slider_frac(
                                    self.audio_pop_state.master_track,
                                    lx,
                                );
                                self.audio_pop_state.master_vol = f;
                                self.audio_pop_state.master_muted = false;
                                self.topbar_state.volume_pct = (f * 100.0).round() as u8;
                                self.topbar_state.volume_muted = false;
                                Win32Shell::set_master_volume(f);
                                self.topbar_dirty = true;
                            }
                            AudioDragTarget::App(pid) => {
                                if let Some(tr) = self.audio_pop_state.track_for_pid(pid) {
                                    let f = AudioPopoverState::slider_frac(tr, lx);
                                    if let Some(sess) =
                                        self.audio_pop_state.sessions.iter_mut().find(|s| s.pid == pid)
                                    {
                                        sess.volume = f;
                                        sess.muted = false;
                                    }
                                    Win32Extras::set_audio_session_volume(pid, f);
                                }
                            }
                        }
                    }
                    self.audio_pop_dirty = true;
                    ap.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.audio_pop_state.hovered = false;
                self.audio_pop_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.audio_pop_state.dragging = None;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.audio_pop_state.cursor_log;
                if let Some(act) = self.audio_pop_state.hit_test(lx, ly) {
                    match act {
                        AudioAction::ToggleMasterMute => {
                            let m = Win32Shell::toggle_master_mute();
                            self.audio_pop_state.master_muted = m;
                            self.topbar_state.volume_muted = m;
                            self.mark_all_dirty();
                        }
                        AudioAction::SetMasterSlider => {
                            self.audio_pop_state.dragging = Some(AudioDragTarget::Master);
                            let f = AudioPopoverState::slider_frac(
                                self.audio_pop_state.master_track,
                                lx,
                            );
                            self.audio_pop_state.master_vol = f;
                            self.audio_pop_state.master_muted = false;
                            self.topbar_state.volume_pct = (f * 100.0).round() as u8;
                            self.topbar_state.volume_muted = false;
                            Win32Shell::set_master_volume(f);
                            self.mark_all_dirty();
                        }
                        AudioAction::ToggleAppMute(pid) => {
                            let m = Win32Extras::toggle_audio_session_mute(pid);
                            if let Some(sess) =
                                self.audio_pop_state.sessions.iter_mut().find(|s| s.pid == pid)
                            {
                                sess.muted = m;
                            }
                            self.audio_pop_dirty = true;
                        }
                        AudioAction::SetAppSlider(pid) => {
                            self.audio_pop_state.dragging = Some(AudioDragTarget::App(pid));
                            if let Some(tr) = self.audio_pop_state.track_for_pid(pid) {
                                let f = AudioPopoverState::slider_frac(tr, lx);
                                if let Some(sess) =
                                    self.audio_pop_state.sessions.iter_mut().find(|s| s.pid == pid)
                                {
                                    sess.volume = f;
                                    sess.muted = false;
                                }
                                Win32Extras::set_audio_session_volume(pid, f);
                                self.audio_pop_dirty = true;
                            }
                        }
                        AudioAction::OpenWindowsSound => {
                            if let Some(w) = &mut self.audio_pop {
                                w.set_shown(false);
                            }
                            Win32Extras::open_windows_settings("sound");
                        }
                        AudioAction::OpenWindowsVolumeMixer => {
                            if let Some(w) = &mut self.audio_pop {
                                w.set_shown(false);
                            }
                            Win32Extras::open_windows_settings("apps-volume");
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                if let Some(w) = &mut self.audio_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.audio_pop) {
                    if w.handle_resize(core, new_size) {
                        self.audio_pop_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let want_h = self.audio_pop_state.preferred_height_log();
                Self::sync_popover_bounds(&self.gpu_core, &mut self.audio_pop, AUDIO_W_LOGICAL, want_h, Some(84.0));
                self.audio_pop_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(ap)) = (&mut self.gpu_core, &mut self.audio_pop) {
                    let sf = ap.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(ap.pos_phys, ap.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.audio_pop_state.build_scene(
                        &core.renderer,
                        &mut self.state.icon_loader,
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.audio_pop_scale.value,
                        self.audio_pop_opacity.value,
                        &mut ap.scene,
                    );
                    ap.render_and_present(core);
                    self.audio_pop_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_health_pop_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(w) = &mut self.health_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(hp) = &self.health_pop {
                    let sf = hp.window.scale_factor() as f32;
                    self.health_pop_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.health_pop_state.hovered = true;
                    self.health_pop_dirty = true;
                    hp.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.health_pop_state.hovered = false;
                self.health_pop_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.health_pop_state.cursor_log;
                if let Some(act) = self.health_pop_state.hit_test(lx, ly) {
                    match act {
                        HealthAction::OpenTaskManager => {
                            if let Some(w) = &mut self.health_pop {
                                w.set_shown(false);
                            }
                            Win32Extras::open_task_manager();
                        }
                        HealthAction::OpenCustomize => {
                            self.settings_win_state
                                .navigate_to(SettingsSection::ModuleDetail(ModuleSubPage::Hardware));
                            self.show_settings_window();
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                if let Some(w) = &mut self.health_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.health_pop) {
                    if w.handle_resize(core, new_size) {
                        self.health_pop_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let want_h = self.health_pop_state.preferred_height_log(&self.state.settings);
                Self::sync_popover_bounds(&self.gpu_core, &mut self.health_pop, HEALTH_W_LOGICAL, want_h, Some(210.0));
                self.health_pop_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(hp)) = (&mut self.gpu_core, &mut self.health_pop) {
                    let sf = hp.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(hp.pos_phys, hp.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.health_pop_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.health_pop_scale.value,
                        self.health_pop_opacity.value,
                        &mut hp.scene,
                    );
                    hp.render_and_present(core);
                    self.health_pop_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_fps_pop_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(w) = &mut self.fps_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(fp) = &self.fps_pop {
                    let sf = fp.window.scale_factor() as f32;
                    self.fps_pop_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.fps_pop_state.hovered = true;
                    self.fps_pop_dirty = true;
                    fp.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.fps_pop_state.hovered = false;
                self.fps_pop_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.fps_pop_state.cursor_log;
                if let Some(act) = self.fps_pop_state.hit_test(lx, ly) {
                    match act {
                        FpsAction::ResetCounters => {
                            self.fps_monitor.reset_stats();
                            self.fps_pop_dirty = true;
                        }
                        FpsAction::OpenConfigure => {
                            self.settings_win_state.navigate_to(
                                SettingsSection::ModuleDetail(ModuleSubPage::FpsTelemetry),
                            );
                            self.show_settings_window();
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                if let Some(w) = &mut self.fps_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.fps_pop) {
                    if w.handle_resize(core, new_size) {
                        self.fps_pop_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let want_h = self.fps_pop_state.preferred_height_log(&self.state.settings);
                Self::sync_popover_bounds(&self.gpu_core, &mut self.fps_pop, FPS_W_LOGICAL, want_h, Some(260.0));
                self.fps_pop_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(fp)) = (&mut self.gpu_core, &mut self.fps_pop) {
                    let sf = fp.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(fp.pos_phys, fp.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.fps_pop_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.fps_pop_scale.value,
                        self.fps_pop_opacity.value,
                        &mut fp.scene,
                    );
                    fp.render_and_present(core);
                    self.fps_pop_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_clip_pop_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(w) = &mut self.clip_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(cp) = &self.clip_pop {
                    let sf = cp.window.scale_factor() as f32;
                    self.clip_pop_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.clip_pop_state.hovered = true;
                    self.clip_pop_dirty = true;
                    cp.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.clip_pop_state.hovered = false;
                self.clip_pop_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.clip_pop_state.cursor_log;
                if let Some(act) = self.clip_pop_state.hit_test(lx, ly) {
                    match act {
                        ClipboardAction::CopyEntry(idx) => {
                            if let Some(entry) = self.clipboard_history.entries.get(idx).cloned() {
                                let _ = Win32Platform::copy_text_to_clipboard(&entry.text);
                                if let Some(w) = &mut self.clip_pop {
                                    w.set_shown(false);
                                }
                                self.push_zly_notification(CapturedNotification::local(
                                    "Clipboard",
                                    "Copied to Clipboard",
                                    entry.preview,
                                    None,
                                    None,
                                ));
                            }
                        }
                        ClipboardAction::TogglePin(idx) => {
                            self.clipboard_history.toggle_pin(idx);
                            self.clip_pop_dirty = true;
                        }
                        ClipboardAction::ClearUnpinned => {
                            self.clipboard_history.clear_unpinned();
                            let want_h = ClipboardPopoverState::preferred_height_log(
                                self.clipboard_history.entries.len(),
                            );
                            Self::sync_popover_bounds(
                                &self.gpu_core,
                                &mut self.clip_pop,
                                CLIP_W_LOGICAL,
                                want_h,
                                Some(170.0),
                            );
                            self.clip_pop_dirty = true;
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                if let Some(w) = &mut self.clip_pop {
                    w.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.clip_pop) {
                    if w.handle_resize(core, new_size) {
                        self.clip_pop_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let want_h = ClipboardPopoverState::preferred_height_log(self.clipboard_history.entries.len());
                Self::sync_popover_bounds(&self.gpu_core, &mut self.clip_pop, CLIP_W_LOGICAL, want_h, Some(170.0));
                self.clip_pop_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(cp)) = (&mut self.gpu_core, &mut self.clip_pop) {
                    let sf = cp.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(cp.pos_phys, cp.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.clip_pop_state.build_scene(
                        sf,
                        &self.state.settings,
                        &self.clipboard_history.entries,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.clip_pop_scale.value,
                        self.clip_pop_opacity.value,
                        &mut cp.scene,
                    );
                    cp.render_and_present(core);
                    self.clip_pop_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_power_menu_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(w) = &mut self.power_menu {
                    w.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(pm) = &self.power_menu {
                    let sf = pm.window.scale_factor() as f32;
                    self.power_menu_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.power_menu_state.hovered = true;
                    self.power_menu_dirty = true;
                    pm.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.power_menu_state.hovered = false;
                self.power_menu_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.power_menu_state.cursor_log;
                let act = self.power_menu_state.hit_test(lx, ly);
                if let Some(w) = &mut self.power_menu {
                    w.set_shown(false);
                }
                if let Some(pa) = act {
                    match pa {
                        PowerMenuAction::OpenZlySettings => self.show_settings_window(),
                        PowerMenuAction::OpenWindowsSettings => {
                            Win32Extras::open_windows_settings("");
                        }
                        PowerMenuAction::OpenTaskManager => Win32Extras::open_task_manager(),
                        PowerMenuAction::LockScreen => Win32Extras::power_lock(),
                        PowerMenuAction::Sleep => Win32Extras::power_sleep(),
                        PowerMenuAction::Restart => Win32Extras::power_restart(),
                        PowerMenuAction::ShutDown => Win32Extras::power_shutdown(),
                        PowerMenuAction::QuitZly => self.quit_shell(event_loop),
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                if let Some(w) = &mut self.power_menu {
                    w.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(w)) = (&self.gpu_core, &mut self.power_menu) {
                    if w.handle_resize(core, new_size) {
                        self.power_menu_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let want_h = crate::power_menu::PowerMenuState::preferred_height_log();
                Self::sync_popover_bounds(&self.gpu_core, &mut self.power_menu, POWER_MENU_W_LOGICAL, want_h, None);
                self.power_menu_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(pm)) = (&mut self.gpu_core, &mut self.power_menu) {
                    let sf = pm.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(pm.pos_phys, pm.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.power_menu_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.power_menu_scale.value,
                        self.power_menu_opacity.value,
                        &mut pm.scene,
                    );
                    pm.render_and_present(core);
                    self.power_menu_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_cc_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                self.cc_state.dragging_slider = None;
                if let Some(cc) = &mut self.cc {
                    cc.set_shown(false);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some(sf) = self.cc.as_ref().map(|c| c.window.scale_factor() as f32) else {
                    return;
                };
                let lx = position.x as f32 / sf;
                let ly = position.y as f32 / sf;
                self.cc_state.cursor_log = [lx, ly];
                self.cc_state.hovered = true;
                if let Some(drag) = self.cc_state.dragging_slider {
                    match drag {
                        CcDragSlider::GlobalLiquid => {
                            let f = ControlCenterState::slider_frac(self.cc_state.global_liq_track, lx);
                            self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        CcDragSlider::DockLiquid => {
                            let f = ControlCenterState::slider_frac(self.cc_state.dock_liq_track, lx);
                            self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        CcDragSlider::TopBarLiquid => {
                            let f = ControlCenterState::slider_frac(self.cc_state.topbar_liq_track, lx);
                            self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                    }
                }
                self.cc_dirty = true;
                if let Some(cc) = &self.cc {
                    cc.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.cc_state.hovered = false;
                self.cc_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.cc_state.dragging_slider = None;
                self.settings_saver.flush_now(&self.state.settings);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.cc_state.cursor_log;
                if let Some(act) = self.cc_state.hit_test(lx, ly) {
                    match act {
                        ControlCenterAction::SetGlobalLiquidSlider => {
                            self.cc_state.dragging_slider = Some(CcDragSlider::GlobalLiquid);
                            let f = ControlCenterState::slider_frac(self.cc_state.global_liq_track, lx);
                            self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        ControlCenterAction::SetDockLiquidSlider => {
                            self.cc_state.dragging_slider = Some(CcDragSlider::DockLiquid);
                            let f = ControlCenterState::slider_frac(self.cc_state.dock_liq_track, lx);
                            self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        ControlCenterAction::SetTopBarLiquidSlider => {
                            self.cc_state.dragging_slider = Some(CcDragSlider::TopBarLiquid);
                            let f = ControlCenterState::slider_frac(self.cc_state.topbar_liq_track, lx);
                            self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        ControlCenterAction::SetUnifiedTheme(theme) => {
                            self.apply_unified_theme(theme);
                        }
                        ControlCenterAction::CycleDockStyle => {
                            self.state.settings.dock_style =
                                self.state.settings.dock_style.cycle_next();
                            save_settings(&self.state.settings);
                            self.sync_dock_window_bounds();
                            self.sync_desktop_work_area();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        ControlCenterAction::ToggleAppHarmony => {
                            self.state.settings.dock_app_harmony =
                                !self.state.settings.dock_app_harmony;
                            if !self.state.settings.dock_app_harmony {
                                self.dock_state.set_app_harmony_active(false);
                            }
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        ControlCenterAction::ToggleExternalBorders => {
                            self.state.settings.style_external_windows =
                                !self.state.settings.style_external_windows;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            if self.state.settings.style_external_windows {
                                let pal = self.state.settings.palette();
                                Win32Shell::apply_macos_dwm_style_to_apps(
                                    &hwnds,
                                    pal.surface,
                                    pal.border,
                                );
                            } else {
                                Win32Shell::reset_macos_dwm_style_on_apps(&hwnds);
                            }
                            self.cc_dirty = true;
                        }
                        ControlCenterAction::OpenSettings => {
                            self.show_settings_window();
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                if let Some(cc) = &mut self.cc {
                    cc.set_shown(false);
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(cc)) = (&self.gpu_core, &mut self.cc) {
                    if cc.handle_resize(core, new_size) {
                        self.cc_dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(core), Some(cc)) = (&self.gpu_core, &mut self.cc) {
                    let sz = cc.window.inner_size();
                    cc.handle_resize(core, sz);
                    self.cc_dirty = true;
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(cc)) = (&mut self.gpu_core, &mut self.cc) {
                    let sf = cc.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(cc.pos_phys, cc.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.cc_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.cc_scale.value,
                        self.cc_opacity.value,
                        &mut cc.scene,
                    );
                    cc.render_and_present(core);
                    self.cc_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_switcher_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                self.close_switcher();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(sw) = &self.switcher {
                    let sf = sw.window.scale_factor() as f32;
                    self.switcher_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.switcher_state.hovered = true;
                    self.switcher_dirty = true;
                    sw.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.switcher_state.hovered = false;
                self.switcher_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.switcher_state.cursor_log;
                if let Some(act) = self.switcher_state.hit_test(lx, ly) {
                    match act {
                        SwitcherAction::FocusApp(hwnd) => {
                            self.close_switcher();
                            Win32Shell::focus_or_toggle_window(hwnd);
                        }
                        SwitcherAction::CloseApp(hwnd) => {
                            Win32Shell::close_external_window(hwnd);
                            self.switcher_state.apps.retain(|a| a.hwnd != hwnd);
                            if self.switcher_state.selected >= self.switcher_state.apps.len() {
                                self.switcher_state.selected = 0;
                            }
                            self.layout_switcher_window();
                            self.switcher_dirty = true;
                        }
                        SwitcherAction::TileAllBsp => {
                            let sf = self
                                .switcher
                                .as_ref()
                                .map(|s| s.window.scale_factor() as f32)
                                .unwrap_or(1.5);
                            self.close_switcher();
                            let hwnds = self.all_zly_hwnds();
                            Win32Shell::tile_windows_bsp(&hwnds, (10.0 * sf).round() as i32);
                        }
                        SwitcherAction::SnapSelected(mode) => {
                            let sf = self
                                .switcher
                                .as_ref()
                                .map(|s| s.window.scale_factor() as f32)
                                .unwrap_or(1.5);
                            let target = self
                                .switcher_state
                                .selected_hwnd()
                                .or((self.last_external_fg_hwnd != 0)
                                    .then_some(self.last_external_fg_hwnd));
                            self.close_switcher();
                            if let Some(hwnd) = target {
                                Win32Shell::snap_window(hwnd, mode, (10.0 * sf).round() as i32);
                                if let Some(companion) = mode.companion_zone() {
                                    self.open_snap_assist(companion, hwnd);
                                }
                            }
                        }
                        SwitcherAction::MinimizeAll => {
                            self.close_switcher();
                            let hwnds = self.all_zly_hwnds();
                            Win32Shell::minimize_all_user_windows(&hwnds);
                        }
                        SwitcherAction::SetStyle(style) => {
                            if self.state.settings.mission_control_style != style {
                                self.state.settings.mission_control_style = style;
                                save_settings(&self.state.settings);
                                self.switcher_thumbs.clear();
                                self.switcher_state.live_thumb_ok.clear();
                                self.layout_switcher_window();
                                self.mark_all_dirty();
                            }
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                ..
            } => {
                self.close_switcher();
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key, state: ElementState::Pressed, .. },
                ..
            } => match logical_key {
                Key::Named(NamedKey::ArrowRight) | Key::Named(NamedKey::Tab) => {
                    self.switcher_state.step_selection(1);
                    self.switcher_dirty = true;
                }
                Key::Named(NamedKey::ArrowLeft) => {
                    self.switcher_state.step_selection(-1);
                    self.switcher_dirty = true;
                }
                Key::Named(NamedKey::Enter) => {
                    if let Some(hwnd) = self.switcher_state.selected_hwnd() {
                        self.close_switcher();
                        Win32Shell::focus_or_toggle_window(hwnd);
                    }
                }
                _ => {}
            },
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(sw)) = (&self.gpu_core, &mut self.switcher) {
                    if sw.handle_resize(core, new_size) {
                        let sf = sw.window.scale_factor() as f32;
                        self.switcher_state.width_log = new_size.width as f32 / sf;
                        self.switcher_state.height_log = new_size.height as f32 / sf;
                        self.switcher_dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.layout_switcher_window();
                self.switcher_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(sw)) = (&mut self.gpu_core, &mut self.switcher) {
                    let sf = sw.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(sw.pos_phys, sw.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.switcher_state.build_scene(
                        &core.renderer,
                        &mut self.state.icon_loader,
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        &mut sw.scene,
                    );
                    sw.render_and_present(core);
                    // Sync zero-copy live 60-240Hz DWM thumbnails inside the rendered preview slots!
                    let live_ok = if sw.visible
                        && self.state.settings.mission_control_style
                            == crate::storage::MissionControlStyle::LivePreview
                    {
                        self.switcher_thumbs
                            .sync(&self.switcher_state.live_thumb_placements)
                    } else {
                        self.switcher_thumbs.clear();
                        Vec::new()
                    };
                    if live_ok != self.switcher_state.live_thumb_ok {
                        self.switcher_state.live_thumb_ok = live_ok;
                        self.switcher_dirty = true;
                        sw.window.request_redraw();
                    } else {
                        self.switcher_dirty = false;
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_snap_overlay_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(so)) = (&self.gpu_core, &mut self.snap_overlay)
                    && so.handle_resize(core, new_size)
                {
                    self.snap_overlay_dirty = true;
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(so)) = (&mut self.gpu_core, &mut self.snap_overlay) {
                    let sf = so.window.scale_factor() as f32;
                    let mon_w_log = so.size_phys[0] as f32 / sf;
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
            _ => {}
        }
    }

    pub(crate) fn handle_snap_assist_event(&mut self, event: WindowEvent) {
        use crate::snap_overlay::SnapAssistAction;
        match event {
            WindowEvent::Focused(false) => {
                self.close_snap_assist();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(sa) = &self.snap_assist {
                    let sf = sa.window.scale_factor() as f32;
                    self.snap_assist_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.snap_assist_state.hovered = true;
                    self.snap_assist_dirty = true;
                    sa.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.snap_assist_state.hovered = false;
                self.snap_assist_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.snap_assist_state.cursor_log;
                if let Some(act) = self.snap_assist_state.hit_test(lx, ly) {
                    match act {
                        SnapAssistAction::PickWindow(hwnd) => {
                            let zone = self.snap_assist_state.target_zone;
                            let sf = self
                                .snap_assist
                                .as_ref()
                                .map(|w| w.window.scale_factor() as f32)
                                .unwrap_or(1.5);
                            self.close_snap_assist();
                            Win32Shell::snap_window(hwnd, zone, (10.0 * sf).round() as i32);
                        }
                        SnapAssistAction::Dismiss => {
                            self.close_snap_assist();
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
                self.close_snap_assist();
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(sa)) = (&self.gpu_core, &mut self.snap_assist)
                    && sa.handle_resize(core, new_size)
                {
                    let sf = sa.window.scale_factor() as f32;
                    self.snap_assist_state.width_log = new_size.width as f32 / sf;
                    self.snap_assist_state.height_log = new_size.height as f32 / sf;
                    self.snap_assist_dirty = true;
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(sa)) = (&mut self.gpu_core, &mut self.snap_assist) {
                    let sf = sa.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(sa.pos_phys, sa.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.snap_assist_state.build_scene(
                        &core.renderer,
                        &mut self.state.icon_loader,
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.snap_assist_scale.value,
                        self.snap_assist_opacity.value,
                        &mut sa.scene,
                    );
                    sa.render_and_present(core);
                    let live_ok = if sa.visible
                        && self.state.settings.mission_control_style
                            == crate::storage::MissionControlStyle::LivePreview
                    {
                        self.snap_assist_thumbs
                            .sync(&self.snap_assist_state.live_thumb_placements)
                    } else {
                        self.snap_assist_thumbs.clear();
                        Vec::new()
                    };
                    if live_ok != self.snap_assist_state.live_thumb_ok {
                        self.snap_assist_state.live_thumb_ok = live_ok;
                        self.snap_assist_dirty = true;
                        sa.window.request_redraw();
                    } else {
                        self.snap_assist_dirty = false;
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn dispatch_topbar_action(
        &mut self,
        event_loop: &ActiveEventLoop,
        act: TopBarAction,
    ) {
        match act {
            TopBarAction::TogglePowerMenu(ax) => self.toggle_power_menu(ax),
            TopBarAction::OpenSettings => self.toggle_settings_window(),
            TopBarAction::ToggleSpotlight => self.toggle_spotlight(),
            TopBarAction::ToggleControlCenter => self.toggle_control_center(),
            TopBarAction::ToggleNotificationCenter => self.toggle_notification_center(),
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
            TopBarAction::ToggleOverflow(ax) => self.toggle_overflow_popover(ax),
            TopBarAction::CycleOverflowPage => {
                let now = self.state.start_time.elapsed().as_secs_f32();
                self.topbar_state.cycle_inline_page(now);
                self.topbar_dirty = true;
                if let Some(tb) = &self.topbar
                    && tb.visible
                {
                    tb.window.request_redraw();
                }
            }
            TopBarAction::QuitShell => self.quit_shell(event_loop),
        }
    }

    pub(crate) fn handle_overflow_pop_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(w) = &mut self.overflow_pop {
                    w.set_shown(false);
                }
                if self.topbar_state.overflow_open {
                    self.topbar_state.overflow_open = false;
                    self.topbar_dirty = true;
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(ov) = &self.overflow_pop {
                    let sf = ov.window.scale_factor() as f32;
                    self.overflow_pop_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.overflow_pop_state.hovered = true;
                    self.overflow_pop_dirty = true;
                    ov.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.overflow_pop_state.hovered = false;
                self.overflow_pop_dirty = true;
                if let Some(ov) = &self.overflow_pop {
                    ov.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.overflow_pop_state.cursor_log;
                if let Some(act) = self.overflow_pop_state.hit_test(lx, ly) {
                    if let Some(w) = &mut self.overflow_pop {
                        w.set_shown(false);
                    }
                    self.topbar_state.overflow_open = false;
                    self.topbar_dirty = true;
                    self.dispatch_topbar_action(event_loop, act);
                    self.sync_backdrop_exclude_rects();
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
                if let Some(w) = &mut self.overflow_pop {
                    w.set_shown(false);
                }
                self.topbar_state.overflow_open = false;
                self.topbar_dirty = true;
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(ov)) = (&self.gpu_core, &mut self.overflow_pop) {
                    if ov.handle_resize(core, new_size) {
                        self.overflow_pop_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let (want_w, want_h) = self
                    .overflow_pop_state
                    .preferred_size_log(self.state.settings.topbar_overflow_style);
                Self::sync_popover_bounds(&self.gpu_core, &mut self.overflow_pop, want_w, want_h, None);
                self.overflow_pop_dirty = true;
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(ov)) = (&mut self.gpu_core, &mut self.overflow_pop) {
                    let sf = ov.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(ov.pos_phys, ov.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.overflow_pop_state.build_scene(
                        &core.renderer,
                        &mut self.state.icon_loader,
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.overflow_pop_scale.value,
                        self.overflow_pop_opacity.value,
                        &mut ov.scene,
                    );
                    ov.render_and_present(core);
                    self.overflow_pop_dirty = false;
                }
            }
            _ => {}
        }
    }

}
