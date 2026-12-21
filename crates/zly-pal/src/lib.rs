//! Platform Abstraction Layer (PAL) isolating OS-specific Win32/DWM internals
//! from the OS-agnostic Zly core so future Linux/Wayland support slots in cleanly.

use std::path::Path;

/// Raw native window identifier (Win32 HWND as `isize`, Wayland surface pointer on Linux).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeWindowId(pub isize);

/// Rectangular region in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectPx {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Visual backdrop material requested from the host compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropKind {
    None,
    AcrylicGlass,
    Mica,
}

/// 1. Window management & fullscreen game yield backend.
pub trait WindowBackend {
    fn is_fullscreen_3d_active(&self) -> bool;
    fn cloak_window(&self, id: NativeWindowId, cloak: bool) -> Result<(), String>;
    fn set_window_rect(&self, id: NativeWindowId, rect: RectPx) -> Result<(), String>;
}

/// 2. File system launching, indexing roots, and live change notifications.
pub trait FsIndexBackend {
    fn default_user_roots(&self) -> Vec<std::path::PathBuf>;
    fn open_path(&self, path: &Path) -> Result<(), String>;
    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), String>;
}

/// 3. Host compositor translucency / dark-mode backdrop integration.
pub trait CompositorBackdrop {
    fn apply_backdrop(&self, id: NativeWindowId, kind: BackdropKind) -> Result<(), String>;
}

/// 4. Native context menu bridge (Sparse MSIX IExplorerCommand on Win11, DBus/Portal on Linux).
pub trait ContextMenuBackend {
    fn is_shell_extension_registered(&self) -> bool;
}

/// 5. Global hotkeys & touchpad gestures.
pub trait InputGestureBackend {
    fn supports_precision_gestures(&self) -> bool;
}

/// 6. System tray / status items bridge.
pub trait SystemTrayBackend {
    fn active_tray_item_count(&self) -> usize;
}
