//! Shared DX12/wgpu window surface host, typed GPU slot IDs, and Win32 keycode helpers.

use std::sync::Arc;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::dpi::PhysicalSize;
use winit::keyboard::KeyCode;
use winit::window::Window;
use zly_gpu::{GlassRenderer, UiScene};
use zly_win32::{
    HotkeyActionId, KeyChord, TouchpadGesture, Win32Platform, WindowDragEvent,
};

/// Rounds a physical pixel dimension up to the nearest multiple of 4 (`ceil_to_4`).
/// Prevents hybrid-GPU cross-adapter DX12/DirectComposition swapchain tile padding (e.g. `281 -> 284`)
/// from stretching via `DXGI_SCALING_STRETCH` and exposing a 1–3px transparent gap at window edges.
#[inline]
pub(crate) const fn align_up_4(px: u32) -> u32 {
    (px + 3) & !3
}

/// Typed GPU render-slot identifier matching `zly_gpu::GlassRenderer` slot indices (`0..17`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum WindowSlot {
    Spotlight = 0,
    TopBar = 1,
    Dock = 2,
    DockMenu = 3,
    ControlCenter = 4,
    Switcher = 5,
    DesktopMenu = 6,
    WindowChrome = 7,
    GenieOverlay = 8,
    Notifications = 9,
    Settings = 10,
    NetworkPopover = 11,
    AudioPopover = 12,
    HealthPopover = 13,
    PowerMenu = 14,
    FpsPopover = 15,
    ClipboardPopover = 16,
    TopBarOverflow = 17,
    SnapOverlay = 18,
    SnapAssist = 19,
}

impl WindowSlot {
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FilePickerTarget {
    DesktopMenuCustomItem,
    AddAppSlotFile,
    AddAppSlotFolder,
    ReplaceAppSlotTarget(usize),
    PickAppSlotCustomLogo(usize),
    AddSpotlightPlace,
}

#[derive(Debug, Clone)]
pub(crate) enum ZlyUserEvent {
    ChordAction(HotkeyActionId),
    ChordPreview(KeyChord),
    ChordRecorded(KeyChord),
    ExternalMinimizeStarted(isize),
    DesktopRightClick(i32, i32),
    FilePicked {
        target: FilePickerTarget,
        path: std::path::PathBuf,
    },
    CapturedNotification(zly_win32::CapturedNotification),
    ExternalDrag(WindowDragEvent),
    Touchpad(TouchpadGesture),
}

/// Active live 20x40 curved Pour-Into-Dock macOS Quartz Genie minimize animation.
pub(crate) struct ActiveExternalGenie {
    pub(crate) win_rect_phys: [f32; 4], // [x, y, w, h] relative to primary monitor origin
    pub(crate) target_dock_x_norm: f32,
    pub(crate) progress: f32,           // 0.0 -> 1.0 over ~425ms
}

/// Shared DX12 GPU core + ONE single `GlassRenderer` (1× FontSystem, 1× Dual Kawase pyramid,
/// 1× 1024x1024 Native Icon Atlas) serving ALL 5 shell windows simultaneously!
pub(crate) struct SharedGpuCore {
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) renderer: GlassRenderer,
    pub(crate) dcomp_supported: bool,
}

pub(crate) struct WindowSurface {
    pub(crate) slot_idx: usize,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) scene: UiScene,
    pub(crate) hwnd_raw: isize,
    pub(crate) window: Arc<Window>,
    pub(crate) pos_phys: [i32; 2],
    pub(crate) size_phys: [u32; 2],
    pub(crate) visible: bool,
}

impl WindowSurface {
    pub(crate) fn set_shown(&mut self, show: bool) {
        if show == self.visible {
            return;
        }
        if show {
            Win32Platform::uncloak_window(self.hwnd_raw);
            self.window.set_visible(true);
            self.window.request_redraw();
        } else {
            Win32Platform::hide_window_instantly(self.hwnd_raw);
            self.window.set_visible(false);
        }
        self.visible = show;
    }

