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
| `src/overlay/` | Reserved boundary for the native transparent zone overlay |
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
- Window movement is handled by Zentra while the configured gesture is active; the initiating click is consumed so it is not also delivered as an ordinary click to the target application.
- Zone hit-testing, monitor work-area selection, and snapping on gesture release.
- GPUI window showing the current gesture, active layout and settings-file path.
- Unit tests for geometry, layout interaction and settings serialization.

## Not implemented yet

This release is version **0.3.2** and includes a Rust type-inference fix in the GPUI configuration UI (`SharedString` is now explicit for the gesture label).

, marking the single-executable integration and initial gesture-driven window-zoning workflow. Some planned user-facing functionality and validation are still in progress. The following work remains:

- Native transparent overlay rendering and live visual highlighting. The current build performs zone hit-testing without drawing the overlay.
- Interactive GPUI controls for changing and saving the gesture, overlay opacity and active layout. The settings schema and persistence layer are in place, but the current GPUI window is informational.
- Startup-with-Windows registration, tray integration and a polished background/minimize lifecycle.
- Full DPI-awareness validation, multi-monitor edge-case testing, elevated-window behavior and broad application compatibility testing.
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

The gesture is represented by a modifier and mouse button. Layout coordinates are normalized to the monitor work area, where `(0, 0)` is the top-left corner and `(1, 1)` is the bottom-right corner. The overlay opacity setting is stored for the upcoming overlay implementation.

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

## Contributing

Keep code comments in English. Update this README whenever project functionality, architecture, build instructions or configuration changes. Do not describe planned overlay or editor functionality as implemented until it has been built and verified.

## License

Zentra is distributed under the MIT License. GPUI is licensed separately under Apache-2.0.
