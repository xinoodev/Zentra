# Zentra

A lightweight, native Windows window-zoning utility written in Rust.

## Architecture

Zentra is split into two executables:

- `zentra.exe`: background window manager. It does not link GPUI and uses Win32 APIs.
- `zentra-ui.exe`: settings and layout editor built with GPUI. It is started only when the user opens the UI.

This split prevents the UI framework and renderer from increasing the resident footprint of the background process.

## Current implementation

- Normalized zone geometry with negative-monitor-coordinate support.
- Pure layout engine with two-column and focus-plus-stack presets.
- Win32 monitor enumeration, including monitor work areas.
- Win32 top-level window enumeration and title/bounds metadata.
- Native window repositioning via `SetWindowPos` without activation or Z-order changes.
- Initial GPUI settings-window shell with a layout preview.

The drag-to-zone overlay, event hooks, tray integration, interactive editor and persistence wiring are still pending. The UI preview is currently presentational, not a finished editor.

## Build on Windows 10+

Install the latest stable Rust MSVC toolchain and Windows build tools.

Background process (does not include GPUI):

```powershell
cargo build --release --bin zentra
```

Settings UI (GPUI):

```powershell
cargo build --release --features ui --bin zentra-ui
```

Run the UI during development:

```powershell
cargo run --features ui --bin zentra-ui
```

GPUI is pre-1.0 and may introduce breaking changes. Zentra currently targets the published `gpui` and `gpui_platform` 0.3 line. See the [GPUI crate documentation](https://docs.rs/gpui/latest/gpui/) and [official examples](https://github.com/zed-industries/zed/tree/main/crates/gpui/examples).

## Performance policy

- No periodic polling loop for window discovery.
- The background executable does not initialize GPUI.
- UI is a separate process and can be closed independently.
- Overlay windows should only exist during an active drag operation.
- Resource targets must be measured on Windows 10; no unmeasured RAM/CPU figures are claimed.

## License

MIT. GPUI is licensed separately under Apache-2.0.
