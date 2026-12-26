# Zly Architecture Lock

This document defines the canonical module boundaries, state ownership, hot paths, and rendering invariants for the **Zly** Windows 11 native Rust desktop shell.

## 1. End-to-End System Architecture

```mermaid
flowchart TD
    subgraph STORAGE["State & Persistence (bins/zly-shell/src/storage)"]
        SET["settings.rs · theme.rs\nUserSettings · ThemePalette · RimOpticsPreset · PopoverStyleMode"]
        PERS["persistence.rs\nDebounced key=value config I/O"]
    end

    subgraph SHELL["Shell UI Modules (bins/zly-shell/src)"]
        UIKIT["ui_kit.rs\nShared Flat TopBar Popover Shell · Monolith / FlatCards · Bars · Buttons"]
        DOCK["dock.rs\n3D Capsule / Full-Width + Raised-Cosine Magnification"]
        TOP["topbar.rs\n32px Modular Top Menu Bar"]
        POPS["8 Dynamic TopBar Popovers & Menus\nNotifications · ControlCenter · Audio · Network\nHealth · FPS · Clipboard · PowerMenu"]
        SWIN["settings_window.rs\nAppearance · Dock · Windows & Snap · Notifications · Modules · Shortcuts · System"]
        SNAP["snap_overlay.rs & switcher.rs\nLiquid TopBar Morph Snap · Ghost Preview · Snap Assist · Dual-Mode Mission Control"]
        SPOT["spotlight.rs\nSearch · File Browser · Quick Look"]
        HAND["handlers/*\nEvent Loop · Sliders · Dynamic Bounds · 60-240Hz Scheduler"]
    end

    subgraph GPU["Single GPU Render Pipeline (crates/zly-gpu)"]
        SCENE["scene.rs\nUiScene · UiQuad (Gradient + Optics) · UiSprite · UiTextRun"]
        REND["renderer.rs\nPer-Window WindowRenderSlot · GlobalsUniform · glyphon"]
        SHAD["shader.wgsl & sprite_shader.wgsl\nSDF Squircle · Customizable Rim Optics · Quartz Genie"]
        KAW["kawase.rs · kawase_shader.wgsl\nDual-Kawase Backdrop Blur Pyramid"]
    end

    subgraph OS["OS & Capture Layer (crates/zly-win32 + backdrop.rs)"]
        BG["backdrop.rs\nLive Screen Capture & Border Inpainting"]
        WIN32["zly-win32\nDComp · AppBar · Telemetry · NVML · WPN · DwmThumbnailHost · RawInput PTP · Hooks"]
    end

    subgraph CORE["OS-Agnostic Core & Index"]
        ZCORE["zly-core\nClosed-Form Analytical Springs · Math"]
        ZIDX["zly-index\nSoA File Table · AVX2/AVX-512 Fuzzy Search"]
        ZPAL["zly-pal\nPlatform Abstraction Traits"]
    end

    SET <--> PERS
    HAND --> SET
    SET --> DOCK & TOP & POPS & SWIN & SNAP & SPOT
    UIKIT --> POPS & TOP
    DOCK & TOP & POPS & SWIN & SNAP & SPOT --> SCENE
    SCENE --> REND
    REND --> SHAD & KAW
    BG --> KAW
    WIN32 <--> HAND
    ZCORE --> DOCK & POPS & SPOT & HAND
    ZIDX --> SPOT
    ZPAL --> WIN32
```

## 2. State Ownership & Boundaries

