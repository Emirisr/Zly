//! GPU core initialization and creation of all 17 overlay WindowSurfaces.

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
use zly_gpu::{FULL_CLIP, GlassRenderer, UiScene, UiSprite};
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
use crate::dock::{DOCK_MENU_H_LOGICAL, DOCK_MENU_W_LOGICAL, DockItemKind, DockMenuAction, DockState, dock_window_height_log};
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
    GpuPreference, PlaceKind, SurfaceTheme, cycle_app_slot_preset, default_hotkeys, default_places,
    save_app_slots, save_hotkeys, save_places, save_settings,
};
#[allow(unused_imports)]
use crate::switcher::{SWITCHER_H_LOGICAL, SWITCHER_W_LOGICAL, SwitcherAction};
#[allow(unused_imports)]
use crate::topbar::{TOPBAR_H_LOGICAL, TopBarAction, TopBarState};
#[allow(unused_imports)]
use crate::window_chrome::{CHROME_H_LOGICAL, CHROME_W_LOGICAL, ChromeAction};
#[allow(unused_imports)]
use crate::window_host::{
    ActiveExternalGenie, SharedGpuCore, WindowSlot, WindowSurface, ZlyUserEvent, align_up_4,
    create_window_surface, extract_hwnd, keycode_to_win32_vk, select_surface_format,
};
use crate::ZlyApp;

impl ZlyApp {
    pub(crate) fn handle_resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu_core.is_some() {
            return;
        }

        let metrics = Win32Shell::primary_monitor_metrics();
        self.guard.save_original_work_area(
            metrics.work_x,
            metrics.work_y,
            metrics.work_x + metrics.work_w as i32,
            metrics.work_y + metrics.work_h as i32,
        );
        self.state.mon_pos_phys = [metrics.mon_x, metrics.mon_y];
        self.state.mon_size_phys = [metrics.mon_w, metrics.mon_h];

        // 3A: If Snap Bar or Precision Touchpad HKCU policy needs a `twinui.dll` reload, raise
        // an ultra-fast (~10ms) Freeze-Frame Curtain BEFORE exiting Explorer AND run the
        // controlled `explorer.exe` restart in PARALLEL while our DX12 GPU core + 20 windows
        // initialize on the main thread!
        let disable_snap = self.state.settings.block_windows_snap_bar;
        let disable_tp = self.state.settings.enable_touchpad_gestures;
        let need_explorer_refresh = (disable_snap || disable_tp)
            && self
                .guard
                .prepare_os_shell_policy_change(disable_snap, disable_tp);
        let startup_curtain = if need_explorer_refresh {
            zly_win32::DesktopTransitionCurtain::capture_and_show()
        } else {
            None
        };
        let explorer_refresh_thread = if need_explorer_refresh {
            Some(std::thread::spawn(
                Win32Shell::restart_explorer_preserving_folders,
            ))
        } else {
            None
        };

        // 1. Create Primary Spotlight Window (skip_taskbar + no_redirection_bitmap = native OS overlay!)
        let spot_attrs = Window::default_attributes()
            .with_title("Zly")
            .with_inner_size(LogicalSize::new(DEFAULT_W as f64, DEFAULT_H as f64))
            .with_min_inner_size(LogicalSize::new(MIN_W as f64, MIN_H as f64))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(true)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let spot_win = Arc::new(
            event_loop
                .create_window(spot_attrs)
                .expect("create spotlight window"),
        );
        let sf = spot_win.scale_factor() as f32;
        let spot_sz = spot_win.outer_size();
        let spot_x = metrics.mon_x + ((metrics.mon_w as i32 - spot_sz.width as i32) / 2);
        let spot_y = metrics.mon_y + ((metrics.mon_h as i32 - spot_sz.height as i32) / 2);
        spot_win.set_outer_position(PhysicalPosition::new(spot_x, spot_y));
        self.state.win_pos_phys = [spot_x, spot_y];
        self.state.win_size_phys = [spot_sz.width, spot_sz.height];
        self.state.win_w = spot_sz.width as f32 / sf;
        self.state.win_h = spot_sz.height as f32 / sf;

        let spot_hwnd = extract_hwnd(&spot_win);
        if spot_hwnd != 0 {
            Win32Platform::configure_liquid_glass_window(spot_hwnd, false);
            Win32Shell::configure_shell_overlay_window(spot_hwnd, false);
        }

        // 2. Initialize Shared DX12 GPU Core using native `wgpu 30` `DxgiFromVisual`
        //    DirectComposition + `Bgra8Unorm` + `CompositeAlphaMode::PreMultiplied`!
        let (mut core, mut spot_bundle) = pollster::block_on(async {
            let mut desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
                event_loop.owned_display_handle(),
            ));
            desc.backends = wgpu::Backends::DX12;
            desc.backend_options.dx12.presentation_system =
                wgpu::Dx12SwapchainKind::DxgiFromVisual;
            let instance = wgpu::Instance::new(desc);

            let spot_surface = instance
                .create_surface(spot_win.clone())
                .expect("create spotlight DxgiFromVisual surface");

