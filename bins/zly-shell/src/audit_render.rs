//! Headless GPU offscreen PNG visual audit harnesses (`--screenshot-*`)
//! and Windows desktop wallpaper loader.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use zly_gpu::{
    FULL_CLIP, GlassRenderer, UiQuad, UiScene, UiSprite, render_offscreen_png_with, srgb_rgba,
};
use zly_index::{load_snapshot, save_snapshot, scan_roots_parallel};
use zly_win32::{
    CapturedNotification, NvmlSampler, SystemHealthSampler, Win32Platform, Win32Shell,
    sample_system_disk,
};

use crate::audio_popover::{AUDIO_W_LOGICAL, AudioPopoverState};
use crate::cli::CliOptions;
use crate::clipboard_popover::{CLIP_W_LOGICAL, ClipboardPopoverState};
use crate::context_menu::{CTX_MENU_H_LOGICAL, CTX_MENU_W_LOGICAL, DesktopContextMenuState};
use crate::control_center::{CC_W_LOGICAL, ControlCenterState};
use crate::dock::{DockState, dock_window_height_log};
use crate::fps_popover::{FPS_W_LOGICAL, FpsPopoverState};
use crate::health_popover::{HEALTH_W_LOGICAL, HealthPopoverState};
use crate::icons::AsyncIconLoader;
use crate::network_popover::{NET_W_LOGICAL, NetworkPopoverState};
use crate::notifications::{NOTIF_H_LOGICAL, NOTIF_W_LOGICAL, NotificationState};
use crate::power_menu::{POWER_MENU_W_LOGICAL, PowerMenuState};
use crate::settings_window::{SETTINGS_H_LOGICAL, SETTINGS_W_LOGICAL, SettingsWindowState};
use crate::storage::{SavedPlace, UserSettings, load_app_slots, load_hotkeys};
use crate::switcher::SwitcherState;
use crate::topbar::{TOPBAR_H_LOGICAL, TopBarState};
use crate::window_chrome::{CHROME_H_LOGICAL, CHROME_W_LOGICAL, WindowChromeState};
use crate::spotlight::{AppState, DEFAULT_H, DEFAULT_W, LIST_PAD_Y, ROW_H, ViewMode};

/// Loads the user's real Windows 11 desktop wallpaper and downscales to <= 960x540
/// RGBA8 for instant (< 0.4 ms) 5-pass GPU Dual Kawase Blur.
pub fn load_desktop_wallpaper_rgba() -> Option<(u32, u32, Vec<u8>)> {
    let path = Win32Platform::desktop_wallpaper_path()?;
    let bytes = std::fs::read(&path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let resized = if img.width() > 960 || img.height() > 540 {
        img.resize(960, 540, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba.into_raw()))
}

fn upload_wallpaper_backdrop(
    renderer: &mut GlassRenderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) {
    if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
        renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
    }
}

