# Zly Codebase Architectural Audit (X-Ray Report)

> **Scope:** Read-only static audit of the entire Zly Cargo workspace (~30,800 LOC across 35 `.rs` files + 3 `.wgsl` shaders).  
> **Line counts:** Physical lines (`LF`-delimited) verified on the current working tree.

---

## 1. Main Modules & Entry Points

Zly is a Rust 2024 Cargo workspace (`Cargo.toml`) composed of 1 binary crate and 6 library crates:

| Crate / Module | Path | Role & Entry Point |
| :--- | :--- | :--- |
| **`zly-shell` (bin)** | `bins/zly-shell/src/main.rs` | Primary executable (`fn main()` at `L10046`). Parses CLI & offscreen screenshot flags (`L10046–L11039`), spawns background indexer/hooks/monitors, and runs the `winit` `EventLoop<ZlyUserEvent>` via `impl ApplicationHandler for ZlyApp` (`L4878`). |
| — Shell UI & Overlay modules | `bins/zly-shell/src/*.rs` (18 sibling modules) | Scene builders + local UI state for Top Bar (`topbar.rs`), Dock & Dock Menu (`dock.rs`), Settings (`settings_window.rs`), Notifications (`notifications.rs`), Control Center (`control_center.rs`), Switcher (`switcher.rs`), Context Menu (`context_menu.rs`), Power Menu (`power_menu.rs`), Window Chrome (`window_chrome.rs`), 5 Top Bar Popovers (`network_`, `audio_`, `health_`, `fps_`, `clipboard_popover.rs`), Quick Look (`preview.rs`), Live Backdrop (`backdrop.rs`), Async Icons (`icons.rs`), and Persistence (`storage.rs`). |
| **`zly-win32`** | `crates/zly-win32/src/` (`lib.rs`, `shell.rs`, `extras.rs`, `hotkeys.rs`, `telemetry.rs`, `recorder.rs`) | Ring-3 Windows 11 OS integration: DWM/AppBar/Taskbar, global mouse/minimize/keyboard hooks, Core Audio, Wi-Fi/Bluetooth, NVML/FPS/Ping/Clipboard monitors, FFmpeg screen recorder, WPN SQLite notification watcher, and `SafeRecoveryGuard`. |
| **`zly-gpu`** | `crates/zly-gpu/src/lib.rs` + 3 `.wgsl` shaders | DX12/`wgpu` compositor (`GlassRenderer`), 3D Liquid Glass SDF shader (`shader.wgsl`), Genie/sprite shader (`sprite_shader.wgsl`), Dual Kawase blur (`kawase_shader.wgsl`), `4096×4096` mipmapped icon atlas, `glyphon` text, and `render_offscreen_png_with`. |
| **`zly-index`** | `crates/zly-index/src/` (`lib.rs`, `table.rs`, `scanner.rs`, `search.rs`, `simd.rs`, `snapshot.rs`) | Clean, isolated SoA file index, parallel scanner, AVX-512/AVX2 bitmask fuzzy search, and BLAKE3 `mmap` snapshot persistence. |
| **`zly-core`** | `crates/zly-core/src/` (`lib.rs`, `spring.rs`, `math.rs`) | OS-agnostic primitives: analytical `Spring`, math evaluator, `FileFlags`, `GenerationCounter`, `SearchHit`. |
| **`zly-pal`** | `crates/zly-pal/src/lib.rs` | 6 platform abstraction traits (`WindowBackend`, `FsIndexBackend`, `CompositorBackdrop`, etc.) — **mostly bypassed** (see §4). |
| **`zly-ipc`** | `crates/zly-ipc/src/lib.rs` | Lock-free `SpscRing` + `rkyv` search envelopes — **completely unwired** (see §4). |

---

## 2. Most Bloated & High-Risk Files

