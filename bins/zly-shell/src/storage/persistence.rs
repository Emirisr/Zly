//! File-backed zero-dependency key=value persistence for Zly settings, app slots, hotkeys, and places.

use std::fs;
use std::path::PathBuf;

use zly_win32::{HotkeyActionId, HotkeyBinding, KeyChord, Win32Platform};

use super::settings::{
    ContextMenuScope, CustomAppSlot, CustomContextMenuItem, DesktopMenuConfig, PlaceKind,
    SavedPlace, UserSettings, default_app_slots,
};
use super::theme::{
    DockStyle, GlassMode, MissionControlStyle, PopoverStyleMode, RimOpticsPreset, RimOpticsScope,
    SurfaceTheme, TopBarOverflowStyle,
};

fn config_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Zly")
    } else {
        std::env::temp_dir().join("Zly")
    }
}

pub fn load_settings() -> UserSettings {
    let mut s = UserSettings::default();
    let path = config_dir().join("settings.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return s;
    };
    let mut version = 1u32;
    for line in content.lines() {
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == "settings_version"
        {
            version = v.trim().parse().unwrap_or(1);
        }
    }
    for line in content.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let b = v.trim() == "1" || v.trim().eq_ignore_ascii_case("true");
            match k.trim() {
                "squircle_icons" if version >= 4 => s.squircle_icons = b,
                "glass_mode" => s.glass_mode = GlassMode::from_str(v),
                "liquid_percent" => s.liquid_percent = v.trim().parse::<u8>().unwrap_or(28).min(100),
                "dock_liquid_percent" => {
                    s.dock_liquid_percent = v.trim().parse::<u8>().unwrap_or(34).min(100)
                }
                "popover_glass_percent" => {
                    s.popover_glass_percent = v.trim().parse::<u8>().unwrap_or(28).min(100)
                }
                "sync_popover_with_topbar" => s.sync_popover_with_topbar = b,
                "popover_style" => {
                    s.popover_style =
                        PopoverStyleMode::from_u8(v.trim().parse::<u8>().unwrap_or(0));
                }
                "rim_optics_preset" => {
                    s.rim_optics_preset =
                        RimOpticsPreset::from_u8(v.trim().parse::<u8>().unwrap_or(1));
                }
                "rim_optics_scope" => {
                    s.rim_optics_scope =
                        RimOpticsScope::from_u8(v.trim().parse::<u8>().unwrap_or(1));
                }
                "rim_refract_pct" => {
                    s.rim_refract_pct = v.trim().parse::<u8>().unwrap_or(42).min(100)
                }
                "rim_bevel_pct" => {
                    s.rim_bevel_pct = v.trim().parse::<u8>().unwrap_or(42).min(100)
                }
                "rim_specular_pct" => {
                    s.rim_specular_pct = v.trim().parse::<u8>().unwrap_or(72).min(100)
                }
                "rim_depth_pct" => {
                    s.rim_depth_pct = v.trim().parse::<u8>().unwrap_or(22).min(100)
                }
                "surface_theme" => {
                    let th = SurfaceTheme::from_u8(v.trim().parse().unwrap_or(0));
                    s.surface_theme = th;
                    s.dock_theme = th;
                }
                "popover_theme" => {
                    let vt = v.trim();
                    if vt.eq_ignore_ascii_case("match") || vt.eq_ignore_ascii_case("none") || vt.is_empty() {
                        s.popover_theme = None;
                    } else if let Ok(n) = vt.parse::<u8>() {
                        s.popover_theme = Some(SurfaceTheme::from_u8(n));
                    }
                }
                "dock_style" => {
                    s.dock_style = DockStyle::from_u8(v.trim().parse().unwrap_or(0))
                }
                "dock_app_harmony" => s.dock_app_harmony = b,
                "dock_harmony_opacity" => {
                    s.dock_harmony_opacity = v.trim().parse::<u8>().unwrap_or(94).min(100)
                }
                "dock_harmony_blur" => s.dock_harmony_blur = b,
                "dock_full_width" if version < 10 => {
                    if b {
                        s.dock_style = DockStyle::FullWidthFlat;
                    }
                }
                "dock_bottom_gap" => {
                    s.dock_bottom_gap = v.trim().parse::<u8>().unwrap_or(2).min(40)
                }
                "dock_icon_spacing" => {
                    s.dock_icon_spacing = v.trim().parse::<u8>().unwrap_or(8).min(28)
                }
                "dock_capsule_height" if version >= 9 => {
                    s.dock_capsule_height = v.trim().parse::<u8>().unwrap_or(54).clamp(42, 84)
                }
                "dock_icon_size" if version >= 9 => {
                    s.dock_icon_size = v.trim().parse::<u8>().unwrap_or(38).clamp(28, 64)
                }
                "dock_mag_enabled" => s.dock_mag_enabled = b,
                "dock_magnification" => {
                    s.dock_magnification = v.trim().parse::<u8>().unwrap_or(55).min(100)
                }
                "dock_mag_spread" => {
                    s.dock_mag_spread = v.trim().parse::<u8>().unwrap_or(48).clamp(10, 100)
                }
                "dock_mag_lift" => {
                    s.dock_mag_lift = v.trim().parse::<u8>().unwrap_or(8).min(20)
                }
                "show_dock_spotlight" => s.show_dock_spotlight = b,
                "show_dock_settings" if version >= 9 => s.show_dock_settings = b,
                "show_dock_tooltips" => s.show_dock_tooltips = b,
                "reserve_dock_work_area" if version >= 10 => s.reserve_dock_work_area = b,
                "hidden_pinned_apps" => {
                    s.hidden_pinned_apps = v
                        .split('|')
                        .map(|x| x.trim().to_ascii_lowercase())
                        .filter(|x| !x.is_empty())
                        .collect();
                }
                "dock_pinned_order" => {
                    s.dock_pinned_order = v
                        .split('|')
                        .map(|x| x.trim().to_ascii_lowercase())
                        .filter(|x| !x.is_empty())
                        .collect();
                }
                "topbar_glass_percent" => {
                    s.topbar_glass_percent = v.trim().parse::<u8>().unwrap_or(24).min(100)
                }
                "topbar_overflow_style" => {
                    s.topbar_overflow_style =
                        TopBarOverflowStyle::from_u8(v.trim().parse::<u8>().unwrap_or(0));
                }
                "topbar_shortcuts_icon_only" => s.topbar_shortcuts_icon_only = b,
                "show_topbar_battery" => s.show_topbar_battery = b,
                "show_topbar_date" => s.show_topbar_date = b,
                "show_topbar_health" => s.show_topbar_health = b,
                "show_topbar_cpu" => s.show_topbar_cpu = b,
                "show_topbar_gpu" => s.show_topbar_gpu = b,
                "show_topbar_ram" => s.show_topbar_ram = b,
                "show_topbar_vram" => s.show_topbar_vram = b,
                "show_topbar_gpu_temp" => s.show_topbar_gpu_temp = b,
                "show_topbar_gpu_power" => s.show_topbar_gpu_power = b,
                "show_topbar_fps" => s.show_topbar_fps = b,
                "show_topbar_fps_value" => s.show_topbar_fps_value = b,
                "show_topbar_fps_1low" => s.show_topbar_fps_1low = b,
                "show_topbar_fps_frametime" => s.show_topbar_fps_frametime = b,
                "show_fps_hud_overlay" => s.show_fps_hud_overlay = b,
                "show_fps_graph" => s.show_fps_graph = b,
                "show_fps_lows" => s.show_fps_lows = b,
                "show_fps_stutters" => s.show_fps_stutters = b,
                "show_fps_usage_strip" => s.show_fps_usage_strip = b,
                "show_topbar_net" => s.show_topbar_net = b,
                "show_topbar_net_jitter" => s.show_topbar_net_jitter = b,
                "show_topbar_net_speed" => s.show_topbar_net_speed = b,
                "ping_target_idx" => s.ping_target_idx = v.trim().parse::<u8>().unwrap_or(0).min(2),
                "show_topbar_media" => s.show_topbar_media = b,
                "show_media_prev_next" => s.show_media_prev_next = b,
                "show_media_play_pause" => s.show_media_play_pause = b,
                "show_media_seek_btns" => s.show_media_seek_btns = b,
                "media_seek_seconds" => {
                    s.media_seek_seconds = v.trim().parse::<u8>().unwrap_or(10).clamp(5, 60)
                }
                "audio_volume_step" => {
                    s.audio_volume_step = v.trim().parse::<u8>().unwrap_or(5).clamp(1, 20)
                }
                "show_topbar_screenshot" => s.show_topbar_screenshot = b,
                "show_topbar_recorder" => s.show_topbar_recorder = b,
                "recorder_fps" => s.recorder_fps = if v.trim() == "60" { 60 } else { 30 },
                "recorder_quality" => {
                    s.recorder_quality = v.trim().parse::<u8>().unwrap_or(0).min(2)
                }
                "recorder_cursor" => s.recorder_cursor = b,
                "show_topbar_clipboard" => s.show_topbar_clipboard = b,
                "show_topbar_color_picker" => s.show_topbar_color_picker = b,
                "show_topbar_focus_timer" => s.show_topbar_focus_timer = b,
                "focus_timer_minutes" => {
                    s.focus_timer_minutes = v.trim().parse::<u8>().unwrap_or(25).clamp(5, 120)
                }
                "show_topbar_keep_awake" => s.show_topbar_keep_awake = b,
                "show_topbar_terminal" => s.show_topbar_terminal = b,
                "show_topbar_mixer_icon" => s.show_topbar_mixer_icon = b,
                "show_topbar_wifi" => s.show_topbar_wifi = b,
                "show_topbar_volume" => s.show_topbar_volume = b,
                "show_topbar_switcher" => s.show_topbar_switcher = b,
                "show_topbar_search" => s.show_topbar_search = b,
                "show_topbar_dock_btn" => s.show_topbar_dock_btn = b,
                "clock_24h" => s.clock_24h = b,
                "clock_show_seconds" => s.clock_show_seconds = b,
                "telemetry_poll_ms" => {
                    s.telemetry_poll_ms = v.trim().parse::<u16>().unwrap_or(1000).clamp(500, 2000)
                }
                "show_mon_cpu" => s.show_mon_cpu = b,
                "show_mon_gpu" => s.show_mon_gpu = b,
                "show_mon_vram" => s.show_mon_vram = b,
                "show_mon_ram" => s.show_mon_ram = b,
                "show_mon_temps_fan" => s.show_mon_temps_fan = b,
                "show_mon_disk" => s.show_mon_disk = b,
                "show_health_footer" => s.show_health_footer = b,
                "show_fps_footer" => s.show_fps_footer = b,
                "show_net_footer" => s.show_net_footer = b,
                "show_cc_footer" => s.show_cc_footer = b,
                "show_net_speed" => s.show_net_speed = b,
                "show_net_ping" => s.show_net_ping = b,
                "show_net_stutters" => s.show_net_stutters = b,
                "show_net_ip" => s.show_net_ip = b,
                "show_net_wifi_list" => s.show_net_wifi_list = b,
                "show_net_bluetooth" => s.show_net_bluetooth = b,
                "show_hidden" => s.show_hidden = b,
                "show_topbar" => s.show_topbar = b,
                "show_dock" => s.show_dock = b,
                "hide_native_taskbar" if version >= 2 => s.hide_native_taskbar = b,
                "block_windows_snap_bar" => s.block_windows_snap_bar = b,
                "mission_control_style" => {
                    s.mission_control_style =
                        MissionControlStyle::from_u8(v.trim().parse::<u8>().unwrap_or(0));
                }
                "enable_topbar_snap_zone" => s.enable_topbar_snap_zone = b,
                "enable_snap_assist" => s.enable_snap_assist = b,
                "enable_touchpad_gestures" => s.enable_touchpad_gestures = b,
                "style_external_windows" if version >= 13 => s.style_external_windows = b,
                "enable_desktop_context_menu" => s.enable_desktop_context_menu = b,
                "enable_genie_animation" => s.enable_genie_animation = b,
                "enable_zly_notifications" => s.enable_zly_notifications = b,
                "suppress_windows_native_toasts" => s.suppress_windows_native_toasts = b,
                "notif_show_banners" => s.notif_show_banners = b,
                "notif_show_app_icon" => s.notif_show_app_icon = b,
                "notif_glass_percent" => {
                    s.notif_glass_percent = v.trim().parse::<u8>().unwrap_or(24).min(100)
                }
                "notif_compact_mode" => s.notif_compact_mode = b,
                "notif_duration_secs" => {
                    s.notif_duration_secs = v.trim().parse::<u8>().unwrap_or(5).clamp(3, 12)
                }
                "notif_max_banners" => {
                    s.notif_max_banners = v.trim().parse::<u8>().unwrap_or(3).clamp(1, 5)
                }
                "gpu_preference" => {
                    if let Ok(n) = v.trim().parse::<u8>() {
                        s.gpu_preference = super::theme::GpuPreference::from_u8(n);
                    }
                }
                _ => {}
            }
        }
    }
    s.desktop_menu = load_desktop_menu_config();
    s
}

