# Liquid Glass Taskbar Studio

A lightweight, pure-native Windows 11 taskbar customizer written in Rust (`Win32` + `GDI+` + `DWM`). Transform the Windows taskbar between **Mac Style**, **Android Style**, **Windows Glass**, **Native Glass**, and **Stock Windows** with one click.

## Highlights

- **1-Click Style Switching**:
  - **Mac Style**: Floating centered Liquid Glass dock with Gaussian hover magnification, elastic click bounce, gliding spotlight, Launchpad app drawer, custom **Mac Control Center** popup (live Display Brightness on supported displays, Volume & Dock Magnification sliders, inline **Wi-Fi** & **Bluetooth** sub-panels, Focus, Capture, Display, Lock PC), active running dots, and Recycle Bin.
  - **Android Style**: Tablet/Desktop-inspired floating glass bar with 9-dot App Drawer, Home / Overview navigation controls (clean two-button navigation), squircle app tiles, active pill underlines, separate Favorites and Recent Running Apps, and custom **Android Quick Settings Shade** (live Material You Brightness & Volume capsule sliders, inline Wi-Fi & Bluetooth device controls, Dock Size selector, and battery/time header).
  - **Windows Glass**: Full-width floating Liquid Glass taskbar with Windows 11 logo, Search (`Win+S`), Task View (`Win+Tab`), centered apps, and system tray pill.
  - **Native Glass**: Applies translucent acrylic glass styling directly to the native Windows `Shell_TrayWnd` (`TaskbarAl` centered or left).
  - **Stock Windows**: Instantly restores the stock Windows taskbar.
- **No Window Overlap (`Reserve Screen Space`)**:
  - Dynamically reserves desktop work area (`SPI_SETWORKAREA`) above floating docks and fits overlapping windows cleanly above the dock bar while keeping fullscreen games/video untouched.
- **Liquid Glass Finish**: Hardware DWM backdrop blur paired with a cached anti-aliased specular top sheen, inner depth groove, multi-stop Fresnel rim highlights, and soft ambient shadow.
- **Ultra-Low GPU & CPU**:
  - Zero Chromium/WebView2 processes (~680 KB native executable).
  - Static glass background & shadow buffer cached in memory; idle frames render at **0 FPS** (`0%` GPU compute).
  - Event-driven spring hover animations stop their 60 Hz timer automatically once settled.
  - Automatic fullscreen detection hides the dock during fullscreen games and videos.
- **Undo & Full Rollback**:
  - **Undo Change**: In-session configuration history stack lets you step backward through style, material, size, and pin edits.
  - **Rollback to Stock**: Captures an initial snapshot of your Windows registry (`TaskbarAl`, startup key, and original desktop work area) on first run (`%APPDATA%\LiquidGlassTaskbar\rollback_snapshot.json`) and cleanly restores your original Windows taskbar visibility, DWM state, alignment, work area, and startup entry via the Studio window (opened from the Dock or Tray right-click menu), Tray/Dock context menus, or `--rollback`.

## Building & Running

```powershell
cargo build --offline --release
.\target\release\liquid-glass-taskbar.exe
```

### CLI Options

- `--style mac|android|windows|native|stock` — Start directly in a chosen style.
- `--rollback` (or `--restore`) — Roll back Windows taskbar visibility, DWM accent, `TaskbarAl`, and startup state to your original snapshot and exit.
- `--test-render` — Run non-destructive diagnostics and render timing checks (best with `cargo run -- --test-render`).
- `--preview <dir>` — Export non-destructive BMP UI previews for visual inspection.

## Controls

- **Left-click app icon**: Launch, focus, cycle multi-window apps, or minimize if already active.
- **Middle-click / Shift+Click app icon**: Open a new instance.
- **Shift+Click Launcher**: Open the native Windows Start Menu.
- **Right-click app icon**: Focus, New Window, Pin / Unpin from Dock, or Close Window(s).
- **Right-click dock or tray icon**: Quick-switch styles, open Liquid Glass Studio, undo/rollback, or Exit & Restore.
