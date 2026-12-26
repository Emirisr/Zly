//! Primary Spotlight and File Browser window event handling.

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
    AppState, DEFAULT_H, DEFAULT_W, FOOTER_H, HEADER_H, HitAction, LIST_PAD_Y, MIN_H, MIN_W,
    PREVIEW_W, PendingWindowOp, ROW_H, SIDEBAR_W, SettingsDragSlider, ViewMode,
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
    pub(crate) fn handle_spotlight_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::Focused(true) => {
                self.state.restore_from_minimize();
            }
            WindowEvent::Focused(false) => {
                self.state.dragging_window_offset = None;
                self.state.dragging_scrollbar = false;
                self.state.dragging_settings_slider = None;
                self.state.dragging_place = None;
                self.state.pressed_id = None;
            }
            WindowEvent::CloseRequested => self.state.start_macos_close(),
            WindowEvent::ModifiersChanged(m) => self.state.modifiers = m,
            WindowEvent::CursorMoved { position, .. } => {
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
                    return;
                }
                let Some(sf) = self.spotlight.as_ref().map(|sp| sp.window.scale_factor() as f32) else {
                    return;
                };
                let lx = position.x as f32 / sf;
                let ly = position.y as f32 / sf;
                self.state.cursor_px = [lx, ly];

                // Drag-to-reorder sidebar Places smoothly (scroll-aware)!
                if let Some(drag_idx) = self.state.dragging_place
                    && lx <= SIDEBAR_W
                {
                    let rel = ((ly - crate::spotlight::PLACES_TOP_Y)
                        / crate::spotlight::PLACE_ROW_STEP)
                        .floor() as isize;
                    let target = (self.state.places_scroll as isize + rel)
                        .clamp(1, (self.state.places.len().saturating_sub(1)) as isize)
                        as usize;
                    if target != drag_idx && drag_idx > 0 {
                        self.state.places.swap(drag_idx, target);
                        self.state.dragging_place = Some(target);
                        save_places(&self.state.places);
                    }
                }

                if self.state.dragging_scrollbar && self.state.scrollbar_track.h > 1.0 {
                    let frac = ((ly - self.state.scrollbar_track.y)
                        / self.state.scrollbar_track.h)
                        .clamp(0.0, 1.0);
                    self.state.scroll_y.snap_to(frac * self.state.max_scroll());
                }

                // Live 144Hz dragging for Global Liquid % and Dock Liquid % sliders!
                if let Some(drag_sl) = self.state.dragging_settings_slider {
                    match drag_sl {
                        SettingsDragSlider::GlobalLiquid if self.state.global_liquid_track.w > 1.0 => {
                            let f = ((lx - self.state.global_liquid_track.x)
                                / self.state.global_liquid_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::DockLiquid if self.state.dock_liquid_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_liquid_track.x)
                                / self.state.dock_liquid_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::PopoverGlass if self.state.popover_glass_track.w > 1.0 => {
                            let f = ((lx - self.state.popover_glass_track.x)
                                / self.state.popover_glass_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.popover_glass_percent = (f * 100.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::TopBarGlass if self.state.topbar_glass_track.w > 1.0 => {
                            let f = ((lx - self.state.topbar_glass_track.x)
                                / self.state.topbar_glass_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.topbar_dirty = true;
                            self.state.dirty = true;
                        }
                        SettingsDragSlider::DockCapsule if self.state.dock_capsule_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_capsule_track.x)
                                / self.state.dock_capsule_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_capsule_height = (50.0 + f * 58.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.sync_dock_window_bounds();
                            self.sync_desktop_work_area();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::DockSize if self.state.dock_size_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_size_track.x)
                                / self.state.dock_size_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_icon_size = (28.0 + f * 40.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsDragSlider::DockMag if self.state.dock_mag_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_mag_track.x)
                                / self.state.dock_mag_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_magnification = (f * 100.0).round() as u8;
                            if self.state.settings.dock_magnification > 0 {
                                self.state.settings.dock_mag_enabled = true;
                            }
                            self.settings_saver.mark_dirty();
                            self.dock_state.trigger_settings_preview();
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        SettingsDragSlider::DockMagSpread if self.state.dock_mag_spread_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_mag_spread_track.x)
                                / self.state.dock_mag_spread_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_mag_spread = (10.0 + f * 90.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.dock_state.trigger_settings_preview();
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        SettingsDragSlider::DockMagLift if self.state.dock_mag_lift_track.w > 1.0 => {
                            let f = ((lx - self.state.dock_mag_lift_track.x)
                                / self.state.dock_mag_lift_track.w)
                                .clamp(0.0, 1.0);
                            self.state.settings.dock_mag_lift = (f * 20.0).round() as u8;
                            self.settings_saver.mark_dirty();
                            self.dock_state.trigger_settings_preview();
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        _ => {}
                    }
                }

                self.state.dirty = true;
                if let Some(spot) = &self.spotlight {
                    spot.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.state.dragging_window_offset = None;
                self.state.dragging_scrollbar = false;
                self.state.dragging_settings_slider = None;
                self.state.dragging_place = None;
                self.state.pressed_id = None;
                self.settings_saver.flush_now(&self.state.settings);
                self.state.dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (lx, ly) = (self.state.cursor_px[0], self.state.cursor_px[1]);
                self.state.armed_for_launch = true;

                let matched = self
                    .state
                    .hit_boxes
                    .iter()
                    .find(|(r, _)| r.contains(lx, ly))
                    .map(|(_, a)| a.clone());

                if let Some(action) = matched {
                    self.state.pressed_id = Some(AppState::action_hover_id(&action));
                    match action {
                        HitAction::CloseWindow => self.state.start_macos_close(),
                        HitAction::MinimizeWindow => self.state.start_macos_minimize(),
                        HitAction::MaximizeWindow => {
                            if let Some(spot) = &self.spotlight {
                                let m = spot.window.is_maximized();
                                spot.window.set_maximized(!m);
                            }
                        }
                        HitAction::SelectPlace(pi) => {
                            if pi > 0 {
                                self.state.dragging_place = Some(pi);
                            }
                            if let Some(p) = self.state.places.get(pi).cloned() {
                                let next = match p.kind {
                                    PlaceKind::Spotlight => ViewMode::Spotlight,
                                    PlaceKind::Apps => ViewMode::Apps,
                                    PlaceKind::Folder(pb) => ViewMode::Folder(pb),
                                };
                                self.state.navigate_to(next, true);
                            }
                        }
                        HitAction::MovePlaceUp(pi) => self.state.move_place(pi, -1),
                        HitAction::MovePlaceDown(pi) => self.state.move_place(pi, 1),
                        HitAction::RemovePlace(pi) => self.state.remove_place(pi),
                        HitAction::PinCurrentFolder => self.state.pin_current_folder(),
                        HitAction::AddPlaceFolder(_) => {
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = Win32Extras::pick_folder_dialog(
                                    "Add Folder to Spotlight Places",
                                ) {
                                    let _ = proxy.send_event(ZlyUserEvent::FilePicked {
                                        target: crate::window_host::FilePickerTarget::AddSpotlightPlace,
                                        path,
                                    });
                                }
                            });
                        }
                        HitAction::OpenSettings => {
                            if self.state.mode == ViewMode::Settings {
                                self.state.navigate_back();
                            } else {
                                self.state.navigate_to(ViewMode::Settings, true);
                            }
                        }
                        HitAction::SelectSettingsTab(tab) => {
                            self.state.settings_tab = tab;
                            self.state.dirty = true;
                        }
                        HitAction::NavBack => self.state.navigate_back(),
                        HitAction::ClearQuery => {
                            self.state.query.clear();
                            self.state.refresh_items();
                        }
                        HitAction::CopyMath => self.state.copy_selected_or_math(),
                        HitAction::ActionOpen => {
                            if self.state.activate_selected(false) {
                                self.dismiss_spotlight(event_loop);
                            }
                        }
                        HitAction::ActionExplorer => {
                            let _ = self.state.activate_selected(true);
                        }
                        HitAction::ActionCopyPath => self.state.copy_selected_or_math(),
                        HitAction::ToggleSquircleSetting => {
                            self.state.settings.squircle_icons = !self.state.settings.squircle_icons;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                            if let Some(dk) = &self.dock {
                                dk.window.request_redraw();
                            }
                            if let Some(sp) = &self.spotlight {
                                sp.window.request_redraw();
                            }
                        }
                        HitAction::SetGlobalLiquidSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::GlobalLiquid);
                            if self.state.global_liquid_track.w > 1.0 {
                                let f = ((lx - self.state.global_liquid_track.x)
                                    / self.state.global_liquid_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetDockLiquidSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockLiquid);
                            if self.state.dock_liquid_track.w > 1.0 {
                                let f = ((lx - self.state.dock_liquid_track.x)
                                    / self.state.dock_liquid_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetPopoverGlassSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::PopoverGlass);
                            if self.state.popover_glass_track.w > 1.0 {
                                let f = ((lx - self.state.popover_glass_track.x)
                                    / self.state.popover_glass_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.popover_glass_percent =
                                    (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.state.sync_backdrop_worker();
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetTopBarGlassSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::TopBarGlass);
                            if self.state.topbar_glass_track.w > 1.0 {
                                let f = ((lx - self.state.topbar_glass_track.x)
                                    / self.state.topbar_glass_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.topbar_glass_percent =
                                    (f * 100.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.topbar_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::ToggleDockMagEnabled => {
                            self.state.settings.dock_mag_enabled =
                                !self.state.settings.dock_mag_enabled;
                            save_settings(&self.state.settings);
                            if self.state.settings.dock_mag_enabled {
                                self.dock_state.trigger_settings_preview();
                            }
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::SetDockCapsuleSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockCapsule);
                            if self.state.dock_capsule_track.w > 1.0 {
                                let f = ((lx - self.state.dock_capsule_track.x)
                                    / self.state.dock_capsule_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_capsule_height =
                                    (50.0 + f * 58.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.sync_dock_window_bounds();
                                self.sync_desktop_work_area();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::SetDockSizeSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockSize);
                            if self.state.dock_size_track.w > 1.0 {
                                let f = ((lx - self.state.dock_size_track.x)
                                    / self.state.dock_size_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_icon_size =
                                    (28.0 + f * 40.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.sync_dock_window_bounds();
                                self.dock_hit_region = None;
                                self.mark_all_dirty();
                            }
                        }
                        HitAction::ToggleDockSpotlightSetting => {
                            self.state.settings.show_dock_spotlight =
                                !self.state.settings.show_dock_spotlight;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state
                                .sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleDockSettingsIconSetting => {
                            self.state.settings.show_dock_settings =
                                !self.state.settings.show_dock_settings;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state
                                .sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleDockTooltipsSetting => {
                            self.state.settings.show_dock_tooltips =
                                !self.state.settings.show_dock_tooltips;
                            save_settings(&self.state.settings);
                            self.dock_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::ToggleReserveDockSpaceSetting => {
                            self.state.settings.reserve_dock_work_area =
                                !self.state.settings.reserve_dock_work_area;
                            save_settings(&self.state.settings);
                            self.sync_desktop_work_area();
                            self.state.dirty = true;
                        }
                        HitAction::RestoreDockAppsSetting => {
                            self.state.settings.show_dock_spotlight = true;
                            self.state.settings.show_dock_settings = true;
                            self.state.settings.hidden_pinned_apps.clear();
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state
                                .sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.state.show_toast("Restored all Dock items");
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleBlockSnapBarSetting => {
                            self.state.settings.block_windows_snap_bar =
                                !self.state.settings.block_windows_snap_bar;
                            save_settings(&self.state.settings);
                            if self.state.settings.block_windows_snap_bar {
                                self.guard.track_win_arranging();
                                Win32Shell::set_win_arranging(false);
                            } else {
                                Win32Shell::set_win_arranging(true);
                            }
                            self.state.dirty = true;
                        }
                        HitAction::ToggleRecycleBinSetting => {
                            let next_hidden = !Win32Shell::is_recycle_bin_hidden();
                            Win32Shell::set_recycle_bin_hidden(next_hidden);
                            self.state.show_toast(if next_hidden {
                                "Recycle Bin hidden from Desktop"
                            } else {
                                "Recycle Bin restored on Desktop"
                            });
                            self.desktop_menu_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::SetDockMagSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockMag);
                            if self.state.dock_mag_track.w > 1.0 {
                                let f = ((lx - self.state.dock_mag_track.x)
                                    / self.state.dock_mag_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_magnification = (f * 100.0).round() as u8;
                                if self.state.settings.dock_magnification > 0 {
                                    self.state.settings.dock_mag_enabled = true;
                                }
                                save_settings(&self.state.settings);
                                self.dock_state.trigger_settings_preview();
                                self.dock_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::SetDockMagSpreadSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockMagSpread);
                            if self.state.dock_mag_spread_track.w > 1.0 {
                                let f = ((lx - self.state.dock_mag_spread_track.x)
                                    / self.state.dock_mag_spread_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_mag_spread =
                                    (10.0 + f * 90.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.dock_state.trigger_settings_preview();
                                self.dock_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::SetDockMagLiftSlider => {
                            self.state.dragging_settings_slider =
                                Some(SettingsDragSlider::DockMagLift);
                            if self.state.dock_mag_lift_track.w > 1.0 {
                                let f = ((lx - self.state.dock_mag_lift_track.x)
                                    / self.state.dock_mag_lift_track.w)
                                    .clamp(0.0, 1.0);
                                self.state.settings.dock_mag_lift = (f * 20.0).round() as u8;
                                save_settings(&self.state.settings);
                                self.dock_state.trigger_settings_preview();
                                self.dock_dirty = true;
                                self.state.dirty = true;
                            }
                        }
                        HitAction::SetSurfaceTheme(theme) => {
                            self.state.settings.surface_theme = theme;
                            self.state.settings.dock_theme = theme;
                            save_settings(&self.state.settings);
                            if self.state.settings.style_external_windows {
                                let hwnds = self.all_zly_hwnds();
                                let pal = self.state.settings.palette();
                                Win32Shell::apply_macos_dwm_style_to_apps(
                                    &hwnds,
                                    pal.surface,
                                    pal.border,
                                );
                            }
                            self.mark_all_dirty();
                        }
                        HitAction::SetDockTheme(theme) => {
                            self.state.settings.dock_theme = theme;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        HitAction::ToggleTopBarSetting => {
                            self.state.settings.show_topbar = !self.state.settings.show_topbar;
                            save_settings(&self.state.settings);
                            self.sync_shell_visibility();
                            self.state.dirty = true;
                        }
                        HitAction::ToggleHideTaskbarSetting => {
                            self.state.settings.hide_native_taskbar =
                                !self.state.settings.hide_native_taskbar;
                            save_settings(&self.state.settings);
                            self.apply_taskbar_setting();
                            self.state.dirty = true;
                        }
                        HitAction::ToggleExternalWindowStyleSetting => {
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
                            self.state.dirty = true;
                        }
                        HitAction::ToggleDesktopMenuSetting => {
                            self.state.settings.enable_desktop_context_menu =
                                !self.state.settings.enable_desktop_context_menu;
                            self.desktop_rclick_hook
                                .set_enabled(self.state.settings.enable_desktop_context_menu);
                            save_settings(&self.state.settings);
                            self.state.dirty = true;
                        }
                        HitAction::ToggleWindowChromeSetting => {
                            self.state.settings.show_topbar_date =
                                !self.state.settings.show_topbar_date;
                            save_settings(&self.state.settings);
                            self.topbar_dirty = true;
                            self.state.dirty = true;
                        }
                        HitAction::ToggleGenieAnimSetting => {
                            self.state.settings.enable_genie_animation =
                                !self.state.settings.enable_genie_animation;
                            self.minimize_hook
                                .set_enabled(self.state.settings.enable_genie_animation);
                            if self.state.settings.enable_genie_animation {
                                self.guard.track_min_animate();
                                Win32Shell::set_min_animate(false);
                            } else {
                                self.guard.restore_min_animate_now();
                            }
                            save_settings(&self.state.settings);
                            self.state.dirty = true;
                        }
                        HitAction::ToggleZlyNotificationsSetting => {
                            self.state.settings.enable_zly_notifications =
                                !self.state.settings.enable_zly_notifications;
                            save_settings(&self.state.settings);
                            self.wpn_watcher.set_enabled(
                                !self.game_yield_active
                                    && self.state.settings.enable_zly_notifications,
                            );
                            if self.state.settings.enable_zly_notifications
                                && self.state.settings.suppress_windows_native_toasts
                            {
                                self.guard.track_windows_toasts();
                                Win32Shell::set_windows_toasts_enabled(true);
                                self.wpn_watcher.set_suppress_native(true);
                            } else {
                                self.wpn_watcher.set_suppress_native(false);
                                self.guard.restore_windows_toasts_now();
                            }
                            self.state.dirty = true;
                        }
                        HitAction::TestNotificationBanner => {
                            let (sample_app, sample_icon) = Win32Shell::resolve_app_icon_key("WhatsApp")
                                .map(|k| ("WhatsApp", Some(k)))
                                .or_else(|| Win32Shell::resolve_app_icon_key("Chrome").map(|k| ("Chrome", Some(k))))
                                .unwrap_or(("Explorer", Win32Shell::resolve_app_icon_key("Explorer")));
                            self.push_zly_notification(CapturedNotification::local(
                                sample_app,
                                "Sample Notification",
                                "Calm Liquid Glass with native app icon.",
                                sample_icon,
                                None,
                            ));
                        }
                        HitAction::ToggleStartupSetting => {
                            let next = !Win32Shell::is_launch_at_startup_enabled();
                            if Win32Shell::set_launch_at_startup(next) {
                                self.state.show_toast(if next {
                                    "Enabled instant startup at Windows login"
                                } else {
                                    "Disabled Windows login startup"
                                });
                            }
                            self.state.dirty = true;
                        }
                        HitAction::ResetPlacesSetting => {
                            self.state.reset_places_to_default();
                        }
                    }
                    return;
                }

                if self.state.scrollbar_track.w > 0.0
                    && self.state.scrollbar_track.contains(lx, ly)
                {
                    self.state.dragging_scrollbar = true;
                    let frac = ((ly - self.state.scrollbar_track.y)
                        / self.state.scrollbar_track.h)
                        .clamp(0.0, 1.0);
                    self.state.scroll_y.set_target(frac * self.state.max_scroll());
                    self.state.dirty = true;
                    return;
                }

                if ly <= HEADER_H {
                    if let Some((cx, cy)) = Win32Platform::cursor_screen_pos() {
                        self.state.dragging_window_offset = Some((
                            cx - self.state.win_pos_phys[0],
                            cy - self.state.win_pos_phys[1],
                        ));
                        self.state.dirty = true;
                    }
                    return;
                }

                if self.state.mode == ViewMode::Settings {
                    return;
                }

                let show_preview = self.state.win_w >= 860.0;
                let center_right = if show_preview {
                    self.state.win_w - PREVIEW_W
                } else {
                    self.state.win_w
                };
                let list_top = HEADER_H + if self.state.math_answer.is_some() { 56.0 } else { 0.0 };
                if lx >= SIDEBAR_W
                    && lx < center_right - 12.0
                    && ly >= list_top
                    && ly < self.state.win_h - FOOTER_H
                {
                    let content_y = ly - list_top + self.state.scroll_y.value - LIST_PAD_Y;
                    if content_y >= 0.0 {
                        let row = (content_y / ROW_H) as usize;
                        if row < self.state.items.len() {
                            let now = Instant::now();
                            let is_double = self.state.last_click.is_some_and(|(pr, t)| {
                                pr == row && now.duration_since(t).as_millis() < 420
                            });
                            self.state.last_click = Some((row, now));

                            if is_double {
                                if self.state.activate_selected(false) {
                                    self.dismiss_spotlight(event_loop);
                                }
                            } else {
                                self.state.selected = row;
                                self.state.ensure_selected_visible();
                                self.state.update_quick_look();
                                self.state.dirty = true;
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.state.cursor_px[0] < SIDEBAR_W {
                    let rows = match delta {
                        MouseScrollDelta::LineDelta(_, y) => {
                            if y > 0.0 { -1 } else if y < 0.0 { 1 } else { 0 }
                        }
                        MouseScrollDelta::PixelDelta(p) => {
                            if p.y > 4.0 { -1 } else if p.y < -4.0 { 1 } else { 0 }
                        }
                    };
                    if rows != 0 {
                        self.state.scroll_places_by(rows);
                    }
                } else {
                    let px = match delta {
                        MouseScrollDelta::LineDelta(_, y) => -y * ROW_H * 2.2,
                        MouseScrollDelta::PixelDelta(p) => -(p.y as f32),
                    };
                    self.state.scroll_by(px);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state,
                        repeat,
                        text,
                        ..
                    },
                ..
            } => {
                if state == ElementState::Released {
                    if self
                        .state
                        .window_ready_at
                        .is_some_and(|t| t.elapsed().as_millis() >= 150)
                    {
                        self.state.armed_for_launch = true;
                    }
                    return;
                }

                let mods = self.state.modifiers.state();
                if logical_key == Key::Named(NamedKey::Escape) {
                    if self.state.mode == ViewMode::Settings {
                        self.state.navigate_back();
                    } else if !self.state.query.is_empty() && !mods.control_key() {
                        self.state.query.clear();
                        self.state.refresh_items();
                    } else {
                        self.state.start_macos_close();
                    }
                    return;
                }

                if self.state.mode == ViewMode::Settings {
                    return;
                }

                if mods.control_key()
                    && let Key::Character(ref c) = logical_key
                    && c.eq_ignore_ascii_case("c")
                {
                    self.state.copy_selected_or_math();
                    return;
                }

                match logical_key {
                    Key::Named(NamedKey::ArrowDown) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(1);
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(-1);
                    }
                    Key::Named(NamedKey::PageDown) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(8);
                    }
                    Key::Named(NamedKey::PageUp) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(-8);
                    }
                    Key::Named(NamedKey::Home) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(-(self.state.items.len() as isize));
                    }
                    Key::Named(NamedKey::End) => {
                        self.state.armed_for_launch = true;
                        self.state.move_selection(self.state.items.len() as isize);
                    }
                    Key::Named(NamedKey::ArrowRight) | Key::Named(NamedKey::Tab) => {
                        self.state.armed_for_launch = true;
                        if let Some(item) = self.state.items.get(self.state.selected).cloned()
                            && item.flags.is_dir()
                        {
                            self.state
                                .navigate_to(ViewMode::Folder(PathBuf::from(&item.full_path)), true);
                        }
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        if mods.alt_key() || self.state.query.is_empty() {
                            self.state.navigate_back();
                        }
                    }
                    Key::Named(NamedKey::Enter) => {
                        let ready = self
                            .state
                            .window_ready_at
                            .is_some_and(|t| t.elapsed().as_millis() >= 450);
                        if repeat || !ready || !self.state.armed_for_launch {
                            return;
                        }
                        if self.state.activate_selected(mods.control_key()) {
                            self.dismiss_spotlight(event_loop);
                        }
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.state.armed_for_launch = true;
                        if self.state.query.is_empty() {
                            self.state.navigate_up();
                        } else {
                            if mods.control_key() {
                                self.state.query.clear();
                            } else {
                                self.state.query.pop();
                            }
                            self.state.refresh_items();
                        }
                    }
                    _ => {
                        if !mods.control_key()
                            && !mods.alt_key()
                            && let Some(t) = text
                        {
                            let mut changed = false;
                            for ch in t.chars() {
                                if !ch.is_control() {
                                    self.state.query.push(ch);
                                    changed = true;
                                }
                            }
                            if changed {
                                self.state.armed_for_launch = true;
                                self.state.refresh_items();
                            }
                        }
                    }
                }
            }
            WindowEvent::Moved(pos) => {
                self.state.win_pos_phys = [pos.x, pos.y];
                if let Some(spot) = &mut self.spotlight {
                    spot.pos_phys = [pos.x, pos.y];
                    self.state.update_monitor_bounds(&spot.window);
                }
                self.state.sync_backdrop_worker();
                self.sync_backdrop_exclude_rects();
                self.state.dirty = true;
                if let Some(spot) = &self.spotlight {
                    spot.window.request_redraw();
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(spot)) = (&self.gpu_core, &mut self.spotlight)
                    && new_size.width > 0
                    && new_size.height > 0
                {
                    let sf = spot.window.scale_factor() as f32;
                    self.state.win_w = new_size.width as f32 / sf;
                    self.state.win_h = new_size.height as f32 / sf;
                    self.state.win_size_phys = [new_size.width, new_size.height];
                    spot.size_phys = [new_size.width, new_size.height];
                    self.state.update_monitor_bounds(&spot.window);
                    self.state.sync_backdrop_worker();
                    spot.config.width = new_size.width;
                    spot.config.height = new_size.height;
                    spot.surface.configure(&core.device, &spot.config);
                    self.state.dirty = true;
                    spot.window.request_redraw();
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(core), Some(spot)) = (&self.gpu_core, &mut self.spotlight) {
                    let sz = spot.window.inner_size();
                    if sz.width > 0 && sz.height > 0 {
                        let sf = spot.window.scale_factor() as f32;
                        self.state.win_w = sz.width as f32 / sf;
                        self.state.win_h = sz.height as f32 / sf;
                        self.state.win_size_phys = [sz.width, sz.height];
                        spot.handle_resize(core, sz);
                        self.state.dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(spot)) = (&mut self.gpu_core, &mut self.spotlight) {
                    let sf = spot.window.scale_factor() as f32;
                    self.state
                        .build_scene(&core.renderer, sf, false, &mut spot.scene);
                    spot.render_and_present(core);
                    self.state.dirty = false;
                }
            }
            _ => {}
        }
    }
}