| File | Lines | Core Responsibilities Tangled Inside | Risk Level |
| :--- | ---: | :--- | :--- |
| **`bins/zly-shell/src/main.rs`** | **11,223** | **God file.** Holds: (1) Spotlight + File Browser + legacy Settings UI (`AppState`, `build_scene` 1,015 LOC, `build_settings_view` 814 LOC); (2) `SharedGpuCore` & `WindowSurface` DX12/wgpu management; (3) `ZlyApp` orchestrating **17 separate `Option<WindowSurface>` windows** + all OS hooks, monitors, Genie capture, and AppBar/taskbar policy; (4) a **3,476-line `window_event()`** (`L6471–L9947`) + 736-line `resumed()` + 738-line `about_to_wait()`; (5) a **1,177-line `fn main()`** with 17 inline offscreen PNG screenshot harnesses (`L10278–L11039`). | **Critical** |
| **`crates/zly-win32/src/shell.rs`** | **3,687** | **10+ OS domains in one file** (`121 unsafe` blocks, `108 fn`s): overlay window styles/hit regions, AppBar/work-area/taskbar hiding, `WH_MOUSE_LL` desktop hook, `SetWinEventHook` minimize hook, dead legacy hotkey listener, Core Audio master volume, BSP tiling/snapping/DWM styling, `IFolderView` desktop item inspection & positioning, Recycle Bin/Registry ops, dynamic `winsqlite3.dll` loader + `wpndatabase.db` WAL notification scraper/XML parser, and Start Menu `.lnk`/UWP icon resolution. | **High** |
| **`bins/zly-shell/src/settings_window.rs`** | **1,848** | Full multi-page Settings UI layout, custom widget drawing (`draw_slider_card`, `draw_toggle_card`, `draw_theme_swatches`, etc.), hit-testing, navigation history, shortcut-category registry, AND live Win32 Registry queries inside `build_scene()` (`L1029–L1030`). | **Medium-High** |
| **`crates/zly-gpu/src/lib.rs`** | **1,570** | Public UI scene primitives (`UiQuad`, `UiSprite`, `UiTextRun`, `UiScene`), 4 wgpu render pipelines, 20-slot multi-window buffer cache (`WindowRenderSlot`), Dual Kawase blur pyramid, `4096×4096` icon atlas + preview + Genie texture upload/CPU mipmap downsampling, `glyphon` text shaping, and headless offscreen PNG rendering (`render_offscreen_png_with`). | **Medium-High** |
| **`bins/zly-shell/src/dock.rs`** | **1,263** | Dock layout math, raised-cosine magnification physics, Dock right-click context menu (`DockMenuState`), running-app reconciliation, hit-region calculation, GPU scene building, AND direct filesystem (`%APPDATA%` Taskband `.lnk` scan) + Win32 UWP pin discovery (`L1175–L1263`). | **Medium** |
| **`crates/zly-win32/src/lib.rs`** | **1,248** | Mixes `DirectCompositionHost` (unused), DWM window configuration, Shell `IShellItemImageFactory` bitmap extraction + pixel normalization, clipboard/cursor helpers, 6 `zly-pal` trait impls, `LiveBackdropCapturer` (GDI BitBlt), and `SafeRecoveryGuard` (panic/exit RAII recovery). | **Medium** |
| **`bins/zly-shell/src/storage.rs`** | **1,115** | Theme definitions & color palettes (`SurfaceTheme`, `ThemePalette`), glass/dock enums, `UserSettings` (140+ fields), hand-written `key=value` parser/serializer (`load_settings`/`save_settings`), plus separate file persistence for `CustomAppSlot`, `HotkeyBinding`, and `SavedPlace`. | **Medium** |
| **`bins/zly-shell/src/topbar.rs`** & **`notifications.rs`** | **1,054** / **996** | Monolithic `build_scene` functions (`topbar.rs:120–951` = 831 LOC) with direct `Win32Shell` calls inside state constructors/push paths. | **Medium** |

---

## 3. Where UI Drawing, OS Calls & Settings/State Are Tangled