    /// Shows or hides a topmost overlay strictly WITHOUT activating it or stealing OS foreground
    /// focus (`SW_SHOWNA`) — used by floating notification banners (N1).
    pub(crate) fn set_shown_no_activate(&mut self, show: bool) {
        if show == self.visible {
            return;
        }
        if show {
            zly_win32::Win32Shell::show_window_no_activate(self.hwnd_raw);
            self.window.request_redraw();
        } else {
            Win32Platform::hide_window_instantly(self.hwnd_raw);
            self.window.set_visible(false);
        }
        self.visible = show;
    }

    /// Reconfigures this window's DXGI swapchain to match the exact 1:1 physical pixel size
    /// whenever Windows resizes or changes DPI scale — guaranteeing ZERO blurry DWM stretching!
    pub(crate) fn handle_resize(&mut self, core: &SharedGpuCore, new_size: PhysicalSize<u32>) -> bool {
        if new_size.width == 0 || new_size.height == 0 {
            return false;
        }
        if self.config.width == new_size.width && self.config.height == new_size.height {
            return false;
        }
        if self.slot_idx == WindowSlot::Dock.index() && crate::diag::is_enabled() {
            crate::diag::log(
                "DOCK_HANDLE_RESIZE",
                &format!(
                    "old_cfg={}x{} -> new={}x{}",
                    self.config.width, self.config.height, new_size.width, new_size.height
                ),
            );
        }
        self.size_phys = [new_size.width, new_size.height];
        self.config.width = new_size.width;
        self.config.height = new_size.height;
        self.surface.configure(&core.device, &self.config);
        self.window.request_redraw();
        true
    }

    pub(crate) fn render_and_present(&mut self, core: &mut SharedGpuCore) {
        if self.config.width == 0 || self.config.height == 0 {
            return;
        }
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                let fw = frame.texture.width();
                let fh = frame.texture.height();
                if fw == 0 || fh == 0 {
                    return;
                }
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                core.renderer.render_slot(
                    self.slot_idx,
                    &core.device,
                    &core.queue,
                    &view,
                    fw,
                    fh,
                    &self.scene,
                );
                core.queue.present(frame);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&core.device, &self.config);
            }
            _ => {}
        }
    }
}

impl Drop for WindowSurface {
    fn drop(&mut self) {
        // Cloak & hide HWND synchronously BEFORE DXGI/DComp swapchain teardown so Windows
        // never flashes a white `COLOR_WINDOW` frame on exit!
        Win32Platform::hide_window_instantly(self.hwnd_raw);
        self.window.set_visible(false);
    }
}

pub(crate) fn extract_hwnd(window: &Window) -> isize {
    window
        .window_handle()
        .ok()
        .and_then(|wh| match wh.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        })
        .unwrap_or(0)
}

pub(crate) fn select_surface_format(caps: &wgpu::SurfaceCapabilities) -> wgpu::TextureFormat {
    // Prefer non-sRGB `Bgra8Unorm` / `Rgba8Unorm` so our linear->sRGB shader + `glyphon::ColorMode::Web`
    // produce exact sRGB-premultiplied alpha for Windows DirectComposition (ZERO gamma-alpha white fog!).
    for preferred in [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgba8Unorm] {
        if caps.formats.contains(&preferred) {
            return preferred;
        }
    }
    caps.formats
        .iter()
        .copied()
        .find(|f| !f.is_srgb())
        .unwrap_or(caps.formats[0])
}

pub(crate) fn create_window_surface(
    core: &SharedGpuCore,
    slot_idx: usize,
    window: Arc<Window>,
    hwnd_raw: isize,
    pos_phys: [i32; 2],
) -> WindowSurface {
    let size = window.inner_size();
    // Native `wgpu 30` `DxgiFromVisual` manages IDCompositionDevice/Target/Visual + Commit() automatically!
    let surface = core
        .instance
        .create_surface(window.clone())
        .expect("create wgpu visual surface");

    let caps = surface.get_capabilities(&core.adapter);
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

    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 1,
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    surface.configure(&core.device, &config);

    WindowSurface {
        slot_idx,
        surface,
        config,
        scene: UiScene::default(),
        hwnd_raw,
        window,
        pos_phys,
        size_phys: [size.width.max(1), size.height.max(1)],
        visible: false,
    }
}

