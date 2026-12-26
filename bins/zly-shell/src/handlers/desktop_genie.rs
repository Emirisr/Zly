//! Desktop context menu actions and 20x40 Quartz Genie minimize overlay.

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
    ActiveExternalGenie, SharedGpuCore, WindowSlot, WindowSurface, ZlyUserEvent,
    create_window_surface, extract_hwnd, keycode_to_win32_vk, select_surface_format,
};
use crate::ZlyApp;

impl ZlyApp {
    pub(crate) fn crop_window_from_frame(
        frame: &(u32, u32, Vec<u8>),
        metrics: MonitorMetrics,
        rect: [i32; 4],
    ) -> Option<(u32, u32, Vec<u8>)> {
        let (fw, fh, ref rgba) = *frame;
        if fw < 32 || fh < 32 || rgba.len() < (fw * fh * 4) as usize {
            return None;
        }
        let sx = fw as f32 / metrics.mon_w.max(1) as f32;
        let sy = fh as f32 / metrics.mon_h.max(1) as f32;
        let x0 = (((rect[0] - metrics.mon_x) as f32 * sx).floor() as i32).clamp(0, fw as i32 - 2) as u32;
        let y0 = (((rect[1] - metrics.mon_y) as f32 * sy).floor() as i32).clamp(0, fh as i32 - 2) as u32;
        let x1 = (((rect[0] + rect[2] - metrics.mon_x) as f32 * sx).ceil() as i32).clamp((x0 + 2) as i32, fw as i32) as u32;
        let y1 = (((rect[1] + rect[3] - metrics.mon_y) as f32 * sy).ceil() as i32).clamp((y0 + 2) as i32, fh as i32) as u32;
        let cw = x1.saturating_sub(x0);
        let ch = y1.saturating_sub(y0);
        if cw < 16 || ch < 16 {
            return None;
        }
        let mut out = vec![0u8; (cw * ch * 4) as usize];
        for row in 0..ch {
            let src_off = (((y0 + row) * fw + x0) * 4) as usize;
            let dst_off = (row * cw * 4) as usize;
            let len = (cw * 4) as usize;
            out[dst_off..dst_off + len].copy_from_slice(&rgba[src_off..src_off + len]);
        }
        Some((cw, ch, out))
    }