1. **Win32 Registry / OS queries inside UI render & state paths:**
   - `settings_window.rs:1029–1030`: `build_scene()` calls `Win32Shell::is_recycle_bin_hidden()` and `Win32Shell::is_launch_at_startup_enabled()` on **every paint frame** of the System tab.
   - `notifications.rs:141–144`: `NotificationState::push()` calls `Win32Shell::system_status().time_str` (which also polls battery/Wi-Fi) and `Win32Shell::resolve_app_icon_key()` (which scans Start Menu folders on disk).
   - `network_popover.rs:61,71–72` & `audio_popover.rs:82–86`: UI popover state structs directly invoke blocking Win32 WLAN/Bluetooth/COM Core Audio APIs on the UI thread.
   - `dock.rs:1175–1263`: `discover_default_pinned_apps()` reads `%APPDATA%` via `std::fs::read_dir` and calls `Win32Shell::discover_pinned_taskband_uwp_apps()` inside the Dock UI module.
   - `topbar.rs:94`: `TopBarState::new()` directly calls `Win32Shell::system_status()`.
   - Almost every popover/panel module directly imports concrete `zly_win32::*` types (`RunningAppInfo`, `NetworkSnapshot`, `AudioAppSession`, `DesktopHitTarget`, `CapturedNotification`, etc.) instead of view-model structs.

2. **Settings persistence (`save_settings`) fused into UI input events & hot paths:**
   - `save_settings()` / `save_*()` is called **145 times directly inside `main.rs`**, scattered across `window_event` match arms.
   - Worse, slider dragging calls `save_settings()` on **every `CursorMoved` event** (`main.rs:3847` via `apply_settings_slider`, `L8335/8342/8349` in Control Center, and `L9158–L9238` in legacy Spotlight Settings), causing synchronous disk writes at mouse-polling frequency while updating GPU dirty flags and Win32 taskbar/AppBar state in the same match arm.

3. **Event loop, window lifecycle, OS side effects & rendering mixed in `ZlyApp` (`main.rs`):**
   - `window_event` (`L6471–L9947`) handles raw `winit` events, hit-testing, slider math, `UserSettings` mutations, `save_settings()` disk I/O, Win32 OS mutations (`set_native_taskbar_visible`, `set_launch_at_startup`, `set_recycle_bin_hidden`, `set_master_volume`, `ShellExecute`, `snap_window`), spring animations, AND `render_and_present()` GPU draws inline in one 3,476-line method.
   - `about_to_wait` (`L5732–L6470`) mixes 60/144Hz spring animation ticking, live backdrop frame uploads, 1s/2s telemetry polling (`health_sampler`, `wpn_watcher`, `clipboard_history`, `list_running_apps`), fullscreen game-yield checks, native taskbar enforcement, and color-picker mouse polling.
   - `WindowSurface` indices (`slot_idx: 0..16`) are hardcoded magic integers in `main.rs:5106–5522`, tightly coupled to `NUM_WINDOW_SLOTS = 20` in `crates/zly-gpu/src/lib.rs:26`.

---

## 4. Dead Code & Notable Duplication

### Dead / Unwired Code
- **Unused crate — `crates/zly-ipc` (237 LOC):** Workspace member, never depended on or imported by any crate.
- **Mostly unused PAL — `crates/zly-pal` (59 LOC):** Only `FsIndexBackend` is called (`main.rs:57`). The other 5 traits (`WindowBackend`, `CompositorBackdrop`, `ContextMenuBackend`, `InputGestureBackend`, `SystemTrayBackend`) are never called by `zly-shell`; the last 3 are stub impls returning `false`/`0` (`zly-win32/src/lib.rs:773–788`).
- **Superseded Embedded Settings UI in `main.rs` (~1,400+ LOC):** All live UI entry points open the standalone `settings_window.rs`. `HitAction::OpenSettings` is `#[allow(dead_code)]` (`main.rs:227`) and `show_spotlight(true)` is never called. Yet `main.rs` still keeps `build_settings_view` (`L2131–L2945`, 814 LOC), `SettingsTab`, `SettingsDragSlider`, 9 slider `RectF` fields on `AppState`, and ~500+ LOC of `window_event` handlers solely reachable via `--screenshot ... --settings` (`L10976`).
- **Dead `zly-win32` APIs & no-op stubs:**
  - `DirectCompositionHost` (`zly-win32/src/lib.rs:91–131`): never instantiated (`wgpu 30` handles `DxgiFromVisual` directly).
  - `Win32Shell::spawn_global_hotkey_listener` (`shell.rs:811–928`) + `GlobalHotkeyHandle` (`L152–L170`): replaced by `GlobalChordEngine` (`hotkeys.rs`), never called.
  - `Win32Shell::scrub_all_shell_popup_dwm_borders()` (`shell.rs:1375`): empty `{}` body still invoked 3× in `main.rs` (`L4654, L5536, L6086`).
  - Unused `pub fn`s: `Win32Platform::exclude_from_capture` (`lib.rs:349`), `Win32Platform::restore_native_taskbar` (`lib.rs:405`), `Win32Shell::set_window_round_region` (`shell.rs:631`), `clear_window_region` (`L653`), `is_chrome_eligible_window` (`L1379`), `hide_visible_windows_toast_cleanly` (`L2041`), `get_windows_toasts_enabled` (`L2229`).
  - Unused `zly_core::ZlyConfig` (`zly-core/src/lib.rs:100–117`).