pub fn load_desktop_menu_config() -> DesktopMenuConfig {
    let mut cfg = DesktopMenuConfig::default();
    let path = config_dir().join("context_menu.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return cfg;
    };
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("custom=") {
            let parts: Vec<&str> = rest.split('|').collect();
            if parts.len() >= 3 {
                let scope = ContextMenuScope::from_u8(parts[0].trim().parse().unwrap_or(2));
                let label = parts[1].trim().to_owned();
                let command = parts[2].trim().to_owned();
                let args = parts.get(3).map(|s| s.trim().to_owned()).unwrap_or_default();
                if !label.is_empty() && !command.is_empty() {
                    cfg.custom_items.push(CustomContextMenuItem {
                        label,
                        command,
                        args,
                        scope,
                    });
                }
            }
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let b = v.trim() == "1" || v.trim().eq_ignore_ascii_case("true");
            match k.trim() {
                "show_new_folder" => cfg.show_new_folder = b,
                "show_new_text_file" => cfg.show_new_text_file = b,
                "show_spotlight" => cfg.show_spotlight = b,
                "show_terminal" => cfg.show_terminal = b,
                "show_desktop_folder" => cfg.show_desktop_folder = b,
                "show_cycle_glass" => cfg.show_cycle_glass = b,
                "show_zly_settings" => cfg.show_zly_settings = b,
                "show_personalize" => cfg.show_personalize = b,
                "show_refresh" => cfg.show_refresh = b,
                "show_item_terminal" => cfg.show_item_terminal = b,
                "show_item_reveal" => cfg.show_item_reveal = b,
                "show_item_copy_path" => cfg.show_item_copy_path = b,
                "show_item_properties" => cfg.show_item_properties = b,
                _ => {}
            }
        }
    }
    cfg
}