    /// Applies any slider drag inside Standalone Zly Settings cleanly in real time.
    pub(crate) fn execute_desktop_menu_action(&mut self, action: DesktopMenuAction) {
        let desktop_dir = std::env::var("USERPROFILE")
            .map(|p| {
                let od = PathBuf::from(&p).join("OneDrive").join("Desktop");
                if od.exists() {
                    od
                } else {
                    PathBuf::from(p).join("Desktop")
                }
            })
            .unwrap_or_else(|_| PathBuf::from("C:\\"));

        match action {
            DesktopMenuAction::NewFolder => {
                let mut idx = 0usize;
                loop {
                    let name = if idx == 0 {
                        "New Folder".to_owned()
                    } else {
                        format!("New Folder ({})", idx + 1)
                    };
                    let target = desktop_dir.join(&name);
                    if !target.exists() {
                        if fs::create_dir(&target).is_ok() {
                            Win32Shell::notify_and_position_desktop_item(
                                &target,
                                true,
                                self.last_desktop_rclick_phys[0],
                                self.last_desktop_rclick_phys[1],
                            );
                        }
                        break;
                    }
                    idx += 1;
                }
            }
            DesktopMenuAction::NewTextFile => {
                let mut idx = 0usize;
                loop {
                    let name = if idx == 0 {
                        "New Note.txt".to_owned()
                    } else {
                        format!("New Note ({}).txt", idx + 1)
                    };
                    let target = desktop_dir.join(&name);
                    if !target.exists() {
                        if fs::write(&target, "").is_ok() {
                            Win32Shell::notify_and_position_desktop_item(
                                &target,
                                false,
                                self.last_desktop_rclick_phys[0],
                                self.last_desktop_rclick_phys[1],
                            );
                        }
                        break;
                    }
                    idx += 1;
                }
            }
            DesktopMenuAction::OpenSpotlight => self.show_spotlight(false),
            DesktopMenuAction::OpenTerminal => {
                let _ = std::process::Command::new("wt.exe")
                    .arg("-d")
                    .arg(&desktop_dir)
                    .spawn()
                    .or_else(|_| {
                        std::process::Command::new("powershell.exe")
                            .current_dir(&desktop_dir)
                            .spawn()
                    });
            }
            DesktopMenuAction::OpenDesktopExplorer => {
                // Open Desktop directly in Zly's own 100% Liquid Glass macOS Finder window!
                self.state
                    .navigate_to(ViewMode::Folder(desktop_dir), false);
                self.show_spotlight(false);
            }
            DesktopMenuAction::CycleLiquidGlass => {
                let next = if self.state.settings.liquid_percent < 20 {
                    45
                } else if self.state.settings.liquid_percent < 85 {
                    100
                } else {
                    0
                };
                self.state.settings.liquid_percent = next;
                self.state.settings.dock_liquid_percent = next;
                self.state.settings.popover_glass_percent = next;
                save_settings(&self.state.settings);
                self.state.sync_backdrop_worker();
                self.mark_all_dirty();
            }
            DesktopMenuAction::OpenZlySettings => self.show_settings_window(),
            DesktopMenuAction::OpenPersonalize => {
                let _ = self
                    .state
                    .platform
                    .open_path(Path::new("ms-settings:personalization"));
            }
            DesktopMenuAction::RefreshDesktop => {
                Win32Shell::refresh_desktop();
            }
            DesktopMenuAction::OpenRecycleBin => {
                Win32Shell::open_recycle_bin();
            }
            DesktopMenuAction::EmptyRecycleBin => {
                Win32Shell::empty_recycle_bin();
            }
            DesktopMenuAction::RemoveRecycleBinFromDesktop => {
                Win32Shell::set_recycle_bin_hidden(true);
                self.state.dirty = true;
            }
            DesktopMenuAction::OpenItem(path) => {
                if path.is_dir() {
                    // Open Desktop folders right inside Zly's own Liquid Glass macOS Finder!
                    self.state.navigate_to(ViewMode::Folder(path), false);
                    self.show_spotlight(false);
                } else {
                    let _ = self.state.platform.open_path(&path);
                }
            }
            DesktopMenuAction::OpenItemTerminal(path) => {
                let _ = std::process::Command::new("wt.exe")
                    .arg("-d")
                    .arg(&path)
                    .spawn()
                    .or_else(|_| {
                        std::process::Command::new("powershell.exe")
                            .current_dir(&path)
                            .spawn()
                    });
            }
            DesktopMenuAction::RevealItem(path) => {
                let _ = self.state.platform.reveal_in_file_manager(&path);
            }
            DesktopMenuAction::CopyItemPath(path) => {
                let _ = Win32Platform::copy_text_to_clipboard(&path.to_string_lossy());
            }
            DesktopMenuAction::DeleteItemToTrash(path) => {
                std::thread::spawn(move || {
                    Win32Platform::init_com_thread();
                    Win32Shell::delete_path_to_recycle_bin(&path);
                });
            }
            DesktopMenuAction::ItemProperties(path) => {
                Win32Shell::show_file_properties(&path);
            }
            DesktopMenuAction::OpenItems(paths) => {
                std::thread::spawn(move || {
                    Win32Platform::init_com_thread();
                    for p in paths {
                        let _ = Win32Platform.open_path(&p);
                    }
                });
            }
            DesktopMenuAction::CopyItemPaths(paths) => {
                let joined = paths
                    .iter()
                    .map(|p| p.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\r\n");
                let _ = Win32Platform::copy_text_to_clipboard(&joined);
            }
            DesktopMenuAction::DeleteItemsToTrash(paths) => {
                std::thread::spawn(move || {
                    Win32Platform::init_com_thread();
                    Win32Shell::delete_paths_to_recycle_bin(&paths);
                });
            }
            DesktopMenuAction::RunCustom {
                command,
                args,
                target_path,
            } => {
                std::thread::spawn(move || {
                    Win32Platform::init_com_thread();
                    let cmd_trim = command.trim();
                    if cmd_trim.is_empty() {
                        return;
                    }
                    let target_str = target_path
                        .as_ref()
                        .unwrap_or(&desktop_dir)
                        .to_string_lossy()
                        .into_owned();
                    let is_exe = Path::new(cmd_trim)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"));
                    if !args.trim().is_empty() {
                        let expanded = args.replace("{path}", &target_str);
                        let _ = std::process::Command::new(cmd_trim)
                            .args(expanded.split_whitespace())
                            .spawn();
                    } else if is_exe {
                        let mut c = std::process::Command::new(cmd_trim);
                        if let Some(ref tp) = target_path {
                            c.arg(tp);
                        }
                        if c.spawn().is_err() {
                            let _ = Win32Platform.open_path(Path::new(cmd_trim));
                        }
                    } else {
                        let _ = Win32Platform.open_path(Path::new(cmd_trim));
                    }
                });
            }
        }
    }

    pub(crate) fn clamp_rect_to_monitor(rect: [i32; 4], m: MonitorMetrics) -> Option<[i32; 4]> {
        let [wx, wy, ww, wh] = rect;
        if ww < 64 || wh < 64 {
            return None;
        }
        // Reject Windows minimized sentinel coordinates (-32000, -32000)
        if wx < m.mon_x - 2000 || wy < m.mon_y - 2000 {
            return None;
        }
        let x0 = wx.max(m.mon_x);
        let y0 = wy.max(m.mon_y);
        let x1 = (wx + ww).min(m.mon_x + m.mon_w as i32);
        let y1 = (wy + wh).min(m.mon_y + m.mon_h as i32);
        let cw = x1 - x0;
        let ch = y1 - y0;
        if cw < 64 || ch < 64 {
            return None;
        }
        Some([x0, y0, cw, ch])
    }

    /// Minimizes ANY external Windows app with our genuine 20x40 curved Pour-Into-Dock Quartz Genie
    /// pulling a crisp live GPU snapshot of that window straight down into its Dock icon!
    pub(crate) fn trigger_external_genie_minimize(&mut self, hwnd_raw: isize, dock_item_idx: Option<usize>) {
        if crate::diag::is_enabled() {
            crate::diag::log(
                "GENIE_TRIGGER_EXT",
                &format!("hwnd={hwnd_raw} dock_idx={dock_item_idx:?} h_act={} h_mix={:.3}", self.dock_state.app_harmony_active, self.dock_state.app_harmony_mix),
            );
        }
        self.recheck_dock_harmony_now(Some(hwnd_raw));
        if hwnd_raw == 0 {
            return;
        }
        self.last_genie_hwnd = (hwnd_raw, Instant::now());
        if hwnd_raw == self.last_external_fg_hwnd {
            self.last_external_fg_was_iconic = true;
        }
        if let Some(wc) = &mut self.win_chrome {
            wc.set_shown(false);
        }
        if !self.state.settings.enable_genie_animation {
            Win32Shell::minimize_window_instant(hwnd_raw);
            return;
        }

        // If a previous Genie is still animating, hide the overlay cleanly BEFORE capturing the next window!
        if self.active_genie.take().is_some()
            && let Some(go) = &mut self.genie_overlay
        {
            go.set_shown(false);
            Win32Shell::dwm_flush();
        }

        let metrics = Win32Shell::primary_monitor_metrics();
        let Some([wx, wy, ww, wh]) = Win32Shell::window_extended_frame_bounds(hwnd_raw)
            .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            .or_else(|| {
                self.last_window_rects
                    .get(&hwnd_raw)
                    .copied()
                    .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            })
        else {
            Win32Shell::minimize_window_instant(hwnd_raw);
            return;
        };

        let target_dock_x_norm = self.dock_target_x_norm_for(hwnd_raw, dock_item_idx, metrics);

        // Reuse persistent GDI capturer for `< 3ms` crisp Retina snapshot BEFORE minimizing!
        if self.genie_capturer.is_none() {
            self.genie_capturer = zly_win32::LiveBackdropCapturer::new();
        }
        let snap = self
            .genie_capturer
            .as_mut()
            .and_then(|cap| cap.capture_region_sharp(wx, wy, ww as u32, wh as u32))
            .or_else(|| {
                self.prev_monitor_frame
                    .as_ref()
                    .or(self.last_monitor_frame.as_ref())
                    .and_then(|f| Self::crop_window_from_frame(f, metrics, [wx, wy, ww, wh]))
            });

        if let Some((sw, sh, rgba)) = snap {
            self.start_genie_overlay_animation(
                [wx, wy, ww, wh],
                metrics,
                target_dock_x_norm,
                sw,
                sh,
                &rgba,
                Some(hwnd_raw),
            );
        } else {
            Win32Shell::minimize_window_instant(hwnd_raw);
        }
    }

    /// Global `EVENT_SYSTEM_MINIMIZESTART` handler: plays our 20x40 Pour-Into-Dock Quartz Genie
    /// whenever ANY app, browser, Explorer window, file, or software is minimized via its `-` button,
    /// `Win+Down`, `Win+D`, or shortcut!
    pub(crate) fn trigger_global_minimize_genie(&mut self, hwnd_raw: isize) {
        if crate::diag::is_enabled() {
            crate::diag::log(
                "GENIE_TRIGGER_GLOBAL",
                &format!("hwnd={hwnd_raw} h_act={} h_mix={:.3}", self.dock_state.app_harmony_active, self.dock_state.app_harmony_mix),
            );
        }
        self.recheck_dock_harmony_now(Some(hwnd_raw));
        if hwnd_raw == 0 || !self.state.settings.enable_genie_animation || self.game_yield_active {
            return;
        }
        if self.all_zly_hwnds().contains(&hwnd_raw) {
            return;
        }
        // Debounce if Dock click already started Genie for this exact HWND
        if self.last_genie_hwnd.0 == hwnd_raw
            && self.last_genie_hwnd.1.elapsed() < Duration::from_millis(550)
        {
            return;
        }
        self.last_genie_hwnd = (hwnd_raw, Instant::now());

        let metrics = Win32Shell::primary_monitor_metrics();
        let Some([wx, wy, ww, wh]) = self
            .last_window_rects
            .get(&hwnd_raw)
            .copied()
            .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            .or_else(|| {
                Win32Shell::window_extended_frame_bounds(hwnd_raw)
                    .and_then(|r| Self::clamp_rect_to_monitor(r, metrics))
            })
        else {
            return;
        };
        if ww < 140 || wh < 100 {
            return;
        }

        let target_dock_x_norm = self.dock_target_x_norm_for(hwnd_raw, None, metrics);

        // Prefer the guaranteed pre-minimize frame (`prev_monitor_frame`, ~45ms prior) so we NEVER
        // accidentally crop an already-hidden desktop wallpaper after `-` was clicked!
        let snap = self
            .prev_monitor_frame
            .as_ref()
            .or(self.last_monitor_frame.as_ref())
            .and_then(|f| Self::crop_window_from_frame(f, metrics, [wx, wy, ww, wh]))
            .or_else(|| {
                if self.genie_capturer.is_none() {
                    self.genie_capturer = zly_win32::LiveBackdropCapturer::new();
                }
                self.genie_capturer
                    .as_mut()
                    .and_then(|cap| cap.capture_region_sharp(wx, wy, ww as u32, wh as u32))
            });

        if let Some((sw, sh, rgba)) = snap {
            self.start_genie_overlay_animation(
                [wx, wy, ww, wh],
                metrics,
                target_dock_x_norm,
                sw,
                sh,
                &rgba,
                None,
            );
        }
    }

    pub(crate) fn dock_target_x_norm_for(
        &self,
        hwnd_raw: isize,
        dock_item_idx: Option<usize>,
        metrics: MonitorMetrics,
    ) -> f32 {
        if let (Some(idx), Some(dk)) = (dock_item_idx, &self.dock) {
            let sf = dk.window.scale_factor() as f32;
            let icon_screen_x = dk.pos_phys[0] as f32 + self.dock_state.icon_center_x(idx) * sf;
            ((icon_screen_x - metrics.mon_x as f32) / metrics.mon_w.max(1) as f32).clamp(0.10, 0.90)
        } else if let Some(dk) = &self.dock
            && let Some(idx) = self
                .dock_state
                .items
                .iter()
                .position(|it| it.running_hwnd == Some(hwnd_raw))
        {
            let sf = dk.window.scale_factor() as f32;
            let icon_screen_x = dk.pos_phys[0] as f32 + self.dock_state.icon_center_x(idx) * sf;
            ((icon_screen_x - metrics.mon_x as f32) / metrics.mon_w.max(1) as f32).clamp(0.10, 0.90)
        } else {
            0.5
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_genie_overlay_animation(
        &mut self,
        [wx, wy, ww, wh]: [i32; 4],
        metrics: MonitorMetrics,
        target_dock_x_norm: f32,
        sw: u32,
        sh: u32,
        rgba: &[u8],
        minimize_hwnd_after: Option<isize>,
    ) {
        if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
            // NEVER move/resize `genie_overlay` synchronously inside a WindowEvent!
            // Instead map the window's exact screen coordinates into `genie_overlay`'s local
            // viewport coordinates -> 0.00px alignment even if AppBar shifted `go` by 32px,
            // with ZERO re-entrant `SetWindowPos` and ZERO swapchain resize crashes!
            let (go_x, go_y) = go
                .window
                .outer_position()
                .map(|p| (p.x, p.y))
                .unwrap_or((go.pos_phys[0], go.pos_phys[1]));
            go.pos_phys = [go_x, go_y];
            let sf = go.window.scale_factor() as f32;
            core.renderer
                .upload_genie_snapshot(&core.device, &core.queue, sw, sh, rgba);
            let win_rect = [
                (wx - go_x) as f32,
                (wy - go_y) as f32,
                ww as f32,
                wh as f32,
            ];
            let dock_screen_x =
                metrics.mon_x as f32 + target_dock_x_norm * metrics.mon_w.max(1) as f32;
            let local_dock_x_norm = ((dock_screen_x - go_x as f32)
                / go.size_phys[0].max(1) as f32)
                .clamp(0.08, 0.92);
            // Frame 0: render 100% un-warped pixel-exact copy (`genie = 0.0`) over the real window,
            // uncloak `genie_overlay`, wait ONE DWM VSync (`DwmFlush`) so Frame 0 is GUARANTEED
            // visible on screen, THEN instantly hide the real window underneath -> ZERO blink,
            // ZERO double-window ghost, ZERO jump!
            go.scene.quads.clear();
            go.scene.icon_sprites.clear();
            go.scene.preview_sprite = None;
            go.scene.texts.clear();
            go.scene.caret = None;
            go.scene.scale_factor = sf;
            go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
            go.scene.win_anim = [1.0, 1.0, 0.0, local_dock_x_norm];
            go.scene.genie_sprite = Some(UiSprite {
                rect: win_rect,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                clip_rect: FULL_CLIP,
                params: [10.0 * sf, 1.0, 1.0, 0.0],
            });
            let t_start = Instant::now();
            go.render_and_present(core);
            go.set_shown(true);
            let t_f0 = t_start.elapsed().as_secs_f64() * 1000.0;
            if let Some(h) = minimize_hwnd_after {
                let t_fl0 = Instant::now();
                Win32Shell::dwm_flush();
                let flush_ms = t_fl0.elapsed().as_secs_f64() * 1000.0;
                let t_m0 = Instant::now();
                Win32Shell::minimize_window_instant(h);
                let min_ms = t_m0.elapsed().as_secs_f64() * 1000.0;
                if crate::diag::is_enabled() {
                    crate::diag::log(
                        "GENIE_START_FRAME0",
                        &format!(
                            "win_rect={win_rect:?} go_pos=({go_x},{go_y}) go_sz={:?} f0={t_f0:.2}ms dwm_flush={flush_ms:.2}ms min_win={min_ms:.2}ms",
                            go.size_phys
                        ),
                    );
                }
            } else if crate::diag::is_enabled() {
                crate::diag::log(
                    "GENIE_START_FRAME0",
                    &format!(
                        "win_rect={win_rect:?} go_pos=({go_x},{go_y}) go_sz={:?} f0={t_f0:.2}ms (global_hook)",
                        go.size_phys
                    ),
                );
            }
            self.last_dock_frame = Instant::now();
            self.active_genie = Some(ActiveExternalGenie {
                win_rect_phys: win_rect,
                target_dock_x_norm: local_dock_x_norm,
                progress: if minimize_hwnd_after.is_some() { 0.002 } else { 0.025 },
            });
            // Kick the event loop immediately into high-FPS Genie presentation!
            go.window.request_redraw();
        } else if let Some(h) = minimize_hwnd_after {
            Win32Shell::minimize_window_instant(h);
        }
    }

    /// Disabled band-aid overlay: Zly NEVER pastes a fake sticker rectangle over external apps'
    /// native titlebars (Chrome/Antigravity/Explorer). Zly's own windows (Finder, Spotlight,
    /// Settings, Control Center, Notifications, Desktop Menu) provide 100% native macOS UI!
    pub(crate) fn handle_genie_overlay_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Moved(pos) => {
                if let Some(go) = &mut self.genie_overlay {
                    go.pos_phys = [pos.x, pos.y];
                }
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(go)) = (&self.gpu_core, &mut self.genie_overlay) {
                    go.handle_resize(core, new_size);
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(go)) = (&mut self.gpu_core, &mut self.genie_overlay) {
                    let sf = go.window.scale_factor() as f32;
                    go.scene.quads.clear();
                    go.scene.icon_sprites.clear();
                    go.scene.preview_sprite = None;
                    go.scene.genie_sprite = None;
                    go.scene.texts.clear();
                    go.scene.caret = None;
                    go.scene.scale_factor = sf;
                    go.scene.clear_color = [0.0, 0.0, 0.0, 0.0];
                    if let Some(g) = &self.active_genie {
                        let opacity = (1.0 - g.progress * g.progress * 0.22).clamp(0.0, 1.0);
                        go.scene.win_anim = [1.0, opacity, g.progress, g.target_dock_x_norm];
                        go.scene.genie_sprite = Some(UiSprite {
                            rect: g.win_rect_phys,
                            uv_rect: [0.0, 0.0, 1.0, 1.0],
                            clip_rect: FULL_CLIP,
                            params: [10.0 * sf, 1.0, 1.0, 0.0], // params.z = 1.0 -> exact per-window S-curve Genie!
                        });
                    }
                    go.render_and_present(core);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_desktop_menu_event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Focused(false) => {
                if let Some(dm) = &mut self.desktop_menu {
                    dm.set_shown(false);
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(dm) = &self.desktop_menu {
                    let sf = dm.window.scale_factor() as f32;
                    self.desktop_menu_state.cursor_log =
                        [position.x as f32 / sf, position.y as f32 / sf];
                    self.desktop_menu_state.hovered = true;
                    self.desktop_menu_dirty = true;
                    dm.window.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.desktop_menu_state.hovered = false;
                self.desktop_menu_dirty = true;
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let [lx, ly] = self.desktop_menu_state.cursor_log;
                let act = self.desktop_menu_state.hit_test(lx, ly);
                if let Some(dm) = &mut self.desktop_menu {
                    dm.set_shown(false);
                }
                self.sync_backdrop_exclude_rects();
                if let Some(menu_act) = act {
                    self.execute_desktop_menu_action(menu_act);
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
                if let Some(dm) = &mut self.desktop_menu {
                    dm.set_shown(false);
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::Resized(new_size) => {
                if let (Some(core), Some(dm)) = (&self.gpu_core, &mut self.desktop_menu) {
                    if dm.handle_resize(core, new_size) {
                        self.desktop_menu_dirty = true;
                    }
                }
                self.sync_backdrop_exclude_rects();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let (Some(core), Some(dm)) = (&self.gpu_core, &mut self.desktop_menu) {
                    let sz = dm.window.inner_size();
                    dm.handle_resize(core, sz);
                    self.desktop_menu_dirty = true;
                }
            }
            WindowEvent::RedrawRequested => {
                if let (Some(core), Some(dm)) = (&mut self.gpu_core, &mut self.desktop_menu) {
                    let sf = dm.window.scale_factor() as f32;
                    let metrics = Win32Shell::primary_monitor_metrics();
                    let norm = Self::win_rect_norm_for(dm.pos_phys, dm.size_phys, metrics);
                    let t = self.state.start_time.elapsed().as_secs_f32();
                    self.desktop_menu_state.build_scene(
                        sf,
                        &self.state.settings,
                        norm,
                        core.dcomp_supported,
                        t,
                        self.desktop_menu_scale.value,
                        self.desktop_menu_opacity.value,
                        &mut dm.scene,
                    );
                    dm.render_and_present(core);
                    self.desktop_menu_dirty = false;
                }
            }
            _ => {}
        }
    }

}