pub(crate) fn keycode_to_win32_vk(code: KeyCode) -> Option<u16> {
    Some(match code {
        KeyCode::KeyA => 0x41,
        KeyCode::KeyB => 0x42,
        KeyCode::KeyC => 0x43,
        KeyCode::KeyD => 0x44,
        KeyCode::KeyE => 0x45,
        KeyCode::KeyF => 0x46,
        KeyCode::KeyG => 0x47,
        KeyCode::KeyH => 0x48,
        KeyCode::KeyI => 0x49,
        KeyCode::KeyJ => 0x4A,
        KeyCode::KeyK => 0x4B,
        KeyCode::KeyL => 0x4C,
        KeyCode::KeyM => 0x4D,
        KeyCode::KeyN => 0x4E,
        KeyCode::KeyO => 0x4F,
        KeyCode::KeyP => 0x50,
        KeyCode::KeyQ => 0x51,
        KeyCode::KeyR => 0x52,
        KeyCode::KeyS => 0x53,
        KeyCode::KeyT => 0x54,
        KeyCode::KeyU => 0x55,
        KeyCode::KeyV => 0x56,
        KeyCode::KeyW => 0x57,
        KeyCode::KeyX => 0x58,
        KeyCode::KeyY => 0x59,
        KeyCode::KeyZ => 0x5A,
        KeyCode::Digit0 => 0x30,
        KeyCode::Digit1 => 0x31,
        KeyCode::Digit2 => 0x32,
        KeyCode::Digit3 => 0x33,
        KeyCode::Digit4 => 0x34,
        KeyCode::Digit5 => 0x35,
        KeyCode::Digit6 => 0x36,
        KeyCode::Digit7 => 0x37,
        KeyCode::Digit8 => 0x38,
        KeyCode::Digit9 => 0x39,
        KeyCode::F1 => 0x70,
        KeyCode::F2 => 0x71,
        KeyCode::F3 => 0x72,
        KeyCode::F4 => 0x73,
        KeyCode::F5 => 0x74,
        KeyCode::F6 => 0x75,
        KeyCode::F7 => 0x76,
        KeyCode::F8 => 0x77,
        KeyCode::F9 => 0x78,
        KeyCode::F10 => 0x79,
        KeyCode::F11 => 0x7A,
        KeyCode::F12 => 0x7B,
        KeyCode::ShiftLeft => 0xA0,
        KeyCode::ShiftRight => 0xA1,
        KeyCode::ControlLeft => 0xA2,
        KeyCode::ControlRight => 0xA3,
        KeyCode::AltLeft => 0xA4,
        KeyCode::AltRight => 0xA5,
        KeyCode::SuperLeft => 0x5B,
        KeyCode::SuperRight => 0x5C,
        KeyCode::Space => 0x20,
        KeyCode::Enter | KeyCode::NumpadEnter => 0x0D,
        KeyCode::Tab => 0x09,
        KeyCode::Backspace => 0x08,
        KeyCode::CapsLock => 0x14,
        KeyCode::Backquote => 0xC0,
        KeyCode::Minus => 0xBD,
        KeyCode::Equal => 0xBB,
        KeyCode::BracketLeft => 0xDB,
        KeyCode::BracketRight => 0xDD,
        KeyCode::Backslash => 0xDC,
        KeyCode::Semicolon => 0xBA,
        KeyCode::Quote => 0xDE,
        KeyCode::Comma => 0xBC,
        KeyCode::Period => 0xBE,
        KeyCode::Slash => 0xBF,
        KeyCode::Insert => 0x2D,
        KeyCode::Delete => 0x2E,
        KeyCode::Home => 0x24,
        KeyCode::End => 0x23,
        KeyCode::PageUp => 0x21,
        KeyCode::PageDown => 0x22,
        KeyCode::ArrowLeft => 0x25,
        KeyCode::ArrowUp => 0x26,
        KeyCode::ArrowRight => 0x27,
        KeyCode::ArrowDown => 0x28,
        KeyCode::Numpad0 => 0x60,
        KeyCode::Numpad1 => 0x61,
        KeyCode::Numpad2 => 0x62,
        KeyCode::Numpad3 => 0x63,
        KeyCode::Numpad4 => 0x64,
        KeyCode::Numpad5 => 0x65,
        KeyCode::Numpad6 => 0x66,
        KeyCode::Numpad7 => 0x67,
        KeyCode::Numpad8 => 0x68,
        KeyCode::Numpad9 => 0x69,
        _ => return None,
    })
}