### Prominent Duplication
- **16× copy-pasted hit-rect structs + `contains(&self, px: f32, py: f32) -> bool`** across 15 files (`RectF`, `DockHitRect`, `DockMenuRow`, `TopBarHitRect`, `NotifHit`, `NetHit`, `AudioHit`, `FpsHit`, `HealthHit`, `DesktopMenuRow`, `CcHit`, `SwitcherHit`, `ClipHit`, `PowerMenuRow`, `SettingsHit`, `ChromeHit`).
- **17× repeated window/popover boilerplate in `main.rs`:** `Option<WindowSurface>` + `*_scale`/`*_opacity` springs + `*_dirty` flags + repeated `Focused(false)` / `CursorMoved` / `Resized` / `RedrawRequested` event arms across `resumed()`, `about_to_wait()`, and `window_event()`.
- **14× repeated `dcomp_active` clear-color + offscreen wallpaper prelude** at the top of every `build_scene()`.
- **17× repeated offscreen PNG screenshot harnesses** inside `fn main()` (`L10278–L11039`, ~762 LOC).
- **3× identical `slider_frac(track: [f32; 4], lx: f32) -> f32`** (`audio_popover.rs:103`, `control_center.rs:81`, `settings_window.rs:408`) + repeated slider bar drawing (`audio_popover.rs:496`, `control_center.rs:357`, `settings_window.rs:1753`).
- **Duplicate utility helpers:** `topbar.rs::fmt_short_rate` vs `health_popover.rs::fmt_rate`; `zly-win32/src/shell.rs::query_window_exe_path` + `friendly_app_name_from_path` vs `extras.rs::query_pid_exe` + `friendly_exe_name`.

---

## 5. Safe Separation-of-Concerns Roadmap (Zero-Breakage Split)

The cleanest way to split Zly **without breaking runtime behavior, visual parity, or Win32 safety** is a staged vertical + horizontal refactor inside the existing workspace (preserving public crate behavior at every step and validating with `cargo test --workspace` + existing `--screenshot-*` audits):

### Phase A — Zero-Risk Structural Cuts inside `bins/zly-shell` (Highest ROI, ~11k → ~1.5k LOC `main.rs`)
1. **Extract CLI + Offscreen Screenshot Harness → `bins/zly-shell/src/cli.rs` & `audit_render.rs`:**
   - Moves ~1,000 LOC out of `fn main()` with zero runtime effect. Deduplicate the 17 offscreen render closures into a single helper.
2. **Extract Shared UI Primitives → `bins/zly-shell/src/ui_kit.rs`:**
   - Single generic `HitBox<A>` (`rect: [f32; 4], action: A`, `contains()`), `slider_frac()`, `init_glass_scene()` (replaces 14× `dcomp_active` preludes), and shared `draw_slider` / `draw_toggle` / `draw_pill` widgets.
3. **Extract Spotlight/File Browser State & Scene → `bins/zly-shell/src/spotlight.rs`:**
   - Moves `AppState`, `ViewMode`, `DisplayItem`, `HitAction`, `build_scene()`, and `refresh_items()` (~2,900 LOC) out of `main.rs`.
   - Retire legacy `build_settings_view` (~1,400 LOC) once `--screenshot ... --settings` points to `settings_window.rs` (or keep isolated in `legacy_settings.rs` until deleted).