pub fn save_desktop_menu_config(cfg: &DesktopMenuConfig) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let b = |v: bool| if v { 1 } else { 0 };
    let mut out = format!(
        "show_new_folder={}\nshow_new_text_file={}\nshow_spotlight={}\nshow_terminal={}\nshow_desktop_folder={}\nshow_cycle_glass={}\nshow_zly_settings={}\nshow_personalize={}\nshow_refresh={}\nshow_item_terminal={}\nshow_item_reveal={}\nshow_item_copy_path={}\nshow_item_properties={}\n",
        b(cfg.show_new_folder),
        b(cfg.show_new_text_file),
        b(cfg.show_spotlight),
        b(cfg.show_terminal),
        b(cfg.show_desktop_folder),
        b(cfg.show_cycle_glass),
        b(cfg.show_zly_settings),
        b(cfg.show_personalize),
        b(cfg.show_refresh),
        b(cfg.show_item_terminal),
        b(cfg.show_item_reveal),
        b(cfg.show_item_copy_path),
        b(cfg.show_item_properties),
    );
    for item in &cfg.custom_items {
        let lbl = item.label.replace('|', " ");
        let cmd = item.command.replace('|', "");
        let args = item.args.replace('|', " ");
        out.push_str(&format!(
            "custom={}|{}|{}|{}\n",
            item.scope.as_u8(),
            lbl,
            cmd,
            args
        ));
    }
    let _ = fs::write(dir.join("context_menu.txt"), out);
}

