<div align="center">
  <img src="https://res.cloudinary.com/dg7ngopcp/image/upload/v1798074084/banner_mqgm9x.png" alt="Zentra banner" width="100%" />
  <p><strong>A lightweight, native window-zoning utility for Windows.</strong></p>
  <p>
    <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust" alt="Rust 2021" />
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2B-blue" alt="Windows 10+" />
    <img src="https://img.shields.io/badge/UI-GPUI-purple" alt="GPUI" />
    <img src="https://img.shields.io/badge/License-MIT-green" alt="MIT license" />
    <img src="https://img.shields.io/badge/Status-Early%20development-yellow" alt="Early development" />
  </p>
</div>

## Overview

Zentra is an early-stage native window-zoning utility for Windows. It is designed around an explicit keyboard-modifier + mouse-button gesture rather than automatically reacting to every native window move. The initial gesture is **Shift + left mouse button**: hold the gesture while moving a window, then release the mouse button to snap it to the zone under the pointer.

The project uses Rust, Win32 and GPUI. The application is packaged as **one process and one executable**: the GPUI settings window and the native input engine are started by `zentra.exe`.

## Architecture

| Module | Responsibility |
| --- | --- |
| `src/main.rs` | Single executable entry point and application startup |
| `src/ui/` | GPUI settings-window shell |
| `src/input/` | Global low-level mouse hook and gesture state |
| `src/overlay/` | Native transparent, click-through zone preview |
| `src/config/` | Serializable settings, validation and user configuration persistence |
| `src/zones/` | Platform-independent layouts, hit-testing and drag-session state |
| `src/platform/windows/` | Win32 monitor discovery, window positioning and snapping |

The GPUI application owns the visible settings window. The low-level mouse hook runs on a dedicated thread with its own message loop; it does not create a second UI event loop on the GPUI thread.

## Current implementation