4. **Extract Window/GPU Host & Popover Shell → `bins/zly-shell/src/window_host.rs`:**
   - Move `SharedGpuCore`, `WindowSurface`, `create_window_surface`, and a typed `enum WindowSlot` (replacing magic `0..16` integers).
   - Introduce a small `AnimatedPopover<S>` wrapper (`surface`, `state`, `scale: Spring`, `opacity: Spring`, `dirty: bool`) to collapse the 10 identical popovers' `resumed()` / `about_to_wait()` / `close_all_top_popovers()` boilerplate.
5. **Split `ZlyApp` Event & Action Handlers → `bins/zly-shell/src/handlers/`:**
   - `handlers/settings.rs`, `handlers/popovers.rs`, `handlers/dock_topbar.rs`, `handlers/spotlight.rs`, `handlers/desktop_genie.rs`, `handlers/scheduler.rs` (moves `about_to_wait` polling & spring tick logic out of `main.rs`).
   - **Result:** `main.rs` drops from **11,223 LOC → ~600–900 LOC** (bootstrap + thin `ApplicationHandler` router).

### Phase B — Decouple Settings Persistence & OS Side Effects (Eliminate Jitter & Layer Leaks)
1. **Settings Dirty-Flag / Debounced Save (`storage.rs` + `settings_store.rs`):**
   - Split `storage.rs` into `theme.rs` (palettes/enums), `settings.rs` (`UserSettings` model + `SettingsStore` with `mark_dirty()` + flush on `MouseUp` or 250ms debounce in `about_to_wait`), and `persistence.rs` (file I/O). Eliminates 145 scattered `save_settings()` calls and stops disk writes during slider drags.
2. **Pure UI `build_scene()` Boundary:**
   - Cache `recycle_bin_hidden` and `launch_at_startup` in state (updated on Settings open / toggle) instead of querying the Windows Registry every frame inside `settings_window.rs::build_scene()`.
   - Move `Win32Extras` / `Win32Shell` refresh calls out of `network_popover.rs`, `audio_popover.rs`, `notifications.rs`, `topbar.rs`, and `dock.rs` into a thin `shell_bridge` / controller layer so every UI module is **100% pure state + scene generation** (no `zly_win32` calls inside UI files, trivially unit-testable and Wayland-ready).

