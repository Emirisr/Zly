# Zly

**A native, hardware-limit-optimized Liquid Glass desktop shell, animated 3D Retina dock, modular menu bar, concave liquid-drop window manager, and sub-millisecond SIMD Spotlight ecosystem for Windows 11 — written in 100% pure Ring-3 Rust.**

[![Language: Rust](https://img.shields.io/badge/Rust-2024%20Edition-09090B?style=flat-square&logo=rust&logoColor=F4F4F5)](https://www.rust-lang.org/)
[![Graphics: DX12 / wgpu](https://img.shields.io/badge/Graphics-DX12%20%2F%20wgpu%20%2B%20DirectComposition-09090B?style=flat-square)](ARCHITECTURE.md)
[![Security: Zero-Injection Ring-3](https://img.shields.io/badge/Security-Zero%20Admin%20%C2%B7%20Zero%20DLL%20Injection-09090B?style=flat-square)](#safety--zero-damage-guarantees)
[![Tests: 43 Passing](https://img.shields.io/badge/Workspace%20Tests-43%20Passing-09090B?style=flat-square)](#building--running)
[![License: All Rights Reserved](https://img.shields.io/badge/License-All%20Rights%20Reserved-09090B?style=flat-square)](LICENSE)

---

## Visual Showcase

### Seamless Concave Liquid-Drop Snap Bar & Dynamic CSG Ghost Preview
![Zly Concave Liquid-Drop Snap Bar and Ghost Preview](docs/assets/snap-liquid-drop.png)

### 32px Retina Modular Top Menu Bar
![Zly Retina Top Menu Bar](docs/assets/topbar-liquid-glass.png)

### 3D Curved Liquid Glass Dock & Raised-Cosine Magnification
![Zly 3D Liquid Glass Dock](docs/assets/dock-liquid-glass.png)

### Mission Control, Spotlight, Settings, Notifications & Desktop Menu

| Dual-Mode Mission Control (`Live` & `Icons`) | Spotlight, File Browser & Quick Look |
| :---: | :---: |
| ![Zly Mission Control](docs/assets/mission-control.png) | ![Zly Spotlight and Quick Look](docs/assets/spotlight-liquid-glass.png) |

| Real-Time Shell, Glass & Rim Optics Settings | Async Notification Center | Liquid Glass Desktop Menu |
| :---: | :---: | :---: |
| ![Zly Settings](docs/assets/settings-liquid-glass.png) | ![Zly Notifications](docs/assets/notifications-liquid-glass.png) | ![Zly Desktop Context Menu](docs/assets/context-menu-liquid-glass.png) |

---

## Why Zly?

Traditional Windows desktop customization stacks stitch together 5–6 separate WebView, Electron, Python, and DLL-injection utilities that consume 600 MB–1.2 GB of RAM, clash with kernel anti-cheat drivers, and introduce micro-stutters during gaming.

**Zly unifies the entire desktop shell into a single native DX12 binary (~10.7 MB, fat LTO, `mimalloc`)** engineered around CPU cache physics, SIMD vectorization, DirectComposition hardware transparency, and strict Ring-3 OS safety:

| Metric | Typical Multi-Tool Stack | Zly (Measured) | Engineering Source |
| :--- | :---: | :---: | :--- |
| **Idle CPU / GPU** | 1%–4% CPU · 2%–8% GPU | **0.00% / 0.00%** | Event-driven **Zero-Draw Idle** (0 draw calls when settled) |
| **GPU Render Cost** | 4–14 ms (dGPU wakeups) | **0.21 ms** (iGPU default) | Single instanced analytical SDF + `WindowsDefault` iGPU preference |
| **1M-File Index RAM** | 300–600 MB | **~37 MB** (~38.8 B/entry) | Contiguous Structure-of-Arrays (SoA) + `StringArena` |
| **1M-File Fuzzy Search** | 15–120 ms | **0.04–0.52 ms** | Runtime AVX-512 / AVX2 64-bit bitmask + $O(N)$ Top-K |
| **Notification Engine UI Cost** | Blocking SQLite polls | **0.000 ms** on UI thread | Dedicated `AsyncWpnWatcher` thread + `ReadDirectoryChangesW` |
| **OS Security Footprint** | DLL injection / Admin hooks | **Zero Admin · Zero Injection** | Pure Ring-3 Win32, DWM, COM, Core Audio, Raw Input HID |

---

## Key Features

### 1. Physically-Based 3D Liquid Glass & Rim Optics (`zly-gpu`)
- **True Hardware Transparency (`Bgra8Unorm` + `DxgiFromVisual` + `PreMultiplied`):** Real-time 60–360Hz desktop windows, video, and games shine cleanly through the glass with zero gamma-alpha milky fog and strict 4px physical swapchain alignment (`align_up_4`) for hybrid iGPU/dGPU laptops.
- **Customizable Rim Optics:** Choose between 4 built-in optical profiles (**macOS Classic**, **macOS Tahoe**, **3D Crystal**, **Flat Clean**) or tune **Refraction**, **Bevel Width**, **Edge Specular**, and **Chromatic Depth** live across `Dock Only`, `Dock & Popovers`, or `All Glass`.
- **10 Unified Themes + Independent Popover Styling:** Includes ultra-dark **Void OLED** and **Pitch** alongside architectural matte neutrals, independent popover themes, and two zero-gradient calm popover styles (**Monolith** hairline dividers and **Flat Cards**).
- **100% Screenshot & Capture Compatible:** Never sets `WDA_EXCLUDEFROMCAPTURE` — Snipping Tool (`Win+Shift+S`), PrintScreen, OBS, and Discord Screen Share always capture Zly faithfully while live border inpainting prevents mirror feedback.

### 2. Concave Liquid-Drop Snap Bar, Dynamic CSG Ghost Preview & Mission Control
- **Seamless TopBar-Attached Liquid Drop (`kind = 47`):** Dragging any window upward near the Top Bar melts a C1-continuous concave-shoulder droplet directly out of the Top Bar surface with identical color, glass translucency, zero seam, and 144Hz–240Hz direct VSync push-follow along X.
- **Dynamic CSG Ghost Preview (`kind = 48`):** Previews all 5 layout groups (**50/50**, **65/35**, **3-Column Thirds**, **4 Quadrants**, **Full Maximize / Center 75%**) at `0 px` edge-to-edge full coverage, with the preview's hairline dynamically wrapping only the touching concave shoulders and bottom edge of the droplet via analytical boolean subtraction (`d = max(d_ghost, -d_notch)`).
- **Zly Snap Assist (`slot 19`):** Immediately presents an interactive second-window picker inside the remaining empty companion zone after snapping a window.
- **Dual-Mode Mission Control (`Alt + \`` / Top Bar `Windows`):** Switch live between **`LivePreview`** (default — zero-copy 60–240Hz GPU-to-GPU `DwmRegisterThumbnail`) and **`IconCards`** (instant minimal-RAM cards), with integrated Auto-Tile BSP, quick-snap controls, and Show Desktop.
- **3/4-Finger Precision Touchpad Gestures (`touchpad.rs`):** Pure Ring-3 Raw Input HID (`UsagePage 0x0D / Usage 0x05`, `RIDEV_INPUTSINK`, `0.00%` idle CPU) maps 3/4-finger Swipe Up → Mission Control, Swipe Down → Dismiss / Show Desktop, and Swipe Left/Right → Focus Previous/Next Window.

### 3. 3D Floating Animated Dock & Multi-Zone Split-Color Adaptive App Harmony
- **3 Dock Styles:** **Floating Pill**, **Full-Width Flat**, and **Full-Width Glass** — permanently mounted on a full-width DirectComposition surface with cached kernel `SetWindowRgn` click-through so empty side space never blocks clicks and minimize/restore never resizes swapchains.
- **Multi-Zone Split-Color Adaptive App Harmony:** Automatically detects both single maximized apps and full-coverage side-by-side / multi-column snapped layouts (`>= 88%` width), sampling each window's lower chrome independently so the left half of the Dock shelf matches the left app and the right half matches the right app seamlessly (with adjustable opacity and optional Dual-Kawase live blur).
- **macOS Physics & Live Drag-to-Reorder:** Raised-cosine magnification (`1.0× → 1.9×`), smooth enter/exit presence animations, `256×256` 5-level mipmapped icon atlas, live drag-to-reorder pinned apps, and a dedicated right-click menu.

### 4. 32px Retina Modular Top Menu Bar & 8 Dynamic Popovers
- **Modular Productivity & Telemetry:** CPU/GPU/NVML/RAM/Disk Health Monitor, real-time FPS & frametime HUD, Network/Ping/Wi-Fi/Bluetooth controls, Core Audio per-app mixer, Media transport controls, Clipboard History, Screen Color Picker, Focus Timer, Keep Awake, built-in Screen Recorder, and unlimited custom App/URL Shortcuts (with automatic dark-mode favicon cleanup).
- **3 Overflow Layouts:** Customize overflow handling as **Tray Grid**, **List Menu**, or animated **Inline Pager**, paired with a fixed-width `136px` active-app title slot with hover marquee.

### 5. Async WPN Notification Center (`AsyncWpnWatcher`)
- **Zero UI-Thread Stall:** Reads Windows Push Notification (`wpndatabase.db-wal`) updates on a dedicated background worker thread and extracts authentic `256×256` sender icons via `shell:AppsFolder\<AUMID>`.
- **Clickable Deep-Link Activation:** Clicking banners or drawer cards activates native targets directly — Snipping Tool editor (`ms-screensketch:edit?filePath=...`), WhatsApp / MSIX chats (`IApplicationActivationManager`), or Zly Recorder `.mp4` captures — while cleanly suppressing duplicate native Windows toasts during active sessions.

### 6. Hardware-Limit Spotlight, File Browser & Quick Look (`zly-index` + `zly-core`)
- **Sub-Millisecond Search:** 1M files in ~37 MB RAM with AVX-512/AVX2 bitmask pre-filtering, BLAKE3-verified `mmap` binary snapshots, and instant atomic generation-counter cancellation.
- **Full File Navigation:** Editable, drag-reorderable Places sidebar (`+ Add Folder...`, reorder, remove, reset), instant Quick Look inspector for code/images/folders, and real-time math expression evaluator (`Ctrl+C` to copy).

### 7. Native Desktop Integration & 20×40 Curved Quartz Genie Minimize
- **Pure Ring-3 Desktop Context Menu:** Desktop-only `WH_MOUSE_LL` hook with customizable actions (`context_menu.txt`), real multi-item desktop selection & atomic delete via `IFolderView::Items(SVGIO_SELECTION)`, and `Shift + Right-Click` passthrough to Windows' native menu.
- **20×40 GPU-Subdivided Quartz Genie:** Curved pour-into-Dock minimize funnel locked 1:1 to DX12 VSync.
- **100% Native External Window Chrome:** External Windows 11 applications keep their unmodified native titlebars, tabs, and Mica surfaces with zero DWM caption override artifacts.

---

## Safety & Zero-Damage Guarantees

1. **Zero Kernel Drivers · Zero DLL Injection · Zero System File Edits:** Runs strictly in Ring-3 standard user space (`Medium Integrity`), never touches `Winlogon\Shell`, and never injects into `explorer.exe`, `dwm.exe`, or games (Vanguard / EAC / BattlEye safe).
2. **Crash-Proof `SafeRecoveryGuard` + Disk Backups:** Before modifying Windows taskbar auto-hide (`StuckRects3`), desktop icon coordinates (`IFolderView`), notification toasts, or `EnableSnapBar` / `PrecisionTouchPad` policy, Zly persists exact pre-Zly baselines to `%LOCALAPPDATA%\Zly\` (`taskbar_state_backup.txt`, `desktop_icons_backup.txt`, `os_shell_policy_backup.txt`). Normal exit, `Ctrl + Alt + Q`, Top Bar `×`, `Ctrl+C`, panic, or logoff/shutdown restores Windows identically to its pre-Zly state.
3. **Freeze-Frame Transition Curtain (`curtain.rs` & `explorer_sync.rs`):** Controlled `explorer.exe` policy syncs run in parallel with DX12 startup, preserve open File Explorer folders via official `IShellWindows` COM, and mask transitions behind a ~10 ms GDI freeze-frame curtain with a smooth 130 ms crossfade.
4. **Automatic Fullscreen Game Yield & Single-Instance Lock:** Detects exclusive 3D fullscreen games via `SHQueryUserNotificationState(QUNS_RUNNING_D3D_FULL_SCREEN)` to yield shell overlays (`0.00%` overhead), and enforces a named Win32 mutex (`Local\ZlyShell_SingleInstance_Mutex_v1`) to prevent duplicate AppBar conflicts.
5. **Non-Destructive Preview Mode:** Launch with `--safe-preview` to test the full shell while leaving the native Windows taskbar untouched.

---

## Workspace Architecture

See [ARCHITECTURE.md](ARCHITECTURE.md) for the complete Mermaid system diagram, state ownership table, and rendering invariants.

```text
Zly/
├── ARCHITECTURE.md               # Canonical architecture lock, data flow, and module boundaries
├── bins/
│   └── zly-shell/                # Main native DX12 shell binary (20 DirectComposition window slots)
│       └── src/
│           ├── topbar.rs         # 32px Retina Modular Top Menu Bar & overflow engines
│           ├── dock.rs           # 3D Floating/Full-Width Dock & Split-Color App Harmony
│           ├── snap_overlay.rs   # Concave Liquid-Drop Snap Bar, CSG Ghost Preview & Snap Assist
│           ├── switcher.rs       # Dual-Mode Mission Control (LivePreview + IconCards)
│           ├── spotlight.rs      # Sub-ms Spotlight, File Browser, Places & Quick Look
│           ├── settings_window.rs# Dedicated 7-section Zly Settings window
│           ├── notifications.rs  # Floating Banners & Notification Center drawer
│           ├── backdrop.rs       # Live screen capture, border inpainting & per-span chrome sampling
│           ├── storage/          # UserSettings, ThemePalette, RimOptics & debounced persistence
│           └── handlers/         # Event loop, bootstrap, 60–240Hz scheduler & shell lifecycle
├── crates/
│   ├── zly-core/                 # OS-agnostic closed-form analytical springs & math evaluator
│   ├── zly-pal/                  # Platform Abstraction Layer traits (Windows 11 now, Linux ready)
│   ├── zly-gpu/                  # DX12/wgpu compositor, WGSL Liquid Glass + Notch/CSG SDFs, Kawase blur, glyphon
│   ├── zly-win32/                # Pure Ring-3 Win32 backend (DComp, AppBar, DwmThumbnailHost, RawInput PTP,
│   │                             #   AsyncWpnWatcher, explorer_sync, curtain, SafeRecoveryGuard, NVML/CoreAudio)
│   ├── zly-index/                # SoA file table, parallel scanner, AVX-512/AVX2 search & mmap snapshots
│   └── zly-ipc/                  # Cache-line-aligned lock-free SPSC shared-memory ring + rkyv zero-copy IPC
└── docs/
    └── assets/                   # Headless Retina GPU visual showcase renders
```

---

## Keyboard Shortcuts & Touchpad Gestures

| Input | Action |
| :--- | :--- |
| `Alt + Space` *(fallback `Ctrl + Space`)* | Toggle Spotlight & File Browser |
| `Alt + \`` | Toggle Dual-Mode Mission Control |
| `3/4-Finger Swipe Up` | Toggle Zly Mission Control |
| `3/4-Finger Swipe Down` | Dismiss Mission Control / Show Desktop |
| `3/4-Finger Swipe Left / Right` | Switch to Previous / Next Open Window |
| `Drag Window to Top Bar` | Open Concave Liquid-Drop Snap Bar + Live CSG Ghost Preview |
| `Win + Left` / `Win + Right` / `Win + Up` | Snap Active Window (`0 px` Left Half / Right Half / Maximize) |
| `Right-Click Desktop` / `Shift + Right-Click` | Open Zly Desktop Context Menu / Native Windows Menu |
| `Ctrl + Alt + Q` | Emergency Safe Quit (instantly restores Windows taskbar, policy & work area) |
| `Enter` / `Ctrl + Enter` *(Spotlight)* | Open selected item / Reveal in Explorer |
| `→` / `Tab` · `←` / `Backspace` *(Spotlight)* | Browse into folder / Navigate up |
| `Ctrl + C` *(Spotlight)* | Copy math result or selected path |
| `Esc` | Clear query / Dismiss active overlay |

---

## Building & Running

### Prerequisites
- **OS:** Windows 11 (x86-64) with a DirectX 12 GPU
- **Toolchain:** Rust Edition 2024 (`rustc 1.85+`)

### Commands

```powershell
# Build optimized release binary (fat LTO, mimalloc, stripped)
cargo build --release -p zly-shell

# Launch Zly in non-destructive safe preview mode (keeps native Windows taskbar visible)
.\target\release\zly-shell.exe --safe-preview

# Launch full Zly desktop shell (with automatic SafeRecoveryGuard)
.\target\release\zly-shell.exe

# Launch directly into Zly Settings
.\target\release\zly-shell.exe --settings

# Run all workspace unit tests (43 tests)
cargo test --workspace

# Run the 1,000,000-entry SoA memory & SIMD search benchmark
cargo run --release -p zly-index --example bench_1m
```

### Headless Visual Audit CLI

Zly ships with a headless offscreen DX12 renderer for pixel-accurate visual verification across themes, glass levels, and layouts:

```powershell
.\target\release\zly-shell.exe --screenshot-snap snap.png --theme obsidian --liquid 38
.\target\release\zly-shell.exe --screenshot-topbar topbar.png --theme obsidian --liquid 32
.\target\release\zly-shell.exe --screenshot-dock dock.png --theme obsidian --liquid 65 --mag 75
.\target\release\zly-shell.exe --screenshot-switcher mission.png --theme obsidian --liquid 32
.\target\release\zly-shell.exe --screenshot-settings-win settings.png --theme obsidian
.\target\release\zly-shell.exe --screenshot-notif-center notifs.png --theme obsidian --liquid 24
.\target\release\zly-shell.exe --screenshot spotlight.png --theme obsidian --liquid 36
.\target\release\zly-shell.exe --screenshot-context-menu menu.png --theme obsidian --liquid 24
```

---

## Roadmap

- [x] **Phase 0 & 1:** Workspace foundation, 1M-file SoA index (~37 MB RAM), AVX-512/AVX2 sub-ms fuzzy search, zero-copy `rkyv` IPC, and Spotlight + Quick Look.
- [x] **Phase 2:** Physically-based 3D Liquid Glass DX12 compositor, Retina `256×256` mipmapped Dock, 32px Retina Top Menu Bar, Control Center, and 100% screenshot-visible live backdrop reflections.
- [x] **Phase 2.5 & 2.6:** Customizable Rim Optics, permanent full-width Dock surface with kernel click-through, desktop icon preservation, calm zero-gradient Popover design system (`Monolith` / `Flat Cards`), `Void OLED`/`Pitch` themes, unlimited custom shortcuts with favicon cleanup, 3-mode TopBar overflow, 4px swapchain alignment, iGPU default, and async deep-linked WPN Notification Center.
- [x] **Phase 2.7:** Seamless concave Liquid-Drop TopBar Snap Bar with dynamic CSG Ghost Preview, `0 px` edge-to-edge snapping, Zly Snap Assist, Dual-Mode Live Preview Mission Control (`DwmRegisterThumbnail`), 3/4-finger Precision Touchpad Raw Input HID gestures, Multi-Zone Split-Color Adaptive App Harmony, crash-safe Explorer policy sync with Freeze-Frame Transition Curtain, and 100% native external window chrome.
- [ ] **Phase 3:** Free Desktop Canvas (grid-free icon/widget stacking + live Lasso preview carousel), Dropover glass shelf, async Zly Files (`IORING_CREATE`), and QUIC + BLAKE3 LAN Transfer Hub.
- [ ] **Phase 4:** Standalone `zly-watchdog.exe`, delta-aware desktop icon tracking, declarative context menu DSL (`zly-menu`), Sparse MSIX `IExplorerCommand`, and WASM AOT plugins.
- [ ] **Phase 5:** Linux Wayland (`zly-linux`) PAL implementation.

---

## License

**All Rights Reserved.** Copyright © 2026 Emir. See [LICENSE](LICENSE) for details.