pub fn save_settings(s: &UserSettings) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let hidden_joined = s.hidden_pinned_apps.join("|");
    let b = |v: bool| if v { 1 } else { 0 };
    let mut body = format!(
        "settings_version=13\nsquircle_icons={}\nglass_mode={}\nliquid_percent={}\ndock_liquid_percent={}\npopover_glass_percent={}\nsurface_theme={}\ndock_theme={}\ndock_style={}\ndock_app_harmony={}\ndock_bottom_gap={}\ndock_capsule_height={}\ndock_icon_size={}\ndock_mag_enabled={}\ndock_magnification={}\ndock_mag_spread={}\ndock_mag_lift={}\nshow_dock_spotlight={}\nshow_dock_settings={}\nshow_dock_tooltips={}\nreserve_dock_work_area={}\nhidden_pinned_apps={}\ntopbar_glass_percent={}\nshow_topbar_battery={}\nshow_topbar_date={}\nshow_topbar_health={}\nshow_topbar_gpu={}\nshow_topbar_net={}\nshow_topbar_media={}\nshow_topbar_screenshot={}\nshow_topbar_recorder={}\nshow_topbar_keep_awake={}\nshow_topbar_terminal={}\nshow_topbar_mixer_icon={}\nshow_topbar_wifi={}\nshow_topbar_volume={}\nshow_topbar_switcher={}\nshow_topbar_search={}\nshow_topbar_dock_btn={}\nshow_mon_cpu={}\nshow_mon_gpu={}\nshow_mon_vram={}\nshow_mon_ram={}\nshow_mon_temps_fan={}\nshow_net_speed={}\nshow_net_ping={}\nshow_net_wifi_list={}\nshow_net_bluetooth={}\nshow_hidden={}\nshow_topbar={}\nshow_dock={}\nhide_native_taskbar={}\nblock_windows_snap_bar={}\nstyle_external_windows={}\nenable_desktop_context_menu={}\nenable_genie_animation={}\nenable_zly_notifications={}\n",
        b(s.squircle_icons),
        s.glass_mode.as_u8(),
        s.liquid_percent,
        s.dock_liquid_percent,
        s.popover_glass_percent,
        s.surface_theme.as_u8(),
        s.surface_theme.as_u8(),
        s.dock_style.as_u8(),
        b(s.dock_app_harmony),
        s.dock_bottom_gap,
        s.dock_capsule_height,
        s.dock_icon_size,
        b(s.dock_mag_enabled),
        s.dock_magnification,
        s.dock_mag_spread,
        s.dock_mag_lift,
        b(s.show_dock_spotlight),
        b(s.show_dock_settings),
        b(s.show_dock_tooltips),
        b(s.reserve_dock_work_area),
        hidden_joined,
        s.topbar_glass_percent,
        b(s.show_topbar_battery),
        b(s.show_topbar_date),
        b(s.show_topbar_health),
        b(s.show_topbar_gpu),
        b(s.show_topbar_net),
        b(s.show_topbar_media),
        b(s.show_topbar_screenshot),
        b(s.show_topbar_recorder),
        b(s.show_topbar_keep_awake),
        b(s.show_topbar_terminal),
        b(s.show_topbar_mixer_icon),
        b(s.show_topbar_wifi),
        b(s.show_topbar_volume),
        b(s.show_topbar_switcher),
        b(s.show_topbar_search),
        b(s.show_topbar_dock_btn),
        b(s.show_mon_cpu),
        b(s.show_mon_gpu),
        b(s.show_mon_vram),
        b(s.show_mon_ram),
        b(s.show_mon_temps_fan),
        b(s.show_net_speed),
        b(s.show_net_ping),
        b(s.show_net_wifi_list),
        b(s.show_net_bluetooth),
        b(s.show_hidden),
        b(s.show_topbar),
        b(s.show_dock),
        b(s.hide_native_taskbar),
        b(s.block_windows_snap_bar),
        b(s.style_external_windows),
        b(s.enable_desktop_context_menu),
        b(s.enable_genie_animation),
        b(s.enable_zly_notifications),
    );
    body.push_str(&format!(
        "show_topbar_cpu={}\nshow_topbar_ram={}\nshow_topbar_vram={}\nshow_topbar_gpu_temp={}\nshow_topbar_gpu_power={}\nshow_topbar_fps={}\nshow_topbar_fps_value={}\nshow_topbar_fps_1low={}\nshow_topbar_fps_frametime={}\nshow_fps_hud_overlay={}\nshow_fps_graph={}\nshow_fps_lows={}\nshow_fps_stutters={}\nshow_fps_usage_strip={}\nshow_topbar_net_jitter={}\nshow_topbar_net_speed={}\nping_target_idx={}\nshow_media_prev_next={}\nshow_media_play_pause={}\nshow_media_seek_btns={}\nmedia_seek_seconds={}\naudio_volume_step={}\nrecorder_fps={}\nrecorder_quality={}\nrecorder_cursor={}\nshow_topbar_clipboard={}\nshow_topbar_color_picker={}\nshow_topbar_focus_timer={}\nfocus_timer_minutes={}\nclock_24h={}\nclock_show_seconds={}\ntelemetry_poll_ms={}\nshow_mon_disk={}\nshow_net_stutters={}\nshow_net_ip={}\n",
        b(s.show_topbar_cpu),
        b(s.show_topbar_ram),
        b(s.show_topbar_vram),
        b(s.show_topbar_gpu_temp),
        b(s.show_topbar_gpu_power),
        b(s.show_topbar_fps),
        b(s.show_topbar_fps_value),
        b(s.show_topbar_fps_1low),
        b(s.show_topbar_fps_frametime),
        b(s.show_fps_hud_overlay),
        b(s.show_fps_graph),
        b(s.show_fps_lows),
        b(s.show_fps_stutters),
        b(s.show_fps_usage_strip),
        b(s.show_topbar_net_jitter),
        b(s.show_topbar_net_speed),
        s.ping_target_idx,
        b(s.show_media_prev_next),
        b(s.show_media_play_pause),
        b(s.show_media_seek_btns),
        s.media_seek_seconds,
        s.audio_volume_step,
        s.recorder_fps,
        s.recorder_quality,
        b(s.recorder_cursor),
        b(s.show_topbar_clipboard),
        b(s.show_topbar_color_picker),
        b(s.show_topbar_focus_timer),
        s.focus_timer_minutes,
        b(s.clock_24h),
        b(s.clock_show_seconds),
        s.telemetry_poll_ms,
        b(s.show_mon_disk),
        b(s.show_net_stutters),
        b(s.show_net_ip),
    ));
    let dock_order_joined = s.dock_pinned_order.join("|");
    let pop_theme_val = s
        .popover_theme
        .map(|th| th.as_u8().to_string())
        .unwrap_or_else(|| "match".to_owned());
    body.push_str(&format!(
        "show_health_footer={}\nshow_fps_footer={}\nshow_net_footer={}\nshow_cc_footer={}\ndock_icon_spacing={}\nsuppress_windows_native_toasts={}\nnotif_show_banners={}\nnotif_show_app_icon={}\nnotif_glass_percent={}\nnotif_compact_mode={}\nnotif_duration_secs={}\nnotif_max_banners={}\nsync_popover_with_topbar={}\npopover_style={}\nrim_optics_preset={}\nrim_optics_scope={}\nrim_refract_pct={}\nrim_bevel_pct={}\nrim_specular_pct={}\nrim_depth_pct={}\ngpu_preference={}\ndock_pinned_order={}\npopover_theme={}\ntopbar_overflow_style={}\ntopbar_shortcuts_icon_only={}\ndock_harmony_opacity={}\ndock_harmony_blur={}\nmission_control_style={}\nenable_topbar_snap_zone={}\nenable_snap_assist={}\nenable_touchpad_gestures={}\n",
        b(s.show_health_footer),
        b(s.show_fps_footer),
        b(s.show_net_footer),
        b(s.show_cc_footer),
        s.dock_icon_spacing,
        b(s.suppress_windows_native_toasts),
        b(s.notif_show_banners),
        b(s.notif_show_app_icon),
        s.notif_glass_percent,
        b(s.notif_compact_mode),
        s.notif_duration_secs,
        s.notif_max_banners,
        b(s.sync_popover_with_topbar),
        s.popover_style.as_u8(),
        s.rim_optics_preset.as_u8(),
        s.rim_optics_scope.as_u8(),
        s.rim_refract_pct,
        s.rim_bevel_pct,
        s.rim_specular_pct,
        s.rim_depth_pct,
        s.gpu_preference.as_u8(),
        dock_order_joined,
        pop_theme_val,
        s.topbar_overflow_style.as_u8(),
        b(s.topbar_shortcuts_icon_only),
        s.dock_harmony_opacity,
        b(s.dock_harmony_blur),
        s.mission_control_style.as_u8(),
        b(s.enable_topbar_snap_zone),
        b(s.enable_snap_assist),
        b(s.enable_touchpad_gestures),
    ));
    let _ = fs::write(dir.join("settings.txt"), body);
}
pub fn load_app_slots() -> Vec<CustomAppSlot> {
    let path = config_dir().join("app_slots.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return default_app_slots();
    };
    let mut slots = Vec::new();
    for line in content.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() >= 3 {
            let custom_icon = parts
                .get(3)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let icon_only = match parts.get(4).map(|s| s.trim()) {
                Some("1") => Some(true),
                Some("0") => Some(false),
                _ => None,
            };
            slots.push(CustomAppSlot {
                show_in_topbar: parts[0].trim() == "1",
                label: parts[1].trim().to_owned(),
                command: parts[2].trim().to_owned(),
                custom_icon,
                icon_only,
            });
        }
    }
    if slots.is_empty() {
        default_app_slots()
    } else {
        slots
    }
}