### Phase C — Split Mega-Crates Internally (`zly-win32` & `zly-gpu`, Zero Public API Breakage)
1. **Split `crates/zly-win32/src/shell.rs` (3,687 LOC) into focused submodules** (re-exported via `pub use` from `shell/mod.rs` so callers don't break):
   - `shell/overlay.rs` (window styles, hit regions, click-through, monitor metrics)
   - `shell/taskbar_appbar.rs` (AppBar, work area, taskbar hide/show, startup/registry)
   - `shell/wm.rs` (running apps, focus/toggle, BSP tiling, snapping, DWM styling)
   - `shell/hooks.rs` (`WH_MOUSE_LL`, `SetWinEventHook`)
   - `shell/desktop.rs` (`IFolderView` hit-test & positioning, Recycle Bin, Taskband UWP pins)
   - `shell/notifications_wpn.rs` (`WpnNotificationWatcher`, `winsqlite3`, WAL/XML parser, toast suppression)
   - `shell/icons_resolve.rs` (Start Menu `.lnk` + AUMID/app name resolution — merged with `extras.rs` helpers)
   - Split `lib.rs` by extracting `capture.rs` (`LiveBackdropCapturer`), `recovery.rs` (`SafeRecoveryGuard`), and `shell_icons.rs` (`extract_shell_bitmap`).
2. **Split `crates/zly-gpu/src/lib.rs` (1,570 LOC) into submodules** (re-exported from `lib.rs`):
   - `scene.rs` (`UiQuad`, `UiSprite`, `UiTextRun`, `UiScene`, `srgb_rgba`)
   - `atlas.rs` (`IconSlot`, 4096×4096 atlas, preview/genie uploads, CPU mipmap/fit helpers)
   - `kawase.rs` (`KawasePyramid` blur passes)
   - `renderer.rs` (`GlassRenderer`, `WindowRenderSlot`)
   - `offscreen.rs` (`render_offscreen_png_with`)
3. **Prune Confirmed Dead Code (Optional Cleanup Pass):**
   - Remove empty `scrub_all_shell_popup_dwm_borders()`, unused `spawn_global_hotkey_listener`, `DirectCompositionHost`, and decide whether `zly-ipc` / `zly-pal` are kept for Phase 4–5 (documenting them as deferred) or trimmed until needed.

### How Far Can We Split Safely?
- **Sweet spot:** Keep the existing 6-crate workspace boundary intact (no risky crate-graph rewrite or premature trait-object explosion over `zly-pal`), and perform **module-level separation inside `zly-shell`, `zly-win32`, and `zly-gpu`**.
- **Target ceiling:** Every Rust file cleanly under **400–800 LOC** with a single clear axis of change (`UI pure layout` | `App state & debounced persistence` | `Window/event routing` | `OS Win32 subsystem` | `GPU pipeline`), with **zero behavioral regressions** and full visual verification via the existing `--screenshot-*` suite.

---

## 6. Refactor Execution Summary (`refactor` branch)

All 8 staged sub-phases (`A1`, `A2`, `A3`, `B1`, `B2`, `C1`, `C2`, `C3`) have been completed on the `refactor` branch with **zero warnings**, **18/18 passing workspace tests**, full `--release` build verification, and live DX12 offscreen `--screenshot-*` verification:

| Sub-Phase | Scope Completed | Key Structural Result |
| :--- | :--- | :--- |
| **A1** | Extracted `cli.rs`, `audit_render.rs`, and `ui_kit.rs` (`HitBox<A>`, `slider_frac`, `reset_glass_scene`, `lerp_srgb_rgba`, `format_thousands`). | Removed 14 duplicate `HitRect` structs, 3 duplicate `slider_frac` impls, and ~1,000 LOC of CLI/audit harnesses from `main.rs`. |
| **A2** | Extracted `spotlight.rs` and `window_host.rs` (including typed `WindowSlot` enum replacing magic `0..16` integers). | `main.rs`: `10,213 → 7,074` LOC. |
| **A3** | Split `ZlyApp` lifecycle and all 17 window event arms into `handlers/{mod,bootstrap,desktop_genie,dock_topbar,popovers,scheduler,settings,shell_ops,spotlight}.rs`. | `main.rs`: `7,074 → 485` LOC (**-95.7%** from original `11,223` LOC). |
| **B1** | Split `storage.rs` (`1,115` LOC) into `storage/{mod,theme,settings,persistence}.rs` and added `SettingsSaveScheduler` (250ms debounce + flush on mouse-up & quit). | Eliminated 144Hz synchronous disk writes during slider drags; added 2 unit tests. |
| **B2** | Cached `recycle_bin_hidden` & `launch_at_startup` on `SettingsWindowState`; injected time/icon metadata into `NotificationState::push`; removed `Win32Shell::system_status()` from `TopBarState::new()`. | Zero Windows Registry or Win32 OS queries during UI paint (`build_scene()`). |
| **C1** | Split `zly-win32/src/shell.rs` (`3,687` LOC) into `shell/{mod,app_icons,desktop,hooks,taskbar,wm,wpn}.rs` and `zly-win32/src/lib.rs` (`1,248` LOC) by extracting `capture.rs` & `recovery.rs`. | 100% public API preserved; all 9 `zly-win32` tests green. |
| **C2** | Split `zly-gpu/src/lib.rs` (`1,570` LOC) into `{lib,scene,kawase,atlas,renderer,offscreen}.rs`. | `zly-gpu/src/lib.rs` reduced to `18` LOC re-export facade; 100% public API preserved. |
| **C3** | Pruned confirmed dead/no-op stubs (`scrub_all_shell_popup_dwm_borders`, `DirectCompositionHost`, legacy `spawn_global_hotkey_listener`), cleared all warnings, and verified release + offscreen GPU renders. | `0` compiler warnings across workspace; `18/18` tests green; verified DX12 offscreen renders. |
