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

Zentra is an early-stage native window-zoning utility for Windows, designed around a small background process and an optional settings interface. Its goal is to provide a lightweight alternative to the window-layout workflow popularized by FancyZones.

The project uses Rust and Win32 for system integration. The GPUI interface is built as a separate executable and is not part of the background process.

## Architecture

The reusable core is exposed as the `zentra` Rust library (`src/lib.rs`). The `zentra` executable is a thin process entry point that delegates to this library. The optional `zentra-ui` executable remains a separate target and only includes GPUI when the `ui` feature is enabled.


| Process | Responsibility | UI dependency |
| --- | --- | --- |
| `zentra.exe` | Background window manager and native window/event handling | None |
| `zentra-ui.exe` | Settings and, eventually, the interactive layout editor | GPUI |

Keeping the UI in a separate process prevents the UI framework and renderer from increasing the resident footprint of the background manager.

## Latest patch — v0.2.3

This patch restructures the project as a reusable Rust library plus the background executable. The core modules are now exported from `src/lib.rs`, so configuration, geometry, layout, interaction, and Win32 platform APIs are compiled as library APIs instead of unused private modules inside the binary. The background executable now calls the library entry point.

It also removes the redundant hard-coded default in `Settings::default` by using the same `default_true` function as the deserializer.

The previous v0.2.2 Windows and GPUI API compatibility fixes are retained:

- Uses the documented Win32 primary-monitor flag value locally instead of importing a constant that is not exported by the selected `windows` crate module.
- Handles the `Result<HWND, Error>` returned by `GetWindow` before checking the owner handle.
- Keeps the GPUI `open_window` task alive and logs asynchronous errors with `TaskExt::detach_and_log_err`.

This is a code-organization and warning-cleanup patch. It does not add the native drag hooks, overlay, or snapping workflow.

## Current implementation

- Normalized zone geometry relative to a monitor work area.
- Layout presets for two-column and focus-plus-stack arrangements.
- Pure zone hit-testing with deterministic handling of shared zone boundaries.
- Platform-independent drag-session state and final-zone selection.
- Initial GPUI settings-window shell with a presentational layout preview.
- Native background message-loop entry point.

The following system integration is **not implemented yet**: Win32 move/size event hooks, monitor discovery, transparent overlay windows, live zone highlighting, final window snapping, multi-monitor drag coordination, and persistent layout editing. The current GPUI preview is not an interactive editor.

## Next development milestone

The next milestone connects the tested interaction layer to Win32:

1. Detect native window move/size start, movement, and completion events.
2. Discover monitor work areas and choose the monitor under the pointer.
3. Display a click-through transparent overlay only while a window is being moved.
4. Highlight the zone currently under the pointer.
5. Snap the dragged window to the selected zone when the move operation ends.
6. Coordinate the behavior across multiple monitors.

The interactive GPUI layout editor will follow after the native drag-to-zone workflow is stable.

## Build

Builds must be performed on Windows 10 or later with the stable Rust MSVC toolchain and the Visual Studio C++ build tools / Windows SDK installed.

Build the background process without GPUI:

```powershell
cargo build --release --bin zentra
```

Build the optional settings UI:

```powershell
cargo build --release --features ui --bin zentra-ui
```

Run the UI during development:

```powershell
cargo run --features ui --bin zentra-ui
```

GPUI is pre-1.0 and may introduce breaking API changes. Zentra currently targets the published `gpui` and `gpui_platform` 0.3 line. See the [GPUI crate documentation](https://docs.rs/gpui/latest/gpui/) and [official examples](https://github.com/zed-industries/zed/tree/main/crates/gpui/examples).

## Configuration

`config.example.toml` contains the initial configuration schema. Zone coordinates are normalized to the monitor work area, where `(0, 0)` is the top-left corner and `(1, 1)` is the bottom-right corner.

## Performance principles

- Keep `zentra.exe` independent from GPUI and its rendering stack.
- Prefer event-driven Win32 notifications over periodic polling.
- Create overlay windows only for the duration of an active drag operation.
- Keep geometry and hit-testing independent from the platform layer so they can be tested without creating native windows.
- Measure CPU and memory usage for `zentra.exe` and `zentra-ui.exe` separately on Windows. No RAM or CPU targets are claimed until they have been measured on representative hardware.

## Testing

Run the platform-independent test suite with:

```powershell
cargo test
```

The interaction and geometry tests do not require a live Windows desktop. Native event hooks, overlays, snapping, and multi-monitor behavior will also require manual testing on Windows 10+.

## Contributing

Contributions should preserve the separation between the background process and the optional UI. Keep code comments in English and update this README whenever project functionality, architecture, build instructions, or configuration changes.

## License

Zentra is distributed under the MIT License. GPUI is licensed separately under Apache-2.0.
