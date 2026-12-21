# Zly

**A native, hardware-limit-optimized macOS Tahoe Liquid Glass desktop shell, animated dock, Retina menu bar, and sub-millisecond Spotlight ecosystem for Windows 11 — written in 100% pure Ring-3 Rust.**

[![Language: Rust](https://img.shields.io/badge/Rust-2024%20Edition-09090B?style=flat-square&logo=rust&logoColor=F4F4F5)](https://www.rust-lang.org/)
[![Graphics: DX12 / wgpu](https://img.shields.io/badge/Graphics-DX12%20%2F%20wgpu%20%2B%20DirectComposition-09090B?style=flat-square)](#architecture)
[![Security: Zero-Injection Ring-3](https://img.shields.io/badge/Security-Zero%20Admin%20%C2%B7%20Zero%20DLL%20Injection-09090B?style=flat-square)](#safety--zero-damage-guarantees)
[![License: All Rights Reserved](https://img.shields.io/badge/License-All%20Rights%20Reserved-09090B?style=flat-square)](LICENSE)

---

## Visual Showcase

### 32px Retina Top Menu Bar
![Zly Retina Top Menu Bar](docs/assets/topbar-liquid-glass.png)

### 3D Curved Liquid Glass Dock & Raised-Cosine Magnification
![Zly 3D Liquid Glass Dock](docs/assets/dock-liquid-glass.png)

### Liquid Glass Spotlight, Quick Look, Settings & Desktop Menu
| Spotlight & Live Quick Look | Real-Time Shell & Glass Settings | Liquid Glass Desktop Menu |
| :---: | :---: | :---: |
| ![Zly Spotlight Liquid Glass](docs/assets/spotlight-liquid-glass.png) | ![Zly Settings Liquid Glass](docs/assets/settings-liquid-glass.png) | ![Zly Desktop Context Menu](docs/assets/context-menu-liquid-glass.png) |

---

## Why Zly?

Traditional Windows desktop customization stacks combine 5–6 separate WebView, Electron, Python, and DLL-injection tools that consume 600 MB–1.2 GB of RAM, clash with anti-cheat drivers, and stutter during gaming.

**Zly unifies the entire desktop shell into a single native DX12 GPU binary (~7 MB)** engineered from first principles around CPU cache physics, SIMD vectorization, DirectComposition transparency, and strict Ring-3 OS safety:

- **Zero WebView / Zero Electron / Zero GC Stutters** — Every pixel (squircle geometry, 3D optical glass, vector icons, and glyph-atlas typography) is rendered directly on DX12 via `wgpu` + `DirectComposition`.
- **Zero Admin / Zero DLL Injection / Zero Kernel Drivers** — Runs 100% as a standard user using official Windows 11 Win32, DWM, COM, Core Audio, and AppBar APIs. Zero anti-cheat risk (Vanguard / EAC / BattlEye safe) and BSOD-impossible by design.
- **Zero-Draw Idle** — Event-driven render loop drops to `0.00%` GPU and `0.00%` CPU when animations settle.

---

## Key Features

### Physically-Based 3D Liquid Glass (`zly-gpu`)
- **True Hardware Transparency (`Bgra8Unorm` + `DxgiFromVisual` + `PreMultiplied`):** Real-time 144Hz–360Hz desktop apps, games, and video shine cleanly through the glass interior with zero gamma-alpha white fog.
- **Real Optical Reflections & Refraction:** Analytical 3D convex glass bevel normals, Schlick Fresnel grazing reflections, Snell lens edge bending with subtle chromatic dispersion, thin overhead/cursor specular catchlights, and total-internal-reflection edge depth.
- **100% Screenshot & Screen-Recording Friendly:** Never sets `WDA_EXCLUDEFROMCAPTURE` — Snipping Tool (`Win+Shift+S`), PrintScreen, OBS, and Discord Screen Share always capture 100% of Zly's UI, while live surrounding-border inpainting prevents mirror feedback.
- **Continuous `0%–100%` Liquid Control + 6 Neutral Matte Themes:** Smoothly blend from solid architectural matte (`Aegis`, `OLED`, `Espresso`, `Iron`, `Pine`, `Titanium`) all the way to crystal-clear Liquid Glass independently for the shell and Dock.

### 3D Floating Animated Dock (`bins/zly-shell/src/dock.rs`)
- **Sculpted 3D Glass Capsule:** Organic rounded corners (`n = 3.0`), soft floating ambient drop shadow, and translucent brushed-glass Spotlight/Settings badges with zero dark corner artifacts.
- **Smooth Raised-Cosine Magnification Wave:** Finite-support macOS magnification curve (`1.0× → 1.9×`), frame-rate-independent exponential smoothing, full-height hover zone, launch bounce animation, and stable running-app slot ordering.
- **Retina `256×256` Mipmapped Icons:** Native Windows Shell icons extracted at `256×256`, un-premultiplied cleanly, and uploaded into a `4096×4096` 5-level trilinear-filtered GPU atlas.
- **Live Taskbar Sync & Right-Click Menu:** Automatically imports pinned Windows taskbar shortcuts, tracks live open apps with focus indicators, and provides a dedicated floating right-click menu.

### 32px Retina Top Menu Bar, Control Center & Window Switcher
- **Retina Vector Chrome:** Crisp 1px `fwidth`-antialiased analytical SDF vector icons (Zly mark, Search, Window Switcher, Wi-Fi, Core Audio Speaker/Mute, live Battery gauge, Control Center toggles, and Safe Quit) paired with pixel-snapped `Inter SemiBold` / `Inter Medium` typography.
- **Live Control Center:** Real-time Core Audio master volume slider + mute toggle, continuous Global & Dock Liquid Glass sliders, Dock Scale slider, unified theme swatches, and shell toggles.
- **Window Switcher (`Alt + \``):** Centered 3D glass pill with large `256×256` app icons, keyboard navigation, and hover-to-close buttons.
- **Liquid Glass Desktop Context Menu (`bins/zly-shell/src/context_menu.rs`):** Replaces the Desktop right-click menu via a pure Ring-3 `WH_MOUSE_LL` Desktop-only hook (`Shift + Right-Click` always passes through to the native Windows menu).
- **Floating macOS Traffic-Light Window Controls & 12×24 Genie Minimize (`bins/zly-shell/src/window_chrome.rs`):** Zero-injection overlay tracking the active Windows 11 app via `DWMWA_EXTENDED_FRAME_BOUNDS` with authentic circular Red/Yellow/Green controls and a 12×24 GPU-subdivided curved macOS Genie minimize funnel into the Dock.

### Hardware-Limit Spotlight Search, File Browser & Quick Look (`zly-index` + `zly-core`)
- **Structure-of-Arrays (SoA) Index:** Packs **1,000,000 files into ~37 MB RAM** (`~38.8 bytes/entry`) using contiguous UTF-8 `StringArena` and zero per-entry heap allocations.
- **Runtime-Dispatched SIMD Search (AVX-512 / AVX2 / Scalar):** 64-bit ASCII bitmask pre-filtering eliminates 97–99% of candidates before fuzzy scoring; `select_nth_unstable` $O(N)$ Top-K selection delivers **0.04–0.52 ms** query times across 1M entries with instant generation-counter cancellation.
- **Zero-Deserialization Persistence:** BLAKE3-verified `mmap` binary snapshots load instantaneously on startup.
- **Live Quick Look & Math Evaluator:** Instant file/code/folder inspector, editable drag-reorderable Places sidebar, and built-in real-time math expression calculator (`Ctrl+C` to copy result).

---

## Safety & Zero-Damage Guarantees

1. **Pure Ring-3 Execution:** Zero kernel drivers (`.sys`), zero registry `Winlogon\Shell` edits, and zero system file modifications.
2. **Automatic Fullscreen Game Mode (`Zero-Budget Yield`):** Detects true exclusive 3D fullscreen games via `SHQueryUserNotificationState(QUNS_RUNNING_D3D_FULL_SCREEN)` and automatically yields shell overlays (`0.00%` overhead) without false-triggering on maximized apps or Snipping Tool.
3. **Instant Safe Recovery (`SafeRecoveryGuard`):** On normal exit, `Ctrl + Alt + Q` emergency quit, Top Bar `×`, or unexpected panic, Zly automatically unregisters its AppBar, restores the original Windows taskbar (`Shell_TrayWnd`) and auto-hide state, and restores the exact desktop work area (`SPI_SETWORKAREA`).
4. **Non-Destructive Preview Mode:** Launch with `--safe-preview` to test the entire shell while leaving the native Windows taskbar visible.

---

## Workspace Architecture

```text
Zly/
├── bins/
│   └── zly-shell/       # Main desktop shell (Spotlight, Top Bar, Dock, Control Center, Switcher)
├── crates/
│   ├── zly-core/        # OS-agnostic core, analytical spring physics, math evaluator, types
│   ├── zly-pal/         # Platform Abstraction Layer traits (Windows 11 now, Linux/Wayland ready)
│   ├── zly-win32/       # Official Ring-3 Windows 11 backend (DWM, AppBar, Core Audio, Shell Icons)
│   ├── zly-gpu/         # DX12/wgpu compositor, 3D Liquid Glass WGSL shader, 256px mipmapped atlas, glyphon
│   ├── zly-index/       # SoA file table, parallel scanner, AVX-512/AVX2 bitmask search, mmap snapshots
│   └── zly-ipc/         # Cache-line-aligned lock-free SPSC shared-memory ring + rkyv zero-copy IPC
└── docs/
    └── assets/          # High-resolution Retina UI showcase renders
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt + Space` *(fallback `Ctrl + Space`)* | Toggle Spotlight & File Browser |
| `Alt + \`` | Toggle Liquid Glass Window Switcher |
| `Right-Click Desktop` / `Shift + Right-Click` | Open Zly Liquid Glass Desktop Menu / Native Windows Menu |
| `Ctrl + Alt + Q` | Emergency Safe Quit (instantly restores native Windows taskbar & work area) |
| `Enter` / `Ctrl + Enter` | Open selected item / Reveal in Explorer |
| `→` / `Tab` · `←` / `Backspace` | Browse into folder / Navigate back or up |
| `Ctrl + C` | Copy math answer or selected file path |
| `Esc` | Clear query / Dismiss active overlay |

---

## Building & Running

### Prerequisites
- Windows 11 (x86-64) with DirectX 12 GPU
- Rust toolchain (Edition 2024, `rustc 1.85+`)

### Commands

```powershell
# Build optimized release binary (fat LTO, mimalloc, stripped)
cargo build --release

# Launch Zly desktop shell (safe preview mode — keeps Windows taskbar visible)
cargo run --release -p zly-shell -- --safe-preview

# Launch full Zly desktop shell (replaces native taskbar with automatic SafeRecoveryGuard)
cargo run --release -p zly-shell

# Open directly into Settings
cargo run --release -p zly-shell -- --settings

# Run all workspace unit tests
cargo test --workspace

# Run the 1,000,000-entry SoA memory & SIMD search benchmark
cargo run --release -p zly-index --example bench_1m
```

### Visual Audit CLI Flags

Zly includes a built-in headless GPU offscreen renderer for automated pixel-by-pixel visual verification:

```powershell
.\target\release\zly-shell.exe --screenshot-dock dock.png --liquid 100 --mag 80
.\target\release\zly-shell.exe --screenshot-topbar topbar.png --liquid 35
.\target\release\zly-shell.exe --screenshot spotlight.png --liquid 100
.\target\release\zly-shell.exe --screenshot settings.png --settings --liquid 100
.\target\release\zly-shell.exe --screenshot-cc control_center.png --liquid 100
```

---

## Roadmap

- [x] **Phase 0 & 1:** Monorepo foundation, SoA file index (1M files / ~37 MB), AVX-512/AVX2 sub-ms fuzzy search, zero-copy `rkyv` IPC, and Spotlight + Quick Look.
- [x] **Phase 2:** Physically-based 3D Liquid Glass compositor, Retina 256×256 mipmapped Dock with raised-cosine magnification, 32px Retina Top Menu Bar, Control Center, Window Switcher, and 100% screenshot-visible live backdrop reflections.
- [ ] **Phase 3:** Free Desktop Canvas (grid-free icon/widget stacking + live Lasso preview carousel), Dropover glass shelf, async Zly Files (`IORING_CREATE`), and QUIC + BLAKE3 LAN Transfer Hub.
- [ ] **Phase 4:** Hybrid Floating / BSP Tiling WM (`DWMWA_CLOAK`), Mission Control, declarative context menu DSL (`zly-menu`), Sparse MSIX `IExplorerCommand`, and WASM AOT plugins.
- [ ] **Phase 5:** Linux Wayland (`zly-linux`) PAL implementation.

---

## License

**All Rights Reserved.** Copyright © 2026 Emir. See [LICENSE](LICENSE) for details.