/// Runs any requested `--screenshot-*` offscreen audit mode.
/// Returns `true` if a screenshot was rendered and `main()` should exit immediately.
pub fn try_run_screenshot_audit(
    opts: &CliOptions,
    settings: UserSettings,
    places: Vec<SavedPlace>,
    roots: &[PathBuf],
    snap: &Path,
) -> bool {
    // 1. 20x40 Pour-Into-Dock Quartz Genie Animation Frame
    if let Some(out_png) = &opts.screenshot_genie {
        let w = 1280u32;
        let h = 720u32;
        let scale = 1.0f32;
        let prog = opts.genie_progress_override;
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let sw = 640u32;
            let sh = 420u32;
            let mut snap_rgba = vec![0u8; (sw * sh * 4) as usize];
            for y in 0..sh {
                for x in 0..sw {
                    let i = ((y * sw + x) * 4) as usize;
                    let is_hdr = y < 34;
                    let is_side = x < 140 && y >= 34;
                    let is_border = x < 2 || y < 2 || x + 2 >= sw || y + 2 >= sh;
                    let is_grid = (x % 40 == 0 || y % 40 == 0) && y >= 34 && x >= 140;
                    let (r, g, b) = if is_border {
                        (0x3F, 0x3F, 0x48)
                    } else if is_hdr {
                        (0x1C, 0x1C, 0x22)
                    } else if is_side {
                        (0x14, 0x14, 0x18)
                    } else if is_grid {
                        (0x22, 0x22, 0x2A)
                    } else {
                        (0x10, 0x10, 0x14)
                    };
                    snap_rgba[i] = r;
                    snap_rgba[i + 1] = g;
                    snap_rgba[i + 2] = b;
                    snap_rgba[i + 3] = 255;
                }
            }
            for (di, (cr, cg, cb)) in [(255, 95, 86), (255, 189, 46), (39, 201, 63)]
                .into_iter()
                .enumerate()
            {
                let cx = 20 + di as i32 * 18;
                let cy = 17i32;
                for dy in -5..=5 {
                    for dx in -5..=5 {
                        if dx * dx + dy * dy <= 25 {
                            let px = (cx + dx) as u32;
                            let py = (cy + dy) as u32;
                            let i = ((py * sw + px) * 4) as usize;
                            snap_rgba[i] = cr;
                            snap_rgba[i + 1] = cg;
                            snap_rgba[i + 2] = cb;
                        }
                    }
                }
            }
            renderer.upload_genie_snapshot(device, queue, sw, sh, &snap_rgba);

            let mut scene = UiScene::default();
            scene.scale_factor = scale;
            scene.clear_color = [0.005, 0.005, 0.007, 1.0];
            scene.win_rect_norm = [0.0, 0.0, 1.0, 1.0];
            scene.win_anim = [1.0, 1.0, prog, 0.56];
            scene.quads.push(UiQuad::backdrop_preview(w as f32, h as f32));
            scene.quads.push(UiQuad::glass_capsule(
                360.0,
                666.0,
                560.0,
                48.0,
                16.0,
                srgb_rgba(0x14, 0x14, 0x18, 0.85),
                srgb_rgba(0xFF, 0xFF, 0xFF, 0.14),
                1.0,
                1.0,
            ));
            scene.genie_sprite = Some(UiSprite {
                rect: [220.0, 70.0, 740.0, 480.0],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                clip_rect: FULL_CLIP,
                params: [12.0, 1.0, 1.0, 0.0],
            });
            scene
        })
        .expect("render genie audit PNG");
        return true;
    }

    // 2. Standalone Dedicated Zly Settings Window
    if let Some(out_png) = &opts.screenshot_settings_win {
        let scale = 2.0f32;
        let w = (SETTINGS_W_LOGICAL * scale) as u32;
        let h = (SETTINGS_H_LOGICAL * scale) as u32;
        let mut sw = SettingsWindowState::new();
        sw.sync_os_flags(
            Win32Shell::is_recycle_bin_hidden(),
            Win32Shell::is_launch_at_startup_enabled(),
        );
        if let Some(sec) = opts.settings_section_override {
            sw.navigate_to(sec);
        }
        let audit_hotkeys = load_hotkeys();
        let audit_slots = load_app_slots();
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            sw.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                &audit_hotkeys,
                &audit_slots,
                false,
                [0.18, 0.14, 0.64, 0.72],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render settings window audit PNG");
        return true;
    }

    // 3. FPS & Frame-Time Telemetry Popover
    if let Some(out_png) = &opts.screenshot_fps {
        let scale = 2.0f32;
        let mut sampler = SystemHealthSampler::new();
        let nvml = NvmlSampler::try_new();
        let mut fp = FpsPopoverState::new();
        fp.health = sampler.sample();
        fp.gpu = nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        fp.fps = zly_win32::FpsTelemetry {
            fps_avg: 164.2,
            fps_1_low: 141.0,
            fps_01_low: 118.4,
            frame_time_ms: 6.1,
            refresh_hz: 165.0,
            stutters_count: 1,
            dropped_frames: 0,
            sparkline_ms: vec![
                6.0, 6.1, 6.2, 5.9, 6.1, 6.4, 6.0, 6.1, 5.8, 6.2, 6.3, 6.1, 9.2, 6.4, 6.0, 6.1,
                6.1, 5.9, 6.2, 6.0, 6.3, 6.1, 6.0, 6.2, 13.8, 6.5, 6.1, 6.0, 5.9, 6.1, 6.2, 6.1,
                6.0, 6.2, 6.1, 6.0, 5.9, 6.3, 6.1, 6.0, 6.2, 6.1, 6.0, 6.1, 6.2, 5.9, 6.1, 6.1,
            ],
        };
        fp.ping = zly_win32::PingTelemetry {
            ping_ms: Some(14),
            jitter_ms: Some(2),
            min_ms: Some(12),
            max_ms: Some(19),
            packet_loss_pct: 0.0,
            stutter_spikes: 0,
            target_label: "1.1.1.1".to_owned(),
            online: true,
            history_ms: vec![14, 15, 13, 14, 16, 14],
        };
        let w = (FPS_W_LOGICAL * scale) as u32;
        let h = (fp.preferred_height_log(&settings) * scale) as u32;
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            fp.build_scene(
                scale,
                &settings,
                [0.58, 0.05, 0.28, 0.50],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render fps popover audit PNG");
        return true;
    }

    // 4. Clipboard History Popover
    if let Some(out_png) = &opts.screenshot_clipboard {
        let scale = 2.0f32;
        let mut cp = ClipboardPopoverState::new();
        let entries = vec![
            zly_win32::ClipboardEntry {
                text: "cargo build --release && cargo test --workspace".into(),
                preview: "cargo build --release && cargo test --workspace".into(),
                chars: 47,
                lines: 1,
                pinned: true,
                time_label: "02:04".into(),
            },
            zly_win32::ClipboardEntry {
                text: "#18181C".into(),
                preview: "#18181C".into(),
                chars: 7,
                lines: 1,
                pinned: false,
                time_label: "02:01".into(),
            },
            zly_win32::ClipboardEntry {
                text: "https://github.com/Emirisr/Zly".into(),
                preview: "https://github.com/Emirisr/Zly".into(),
                chars: 30,
                lines: 1,
                pinned: false,
                time_label: "01:55".into(),
            },
        ];
        let w = (CLIP_W_LOGICAL * scale) as u32;
        let h = (ClipboardPopoverState::preferred_height_log(entries.len()) * scale) as u32;
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            cp.build_scene(
                scale,
                &settings,
                &entries,
                [0.64, 0.05, 0.28, 0.48],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render clipboard popover audit PNG");
        return true;
    }

    // 5. Dedicated Wi-Fi, Ping & Bluetooth Popover
    if let Some(out_png) = &opts.screenshot_network {
        let scale = 2.0f32;
        let mut np = NetworkPopoverState::new();
        np.refresh();
        np.net_down_kbps = 1840.0;
        np.net_up_kbps = 260.0;
        np.ping = zly_win32::PingTelemetry {
            ping_ms: Some(14),
            jitter_ms: Some(2),
            min_ms: Some(12),
            max_ms: Some(19),
            packet_loss_pct: 0.0,
            stutter_spikes: 0,
            target_label: "1.1.1.1".to_owned(),
            online: true,
            history_ms: vec![14, 15, 13, 14],
        };
        let w = (NET_W_LOGICAL * scale) as u32;
        let h = (np.preferred_height_log(&settings) * scale) as u32;
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            np.build_scene(
                scale,
                &settings,
                [0.68, 0.05, 0.28, 0.56],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render network popover audit PNG");
        return true;
    }

    // 6. Dedicated Audio Volume & Per-App Sound Mixer Popover
    if let Some(out_png) = &opts.screenshot_audio {
        Win32Platform::init_com_thread();
        let scale = 2.0f32;
        let mut ap = AudioPopoverState::new();
        ap.refresh();
        let w = (AUDIO_W_LOGICAL * scale) as u32;
        let h = (ap.preferred_height_log() * scale) as u32;
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            for sess in &ap.sessions {
                if !sess.exe_path.is_empty()
                    && let Some(bmp) =
                        Win32Platform::extract_shell_bitmap(Path::new(&sess.exe_path), 256, false)
                {
                    renderer.upload_icon(
                        queue,
                        sess.exe_path.clone(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            ap.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.70, 0.05, 0.28, 0.58],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render audio popover audit PNG");
        return true;
    }

    // 7. Pure Hardware System Monitor Popover (Real NVML GPU)
    if let Some(out_png) = &opts.screenshot_health {
        let scale = 2.0f32;
        let mut sampler = SystemHealthSampler::new();
        let nvml = NvmlSampler::try_new();
        let mut hp = HealthPopoverState::new();
        hp.metrics = sampler.sample();
        hp.gpu = nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        hp.disk = sample_system_disk();
        let w = (HEALTH_W_LOGICAL * scale) as u32;
        let h = (hp.preferred_height_log(&settings) * scale) as u32;
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            hp.build_scene(
                scale,
                &settings,
                [0.64, 0.05, 0.26, 0.46],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render health popover audit PNG");
        return true;
    }

    // 8. System & Power Dropdown Menu
    if let Some(out_png) = &opts.screenshot_power {
        let scale = 2.0f32;
        let w = (POWER_MENU_W_LOGICAL * scale) as u32;
        let h = (PowerMenuState::preferred_height_log() * scale) as u32;
        let mut pm = PowerMenuState::new();
        pm.hovered = true;
        pm.cursor_log = [100.0, 140.0];
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            pm.build_scene(
                scale,
                &settings,
                [0.02, 0.04, 0.22, 0.42],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render power menu audit PNG");
        return true;
    }

    // 8b. TopBar Overflow Popover (Tray Grid O2 & List Menu O1)
    if let Some(out_png) = &opts.screenshot_overflow {
        let mut settings = settings.clone();
        if let Some(st) = opts.overflow_style_override {
            settings.topbar_overflow_style = st;
        }
        let scale = 2.0f32;
        let mut ov = crate::overflow_popover::TopBarOverflowState::new();
        ov.items = vec![
            crate::topbar::TopBarOverflowItem {
                label: "GitHub".into(),
                value_hint: String::new(),
                glyph: 42,
                icon_key: Some("https://github.com".into()),
                active: false,
                action: crate::topbar::TopBarAction::LaunchAppSlot(0),
            },
            crate::topbar::TopBarOverflowItem {
                label: "Screenshot".into(),
                value_hint: String::new(),
                glyph: 33,
                icon_key: None,
                active: false,
                action: crate::topbar::TopBarAction::TakeScreenshot,
            },
            crate::topbar::TopBarOverflowItem {
                label: "Clipboard History".into(),
                value_hint: String::new(),
                glyph: 37,
                icon_key: None,
                active: false,
                action: crate::topbar::TopBarAction::ToggleClipboardPopover,
            },
            crate::topbar::TopBarOverflowItem {
                label: "Focus Timer".into(),
                value_hint: "24:15".into(),
                glyph: 39,
                icon_key: None,
                active: true,
                action: crate::topbar::TopBarAction::ToggleFocusTimer,
            },
            crate::topbar::TopBarOverflowItem {
                label: "FPS Telemetry".into(),
                value_hint: "165 FPS".into(),
                glyph: 36,
                icon_key: None,
                active: false,
                action: crate::topbar::TopBarAction::ToggleFpsPopover,
            },
            crate::topbar::TopBarOverflowItem {
                label: "Hardware Monitor".into(),
                value_hint: "CPU 18% · RAM 52%".into(),
                glyph: 25,
                icon_key: None,
                active: false,
                action: crate::topbar::TopBarAction::ToggleHealthPopover,
            },
        ];
        ov.hovered = true;
        ov.cursor_log = [32.0, 32.0];
        let (lw, lh) = ov.preferred_size_log(settings.topbar_overflow_style);
        let w = (lw * scale) as u32;
        let h = (lh * scale) as u32;
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            ov.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.40, 0.04, 0.22, 0.28],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render overflow popover audit PNG");
        return true;
    }

    // 9. Top Menu Bar
    if let Some(out_png) = &opts.screenshot_topbar {
        let scale = 2.0f32;
        let log_w = 1440.0f32;
        let w = (log_w * scale) as u32;
        let h = (TOPBAR_H_LOGICAL * scale) as u32;
        let mut tb = TopBarState::new(log_w);
        tb.status = Win32Shell::system_status();
        let mut sampler = SystemHealthSampler::new();
        let nvml = NvmlSampler::try_new();
        tb.active_app = "Antigravity IDE".to_owned();
        tb.health = sampler.sample();
        tb.gpu = nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        tb.fps = zly_win32::FpsTelemetry {
            fps_avg: 165.0,
            fps_1_low: 142.0,
            fps_01_low: 121.0,
            frame_time_ms: 6.1,
            refresh_hz: 165.0,
            ..Default::default()
        };
        tb.ping = zly_win32::PingTelemetry {
            ping_ms: Some(14),
            jitter_ms: Some(2),
            target_label: "1.1.1.1".to_owned(),
            online: true,
            ..Default::default()
        };
        tb.hovered = true;
        tb.cursor_log = [log_w - 220.0, 14.0];
        if opts.muted_preview {
            tb.volume_muted = true;
            tb.volume_pct = 0;
            tb.hovered = false;
        }
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            tb.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.0, 0.0, 1.0, 0.04],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render topbar audit PNG");
        return true;
    }

    // 10. Control Center Popover
    if let Some(out_png) = &opts.screenshot_cc {
        let scale = 2.0f32;
        let w = (CC_W_LOGICAL * scale) as u32;
        let h = (ControlCenterState::preferred_height_log(&settings) * scale) as u32;
        let mut cc = ControlCenterState::new();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            cc.build_scene(
                scale,
                &settings,
                [0.72, 0.05, 0.26, 0.55],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render control center audit PNG");
        return true;
    }

    // 11. Liquid Glass Window Switcher / Dual-Mode Mission Control
    if let Some(out_png) = &opts.screenshot_switcher {
        Win32Platform::init_com_thread();
        let scale = 2.0f32;
        let mut sw = SwitcherState::new();
        sw.refresh(Win32Shell::list_running_apps(&[]));
        let (w_log, h_log) = sw.preferred_size_log(settings.mission_control_style, 1440.0, 900.0);
        sw.width_log = w_log;
        sw.height_log = h_log;
        let w = (w_log * scale) as u32;
        let h = (h_log * scale) as u32;
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            for app in &sw.apps {
                if let Some(bmp) =
                    Win32Platform::extract_shell_bitmap(Path::new(&app.icon_key), 256, false)
                {
                    renderer.upload_icon(
                        queue,
                        app.icon_key.clone(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            sw.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.12, 0.14, 0.76, 0.72],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render switcher audit PNG");
        return true;
    }

    // 11b. Liquid TopBar Morph Snap Bar + Ghost Preview Audit
    if let Some(out_png) = &opts.screenshot_snap {
        let scale = 1.5f32;
        let mon_w_log = 1280.0f32;
        let mon_h_log = 720.0f32;
        let w = (mon_w_log * scale) as u32;
        let h = (mon_h_log * scale) as u32;
        let metrics = zly_win32::MonitorMetrics {
            mon_x: 0,
            mon_y: 0,
            mon_w: w,
            mon_h: h,
            work_x: 0,
            work_y: (TOPBAR_H_LOGICAL * scale) as i32,
            work_w: w,
            work_h: h - (TOPBAR_H_LOGICAL * scale) as u32,
        };
        let mut so = crate::snap_overlay::SnapOverlayState::new();
        so.begin_drag(1, 560.0, mon_w_log);
        so.expanded = true;
        so.reveal.snap_to(1.0);
        so.reveal.set_target(1.0);
        // Hover over the Left Half sub-zone inside the first group card
        so.update_cursor(560.0 - 248.0 + 30.0, TOPBAR_H_LOGICAL + 48.0, mon_w_log, metrics, scale);
        so.ghost_alpha.snap_to(1.0);
        let mut tb = TopBarState::new(mon_w_log);
        tb.active_app = "Antigravity IDE".to_owned();
        tb.status = Win32Shell::system_status();
        tb.volume_muted = true;
        tb.snap_notch_cutout = so.active_top_notch_span(mon_w_log);
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            so.build_scene(mon_w_log, mon_h_log, scale, &settings, false, 0.0, &mut scene);
            let mut tb_scene = UiScene::default();
            tb.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.0, 0.0, 1.0, 0.04],
                true,
                0.0,
                &mut tb_scene,
            );
            scene.quads.extend(tb_scene.quads);
            scene.texts.extend(tb_scene.texts);
            scene
        })
        .expect("render snap overlay audit PNG");
        return true;
    }

    // 12. Desktop Right-Click Menu (`zly-menu`)
    if let Some(out_png) = &opts.screenshot_context_menu {
        let scale = 2.0f32;
        let w = (CTX_MENU_W_LOGICAL * scale) as u32;
        let h = (CTX_MENU_H_LOGICAL * scale) as u32;
        let mut dm = DesktopContextMenuState::new();
        dm.hovered = true;
        dm.cursor_log = [120.0, 96.0];
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            dm.build_scene(
                scale,
                &settings,
                [0.35, 0.25, 0.22, 0.36],
                false,
                0.0,
                1.0,
                1.0,
                &mut scene,
            );
            scene
        })
        .expect("render desktop context menu audit PNG");
        return true;
    }

    // 13. Floating Liquid Glass Notification Banners
    if let Some(out_png) = &opts.screenshot_notif {
        let scale = 2.0f32;
        let w = (NOTIF_W_LOGICAL * scale) as u32;
        let h = (NOTIF_H_LOGICAL * scale) as u32;
        let mut ns = NotificationState::new();
        let wa_key = Win32Shell::resolve_app_icon_key("WhatsApp");
        let disc_key = Win32Shell::resolve_app_icon_key("Discord");
        let chrome_key = Win32Shell::resolve_app_icon_key("Chrome");
        ns.push(
            CapturedNotification::local(
                "Discord",
                "Design Review",
                "New notification cards look ultra clean!",
                disc_key.clone(),
                None,
            ),
            &settings,
            "18:30".to_owned(),
            disc_key.clone(),
        );
        ns.push(
            CapturedNotification::local(
                "WhatsApp",
                "Umut",
                "Aksama bulusuyor muyuz?",
                wa_key.clone(),
                None,
            ),
            &settings,
            "18:31".to_owned(),
            wa_key.clone(),
        );
        for item in &mut ns.items {
            item.slide_x.snap_to(0.0);
            item.opacity.snap_to(1.0);
        }
        ns.hovered = true;
        ns.cursor_log = [120.0, 40.0];
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            for key in [wa_key.as_deref(), disc_key.as_deref(), chrome_key.as_deref()]
                .into_iter()
                .flatten()
            {
                if let Some(bmp) = Win32Platform::extract_shell_bitmap(Path::new(key), 256, false) {
                    renderer.upload_icon(
                        queue,
                        key.to_owned(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            ns.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.72, 0.04, 0.26, 0.28],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render notifications audit PNG");
        return true;
    }

    // 14. Top Bar Notification Center Drawer
    if let Some(out_png) = &opts.screenshot_notif_center {
        let scale = 2.0f32;
        let w = (NOTIF_W_LOGICAL * scale) as u32;
        let mut ns = NotificationState::new();
        let wa_key = Win32Shell::resolve_app_icon_key("WhatsApp");
        let disc_key = Win32Shell::resolve_app_icon_key("Discord");
        let chrome_key = Win32Shell::resolve_app_icon_key("Chrome");
        ns.push(
            CapturedNotification::local(
                "Chrome",
                "GitHub",
                "Pull request #42 merged cleanly.",
                chrome_key.clone(),
                None,
            ),
            &settings,
            "18:25".to_owned(),
            chrome_key.clone(),
        );
        ns.push(
            CapturedNotification::local(
                "Discord",
                "Emir",
                "Liquid Glass drawer matches Top Bar tone!",
                disc_key.clone(),
                None,
            ),
            &settings,
            "18:28".to_owned(),
            disc_key.clone(),
        );
        ns.push(
            CapturedNotification::local(
                "WhatsApp",
                "Umut",
                "Aksama bulusuyor muyuz?",
                wa_key.clone(),
                None,
            ),
            &settings,
            "18:31".to_owned(),
            wa_key.clone(),
        );
        ns.open_drawer();
        ns.drawer_scale.snap_to(1.0);
        ns.drawer_opacity.snap_to(1.0);
        let h = (ns.preferred_window_height_log(&settings) * scale) as u32;
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            for key in [wa_key.as_deref(), disc_key.as_deref(), chrome_key.as_deref()]
                .into_iter()
                .flatten()
            {
                if let Some(bmp) = Win32Platform::extract_shell_bitmap(Path::new(key), 256, false) {
                    renderer.upload_icon(
                        queue,
                        key.to_owned(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            ns.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.72, 0.04, 0.26, 0.44],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render notification center audit PNG");
        return true;
    }

    // 15. Floating macOS Traffic-Light Window Controls
    if let Some(out_png) = &opts.screenshot_chrome {
        let scale = 2.0f32;
        let w = (CHROME_W_LOGICAL * scale) as u32;
        let h = (CHROME_H_LOGICAL * scale) as u32;
        let mut wc = WindowChromeState::new();
        wc.hovered = true;
        wc.cursor_log = [88.0, 15.0];
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            let mut scene = UiScene::default();
            wc.build_scene(
                scale,
                &settings,
                [0.85, 0.08, 0.10, 0.04],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render macos window chrome audit PNG");
        return true;
    }

    // 16. Compact Floating Animated Dock
    if let Some(out_png) = &opts.screenshot_dock {
        Win32Platform::init_com_thread();
        let scale = 2.0f32;
        let init_h = dock_window_height_log(&settings);
        let mut dk = DockState::new(760.0, init_h);
        if opts.harmony_preview {
            dk.set_app_harmony_active(true);
            dk.set_app_harmony_color([0x18, 0x18, 0x1B]);
            dk.app_harmony_mix = 1.0;
            dk.app_harmony_rgb = [24.0, 24.0, 27.0];
        }
        let running = Win32Shell::list_running_apps(&[]);
        dk.sync_running_apps(&running, &settings);
        let (log_w, log_h) = dk.preferred_window_size_log(&settings, 1400.0);
        dk.width_log = log_w;
        dk.height_log = log_h;
        dk.hovered = true;
        dk.cursor_log = [log_w * 0.44, log_h - 32.0];
        for _ in 0..25 {
            dk.tick_animation(0.016, &settings);
        }
        let w = (log_w * scale) as u32;
        let h = (log_h * scale) as u32;
        let mut icon_loader = AsyncIconLoader::spawn();
        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            upload_wallpaper_backdrop(renderer, device, queue);
            for item in &dk.items {
                if let Some(ref key) = item.icon_key
                    && let Some(bmp) =
                        Win32Platform::extract_shell_bitmap(Path::new(key), 256, false)
                {
                    renderer.upload_icon(
                        queue,
                        key.clone(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            let mut scene = UiScene::default();
            dk.build_scene(
                renderer,
                &mut icon_loader,
                scale,
                &settings,
                [0.20, 0.88, 0.60, 0.10],
                false,
                0.0,
                &mut scene,
            );
            scene
        })
        .expect("render dock audit PNG");
        return true;
    }

    // 17. Spotlight & File Browser / Legacy Settings
    if let Some(out_png) = &opts.screenshot_out {
        Win32Platform::init_com_thread();
        let table = load_snapshot(snap).unwrap_or_else(|_| {
            let t = scan_roots_parallel(roots, 8);
            let _ = save_snapshot(&t, snap);
            t
        });
        let done = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let mut st = AppState::new(Arc::new(Mutex::new(table)), done, settings, places);
        st.snap_window_animations_settled();
        if opts.open_settings {
            if let Some(t) = opts.settings_tab_override {
                st.settings_tab = t;
            }
            st.navigate_to(ViewMode::Settings, false);
            st.snap_window_animations_settled();
            if let Some(ty) = st.sidebar_target_y() {
                st.sidebar_pill_y.snap_to(ty);
            }
        } else if let Some(dir) = &opts.browse_folder {
            st.navigate_to(ViewMode::Folder(dir.clone()), false);
            st.snap_window_animations_settled();
        }
        if let Some(q) = &opts.initial_query {
            st.query = q.clone();
            st.refresh_items();
        }
        if !opts.open_settings && st.items.len() > 2 {
            st.selected = 2;
            st.ensure_selected_visible();
            st.selection_visual_y.snap_to(LIST_PAD_Y + 2.0 * ROW_H);
            st.update_quick_look();
        }
        st.cursor_px = [100.0, 128.0];

        let scale = 2.0f32;
        let margin = 26.0 * scale;
        let w = (DEFAULT_W * scale + margin * 2.0) as u32;
        let h = (DEFAULT_H * scale + margin * 2.0) as u32;

        render_offscreen_png_with(w, h, out_png, |renderer, device, queue| {
            if let Some((wp_w, wp_h, wp_rgba)) = load_desktop_wallpaper_rgba() {
                renderer.upload_backdrop_and_blur(device, queue, wp_w, wp_h, &wp_rgba);
            } else if let Some(mut cap) = zly_win32::LiveBackdropCapturer::new()
                && let Some((cw, ch, rgba)) = cap.capture_region(240, 120, 1200, 760)
            {
                renderer.upload_backdrop_and_blur(device, queue, cw, ch, &rgba);
            }
            for item in st.items.iter().take(16) {
                if let Some(bmp) =
                    Win32Platform::extract_shell_bitmap(Path::new(&item.full_path), 256, false)
                {
                    renderer.upload_icon(
                        queue,
                        item.full_path.clone(),
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                        bmp.dominant_rgb,
                    );
                }
            }
            if let Some(ql) = &st.quick_look
                && let Some(bmp) =
                    Win32Platform::extract_shell_bitmap(Path::new(&ql.path), 256, true)
            {
                renderer.upload_preview(queue, bmp.width, bmp.height, &bmp.rgba);
                st.preview_ready_for = ql.path.clone();
            }

            let mut scene = UiScene::default();
            st.build_scene(renderer, scale, true, &mut scene);
            scene
        })
        .expect("render offscreen PNG");
        return true;
    }

    false
}
