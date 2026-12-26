//! Dedicated Settings window event handling, sliders, and shortcut recording.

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
    CapturedNotification, HotkeyActionId, HotkeyBinding, KeyChord, MonitorMetrics, ScreenRecorder,
    Win32Extras, Win32Platform, Win32Shell, WindowSnapMode, local_ipv4_address,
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
    SettingsWinAction, SettingsWindowState, SlotEditField,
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
    pub(crate) fn apply_settings_slider(&mut self, kind: SettingsSliderKind, frac: f32) {
        let f = frac.clamp(0.0, 1.0);
        match kind {
            SettingsSliderKind::GlobalLiquid => {
                self.state.settings.liquid_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::DockLiquid => {
                self.state.settings.dock_liquid_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::PopoverGlass => {
                self.state.settings.sync_popover_with_topbar = false;
                self.state.settings.popover_glass_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::TopBarGlass => {
                self.state.settings.topbar_glass_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
            }
            SettingsSliderKind::NotifGlass => {
                self.state.settings.sync_popover_with_topbar = false;
                self.state.settings.notif_glass_percent = (f * 100.0).round() as u8;
                self.state.sync_backdrop_worker();
                self.notif_dirty = true;
            }
            SettingsSliderKind::RimRefract => {
                self.state.settings.rim_refract_pct = (f * 100.0).round() as u8;
                self.state.settings.sync_rim_preset_from_sliders();
            }
            SettingsSliderKind::RimBevel => {
                self.state.settings.rim_bevel_pct = (f * 100.0).round() as u8;
                self.state.settings.sync_rim_preset_from_sliders();
            }
            SettingsSliderKind::RimSpecular => {
                self.state.settings.rim_specular_pct = (f * 100.0).round() as u8;
                self.state.settings.sync_rim_preset_from_sliders();
            }
            SettingsSliderKind::RimDepth => {
                self.state.settings.rim_depth_pct = (f * 100.0).round() as u8;
                self.state.settings.sync_rim_preset_from_sliders();
            }
            SettingsSliderKind::DockCapsuleHeight => {
                self.state.settings.dock_capsule_height = (42.0 + f * 42.0).round() as u8;
                self.sync_dock_window_bounds();
                // 2A: Defer OS AppBar work-area update until mouse release -> ZERO drag storm!
                self.pending_work_area_sync = true;
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockIconSize => {
                self.state.settings.dock_icon_size = (28.0 + f * 36.0).round() as u8;
                self.sync_dock_window_bounds();
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockIconSpacing => {
                self.state.settings.dock_icon_spacing = (f * 28.0).round() as u8;
                self.sync_dock_window_bounds();
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockBottomGap => {
                self.state.settings.dock_bottom_gap = (f * 40.0).round() as u8;
                self.sync_dock_window_bounds();
                // 2A: Defer OS AppBar work-area update until mouse release -> ZERO drag storm!
                self.pending_work_area_sync = true;
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockMagStrength => {
                self.state.settings.dock_magnification = (f * 100.0).round() as u8;
                self.dock_state.trigger_settings_preview();
            }
            SettingsSliderKind::DockMagSpread => {
                self.state.settings.dock_mag_spread = (10.0 + f * 90.0).round() as u8;
                self.dock_state.trigger_settings_preview();
            }
            SettingsSliderKind::DockHarmonyOpacity => {
                self.state.settings.dock_harmony_opacity = (f * 100.0).round() as u8;
                self.dock_hit_region = None;
            }
            SettingsSliderKind::DockMagLift => {
                self.state.settings.dock_mag_lift = (f * 20.0).round() as u8;
                self.dock_state.trigger_settings_preview();
            }
        }
        self.settings_saver.mark_dirty();
        self.mark_all_dirty();
    }

    pub(crate) fn commit_recorded_hotkey(&mut self, target_action: HotkeyActionId, chord: KeyChord) {
        self.settings_win_state.recording_preview = None;
        self.chord_engine.set_recording(false);
        if chord.is_empty() {
            self.settings_win_dirty = true;
            if let Some(sw) = &self.settings_win
                && sw.visible
            {
                sw.window.request_redraw();
            }
            return;
        }
        if let Some(other) = self
            .hotkeys
            .iter()
            .find(|b| b.action != target_action && b.chord == chord)
        {
            self.settings_win_state.hotkey_warning = Some(format!(
                "Conflict: '{}' is already bound to {}",
                chord.format_human(),
                other.action.label()
            ));
            self.settings_win_dirty = true;
            if let Some(sw) = &self.settings_win
                && sw.visible
            {
                sw.window.request_redraw();
            }
            return;
        }
        self.settings_win_state.hotkey_warning = chord
            .os_conflict_warning()
            .map(|w| format!("Bound '{}' — Note: {}", chord.format_human(), w));
        if let Some(slot) = self.hotkeys.iter_mut().find(|b| b.action == target_action) {
            slot.chord = chord;
        } else {
            self.hotkeys.push(HotkeyBinding {
                action: target_action,
                chord,
            });
        }
        save_hotkeys(&self.hotkeys);
        self.chord_engine.update_bindings(self.hotkeys.clone());
        self.settings_win_dirty = true;
        if let Some(sw) = &self.settings_win
            && sw.visible
        {
            sw.window.request_redraw();
        }
    }

    pub(crate) fn handle_settings_win_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                // Do NOT cancel active shortcut recording on temporary focus flicker
                // (e.g. when pressing Alt / Win while building a chord) — Right-Click saves, Esc cancels!
                if self.pending_work_area_sync && self.settings_win_state.dragging_slider.is_none() {
                    self.pending_work_area_sync = false;
                    self.sync_desktop_work_area();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(sf) = self.settings_win.as_ref().map(|sw| sw.window.scale_factor() as f32) {
                    let lx = position.x as f32 / sf;
                    let ly = position.y as f32 / sf;
                    self.settings_win_state.cursor_log = [lx, ly];
                    self.settings_win_state.hovered = true;
                    if let Some(kind) = self.settings_win_state.dragging_slider
                        && let Some(tr) = self.settings_win_state.track_for(kind)
                    {
                        let frac = SettingsWindowState::slider_frac(tr, lx);
                        self.apply_settings_slider(kind, frac);
                    }
                    self.settings_win_dirty = true;
                    if let Some(sw) = &self.settings_win {
                        sw.window.request_redraw();
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.settings_win_state.hovered = false;
                self.settings_win_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.settings_win_state.dragging_slider = None;
                self.settings_win_state.dragging_window_offset = None;
                self.settings_saver.flush_now(&self.state.settings);
                if self.pending_work_area_sync {
                    self.pending_work_area_sync = false;
                    self.sync_desktop_work_area();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.settings_win_state.section
                    == SettingsSection::ModuleDetail(ModuleSubPage::AppShortcuts)
                {
                    let dy = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(p) => p.y as f32 / 32.0,
                    };
                    let max_scroll = self.app_slots.len().saturating_sub(6);
                    if dy < 0.0 && self.settings_win_state.app_slots_scroll < max_scroll {
                        self.settings_win_state.app_slots_scroll += 1;
                        self.settings_win_dirty = true;
                    } else if dy > 0.0 && self.settings_win_state.app_slots_scroll > 0 {
                        self.settings_win_state.app_slots_scroll -= 1;
                        self.settings_win_dirty = true;
                    }
                    if let Some(sw) = &self.settings_win {
                        sw.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let [lx, ly] = self.settings_win_state.cursor_log;
                // Right-click while recording commits & saves the pressed keys (excluding right-click!)
                if let Some(target_action) = self.settings_win_state.recording_hotkey.take() {
                    let committed = self
                        .chord_engine
                        .commit_current_recording()
                        .or_else(|| self.settings_win_state.recording_preview.clone())
                        .unwrap_or_else(|| KeyChord::new(Vec::new()));
                    self.commit_recorded_hotkey(target_action, committed);
                    return;
                }
                // Right-click directly on a slot logo resets custom logo back to auto-detected icon!
                if let Some(SettingsWinAction::PickAppSlotLogo(idx)) =
                    self.settings_win_state.hit_test(lx, ly)
                {
                    if let Some(sl) = self.app_slots.get_mut(idx)
                        && sl.custom_icon.take().is_some()
                    {
                        save_app_slots(&self.app_slots);
                        self.topbar_state.app_slots = self.app_slots.clone();
                        self.mark_all_dirty();
                    }
                    return;
                }
                // Right-click directly on any shortcut badge clears it to Unassigned!
                if let Some(SettingsWinAction::StartRecordHotkey(action_id)) =
                    self.settings_win_state.hit_test(lx, ly)
                {
                    if let Some(b) = self.hotkeys.iter_mut().find(|b| b.action == action_id) {
                        b.chord = KeyChord::new(Vec::new());
                    }
                    save_hotkeys(&self.hotkeys);
                    self.chord_engine.update_bindings(self.hotkeys.clone());
                    self.settings_win_state.hotkey_warning = None;
                    self.settings_win_dirty = true;
                } else if ly <= 44.0 {
                    let ax = self
                        .settings_win
                        .as_ref()
                        .map(|w| w.pos_phys[0] as f32 / w.window.scale_factor() as f32 + lx)
                        .unwrap_or(100.0);
                    self.toggle_power_menu(ax);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.settings_win_state.cursor_log;
                let hit = self.settings_win_state.hit_test(lx, ly);
                // Commit any active inline slot text edit cleanly when clicking elsewhere!
                if let Some((eidx, efield)) = self.settings_win_state.editing_slot {
                    let clicking_same = matches!(
                        hit,
                        Some(SettingsWinAction::EditAppSlotField(i, f)) if i == eidx && f == efield
                    );
                    if !clicking_same {
                        self.commit_slot_inline_edit();
                    }
                }
                if self.settings_win_state.recording_hotkey.is_some() {
                    let has_keys = self
                        .settings_win_state
                        .recording_preview
                        .as_ref()
                        .is_some_and(|c| !c.is_empty());
                    if has_keys {
                        // Left-click after pressing keys ALSO saves the chord cleanly!
                        if let Some(target_action) =
                            self.settings_win_state.recording_hotkey.take()
                        {
                            let committed = self
                                .chord_engine
                                .commit_current_recording()
                                .or_else(|| self.settings_win_state.recording_preview.clone())
                                .unwrap_or_else(|| KeyChord::new(Vec::new()));
                            self.commit_recorded_hotkey(target_action, committed);
                        }
                        return;
                    }
                    if !matches!(hit, Some(SettingsWinAction::StartRecordHotkey(_))) {
                        self.settings_win_state.recording_hotkey = None;
                        self.settings_win_state.recording_preview = None;
                        self.chord_engine.set_recording(false);
                        self.settings_win_dirty = true;
                    }
                }
                if let Some(act) = hit {
                    match act {
                        SettingsWinAction::CloseWindow => {
                            self.settings_win_state.recording_hotkey = None;
                            self.settings_win_state.recording_preview = None;
                            self.chord_engine.set_recording(false);
                            self.settings_win_state.dragging_slider = None;
                            self.settings_win_state.dragging_window_offset = None;
                            if let Some(sw) = &mut self.settings_win {
                                sw.set_shown(false);
                            }
                            self.dock_state.settings_running = None;
                            self.sync_settings_dock_presence();
                            self.sync_backdrop_exclude_rects();
                        }
                        SettingsWinAction::NavBack => {
                            if self.settings_win_state.go_back() {
                                self.settings_win_dirty = true;
                            }
                        }
                        SettingsWinAction::NavForward => {
                            if self.settings_win_state.go_forward() {
                                self.settings_win_dirty = true;
                            }
                        }
                        SettingsWinAction::SelectSection(sec) => {
                            self.settings_win_state.navigate_to(sec);
                            self.settings_win_dirty = true;
                        }
                        SettingsWinAction::SelectShortcutCategory(cat) => {
                            self.settings_win_state.shortcut_cat = cat;
                            self.settings_win_dirty = true;
                        }
                        SettingsWinAction::SetUnifiedTheme(theme) => {
                            self.apply_unified_theme(theme);
                        }
                        SettingsWinAction::SetPopoverTheme(opt_theme) => {
                            self.state.settings.popover_theme = opt_theme;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxNewFolder => {
                            self.state.settings.desktop_menu.show_new_folder =
                                !self.state.settings.desktop_menu.show_new_folder;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxNewTextFile => {
                            self.state.settings.desktop_menu.show_new_text_file =
                                !self.state.settings.desktop_menu.show_new_text_file;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxSpotlight => {
                            self.state.settings.desktop_menu.show_spotlight =
                                !self.state.settings.desktop_menu.show_spotlight;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxTerminal => {
                            self.state.settings.desktop_menu.show_terminal =
                                !self.state.settings.desktop_menu.show_terminal;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxDesktopFolder => {
                            self.state.settings.desktop_menu.show_desktop_folder =
                                !self.state.settings.desktop_menu.show_desktop_folder;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxCycleGlass => {
                            self.state.settings.desktop_menu.show_cycle_glass =
                                !self.state.settings.desktop_menu.show_cycle_glass;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxZlySettings => {
                            self.state.settings.desktop_menu.show_zly_settings =
                                !self.state.settings.desktop_menu.show_zly_settings;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxPersonalize => {
                            self.state.settings.desktop_menu.show_personalize =
                                !self.state.settings.desktop_menu.show_personalize;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxRefresh => {
                            self.state.settings.desktop_menu.show_refresh =
                                !self.state.settings.desktop_menu.show_refresh;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxItemTerminal => {
                            self.state.settings.desktop_menu.show_item_terminal =
                                !self.state.settings.desktop_menu.show_item_terminal;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxItemReveal => {
                            self.state.settings.desktop_menu.show_item_reveal =
                                !self.state.settings.desktop_menu.show_item_reveal;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxItemCopyPath => {
                            self.state.settings.desktop_menu.show_item_copy_path =
                                !self.state.settings.desktop_menu.show_item_copy_path;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCtxItemProperties => {
                            self.state.settings.desktop_menu.show_item_properties =
                                !self.state.settings.desktop_menu.show_item_properties;
                            crate::storage::save_desktop_menu_config(&self.state.settings.desktop_menu);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::AddCtxCustomFile => {
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = Win32Extras::pick_file_dialog(
                                    "Select App, File, or Script for Right-Click Menu",
                                ) {
                                    let _ = proxy.send_event(ZlyUserEvent::FilePicked {
                                        target: crate::window_host::FilePickerTarget::DesktopMenuCustomItem,
                                        path,
                                    });
                                }
                            });
                        }
                        SettingsWinAction::AddCtxCustomFolder => {
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = Win32Extras::pick_folder_dialog(
                                    "Select Folder for Right-Click Menu",
                                ) {
                                    let _ = proxy.send_event(ZlyUserEvent::FilePicked {
                                        target: crate::window_host::FilePickerTarget::DesktopMenuCustomItem,
                                        path,
                                    });
                                }
                            });
                        }
                        SettingsWinAction::CycleCtxCustomScope(idx) => {
                            if let Some(it) =
                                self.state.settings.desktop_menu.custom_items.get_mut(idx)
                            {
                                it.scope = it.scope.cycle_next();
                                crate::storage::save_desktop_menu_config(
                                    &self.state.settings.desktop_menu,
                                );
                                self.mark_all_dirty();
                            }
                        }
                        SettingsWinAction::RemoveCtxCustomItem(idx) => {
                            if idx < self.state.settings.desktop_menu.custom_items.len() {
                                self.state.settings.desktop_menu.custom_items.remove(idx);
                                crate::storage::save_desktop_menu_config(
                                    &self.state.settings.desktop_menu,
                                );
                                self.mark_all_dirty();
                            }
                        }
                        SettingsWinAction::ResetDesktopMenuDefaults => {
                            self.state.settings.desktop_menu =
                                crate::storage::DesktopMenuConfig::default();
                            crate::storage::save_desktop_menu_config(
                                &self.state.settings.desktop_menu,
                            );
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::SetRimOpticsPreset(preset) => {
                            self.state.settings.apply_rim_preset(preset);
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::SetRimOpticsScope(scope) => {
                            self.state.settings.rim_optics_scope = scope;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::SetPopoverStyle(mode) => {
                            self.state.settings.popover_style = mode;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleSyncPopoverWithTopBar => {
                            self.state.settings.sync_popover_with_topbar =
                                !self.state.settings.sync_popover_with_topbar;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::StartSlider(kind) => {
                            self.settings_win_state.dragging_slider = Some(kind);
                            if let Some(tr) = self.settings_win_state.track_for(kind) {
                                let frac = SettingsWindowState::slider_frac(tr, lx);
                                self.apply_settings_slider(kind, frac);
                            }
                        }
                        SettingsWinAction::SetDockStyle(style) => {
                            self.state.settings.dock_style = style;
                            save_settings(&self.state.settings);
                            self.sync_dock_window_bounds();
                            self.sync_desktop_work_area();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleDockAppHarmony => {
                            self.state.settings.dock_app_harmony =
                                !self.state.settings.dock_app_harmony;
                            if !self.state.settings.dock_app_harmony {
                                self.dock_state.set_app_harmony_active(false);
                            }
                            save_settings(&self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleDockHarmonyBlur => {
                            self.state.settings.dock_harmony_blur =
                                !self.state.settings.dock_harmony_blur;
                            save_settings(&self.state.settings);
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleSquircleIcons => {
                            self.state.settings.squircle_icons = !self.state.settings.squircle_icons;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleExternalWindowBorders => {
                            self.state.settings.style_external_windows =
                                !self.state.settings.style_external_windows;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            if self.state.settings.style_external_windows {
                                let pal = self.state.settings.palette();
                                Win32Shell::apply_macos_dwm_style_to_apps(&hwnds, pal.surface, pal.border);
                            } else {
                                Win32Shell::reset_macos_dwm_style_on_apps(&hwnds);
                            }
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleDockMagEnabled => {
                            self.state.settings.dock_mag_enabled = !self.state.settings.dock_mag_enabled;
                            save_settings(&self.state.settings);
                            self.dock_state.trigger_settings_preview();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleDockTooltips => {
                            self.state.settings.show_dock_tooltips = !self.state.settings.show_dock_tooltips;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleReserveDockWorkArea => {
                            self.state.settings.reserve_dock_work_area =
                                !self.state.settings.reserve_dock_work_area;
                            save_settings(&self.state.settings);
                            self.sync_desktop_work_area();
                            self.dock_hit_region = None;
                            self.sync_backdrop_exclude_rects();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleHideNativeTaskbar => {
                            self.state.settings.hide_native_taskbar =
                                !self.state.settings.hide_native_taskbar;
                            save_settings(&self.state.settings);
                            self.apply_taskbar_setting();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleDockSpotlight => {
                            self.state.settings.show_dock_spotlight = !self.state.settings.show_dock_spotlight;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state.sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::RestoreDockItems => {
                            self.state.settings.hidden_pinned_apps.clear();
                            self.state.settings.show_dock_spotlight = true;
                            save_settings(&self.state.settings);
                            let hwnds = self.all_zly_hwnds();
                            let running = Win32Shell::list_running_apps(&hwnds);
                            self.dock_state.sync_running_apps(&running, &self.state.settings);
                            self.sync_dock_window_bounds();
                            self.dock_hit_region = None;
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleShowTopBar => {
                            self.state.settings.show_topbar = !self.state.settings.show_topbar;
                            save_settings(&self.state.settings);
                            self.sync_shell_visibility();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarHealth => {
                            self.state.settings.show_topbar_health = !self.state.settings.show_topbar_health;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarCpu => {
                            self.state.settings.show_topbar_cpu = !self.state.settings.show_topbar_cpu;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarGpu => {
                            self.state.settings.show_topbar_gpu = !self.state.settings.show_topbar_gpu;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarRam => {
                            self.state.settings.show_topbar_ram = !self.state.settings.show_topbar_ram;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarVram => {
                            self.state.settings.show_topbar_vram = !self.state.settings.show_topbar_vram;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarGpuTemp => {
                            self.state.settings.show_topbar_gpu_temp = !self.state.settings.show_topbar_gpu_temp;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarGpuPower => {
                            self.state.settings.show_topbar_gpu_power = !self.state.settings.show_topbar_gpu_power;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMonDisk => {
                            self.state.settings.show_mon_disk = !self.state.settings.show_mon_disk;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleHealthFooter => {
                            self.state.settings.show_health_footer =
                                !self.state.settings.show_health_footer;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleFpsFooter => {
                            self.state.settings.show_fps_footer =
                                !self.state.settings.show_fps_footer;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNetFooter => {
                            self.state.settings.show_net_footer =
                                !self.state.settings.show_net_footer;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleCcFooter => {
                            self.state.settings.show_cc_footer =
                                !self.state.settings.show_cc_footer;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CycleTelemetryPollRate => {
                            self.state.settings.telemetry_poll_ms = match self.state.settings.telemetry_poll_ms {
                                500 => 1000,
                                1000 => 2000,
                                _ => 500,
                            };
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarFps => {
                            self.state.settings.show_topbar_fps = !self.state.settings.show_topbar_fps;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarFpsValue => {
                            self.state.settings.show_topbar_fps_value = !self.state.settings.show_topbar_fps_value;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarFps1Low => {
                            self.state.settings.show_topbar_fps_1low = !self.state.settings.show_topbar_fps_1low;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarFpsFrameTime => {
                            self.state.settings.show_topbar_fps_frametime = !self.state.settings.show_topbar_fps_frametime;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleFpsGraph => {
                            self.state.settings.show_fps_graph = !self.state.settings.show_fps_graph;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleFpsLows => {
                            self.state.settings.show_fps_lows = !self.state.settings.show_fps_lows;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleFpsStutters => {
                            self.state.settings.show_fps_stutters = !self.state.settings.show_fps_stutters;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleFpsUsageStrip => {
                            self.state.settings.show_fps_usage_strip = !self.state.settings.show_fps_usage_strip;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ResetFpsStats => {
                            self.fps_monitor.reset_stats();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarNet => {
                            self.state.settings.show_topbar_net = !self.state.settings.show_topbar_net;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarNetJitter => {
                            self.state.settings.show_topbar_net_jitter = !self.state.settings.show_topbar_net_jitter;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarNetSpeed => {
                            self.state.settings.show_topbar_net_speed = !self.state.settings.show_topbar_net_speed;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CyclePingTarget => {
                            self.state.settings.ping_target_idx = (self.state.settings.ping_target_idx + 1) % 3;
                            self.ping_monitor.set_target(self.state.settings.ping_target_idx);
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNetStutters => {
                            self.state.settings.show_net_stutters = !self.state.settings.show_net_stutters;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNetIp => {
                            self.state.settings.show_net_ip = !self.state.settings.show_net_ip;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarMedia => {
                            self.state.settings.show_topbar_media = !self.state.settings.show_topbar_media;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMediaPrevNext => {
                            self.state.settings.show_media_prev_next = !self.state.settings.show_media_prev_next;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMediaPlayPause => {
                            self.state.settings.show_media_play_pause = !self.state.settings.show_media_play_pause;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMediaSeekBtns => {
                            self.state.settings.show_media_seek_btns = !self.state.settings.show_media_seek_btns;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CycleMediaSeekSeconds => {
                            self.state.settings.media_seek_seconds = match self.state.settings.media_seek_seconds {
                                5 => 10,
                                10 => 15,
                                15 => 30,
                                _ => 5,
                            };
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CycleAudioVolumeStep => {
                            self.state.settings.audio_volume_step = match self.state.settings.audio_volume_step {
                                2 => 5,
                                5 => 10,
                                _ => 2,
                            };
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleRecorderFps => {
                            self.state.settings.recorder_fps = if self.state.settings.recorder_fps >= 60 { 30 } else { 60 };
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CycleRecorderQuality => {
                            self.state.settings.recorder_quality = (self.state.settings.recorder_quality + 1) % 3;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleRecorderCursor => {
                            self.state.settings.recorder_cursor = !self.state.settings.recorder_cursor;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::OpenRecordingsFolder => {
                            ScreenRecorder::open_recordings_folder();
                        }
                        SettingsWinAction::ToggleTopBarClipboard => {
                            self.state.settings.show_topbar_clipboard = !self.state.settings.show_topbar_clipboard;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarColorPicker => {
                            self.state.settings.show_topbar_color_picker = !self.state.settings.show_topbar_color_picker;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarFocusTimer => {
                            self.state.settings.show_topbar_focus_timer = !self.state.settings.show_topbar_focus_timer;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CycleFocusDuration => {
                            self.state.settings.focus_timer_minutes = match self.state.settings.focus_timer_minutes {
                                15 => 25,
                                25 => 45,
                                45 => 60,
                                _ => 15,
                            };
                            self.focus_remaining_secs = self.state.settings.focus_timer_minutes as u64 * 60;
                            self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::AddAppSlotFile => {
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = Win32Extras::pick_file_dialog(
                                    "Select Application, Executable, or Any File",
                                ) {
                                    let _ = proxy.send_event(ZlyUserEvent::FilePicked {
                                        target: crate::window_host::FilePickerTarget::AddAppSlotFile,
                                        path,
                                    });
                                }
                            });
                        }
                        SettingsWinAction::AddAppSlotFolder => {
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = Win32Extras::pick_folder_dialog(
                                    "Select Any Folder for Shortcut Module",
                                ) {
                                    let _ = proxy.send_event(ZlyUserEvent::FilePicked {
                                        target: crate::window_host::FilePickerTarget::AddAppSlotFolder,
                                        path,
                                    });
                                }
                            });
                        }
                        SettingsWinAction::AddAppSlotUrl => {
                            let new_idx = self.app_slots.len();
                            self.app_slots.push(crate::storage::CustomAppSlot {
                                show_in_topbar: true,
                                label: "New Shortcut".to_owned(),
                                command: String::new(),
                                custom_icon: None,
                                icon_only: None,
                            });
                            save_app_slots(&self.app_slots);
                            self.topbar_state.app_slots = self.app_slots.clone();
                            self.settings_win_state.app_slots_scroll =
                                self.app_slots.len().saturating_sub(6);
                            self.settings_win_state.editing_slot =
                                Some((new_idx, SlotEditField::Command));
                            self.settings_win_state.editing_buffer.clear();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleGlobalShortcutsIconOnly => {
                            let next = !self.state.settings.topbar_shortcuts_icon_only;
                            self.state.settings.topbar_shortcuts_icon_only = next;
                            // Reset per-slot overrides so global toggle takes immediate effect on all shortcuts.
                            for sl in &mut self.app_slots {
                                sl.icon_only = None;
                            }
                            save_settings(&self.state.settings);
                            save_app_slots(&self.app_slots);
                            self.topbar_state.app_slots = self.app_slots.clone();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleAppSlotTopBar(idx) => {
                            if let Some(sl) = self.app_slots.get_mut(idx) {
                                sl.show_in_topbar = !sl.show_in_topbar;
                                save_app_slots(&self.app_slots);
                                self.topbar_state.app_slots = self.app_slots.clone();
                                self.mark_all_dirty();
                            }
                        }
                        SettingsWinAction::ToggleAppSlotIconOnly(idx) => {
                            let global_ico = self.state.settings.topbar_shortcuts_icon_only;
                            if let Some(sl) = self.app_slots.get_mut(idx) {
                                let cur = sl.effective_icon_only(global_ico);
                                sl.icon_only = Some(!cur);
                                save_app_slots(&self.app_slots);
                                self.topbar_state.app_slots = self.app_slots.clone();
                                self.mark_all_dirty();
                            }
                        }
                        SettingsWinAction::CycleAppSlotPreset(idx) => {
                            if let Some(sl) = self.app_slots.get_mut(idx) {
                                cycle_app_slot_preset(sl);
                                save_app_slots(&self.app_slots);
                                self.topbar_state.app_slots = self.app_slots.clone();
                                self.mark_all_dirty();
                            }
                        }
                        SettingsWinAction::BrowseAppSlotTarget(idx) => {
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = Win32Extras::pick_file_dialog(
                                    "Select Target Application or File for Shortcut",
                                ) {
                                    let _ = proxy.send_event(ZlyUserEvent::FilePicked {
                                        target: crate::window_host::FilePickerTarget::ReplaceAppSlotTarget(idx),
                                        path,
                                    });
                                }
                            });
                        }
                        SettingsWinAction::PickAppSlotLogo(idx) => {
                            let proxy = self.event_proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = Win32Extras::pick_file_dialog(
                                    "Select Custom Logo (PNG, JPG, WEBP, ICO, or EXE)",
                                ) {
                                    let _ = proxy.send_event(ZlyUserEvent::FilePicked {
                                        target: crate::window_host::FilePickerTarget::PickAppSlotCustomLogo(idx),
                                        path,
                                    });
                                }
                            });
                        }
                        SettingsWinAction::ResetAppSlotLogo(idx) => {
                            if let Some(sl) = self.app_slots.get_mut(idx) {
                                sl.custom_icon = None;
                                if let Some(key) = sl.effective_icon_key() {
                                    self.state.icon_loader.invalidate_icon(&key);
                                    self.state.icon_loader.request_icon(&key);
                                }
                                save_app_slots(&self.app_slots);
                                self.topbar_state.app_slots = self.app_slots.clone();
                                self.mark_all_dirty();
                            }
                        }
                        SettingsWinAction::EditAppSlotField(idx, field) => {
                            if let Some(sl) = self.app_slots.get(idx) {
                                self.settings_win_state.editing_slot = Some((idx, field));
                                self.settings_win_state.editing_buffer = match field {
                                    SlotEditField::Label => sl.label.clone(),
                                    SlotEditField::Command => sl.command.clone(),
                                };
                                self.settings_win_dirty = true;
                            }
                        }
                        SettingsWinAction::DeleteAppSlot(idx) => {
                            if idx < self.app_slots.len() {
                                self.settings_win_state.editing_slot = None;
                                self.app_slots.remove(idx);
                                // Shift any higher slot hotkeys down by 1 so bindings stay attached to their apps!
                                let del_u16 = idx as u16;
                                self.hotkeys.retain(|b| {
                                    !matches!(b.action, HotkeyActionId::LaunchAppSlot(i) if i == del_u16)
                                });
                                for b in &mut self.hotkeys {
                                    if let HotkeyActionId::LaunchAppSlot(i) = b.action
                                        && i > del_u16
                                    {
                                        b.action = HotkeyActionId::LaunchAppSlot(i - 1);
                                    }
                                }
                                save_hotkeys(&self.hotkeys);
                                self.chord_engine.update_bindings(self.hotkeys.clone());
                                save_app_slots(&self.app_slots);
                                self.topbar_state.app_slots = self.app_slots.clone();
                                self.mark_all_dirty();
                            }
                        }
                        SettingsWinAction::LaunchAppSlotNow(idx) => {
                            self.launch_app_slot(idx);
                        }
                        SettingsWinAction::ToggleClock24h => {
                            self.state.settings.clock_24h = !self.state.settings.clock_24h;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleClockSeconds => {
                            self.state.settings.clock_show_seconds = !self.state.settings.clock_show_seconds;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarScreenshot => {
                            self.state.settings.show_topbar_screenshot =
                                !self.state.settings.show_topbar_screenshot;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarRecorder => {
                            self.state.settings.show_topbar_recorder =
                                !self.state.settings.show_topbar_recorder;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarKeepAwake => {
                            self.state.settings.show_topbar_keep_awake =
                                !self.state.settings.show_topbar_keep_awake;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarTerminal => {
                            self.state.settings.show_topbar_terminal =
                                !self.state.settings.show_topbar_terminal;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarMixerIcon => {
                            self.state.settings.show_topbar_mixer_icon =
                                !self.state.settings.show_topbar_mixer_icon;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarWifi => {
                            self.state.settings.show_topbar_wifi = !self.state.settings.show_topbar_wifi;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarVolume => {
                            self.state.settings.show_topbar_volume = !self.state.settings.show_topbar_volume;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::SetTopBarOverflowStyle(mode) => {
                            self.state.settings.topbar_overflow_style = mode;
                            self.topbar_state.inline_page = 0;
                            self.close_all_top_popovers();
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarSwitcher => {
                            self.state.settings.show_topbar_switcher = !self.state.settings.show_topbar_switcher;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarBattery => {
                            self.state.settings.show_topbar_battery = !self.state.settings.show_topbar_battery;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarDate => {
                            self.state.settings.show_topbar_date = !self.state.settings.show_topbar_date;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarSearch => {
                            self.state.settings.show_topbar_search = !self.state.settings.show_topbar_search;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMonCpu => {
                            self.state.settings.show_mon_cpu = !self.state.settings.show_mon_cpu;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMonGpu => {
                            self.state.settings.show_mon_gpu = !self.state.settings.show_mon_gpu;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMonVram => {
                            self.state.settings.show_mon_vram = !self.state.settings.show_mon_vram;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMonRam => {
                            self.state.settings.show_mon_ram = !self.state.settings.show_mon_ram;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleMonTempsFan => {
                            self.state.settings.show_mon_temps_fan =
                                !self.state.settings.show_mon_temps_fan;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNetSpeed => {
                            self.state.settings.show_net_speed = !self.state.settings.show_net_speed;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNetPing => {
                            self.state.settings.show_net_ping = !self.state.settings.show_net_ping;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNetWifiList => {
                            self.state.settings.show_net_wifi_list =
                                !self.state.settings.show_net_wifi_list;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNetBluetooth => {
                            self.state.settings.show_net_bluetooth =
                                !self.state.settings.show_net_bluetooth;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::StartRecordHotkey(action_id) => {
                            self.settings_win_state.recording_hotkey = Some(action_id);
                            self.settings_win_state.recording_preview = None;
                            self.settings_win_state.hotkey_warning = None;
                            self.chord_engine.set_recording(true);
                            self.settings_win_dirty = true;
                        }
                        SettingsWinAction::ClearHotkey(action_id) => {
                            self.settings_win_state.recording_hotkey = None;
                            self.settings_win_state.recording_preview = None;
                            self.chord_engine.set_recording(false);
                            if let Some(b) = self.hotkeys.iter_mut().find(|b| b.action == action_id) {
                                b.chord = KeyChord::new(Vec::new());
                            }
                            save_hotkeys(&self.hotkeys);
                            self.chord_engine.update_bindings(self.hotkeys.clone());
                            self.settings_win_state.hotkey_warning = None;
                            self.settings_win_dirty = true;
                        }
                        SettingsWinAction::ResetDefaultHotkeys => {
                            self.settings_win_state.recording_hotkey = None;
                            self.chord_engine.set_recording(false);
                            self.hotkeys = default_hotkeys();
                            save_hotkeys(&self.hotkeys);
                            self.chord_engine.update_bindings(self.hotkeys.clone());
                            self.settings_win_state.hotkey_warning = None;
                            self.settings_win_dirty = true;
                        }
                        SettingsWinAction::ToggleDesktopMenu => {
                            self.state.settings.enable_desktop_context_menu =
                                !self.state.settings.enable_desktop_context_menu;
                            self.desktop_rclick_hook
                                .set_enabled(self.state.settings.enable_desktop_context_menu);
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleGenieAnim => {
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
                            self.state.sync_backdrop_worker();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleBlockSnapBar => {
                            self.state.settings.block_windows_snap_bar =
                                !self.state.settings.block_windows_snap_bar;
                            save_settings(&self.state.settings);
                            if self.state.settings.block_windows_snap_bar {
                                self.guard.track_win_arranging();
                                Win32Shell::set_win_arranging(false);
                            } else {
                                self.guard.restore_win_arranging_now();
                            }
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::SetMissionControlStyle(mode) => {
                            self.state.settings.mission_control_style = mode;
                            save_settings(&self.state.settings);
                            self.switcher_thumbs.clear();
                            self.switcher_state.live_thumb_ok.clear();
                            self.snap_assist_thumbs.clear();
                            self.snap_assist_state.live_thumb_ok.clear();
                            if self.switcher.as_ref().is_some_and(|w| w.visible) {
                                self.layout_switcher_window();
                            }
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTopBarSnapZone => {
                            self.state.settings.enable_topbar_snap_zone =
                                !self.state.settings.enable_topbar_snap_zone;
                            self.window_drag_hook
                                .set_enabled(self.state.settings.enable_topbar_snap_zone);
                            if !self.state.settings.enable_topbar_snap_zone {
                                let _ = self.snap_overlay_state.finish_drag();
                                if let Some(so) = &mut self.snap_overlay {
                                    so.set_shown_no_activate(false);
                                }
                            }
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleSnapAssist => {
                            self.state.settings.enable_snap_assist =
                                !self.state.settings.enable_snap_assist;
                            if !self.state.settings.enable_snap_assist {
                                self.close_snap_assist();
                            }
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleTouchpadGestures => {
                            self.state.settings.enable_touchpad_gestures =
                                !self.state.settings.enable_touchpad_gestures;
                            self.touchpad_watcher
                                .set_enabled(self.state.settings.enable_touchpad_gestures);
                            if self.state.settings.enable_touchpad_gestures {
                                let tp_bak = self.guard.track_touchpad_slides();
                                Win32Shell::set_native_touchpad_slides_disabled(true, tp_bak);
                            } else {
                                self.guard.restore_touchpad_slides_now();
                            }
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::OpenMissionControl => {
                            self.toggle_switcher();
                        }
                        SettingsWinAction::ToggleHideRecycleBin => {
                            let cur = Win32Shell::is_recycle_bin_hidden();
                            Win32Shell::set_recycle_bin_hidden(!cur);
                            self.settings_win_state.recycle_bin_hidden =
                                Win32Shell::is_recycle_bin_hidden();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleZlyNotifications => {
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
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleSuppressWindowsToasts => {
                            self.state.settings.suppress_windows_native_toasts =
                                !self.state.settings.suppress_windows_native_toasts;
                            save_settings(&self.state.settings);
                            if self.state.settings.enable_zly_notifications
                                && self.state.settings.suppress_windows_native_toasts
                            {
                                self.guard.track_windows_toasts();
                                Win32Shell::set_windows_toasts_enabled(true);
                                self.wpn_watcher.set_suppress_native(true);
                            } else {
                                self.wpn_watcher.set_suppress_native(false);
                                Win32Shell::restore_native_windows_toast_host();
                            }
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNotifShowBanners => {
                            self.state.settings.notif_show_banners =
                                !self.state.settings.notif_show_banners;
                            if !self.state.settings.notif_show_banners {
                                self.notif_state.items.clear();
                                if !self.notif_state.drawer_open
                                    && let Some(nw) = &mut self.notif
                                {
                                    nw.set_shown(false);
                                }
                            }
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNotifShowAppIcon => {
                            self.state.settings.notif_show_app_icon =
                                !self.state.settings.notif_show_app_icon;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleNotifCompactMode => {
                            self.state.settings.notif_compact_mode =
                                !self.state.settings.notif_compact_mode;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CycleNotifDuration => {
                            self.state.settings.notif_duration_secs =
                                match self.state.settings.notif_duration_secs {
                                    3 => 5,
                                    5 => 8,
                                    8 => 12,
                                    _ => 3,
                                };
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::CycleNotifMaxBanners => {
                            self.state.settings.notif_max_banners =
                                (self.state.settings.notif_max_banners % 5) + 1;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::OpenNotificationCenter => {
                            self.toggle_notification_center();
                        }
                        SettingsWinAction::ToggleDoNotDisturb => {
                            self.notif_state.do_not_disturb = !self.notif_state.do_not_disturb;
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleStartup => {
                            let cur = Win32Shell::is_launch_at_startup_enabled();
                            Win32Shell::set_launch_at_startup(!cur);
                            self.settings_win_state.launch_at_startup =
                                Win32Shell::is_launch_at_startup_enabled();
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::SetGpuPreference(pref) => {
                            self.state.settings.gpu_preference = pref;
                            save_settings(&self.state.settings);
                            self.mark_all_dirty();
                        }
                        SettingsWinAction::ToggleKeepAwakeState => {
                            self.toggle_keep_awake();
                        }
                        SettingsWinAction::PreviewNotification => {
                            let (sample_app, sample_icon) = Win32Shell::resolve_app_icon_key("WhatsApp")
                                .map(|k| ("WhatsApp", Some(k)))
                                .or_else(|| Win32Shell::resolve_app_icon_key("Discord").map(|k| ("Discord", Some(k))))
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
                        SettingsWinAction::OpenWindowsSettings => {
                            Win32Extras::open_windows_settings("");
                        }
                        SettingsWinAction::QuitShell => {
                            self.quit_shell(event_loop);
                        }
                    }
                } else if self.settings_win_state.is_in_drag_header(lx, ly)
                    && let (Some((cx, cy)), Some(sw)) =
                        (Win32Platform::cursor_screen_pos(), &self.settings_win)
                {
                    self.settings_win_state.dragging_window_offset =
                        Some((cx - sw.pos_phys[0], cy - sw.pos_phys[1]));
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Back,
                ..
            } => {
                if self.settings_win_state.go_back() {
                    self.settings_win_dirty = true;
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Forward,
                ..
            } => {
                if self.settings_win_state.go_forward() {
                    self.settings_win_dirty = true;
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        physical_key,
                        text,
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                if self.settings_win_state.editing_slot.is_some() {
                    if logical_key == Key::Named(NamedKey::Escape) {
                        self.settings_win_state.editing_slot = None;
                        self.settings_win_state.editing_buffer.clear();
                        self.settings_win_dirty = true;
                    } else if logical_key == Key::Named(NamedKey::Enter) {
                        self.commit_slot_inline_edit();
                    } else if logical_key == Key::Named(NamedKey::Backspace) {
                        self.settings_win_state.editing_buffer.pop();
                        self.settings_win_dirty = true;
                    } else {
                        let ctrl_down = Win32Platform::is_ctrl_down();
                        if ctrl_down
                            && matches!(physical_key, PhysicalKey::Code(winit::keyboard::KeyCode::KeyV))
                        {
                            if let Some(clip) = zly_win32::read_clipboard_text() {
                                let clean: String = clip
                                    .chars()
                                    .filter(|c| !c.is_control() && *c != '|')
                                    .take(260)
                                    .collect();
                                self.settings_win_state.editing_buffer.push_str(&clean);
                                self.settings_win_dirty = true;
                            }
                        } else if !ctrl_down
                            && let Some(t) = text
                        {
                            for ch in t.chars() {
                                if !ch.is_control()
                                    && ch != '|'
                                    && self.settings_win_state.editing_buffer.len() < 260
                                {
                                    self.settings_win_state.editing_buffer.push(ch);
                                }
                            }
                            self.settings_win_dirty = true;
                        }
                    }
                    if let Some(sw) = &self.settings_win {
                        sw.window.request_redraw();
                    }
                } else if logical_key == Key::Named(NamedKey::Escape) {
                    if self.settings_win_state.recording_hotkey.is_some() {
                        self.settings_win_state.recording_hotkey = None;
                        self.settings_win_state.recording_preview = None;
                        self.chord_engine.set_recording(false);
                        self.settings_win_dirty = true;
                    } else if let Some(sw) = &mut self.settings_win {
                        sw.set_shown(false);
                        self.settings_win_state.dragging_slider = None;
                        self.settings_win_state.dragging_window_offset = None;
                        self.dock_state.settings_running = None;
                        self.sync_settings_dock_presence();
                        self.sync_backdrop_exclude_rects();
                    }
                } else if self.settings_win_state.recording_hotkey.is_some() {
                    if let PhysicalKey::Code(code) = physical_key
                        && let Some(vk) = keycode_to_win32_vk(code)
                        && let Some(ch) = self.chord_engine.push_recorded_vk(vk)
                    {
                        self.settings_win_state.recording_preview = Some(ch);
                        self.settings_win_dirty = true;
                        if let Some(sw) = &self.settings_win {
                            sw.window.request_redraw();
                        }
                    }
                } else if logical_key == Key::Named(NamedKey::Backspace)
                    && self.settings_win_state.go_back()
                {
                    self.settings_win_dirty = true;
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(sw)) = (&self.gpu_core, &mut self.settings_win) {
                    if sw.handle_resize(core, new_size) {
                        self.settings_win_dirty = true;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(core), Some(sw)) = (&self.gpu_core, &mut self.settings_win) {
                    let sf = (sw.window.scale_factor() as f32).max(1.0);
                    let want_w = (SETTINGS_W_LOGICAL * sf).round().max(480.0) as u32;
                    let want_h = (SETTINGS_H_LOGICAL * sf).round().max(360.0) as u32;
                    let sz = sw
                        .window
                        .request_inner_size(PhysicalSize::new(want_w, want_h))
                        .unwrap_or(PhysicalSize::new(want_w, want_h));
                    sw.handle_resize(core, sz);
                    self.settings_win_dirty = true;
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(sw)) = (&mut self.gpu_core, &mut self.settings_win) {
                    let sf = sw.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(sw.pos_phys, sw.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.settings_win_state.build_scene(
                        &core.renderer,
                        &mut self.state.icon_loader,
                        sf,
                        &self.state.settings,
                        &self.hotkeys,
                        &self.app_slots,
                        self.notif_state.do_not_disturb,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.settings_win_scale.value,
                        self.settings_win_opacity.value,
                        &mut sw.scene,
                    );
                    sw.render_and_present(core);
                    self.settings_win_dirty = false;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn commit_slot_inline_edit(&mut self) {
        let Some((idx, field)) = self.settings_win_state.editing_slot.take() else {
            return;
        };
        let val = self.settings_win_state.editing_buffer.trim().to_owned();
        self.settings_win_state.editing_buffer.clear();
        if let Some(sl) = self.app_slots.get_mut(idx) {
            match field {
                SlotEditField::Label => {
                    if !val.is_empty() {
                        sl.label = val;
                    }
                }
                SlotEditField::Command => {
                    sl.command = val.clone();
                    // Auto-populate a clean label if still at default `"New Shortcut"`!
                    if (sl.label == "New Shortcut" || sl.label.is_empty()) && !val.is_empty() {
                        if let Some(url) = crate::storage::detect_web_url(&val)
                            && let Some(host) = crate::icons::extract_url_host(&url)
                        {
                            let short = host.strip_prefix("www.").unwrap_or(&host);
                            let name = short.split('.').next().unwrap_or(short);
                            let mut ch = name.chars();
                            sl.label = match ch.next() {
                                Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(),
                                None => "Website".to_owned(),
                            };
                        } else if let Some(stem) = Path::new(&val)
                            .file_stem()
                            .or_else(|| Path::new(&val).file_name())
                            .map(|s| s.to_string_lossy().into_owned())
                            .filter(|s| !s.is_empty())
                        {
                            sl.label = stem;
                        }
                    }
                    if let Some(key) = sl.effective_icon_key() {
                        self.state.icon_loader.invalidate_icon(&key);
                        self.state.icon_loader.request_icon(&key);
                    }
                }
            }
            save_app_slots(&self.app_slots);
            self.topbar_state.app_slots = self.app_slots.clone();
            self.mark_all_dirty();
        }
    }
}