- One `zentra.exe` target; GPUI is no longer behind an optional feature or separate binary.
- Persistent TOML settings under the current user's configuration directory (`Zentra/config.toml`).
- Configurable gesture schema for Shift, Ctrl, Alt, Ctrl+Shift, Alt+Shift, Ctrl+Alt or Win, combined with left, right or middle mouse button.
- Default gesture: Shift + left mouse button.
- Global `WH_MOUSE_LL` hook for gesture activation, pointer movement and release.
- The configured gesture starts a Zentra-controlled free-form drag for left, right or middle mouse buttons after a small pointer-movement threshold. The grabbed point stays under the cursor while the window is moved with Win32 `SetWindowPos`, executed on a dedicated `zentra-window-mover` thread so the hook callback stays fast. Zentra does not depend on the target application's `WM_NCLBUTTONDOWN` handling.
- A grab works from any point on the window surface (resolved to its top-level window).
- The dragged window is raised above the zone overlay for the duration of the drag and its z-order is restored on release.
- Pressing Escape during a drag cancels it: the window returns to its original position and no snap occurs. Escape is detected by a low-level keyboard hook, so it works without moving the mouse.
- The initiating button-down, drag movement and button-up are consumed while the gesture is active, preventing the target application from handling the same interaction in parallel. The target window is explicitly foregrounded when the drag begins.
- Zone hit-testing, monitor work-area tracking, live native overlay rendering after drag initiation, and snapping on gesture release.
- Predefined layouts: `columns-2`, `columns-3`, `columns-wide-narrow` (7:3), `rows-2`, `rows-large-small` (2:1), `grid-2x2`, `focus-and-stack` and `main-and-sidebars` (1:2:1). The active one is chosen with `active_layout`. A `[[layouts]]` entry with the same `id` replaces the predefined layout.
- A native, topmost, click-through overlay showing all available zones as they will be placed (including the layout's gap and margin), and highlighting the zone currently under the pointer. The overlay is synchronously painted when first shown and when its visible state changes.
- Spacing is stored per layout in `layout_spacing` (`config.toml`, keyed by layout id), so each layout has its own gap and margin. It is edited in the Default tab (above the Duplicate/Restore buttons), inside the custom layout editor that opens from "New custom layout" or "Edit selected layout", and in the visual editor (saved with "Save layout"): `gap` is the space between neighbouring windows and `margin` is the space between the outer windows and the work area edges (taskbar excluded). Both range from 0 to 200 px and are edited by clicking the "Gap N px" or "Margin N px" value, then pressing Up/Down (±1), typing digits or Backspace; Escape releases the value. Each interior edge gives up half of `gap`, so neighbours end up `gap` pixels apart, while outer edges sit exactly `margin` pixels from the work area. The invisible resize border and shadow that Windows 10/11 adds around each window is compensated, so the visible gap matches the configured value. Settings written by schema 1 had one global gap and margin; they are copied to every layout when the file is loaded and are not written back.
- Windows that cannot be managed are ignored: shell surfaces (taskbar, desktop), tool windows, minimized and maximized windows, and windows of elevated processes when Zentra is not elevated.
- Non-resizable windows keep their size and are centred in the selected zone. Resizable windows are fitted to the zone and clamped inside the work area, so minimum sizes enforced by the application cannot push them off-screen.
- If the dragged window is closed, minimized or maximized during a drag, the drag is abandoned without snapping. A new gesture clears any leftover drag state first.
- A gesture that remains a click (without dragging) does not snap the window. Releasing an active drag outside every zone leaves the window at its free-form position rather than snapping it to the last or nearest zone.
- GPUI window showing the current gesture and a layout list with Default and Custom tabs. Each layout shows a thumbnail, its zone count and an "Active" badge. Choosing a layout applies and saves it straight away. Delete asks for confirmation first. Configuration problems found at startup are listed in a panel until dismissed. The settings-file path is shown at the bottom.
- Custom layout editor in the Custom tab: create a layout from scratch, split zones left/right or top/bottom, remove zones, resize zones and drag dividers. Layouts must tile the screen without overlaps or gaps; "Save layout" stores the layout and applies it immediately.
- Visual layout editor (Fase 4.1 and 4.2): "Visual editor" / "Edit visually" open a fullscreen overlay over the primary monitor with zone numbers and pixel sizes, guide lines at 25/50/75% that drags snap to, click to select, split horizontally or vertically, delete, nudge sizes, drag dividers and live preview. Dividers close to a guide snap onto it automatically. Undo and Redo (Ctrl+Z / Ctrl+Y) cover every change, Reset restores the layout from when the editor opened, and "Save layout" validates the tiling before applying. The editor has a name line under the title ("Layout name: … (click to edit)"); clicking it starts editing with a blinking caret, up to 40 characters, and an empty name is rejected on save.
- Layout management: duplicate any layout, rename or delete custom layouts, restore the default layout as active, and import or export a single custom layout as a TOML file together with its gap and margin (imports are validated before anything is saved; files without spacing import with 0/0). If the settings file cannot be parsed, it is copied to `config.toml.bak` and defaults are loaded. Individual damaged or duplicated layouts are dropped while the rest are kept, and an unknown active layout falls back to the default. Settings files from a newer schema version are treated like damaged files: they are copied to `config.toml.bak` and defaults are loaded.
- Unit tests for geometry, layout interaction, layout editing and settings serialization.

## Not implemented yet

The following work remains:

- Interactive GPUI controls for changing and saving the gesture and overlay opacity. Layout selection and saving are already available in the GPUI window.
- Startup-with-Windows registration, tray integration and a polished background/minimize lifecycle.
- Full DPI-awareness validation, multi-monitor edge-case testing and broad application compatibility testing. Elevated windows are skipped rather than moved.
- Windows build and runtime verification on a machine with the MSVC toolchain and Windows SDK.

## Build and run

Build on Windows 10 or later with the stable Rust MSVC toolchain, Visual Studio C++ build tools and Windows SDK installed.

```powershell
cargo build --release --bin zentra
cargo run --release --bin zentra
```

Run the platform-independent test suite with:

```powershell
cargo test
```

GPUI is pre-1.0 and may introduce breaking API changes. Zentra currently targets the published `gpui` and `gpui_platform` 0.3 line. See the [GPUI crate documentation](https://docs.rs/gpui/latest/gpui/) and [official examples](https://github.com/zed-industries/zed/tree/main/crates/gpui/examples).

## Configuration

On Windows, the application creates its settings file on first launch in the user's configuration directory, under `Zentra/config.toml`. `config.example.toml` documents the current schema.

The gesture is a key combination recorded in press order, plus a mouse button (left, right or middle). Press "Record new gesture", press the keys in the order you want (Zentra shows them as they are pressed), choose the mouse button and click "Save gesture", or "Cancel" to discard. Keys are stored as `combo` (Windows virtual-key codes) with `mouse_button`. The gesture matches when those keys were pressed in that order, other keys may be held too. Outside recording, the mouse button can be changed directly; the panel shows conflicts with well-known bindings (for example Shift + right click in Explorer), has a test area and a button that restores Shift + left click. Schema 2 `modifier` and schema 3 `[gesture.keys]` values are migrated automatically. Keys pressed before Zentra starts are not known to it. Layout coordinates are normalized to the monitor work area, where `(0, 0)` is the top-left corner and `(1, 1)` is the bottom-right corner. The overlay opacity setting controls the native preview transparency. While a gesture is held, Zentra waits for a small pointer movement before showing the overlay and moving the window, preserving the cursor-to-window offset. On release, it snaps only when the pointer is inside a defined zone; a click without a drag does not snap.

## Performance principles

- Keep geometry, layout validation and hit-testing independent from Win32.
- Use event-driven input hooks instead of a continuous polling loop.
- Keep the native input hook on a dedicated message-loop thread.
- Only move a window while the configured gesture is held.
- Measure CPU and memory on Windows before publishing performance claims; no RAM or CPU targets are claimed yet.

## Testing

Run:

```powershell
cargo test
```

The geometry, layout and configuration tests are platform-independent. The low-level hook, native window movement and snapping require manual testing on Windows 10+.

## License

Zentra is distributed under the MIT License. GPUI is licensed separately under Apache-2.0.