            let power_preference = match self.state.settings.gpu_preference {
                GpuPreference::WindowsDefault => wgpu::PowerPreference::LowPower,
                GpuPreference::HighPerformance => wgpu::PowerPreference::HighPerformance,
            };
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference,
                    compatible_surface: Some(&spot_surface),
                    force_fallback_adapter: false,
                    ..Default::default()
                })
                .await
                .expect("find DX12 GPU adapter");
            if crate::diag::is_enabled() {
                let info = adapter.get_info();
                crate::diag::log(
                    "GPU_ADAPTER",
                    &format!(
                        "pref={:?} name={} vendor=0x{:X} type={:?} backend={:?}",
                        self.state.settings.gpu_preference,
                        info.name,
                        info.vendor,
                        info.device_type,
                        info.backend
                    ),
                );
            }
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor::default())
                .await
                .expect("create GPU device");

            let caps = spot_surface.get_capabilities(&adapter);
            let format = select_surface_format(&caps);
            let alpha_mode = if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
            {
                wgpu::CompositeAlphaMode::PreMultiplied
            } else if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
            {
                wgpu::CompositeAlphaMode::PostMultiplied
            } else {
                caps.alpha_modes[0]
            };
            let dcomp_supported = matches!(
                alpha_mode,
                wgpu::CompositeAlphaMode::PreMultiplied | wgpu::CompositeAlphaMode::PostMultiplied
            );

            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: spot_sz.width.max(1),
                height: spot_sz.height.max(1),
                present_mode: wgpu::PresentMode::Fifo,
                alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: 1,
                color_space: wgpu::SurfaceColorSpace::Auto,
            };
            spot_surface.configure(&device, &config);

            let renderer = GlassRenderer::new(&device, &queue, config.format);
            let spot_bundle = WindowSurface {
                slot_idx: WindowSlot::Spotlight.index(),
                surface: spot_surface,
                config,
                scene: UiScene::default(),
                hwnd_raw: spot_hwnd,
                window: spot_win,
                pos_phys: [spot_x, spot_y],
                size_phys: [spot_sz.width.max(1), spot_sz.height.max(1)],
                visible: false,
            };
            let core = SharedGpuCore {
                instance,
                adapter,
                device,
                queue,
                renderer,
                dcomp_supported,
            };
            (core, spot_bundle)
        });

        self.state.dcomp_active = core.dcomp_supported;

        // 3. Create macOS Top Menu Bar Window (32px tall, full width, NOACTIVATE + skip_taskbar)
        let tb_h_phys = align_up_4((TOPBAR_H_LOGICAL * sf).round().max(24.0) as u32);
        let tb_attrs = Window::default_attributes()
            .with_title("Zly Menu Bar")
            .with_inner_size(PhysicalSize::new(metrics.mon_w, tb_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let tb_win = Arc::new(
            event_loop
                .create_window(tb_attrs)
                .expect("create topbar window"),
        );
        tb_win.set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
        let tb_hwnd = extract_hwnd(&tb_win);
        Win32Shell::configure_shell_overlay_window(tb_hwnd, true);
        let mut tb_bundle =
            create_window_surface(&core, WindowSlot::TopBar.index(), tb_win, tb_hwnd, [metrics.mon_x, metrics.mon_y]);
        self.topbar_state = TopBarState::new(metrics.mon_w as f32 / sf);
        self.topbar_state.status = Win32Shell::system_status();

        // 4. Create full-width transparent macOS Floating Animated Dock Window (1A: permanently
        //    full monitor width so Floating Pill & Adaptive App Harmony never resize/reconfigure
        //    swapchains or desync Win32 HRGN on minimize/restore; side space is 100% click-through!)
        let init_dock_h = dock_window_height_log(&self.state.settings);
        let mut init_dock_state = DockState::new(metrics.mon_w as f32 / sf, init_dock_h);
        let init_running = Win32Shell::list_running_apps(&[spot_hwnd, tb_hwnd]);
        init_dock_state.sync_running_apps(&init_running, &self.state.settings);
        let (dock_w_log, dock_h_log) = init_dock_state
            .preferred_window_size_log(&self.state.settings, metrics.mon_w as f32 / sf);
        let dock_w_phys = metrics.mon_w.max(360);
        let dock_h_phys = align_up_4((dock_h_log * sf).round().max(80.0) as u32);
        init_dock_state.width_log = dock_w_phys as f32 / sf;
        init_dock_state.height_log = dock_h_phys as f32 / sf;
        let _ = dock_w_log;
        let dock_x = metrics.mon_x;
        let dock_y = if self.state.settings.hide_native_taskbar {
            metrics.mon_y + metrics.mon_h as i32 - dock_h_phys as i32
        } else {
            metrics.work_y + metrics.work_h as i32 - dock_h_phys as i32
        };
        let dock_attrs = Window::default_attributes()
            .with_title("Zly Dock")
            .with_inner_size(PhysicalSize::new(dock_w_phys, dock_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let dock_win = Arc::new(
            event_loop
                .create_window(dock_attrs)
                .expect("create dock window"),
        );
        dock_win.set_outer_position(PhysicalPosition::new(dock_x, dock_y));
        let dock_hwnd = extract_hwnd(&dock_win);
        Win32Shell::configure_shell_overlay_window(dock_hwnd, true);
        let mut dock_bundle =
            create_window_surface(&core, WindowSlot::Dock.index(), dock_win, dock_hwnd, [dock_x, dock_y]);
        self.dock_state = init_dock_state;

        // 4a. Create separate Floating Dock Right-Click Context Menu Window (hidden until right-click!)
        let dm_w_phys = align_up_4((DOCK_MENU_W_LOGICAL * sf).round() as u32);
        let dm_h_phys = align_up_4((DOCK_MENU_H_LOGICAL * sf).round() as u32);
        let dm_attrs = Window::default_attributes()
            .with_title("Zly Dock Menu")
            .with_inner_size(PhysicalSize::new(dm_w_phys, dm_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let dm_win = Arc::new(
            event_loop
                .create_window(dm_attrs)
                .expect("create dock menu window"),
        );
        let dm_hwnd = extract_hwnd(&dm_win);
        Win32Shell::configure_shell_overlay_window(dm_hwnd, false);
        let dm_bundle = create_window_surface(&core, WindowSlot::DockMenu.index(), dm_win, dm_hwnd, [dock_x, dock_y]);

        // 4b. Create macOS Control Center Popover Window (top-right under Top Bar)
        let cc_w_phys = align_up_4((CC_W_LOGICAL * sf).round() as u32);
        let cc_h_phys = align_up_4((CC_H_LOGICAL * sf).round() as u32);
        let cc_x = metrics.mon_x + metrics.mon_w as i32 - cc_w_phys as i32 - (10.0 * sf).round() as i32;
        let cc_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let cc_attrs = Window::default_attributes()
            .with_title("Zly Control Center")
            .with_inner_size(PhysicalSize::new(cc_w_phys, cc_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let cc_win = Arc::new(
            event_loop
                .create_window(cc_attrs)
                .expect("create control center window"),
        );
        cc_win.set_outer_position(PhysicalPosition::new(cc_x, cc_y));
        let cc_hwnd = extract_hwnd(&cc_win);
        Win32Shell::configure_shell_overlay_window(cc_hwnd, false);
        let cc_bundle = create_window_surface(&core, WindowSlot::ControlCenter.index(), cc_win, cc_hwnd, [cc_x, cc_y]);

        // 4c. Create macOS Liquid Glass Window Switcher (`Alt + \``)
        let sw_w_phys = align_up_4((SWITCHER_W_LOGICAL * sf).round() as u32);
        let sw_h_phys = align_up_4((SWITCHER_H_LOGICAL * sf).round() as u32);
        let sw_x = metrics.mon_x + ((metrics.mon_w as i32 - sw_w_phys as i32) / 2);
        let sw_y = metrics.mon_y + ((metrics.mon_h as i32 - sw_h_phys as i32) / 2);
        let sw_attrs = Window::default_attributes()
            .with_title("Zly Switcher")
            .with_inner_size(PhysicalSize::new(sw_w_phys, sw_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let sw_win = Arc::new(
            event_loop
                .create_window(sw_attrs)
                .expect("create switcher window"),
        );
        sw_win.set_outer_position(PhysicalPosition::new(sw_x, sw_y));
        let sw_hwnd = extract_hwnd(&sw_win);
        Win32Shell::configure_shell_overlay_window(sw_hwnd, false);
        let sw_bundle = create_window_surface(&core, WindowSlot::Switcher.index(), sw_win, sw_hwnd, [sw_x, sw_y]);

        // 4d. Create Zly Liquid Glass Desktop Right-Click Context Menu Window (slot 6)
        let ctx_w_phys = align_up_4((CTX_MENU_W_LOGICAL * sf).round() as u32);
        let ctx_h_phys = align_up_4((CTX_MENU_H_LOGICAL * sf).round() as u32);
        let ctx_attrs = Window::default_attributes()
            .with_title("Zly Desktop Menu")
            .with_inner_size(PhysicalSize::new(ctx_w_phys, ctx_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let ctx_win = Arc::new(
            event_loop
                .create_window(ctx_attrs)
                .expect("create desktop context menu window"),
        );
        let ctx_hwnd = extract_hwnd(&ctx_win);
        Win32Shell::configure_shell_overlay_window(ctx_hwnd, false);
        let ctx_bundle = create_window_surface(&core, WindowSlot::DesktopMenu.index(), ctx_win, ctx_hwnd, [200, 200]);

        // 4e. Create Floating macOS Traffic-Light Window Controls Overlay (slot 7, NOACTIVATE!)
        let wc_w_phys = align_up_4((CHROME_W_LOGICAL * sf).round() as u32);
        let wc_h_phys = align_up_4((CHROME_H_LOGICAL * sf).round() as u32);
        let wc_attrs = Window::default_attributes()
            .with_title("Zly Window Controls")
            .with_inner_size(PhysicalSize::new(wc_w_phys, wc_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let wc_win = Arc::new(
            event_loop
                .create_window(wc_attrs)
                .expect("create macos traffic-light chrome window"),
        );
        let wc_hwnd = extract_hwnd(&wc_win);
        Win32Shell::configure_shell_overlay_window(wc_hwnd, true);
        let wc_bundle = create_window_surface(&core, WindowSlot::WindowChrome.index(), wc_win, wc_hwnd, [0, 0]);

        // 4f. Create Fullscreen Click-Through macOS Genie Minimize Animation Overlay (slot 8)
        let go_attrs = Window::default_attributes()
            .with_title("Zly Genie Overlay")
            .with_inner_size(PhysicalSize::new(metrics.mon_w, metrics.mon_h))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let go_win = Arc::new(
            event_loop
                .create_window(go_attrs)
                .expect("create genie overlay window"),
        );
        go_win.set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
        let go_hwnd = extract_hwnd(&go_win);
        Win32Shell::configure_shell_overlay_window(go_hwnd, true);
        Win32Shell::set_click_through(go_hwnd, true);
        let mut go_bundle =
            create_window_surface(&core, WindowSlot::GenieOverlay.index(), go_win, go_hwnd, [metrics.mon_x, metrics.mon_y]);

        // 4g. Create Zly Liquid Glass macOS Notification Banner Overlay (slot 9, top-right under Top Bar!)
        //     N1: Fixed full-ceiling swapchain (`NOTIF_W_LOGICAL x NOTIF_H_LOGICAL`) + permanent
        //     `WS_EX_NOACTIVATE` for banners -> ZERO swapchain resizes, ZERO focus steals!
        let nw_phys = align_up_4((NOTIF_W_LOGICAL * sf).round() as u32);
        let nh_phys = align_up_4((NOTIF_H_LOGICAL * sf).round() as u32);
        let pad_edge = (8.0 * sf).round() as i32;
        let nx = (metrics.mon_x + metrics.mon_w as i32 - nw_phys as i32)
            .clamp(metrics.mon_x + pad_edge, (metrics.mon_x + metrics.mon_w as i32 - nw_phys as i32).max(metrics.mon_x + pad_edge));
        let ny = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let notif_attrs = Window::default_attributes()
            .with_title("Zly Notifications")
            .with_inner_size(PhysicalSize::new(nw_phys, nh_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let notif_win = Arc::new(
            event_loop
                .create_window(notif_attrs)
                .expect("create notifications window"),
        );
        notif_win.set_outer_position(PhysicalPosition::new(nx, ny));
        let notif_hwnd = extract_hwnd(&notif_win);
        Win32Shell::configure_shell_overlay_window(notif_hwnd, true);
        let notif_bundle = create_window_surface(&core, WindowSlot::Notifications.index(), notif_win, notif_hwnd, [nx, ny]);

        // 4h. Standalone Dedicated Zly Settings Window (slot 10 — completely separate from Spotlight!)
        let swin_w_phys = align_up_4((SETTINGS_W_LOGICAL * sf).round() as u32);
        let swin_h_phys = align_up_4((SETTINGS_H_LOGICAL * sf).round() as u32);
        let swin_x = metrics.mon_x + ((metrics.mon_w as i32 - swin_w_phys as i32) / 2);
        let swin_y = metrics.mon_y + ((metrics.mon_h as i32 - swin_h_phys as i32) / 2);
        let swin_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Settings")
                        .with_inner_size(PhysicalSize::new(swin_w_phys, swin_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create settings window"),
        );
        swin_win.set_outer_position(PhysicalPosition::new(swin_x, swin_y));
        let swin_hwnd = extract_hwnd(&swin_win);
        Win32Shell::configure_normal_app_window(swin_hwnd);
        let swin_bundle = create_window_surface(&core, WindowSlot::Settings.index(), swin_win, swin_hwnd, [swin_x, swin_y]);

        // 4i. Dedicated Wi-Fi & Bluetooth Popover (slot 11)
        let np_w_phys = align_up_4((NET_W_LOGICAL * sf).round() as u32);
        let np_h_phys = align_up_4((NET_H_LOGICAL * sf).round() as u32);
        let np_x = (metrics.mon_x + metrics.mon_w as i32 - np_w_phys as i32 - (120.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let np_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let np_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Network")
                        .with_inner_size(PhysicalSize::new(np_w_phys, np_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create network popover"),
        );
        np_win.set_outer_position(PhysicalPosition::new(np_x, np_y));
        let np_hwnd = extract_hwnd(&np_win);
        Win32Shell::configure_shell_overlay_window(np_hwnd, false);
        let np_bundle = create_window_surface(&core, WindowSlot::NetworkPopover.index(), np_win, np_hwnd, [np_x, np_y]);

        // 4j. Dedicated Audio Volume & Per-App Mixer Popover (slot 12)
        let ap_w_phys = align_up_4((AUDIO_W_LOGICAL * sf).round() as u32);
        let ap_h_phys = align_up_4((AUDIO_H_LOGICAL * sf).round() as u32);
        let ap_x = (metrics.mon_x + metrics.mon_w as i32 - ap_w_phys as i32 - (84.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let ap_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let ap_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Audio Mixer")
                        .with_inner_size(PhysicalSize::new(ap_w_phys, ap_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create audio popover"),
        );
        ap_win.set_outer_position(PhysicalPosition::new(ap_x, ap_y));
        let ap_hwnd = extract_hwnd(&ap_win);
        Win32Shell::configure_shell_overlay_window(ap_hwnd, false);
        let ap_bundle = create_window_surface(&core, WindowSlot::AudioPopover.index(), ap_win, ap_hwnd, [ap_x, ap_y]);

        // 4k. Dedicated System Health & Utilities Popover (slot 13)
        let hp_w_phys = align_up_4((HEALTH_W_LOGICAL * sf).round() as u32);
        let hp_h_phys = align_up_4((HEALTH_H_LOGICAL * sf).round() as u32);
        let hp_x = (metrics.mon_x + metrics.mon_w as i32 - hp_w_phys as i32 - (210.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let hp_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let hp_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly System Health")
                        .with_inner_size(PhysicalSize::new(hp_w_phys, hp_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create health popover"),
        );
        hp_win.set_outer_position(PhysicalPosition::new(hp_x, hp_y));
        let hp_hwnd = extract_hwnd(&hp_win);
        Win32Shell::configure_shell_overlay_window(hp_hwnd, false);
        let hp_bundle = create_window_surface(&core, WindowSlot::HealthPopover.index(), hp_win, hp_hwnd, [hp_x, hp_y]);

        // 4l. Dedicated System & Power Dropdown Menu (slot 14)
        let pm_w_phys = align_up_4((POWER_MENU_W_LOGICAL * sf).round() as u32);
        let pm_h_phys = align_up_4((POWER_MENU_H_LOGICAL * sf).round() as u32);
        let pm_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Power Menu")
                        .with_inner_size(PhysicalSize::new(pm_w_phys, pm_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create power menu"),
        );
        let pm_hwnd = extract_hwnd(&pm_win);
        Win32Shell::configure_shell_overlay_window(pm_hwnd, false);
        let pm_bundle = create_window_surface(&core, WindowSlot::PowerMenu.index(), pm_win, pm_hwnd, [8, tb_h_phys as i32]);

        // 4m. Dedicated FPS & Frame-Time Telemetry Popover (slot 15)
        let fp_w_phys = align_up_4((FPS_W_LOGICAL * sf).round() as u32);
        let fp_h_phys = align_up_4((FPS_H_LOGICAL * sf).round() as u32);
        let fp_x = (metrics.mon_x + metrics.mon_w as i32 - fp_w_phys as i32 - (260.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let fp_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let fp_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly FPS Telemetry")
                        .with_inner_size(PhysicalSize::new(fp_w_phys, fp_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create fps popover"),
        );
        fp_win.set_outer_position(PhysicalPosition::new(fp_x, fp_y));
        let fp_hwnd = extract_hwnd(&fp_win);
        Win32Shell::configure_shell_overlay_window(fp_hwnd, false);
        let fp_bundle = create_window_surface(&core, WindowSlot::FpsPopover.index(), fp_win, fp_hwnd, [fp_x, fp_y]);

        // 4n. Dedicated Clipboard History Popover (slot 16)
        let cp_w_phys = align_up_4((CLIP_W_LOGICAL * sf).round() as u32);
        let cp_h_phys = align_up_4((CLIP_H_LOGICAL * sf).round() as u32);
        let cp_x = (metrics.mon_x + metrics.mon_w as i32 - cp_w_phys as i32 - (170.0 * sf).round() as i32)
            .max(metrics.mon_x + 8);
        let cp_y = metrics.mon_y + tb_h_phys as i32 + (6.0 * sf).round() as i32;
        let cp_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Clipboard")
                        .with_inner_size(PhysicalSize::new(cp_w_phys, cp_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create clipboard popover"),
        );
        cp_win.set_outer_position(PhysicalPosition::new(cp_x, cp_y));
        let cp_hwnd = extract_hwnd(&cp_win);
        Win32Shell::configure_shell_overlay_window(cp_hwnd, false);
        let cp_bundle = create_window_surface(&core, WindowSlot::ClipboardPopover.index(), cp_win, cp_hwnd, [cp_x, cp_y]);

        // 4o. Dedicated Dynamic TopBar Overflow Popover (slot 17 — Tray Grid O2 & List Menu O1)
        let ov_w_phys = align_up_4((crate::overflow_popover::OVERFLOW_DEFAULT_W_LOGICAL * sf).round() as u32);
        let ov_h_phys = align_up_4((crate::overflow_popover::OVERFLOW_DEFAULT_H_LOGICAL * sf).round() as u32);
        let ov_win = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Zly Overflow")
                        .with_inner_size(PhysicalSize::new(ov_w_phys, ov_h_phys))
                        .with_decorations(false)
                        .with_transparent(true)
                        .with_visible(false)
                        .with_resizable(false)
                        .with_skip_taskbar(true)
                        .with_no_redirection_bitmap(true),
                )
                .expect("create topbar overflow popover"),
        );
        let ov_hwnd = extract_hwnd(&ov_win);
        Win32Shell::configure_shell_overlay_window(ov_hwnd, false);
        let ov_bundle = create_window_surface(
            &core,
            WindowSlot::TopBarOverflow.index(),
            ov_win,
            ov_hwnd,
            [metrics.mon_x + 200, metrics.mon_y + tb_h_phys as i32 + 6],
        );

        // 4p. Fullscreen Click-Through Liquid TopBar Morph Snap Bar + Ghost Preview Overlay (slot 18)
        let so_attrs = Window::default_attributes()
            .with_title("Zly Snap Overlay")
            .with_inner_size(PhysicalSize::new(metrics.mon_w, metrics.mon_h))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let so_win = Arc::new(
            event_loop
                .create_window(so_attrs)
                .expect("create snap overlay window"),
        );
        so_win.set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
        let so_hwnd = extract_hwnd(&so_win);
        Win32Shell::configure_shell_overlay_window(so_hwnd, true);
        Win32Shell::set_click_through(so_hwnd, true);
        let mut so_bundle = create_window_surface(
            &core,
            WindowSlot::SnapOverlay.index(),
            so_win,
            so_hwnd,
            [metrics.mon_x, metrics.mon_y],
        );

        // 4q. Interactive Quick Second-Window Picker / Zly Snap Assist Window (slot 19)
        let sa_w_phys = align_up_4((520.0 * sf).round() as u32);
        let sa_h_phys = align_up_4((380.0 * sf).round() as u32);
        let sa_attrs = Window::default_attributes()
            .with_title("Zly Snap Assist")
            .with_inner_size(PhysicalSize::new(sa_w_phys, sa_h_phys))
            .with_decorations(false)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(false)
            .with_skip_taskbar(true)
            .with_no_redirection_bitmap(true);
        let sa_win = Arc::new(
            event_loop
                .create_window(sa_attrs)
                .expect("create snap assist window"),
        );
        let sa_hwnd = extract_hwnd(&sa_win);
        Win32Shell::configure_shell_overlay_window(sa_hwnd, false);
        let sa_bundle = create_window_surface(
            &core,
            WindowSlot::SnapAssist.index(),
            sa_win,
            sa_hwnd,
            [metrics.mon_x + 200, metrics.mon_y + 80],
        );

        // Bind live zero-copy DWM thumbnail hosts to Mission Control & Snap Assist HWNDs
        self.switcher_thumbs.set_dest_hwnd(sw_hwnd);
        self.snap_assist_thumbs.set_dest_hwnd(sa_hwnd);

        // 5. Seed initial live behind-monitor backdrop ONCE into the single shared `GlassRenderer`!
        let seed_backdrop = zly_win32::LiveBackdropCapturer::new()
            .and_then(|mut cap| {
                cap.capture_region(metrics.mon_x, metrics.mon_y, metrics.mon_w, metrics.mon_h)
            })
            .or_else(load_desktop_wallpaper_rgba);
        let mut init_harmony_rgb: Option<[u8; 3]> = None;
        if let Some((bw, bh, rgba)) = seed_backdrop {
            init_harmony_rgb = Some(crate::backdrop::sample_bottom_app_rgb(&rgba, bw, bh));
            core.renderer
                .upload_backdrop_and_blur(&core.device, &core.queue, bw, bh, &rgba);
        }

        // Immediately scrub any stuck DWM border colors from Windows Notification Toast / XAML popups!

        // Initial running apps + system status + real Windows audio volume sync
        let zly_hwnds = [
            spot_hwnd, tb_hwnd, dock_hwnd, dm_hwnd, cc_hwnd, sw_hwnd, ctx_hwnd, wc_hwnd, go_hwnd,
            notif_hwnd, swin_hwnd, np_hwnd, ap_hwnd, hp_hwnd, pm_hwnd, fp_hwnd, cp_hwnd, ov_hwnd,
            so_hwnd, sa_hwnd,
        ];
        self.topbar_state.active_app = Win32Shell::foreground_app_name(&zly_hwnds);
        self.topbar_state.status = Win32Shell::system_status();
        self.topbar_state.health = self.health_sampler.sample();
        let init_gpu = self.nvml.as_ref().map(|n| n.sample()).unwrap_or_default();
        self.topbar_state.gpu = init_gpu.clone();
        self.topbar_state.fps = self.fps_monitor.latest();
        self.topbar_state.ping = self.ping_monitor.latest();
        self.topbar_state.app_slots = self.app_slots.clone();
        self.topbar_state.focus_remaining_secs = self.focus_remaining_secs;
        self.health_pop_state.metrics = self.topbar_state.health;
        self.health_pop_state.gpu = init_gpu;
        self.health_pop_state.disk = sample_system_disk();
        let (vol, muted) = Win32Shell::get_master_volume();
        self.topbar_state.volume_pct = (vol * 100.0).round() as u8;
        self.topbar_state.volume_muted = muted;
        let running = Win32Shell::list_running_apps(&zly_hwnds);
        for app in &running {
            if !app.is_minimized
                && let Some(r) = Win32Shell::window_extended_frame_bounds(app.hwnd)
            {
                self.last_window_rects.insert(app.hwnd, r);
            }
        }
        self.dock_state.sync_running_apps(&running, &self.state.settings);
        if let Some(rgb) = init_harmony_rgb {
            self.dock_state.set_app_harmony_color(rgb);
            self.dock_state.app_harmony_rgb = [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32];
        }
        if self.state.settings.dock_app_harmony {
            let init_spans = Win32Shell::bottom_app_harmony_spans(&zly_hwnds);
            let any_max = !init_spans.is_empty();
            self.state.backdrop_worker.update_harmony_spans(init_spans);
            if any_max {
                self.dock_state.set_app_harmony_active(true);
                self.dock_state.app_harmony_mix = 1.0;
            }
        }

        // Render Frame 1 offscreen on active windows, THEN uncloak & show -> ZERO startup white flash!
        let time_sec = self.state.start_time.elapsed().as_secs_f32();
        self.state
            .build_scene(&core.renderer, sf, false, &mut spot_bundle.scene);
        spot_bundle.render_and_present(&mut core);

        let tb_norm = Self::win_rect_norm_for(tb_bundle.pos_phys, tb_bundle.size_phys, metrics);
        self.topbar_state.build_scene(
            &core.renderer,
            &mut self.state.icon_loader,
            sf,
            &self.state.settings,
            tb_norm,
            core.dcomp_supported,
            time_sec,
            &mut tb_bundle.scene,
        );
        tb_bundle.render_and_present(&mut core);

        let dk_norm = Self::win_rect_norm_for(dock_bundle.pos_phys, dock_bundle.size_phys, metrics);
        self.dock_state.build_scene(
            &core.renderer,
            &mut self.state.icon_loader,
            sf,
            &self.state.settings,
            dk_norm,
            core.dcomp_supported,
            time_sec,
            &mut dock_bundle.scene,
        );
        dock_bundle.render_and_present(&mut core);
        // Immediately lock the Dock's kernel `SetWindowRgn` strictly to the EXACT rounded visible
        // Dock pill (`CreateRoundRectRgn`) so ZERO rectangle or shadow box ever appears!
        let init_rgn = self.dock_state.idle_hit_region_phys(sf, &self.state.settings);
        Win32Shell::set_window_round_hit_region(dock_hwnd, Some(init_rgn));
        self.dock_hit_region = Some(Some(init_rgn));

        if self.state.settings.enable_zly_notifications
            && self.state.settings.suppress_windows_native_toasts
        {
            self.guard.track_windows_toasts();
            // Ensure Windows keeps writing notifications into wpndatabase.db-wal while we
            // cleanly suppress the native side toast CoreWindow (zero flash, zero duplicates!)
            Win32Shell::set_windows_toasts_enabled(true);
            Win32Shell::suppress_native_windows_toast_host();
        }
        if self.state.settings.enable_genie_animation {
            self.guard.track_min_animate();
            Win32Shell::set_min_animate(false);
        }

        // Join the parallel Explorer refresh thread BEFORE touching desktop icons, hiding the
        // fresh Shell_TrayWnd, or registering AppBars (by now GPU init overlapped ~200–300ms!).
        if let Some(handle) = explorer_refresh_thread
            && let Ok(rep) = handle.join()
            && crate::diag::is_enabled()
        {
            crate::diag::log(
                "EXPLORER_SYNC_STARTUP",
                &format!(
                    "restarted={} saved_folders={} reopened={} elapsed_ms={}",
                    rep.restarted, rep.saved_folders, rep.reopened_folders, rep.elapsed_ms
                ),
            );
        }

        crate::diag::log_desktop_checkpoint("STARTUP_BASELINE");
        // If a previous session was hard-killed (TerminateProcess), recover its saved icon layout first!
        if let Some(prev_crash_icons) = Win32Shell::read_desktop_icon_backup_file() {
            let recovered = Win32Shell::restore_desktop_icon_layout(&prev_crash_icons);
            if crate::diag::is_enabled() {
                crate::diag::log("ICON_RESTORE_CRASH_RECOVERY", &format!("recovered={recovered}"));
            }
        }
        let startup_desktop_icons = Win32Shell::snapshot_desktop_icon_layout();
        self.startup_desktop_icons = startup_desktop_icons.clone();
        self.guard
            .save_desktop_icon_layout(startup_desktop_icons.clone());
        if self.state.settings.hide_native_taskbar {
            self.guard.arm();
            // Step 1: Set Shell_TrayWnd to ABS_AUTOHIDE so Windows NEVER re-reserves the 48px bottom gap
            Win32Shell::set_taskbar_autohide(true);
            Win32Shell::set_native_taskbar_visible(false);
            crate::diag::log_desktop_checkpoint("STARTUP_AFTER_HIDE_TASKBAR");
        }
        if self.state.settings.show_topbar {
            tb_bundle.set_shown(true);
            Win32Shell::register_top_appbar(
                tb_hwnd,
                metrics.mon_x,
                metrics.mon_y,
                metrics.mon_w,
                tb_h_phys,
            );
            self.guard.track_appbar(tb_hwnd);
            // Lock TopBar strictly at `(mon_x, mon_y)` (`y = 0`) so Windows' work-area shift
            // NEVER pushes TopBar itself down to `y = 48` on top of app titlebars!
            tb_bundle
                .window
                .set_outer_position(PhysicalPosition::new(metrics.mon_x, metrics.mon_y));
            tb_bundle.pos_phys = [metrics.mon_x, metrics.mon_y];
            crate::diag::log_desktop_checkpoint("STARTUP_AFTER_TOP_APPBAR");
        }
        let mut init_bottom_reserve = 0u32;
        if self.state.settings.show_dock {
            dock_bundle.set_shown(true);
            if self.state.settings.hide_native_taskbar
                && (self.state.settings.dock_style.is_full_width()
                    || self.state.settings.reserve_dock_work_area)
            {
                let extra_log = crate::dock::dock_bottom_margin_log(&self.state.settings);
                let reserve_h = ((self.state.settings.dock_capsule_height as f32 + extra_log) * sf)
                    .round()
                    .max(36.0) as u32;
                Win32Shell::register_bottom_appbar(
                    dock_hwnd,
                    metrics.mon_x,
                    metrics.mon_y,
                    metrics.mon_w,
                    metrics.mon_h,
                    reserve_h,
                );
                self.guard.track_bottom_appbar(dock_hwnd);
                init_bottom_reserve = reserve_h;
                dock_bundle
                    .window
                    .set_outer_position(PhysicalPosition::new(dock_x, dock_y));
                dock_bundle.pos_phys = [dock_x, dock_y];
                crate::diag::log_desktop_checkpoint("STARTUP_AFTER_BOT_APPBAR");
            }
        }
        self.bottom_appbar_reserve = init_bottom_reserve;
        // 2A: Immediately restore any desktop icons displaced by TopBar/Bottom AppBar work-area shift
        // and start non-blocking quiescence verification (3 consecutive 0-drift checks up to 1200ms).
        if !startup_desktop_icons.is_empty() {
            let restored = Win32Shell::restore_desktop_icon_layout(&startup_desktop_icons);
            if crate::diag::is_enabled() {
                crate::diag::log("ICON_RESTORE_STARTUP", &format!("restored={restored}"));
                crate::diag::log_desktop_checkpoint("STARTUP_AFTER_ICON_RESTORE");
            }
            self.pending_icon_restore = Some(crate::PendingIconRestore::start(startup_desktop_icons));
        }

        // Lock Genie overlay strictly to full primary monitor `(mon_x, mon_y, mon_w, mon_h)` AFTER
        // Top/Bottom AppBars finish reserving desktop work area so `go_y == 0` and `dock_y` is exact!
        Win32Shell::set_overlay_bounds(
            go_hwnd,
            metrics.mon_x,
            metrics.mon_y,
            metrics.mon_w,
            metrics.mon_h,
        );
        go_bundle.pos_phys = [metrics.mon_x, metrics.mon_y];
        Win32Shell::set_overlay_bounds(
            so_hwnd,
            metrics.mon_x,
            metrics.mon_y,
            metrics.mon_w,
            metrics.mon_h,
        );
        so_bundle.pos_phys = [metrics.mon_x, metrics.mon_y];

        // Immediately shift any already-open window whose titlebar was at `y = 0` cleanly below Top Bar!
        if self.state.settings.show_topbar {
            Win32Shell::clamp_windows_into_work_area(&zly_hwnds);
        }

        if self.state.settings.style_external_windows {
            let pal = self.state.settings.palette();
            Win32Shell::apply_macos_dwm_style_to_apps(&zly_hwnds, pal.surface, pal.border);
        } else {
            Win32Shell::reset_macos_dwm_style_on_apps(&zly_hwnds);
        }

        if self.start_with_spotlight_open || !self.shell_mode_active() {
            spot_bundle.set_shown(true);
            spot_bundle.window.focus_window();
        }

        self.state.sync_backdrop_worker();
        self.state.window_ready_at = Some(Instant::now());
        self.gpu_core = Some(core);
        self.spotlight = Some(spot_bundle);
        self.topbar = Some(tb_bundle);
        self.dock = Some(dock_bundle);
        self.dock_menu = Some(dm_bundle);
        self.cc = Some(cc_bundle);
        self.switcher = Some(sw_bundle);
        self.desktop_menu = Some(ctx_bundle);
        self.win_chrome = Some(wc_bundle);
        self.genie_overlay = Some(go_bundle);
        self.notif = Some(notif_bundle);
        self.settings_win = Some(swin_bundle);
        self.net_pop = Some(np_bundle);
        self.audio_pop = Some(ap_bundle);
        self.health_pop = Some(hp_bundle);
        self.power_menu = Some(pm_bundle);
        self.fps_pop = Some(fp_bundle);
        self.clip_pop = Some(cp_bundle);
        self.overflow_pop = Some(ov_bundle);
        self.snap_overlay = Some(so_bundle);
        self.snap_assist = Some(sa_bundle);
        if self.start_with_settings_open {
            self.show_settings_window();
        }
        self.sync_backdrop_exclude_rects();
        // Smoothly crossfade out the freeze-frame transition curtain now that TopBar & Dock are live!
        if let Some(curtain) = startup_curtain {
            curtain.fade_out_and_close(130);
        }
    }

}