| Domain | Owner Module | Invariants |
| :--- | :--- | :--- |
| **User Configuration & Theme** | `bins/zly-shell/src/storage/settings.rs` & `theme.rs` | Single source of truth (`UserSettings`). Disk writes happen exclusively through `SettingsSaveScheduler` (debounced) or explicit button saves—never in hot render loops. |
| **GPU Compositor & Shaders** | `crates/zly-gpu` (`scene.rs`, `renderer.rs`, `shader.wgsl`, `sprite_shader.wgsl`) | Zero-allocation instanced SDF + sprite + `glyphon` text pipeline. Per-window `WindowRenderSlot` prevents cross-window uniform races. `GlobalsUniform` layout MUST stay 16-byte aligned and identical across `shader.wgsl` and `sprite_shader.wgsl`. |
| **Shared TopBar Popover Design System** | `bins/zly-shell/src/ui_kit.rs` | Canonical owner of calm TopBar-matched flat matte/smoked popover shells (`Monolith` hairline dividers & `FlatCards` borderless 2nd-tone cards, strictly 1–2 flat tones, zero gradients), sliders, metric bars, and calm buttons across all 8 TopBar popovers. |
| **Dock Full-Width Surface & Kernel Click-Through** | `bins/zly-shell/src/dock.rs` & `handlers/shell_ops.rs` | Dock window stays permanently full monitor width (`mon_w × dock_h`) across Floating Pill, Full-Width modes, and Adaptive App Harmony so minimize/restore NEVER resizes swapchains or desyncs Win32 `SetWindowRgn`. Empty side space is 100% transparent and kernel click-through. |
| **Desktop Icon & Work-Area Preservation** | `crates/zly-win32/src/shell/desktop.rs` & `taskbar.rs` | Dock slider drags defer OS `ABE_BOTTOM` AppBar updates until mouse release and update in-place via `ABM_SETPOS` (no `ABM_REMOVE` flip-flop). Desktop icon `(x, y)` coordinates are snapshotted via `IFolderView::GetItemPosition` before AppBar/taskbar transitions and restored via `SVSI_POSITIONITEM`. |
| **Dynamic Popover Sizing & Multi-DPI Placement** | `bins/zly-shell/src/handlers/shell_ops.rs` | Every popover computes its exact content-driven `preferred_height_log()` top-to-bottom (zero fixed bottom buttons or dead vertical gaps) and clamps to live `MonitorMetrics` + `scale_factor()`. |
| **Liquid TopBar Snap, Snap Assist & Mission Control** | `bins/zly-shell/src/snap_overlay.rs`, `switcher.rs` & `crates/zly-win32/src/shell/{explorer_sync,live_thumb,touchpad,hooks}.rs` | TopBar (`32px`, `ABE_TOP`) NEVER resizes during window drags; the Liquid Morph Snap Bar + Ghost Preview render on a separate fullscreen click-through `WS_EX_NOACTIVATE` overlay (`slot 18`), Snap Assist (`slot 19`) fills companion zones, and Mission Control supports customizable `LivePreview` (zero-copy 60–240Hz `DwmRegisterThumbnail`) and `IconCards` driven by TopBar, `Alt+\``, or 3/4-finger Precision Touchpad Raw Input (`UsagePage 0x0D / 0x05`). `explorer_sync.rs` snapshots pre-Zly `EnableSnapBar` & `PrecisionTouchPad` slide keys to disk (`os_shell_policy_backup.txt`), refreshes `explorer.exe` cleanly while preserving open `IShellWindows` folders on takeover/exit, and leaves external window titlebars 100% native Windows 11. |
| **Refresh-Rate-Independent Motion** | `crates/zly-core/src/spring.rs` & `handlers/scheduler.rs` | Closed-form analytical springs + exponential smoothing (`dt` clamped `0.0005..=0.05s`) run natively at 60Hz, 75Hz, 120Hz, 144Hz, 165Hz, 240Hz+ via DX12 Fifo VSync, entering Zero-Draw Idle when settled. |

## 3. Hot Paths & Performance Rules

1. **Active Animation / Drag Frame:** `handle_about_to_wait` -> `Spring::step(dt)` / `DockState::tick_animation(dt)` -> `build_scene` -> `GlassRenderer::render_slot` (single SDF instanced draw call + sprite draw call + `glyphon` pass).
2. **Zero Blocking I/O on Render Thread:** Icon extraction (`AsyncIconLoader`), screen capture (`LiveBackdropWorker`), file indexing, and ping/FPS telemetry run on dedicated worker threads.
3. **No Artificial Shadow Rectangles:** `UiQuad` uses razor-tight 2px AA padding (`shadow_alpha = 0.0`), and `0% Matte` strictly enforces `alpha = 1.0`.

## 4. Top 3 Edge Cases

1. **Cross-Shader Uniform Layout Drift:** Both `shader.wgsl` and `sprite_shader.wgsl` bind `@group(0) @binding(0)` (`GlobalsUniform`). Any uniform expansion MUST update both WGSL files and `GlobalsUniform` in `renderer.rs` atomically.
2. **Low Logical Height / High DPI Displays (e.g., 1920x1080 @ 150% = 720px logical height):** Popovers MUST dynamically size to their live content and clamp safely below the Top Bar and above the monitor bottom/Dock without clipping controls.
3. **Config Backward Compatibility:** Adding new rim optics or popover glass keys to `settings.txt` MUST preserve safe defaults for existing user configs without resetting unrelated preferences.