pub fn save_app_slots(slots: &[CustomAppSlot]) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::new();
    for sl in slots {
        let lbl = sl.label.replace('|', " ");
        let cmd = sl.command.replace('|', "");
        let ico = sl
            .custom_icon
            .as_deref()
            .unwrap_or("")
            .replace('|', "");
        let ico_only = match sl.icon_only {
            Some(true) => "1",
            Some(false) => "0",
            None => "",
        };
        out.push_str(&format!(
            "{}|{}|{}|{}|{}\n",
            if sl.show_in_topbar { 1 } else { 0 },
            lbl,
            cmd,
            ico,
            ico_only,
        ));
    }
    let _ = fs::write(dir.join("app_slots.txt"), out);
}
pub fn default_hotkeys() -> Vec<HotkeyBinding> {
    HotkeyActionId::ALL
        .into_iter()
        .map(|action| HotkeyBinding {
            action,
            chord: action.default_chord(),
        })
        .collect()
}

pub fn load_hotkeys() -> Vec<HotkeyBinding> {
    let mut bindings = default_hotkeys();
    let path = config_dir().join("hotkeys.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return bindings;
    };
    for line in content.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            let chord = KeyChord::deserialize(v.trim());
            if let Some(b) = bindings.iter_mut().find(|b| b.action.key_name().as_ref() == k) {
                b.chord = chord;
            } else if let Some(action) = HotkeyActionId::from_key_name(k) {
                bindings.push(HotkeyBinding { action, chord });
            }
        }
    }
    bindings
}

