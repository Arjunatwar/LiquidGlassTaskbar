# Liquid Glass Taskbar Studio

A lightweight, pure-native Windows 11 taskbar customizer written in Rust (`Win32` + `GDI+` + `DWM`). Transform the Windows taskbar between **Mac Style**, **Android Style**, **Windows Glass**, **Native Glass**, and **Stock Windows** with one click.

## Highlights

- **1-Click Style Switching**:
  - **Mac Style**: Floating centered Liquid Glass dock with smooth neighbor-push wave hover magnification, elastic click bounce, **Mac Genie / Scale Minimize & Maximize window animations**, Launchpad app drawer, custom **Mac Control Center** popup (live Display Brightness on supported displays, Volume & Dock Magnification sliders, inline **Wi-Fi** & **Bluetooth** sub-panels, Media Playback controls, HQ Glass toggle, Focus, Capture, Display, Lock PC), active running dots, and Recycle Bin.
  - **Android Style**: Tablet/Desktop-inspired floating glass bar with 9-dot App Drawer, Home / Overview navigation controls (clean two-button navigation), squircle app tiles, active pill underlines, separate Favorites and Recent Running Apps, and custom **Android Quick Settings Shade** (live Material You Brightness & Volume capsule sliders, inline Wi-Fi & Bluetooth device controls, Media controls, HQ Glass toggle, Dock Size selector, and battery/time header).
  - **Windows Glass**: Full-width floating Liquid Glass taskbar with Windows 11 logo, Search (`Win+S`), Task View (`Win+Tab`), centered apps, and system tray pill.
  - **Native Glass**: Applies translucent acrylic glass styling directly to the native Windows `Shell_TrayWnd` (`TaskbarAl` centered or left).
  - **Stock Windows**: Instantly restores the stock Windows taskbar.
- **Fixed-Height Window Non-Overlap (`Reserve Screen Space`) & Smart Auto-Hide**:
  - Reserves a **fixed** desktop taskbar work-area height above the floating dock (never resizing maximized windows repeatedly on focus/hover switches), or enable **Smart Auto-Hide Dock** to slide the dock offscreen until your cursor touches the bottom edge.
- **High-Quality Liquid Glass Shader (`Standard` / `High Quality`)**:
  - **High Quality** uses a cached analytical SDF refractive shader with silky Gaussian ambient shadows, curved meniscus specular dome light, Schlick Fresnel bevels, prismatic edge chromatic dispersion, optical groove depth, and sub-LSB gradient dithering — paired with hardware DWM acrylic blur.
  - **0ms Fast-Path**: Static glass surfaces are cached in memory (`0%` idle GPU usage); animations run event-driven and sleep automatically when settled.
- **Ultra-Low GPU & CPU**:
  - Zero Chromium/WebView2 processes (~853 KB standalone native executable).
  - Mouse-wheel over the tray status pill adjusts system volume directly; silent `--autostart` keeps the Studio hidden in the tray on Windows sign-in.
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
- `--autostart` (or `--background` / `--silent` / `--minimized`) — Start silently into the customized taskbar with Studio minimized to the system tray (used automatically by Windows Startup).
- `--rollback` (or `--restore`) — Roll back Windows taskbar visibility, DWM accent, `TaskbarAl`, work area, and startup state to your original snapshot and exit.
- `--test-render` — Run non-destructive diagnostics and render timing checks.
- `--preview <dir>` — Export non-destructive BMP UI previews for visual inspection.

## Controls

- **Left-click app icon**: Launch, focus, cycle multi-window apps, or Mac Genie/Scale minimize & restore.
- **Middle-click / Shift+Click app icon**: Open a new instance.
- **Scroll wheel over Status Pill**: Adjust master volume smoothly.
- **Shift+Click Launcher**: Open the native Windows Start Menu.
- **Right-click app icon**: Focus, Minimize / Maximize (with Mac animation), New Window, Pin / Unpin from Dock, or Close Window(s).
- **Right-click dock or tray icon**: Quick-switch styles, toggle High Quality Liquid Glass, open Liquid Glass Studio, undo/rollback, or Exit & Restore.
