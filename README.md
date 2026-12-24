# Zentra

Zentra is a lightweight, native Windows window-zoning utility written in Rust.

## Goals

- Native Win32 implementation; no Electron, Chromium, WebView2 or embedded browser.
- Event-driven window management instead of continuous polling.
- Custom layouts and fast window snapping.
- Multi-monitor and DPI-aware behavior.
- Small release binary and low idle resource usage.

## Current status

**Foundation / early development.** This repository establishes the project structure,
configuration model, geometry engine and Windows platform boundary. It is not yet a
complete FancyZones replacement.

## Build

On Windows with the Rust MSVC toolchain:

```powershell
rustup default stable-x86_64-pc-windows-msvc
cargo build
cargo run
```

For an optimized build:

```powershell
cargo build --release
```

The Windows-specific implementation is behind `cfg(windows)`. A non-Windows build
only reports that Zentra currently targets Windows.

## Initial milestone

1. Define and validate layouts.
2. Enumerate top-level windows and monitors.
3. Implement native snapping with `SetWindowPos`.
4. Add drag-to-zone overlays.
5. Add a native layout editor and tray integration.

## Configuration

Zentra stores user configuration in a TOML file. The initial schema is documented
in `config.example.toml`.

## Performance policy

- No permanent polling loop.
- No browser runtime or embedded web UI.
- Create overlays only while a layout interaction is active.
- Keep layout calculations independent of Win32 calls.
- Measure idle CPU/RAM on real Windows 10 systems before making performance claims.

## License

MIT. See `LICENSE`.