pub fn save_hotkeys(bindings: &[HotkeyBinding]) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::new();
    for b in bindings {
        out.push_str(&format!("{}={}\n", b.action.key_name(), b.chord.serialize()));
    }
    let _ = fs::write(dir.join("hotkeys.txt"), out);
}

pub fn default_places() -> Vec<SavedPlace> {
    let mut places = vec![
        SavedPlace {
            label: "Spotlight".into(),
            kind: PlaceKind::Spotlight,
            glyph_kind: 1,
        },
        SavedPlace {
            label: "Applications".into(),
            kind: PlaceKind::Apps,
            glyph_kind: 3,
        },
    ];

    if let Ok(profile) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(profile);
        for (label, sub, glyph) in [
            ("Desktop", "Desktop", 7u32),
            ("Downloads", "Downloads", 2u32),
            ("Documents", "Documents", 4u32),
        ] {
            let p = base.join(sub);
            if p.exists() {
                places.push(SavedPlace {
                    label: label.into(),
                    kind: PlaceKind::Folder(p),
                    glyph_kind: glyph,
                });
            }
        }
    }

    let proj = PathBuf::from(r"C:\antigravityKod");
    if proj.exists() {
        places.push(SavedPlace {
            label: "Projects".into(),
            kind: PlaceKind::Folder(proj),
            glyph_kind: 4,
        });
    }

    for drv in Win32Platform::list_drives() {
        let label = drv.to_string_lossy().trim_end_matches('\\').to_owned();
        places.push(SavedPlace {
            label,
            kind: PlaceKind::Folder(drv),
            glyph_kind: 6,
        });
    }

    places
}

pub fn load_places() -> Vec<SavedPlace> {
    let path = config_dir().join("places.txt");
    let Ok(content) = fs::read_to_string(path) else {
        return default_places();
    };
    let mut places = Vec::new();
    for line in content.lines() {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() < 3 {
            continue;
        }
        let kind = match parts[0] {
            "spotlight" => PlaceKind::Spotlight,
            "apps" => PlaceKind::Apps,
            "folder" if parts.len() >= 4 => {
                let pb = PathBuf::from(parts[3]);
                if !pb.exists() {
                    continue;
                }
                PlaceKind::Folder(pb)
            }
            _ => continue,
        };
        let label = parts[1].to_owned();
        let glyph_kind = parts[2].parse::<u32>().unwrap_or(2);
        places.push(SavedPlace {
            label,
            kind,
            glyph_kind,
        });
    }
    if places.is_empty() {
        default_places()
    } else {
        places
    }
}

pub fn save_places(places: &[SavedPlace]) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let mut out = String::new();
    for p in places {
        match &p.kind {
            PlaceKind::Spotlight => {
                out.push_str(&format!("spotlight|{}|{}\n", p.label, p.glyph_kind));
            }
            PlaceKind::Apps => {
                out.push_str(&format!("apps|{}|{}\n", p.label, p.glyph_kind));
            }
            PlaceKind::Folder(pb) => {
                out.push_str(&format!(
                    "folder|{}|{}|{}\n",
                    p.label,
                    p.glyph_kind,
                    pb.to_string_lossy()
                ));
            }
        }
    }
    let _ = fs::write(dir.join("places.txt"), out);
}
