# Liquid Glass Taskbar Studio

A lightweight, pure-native Windows 11 taskbar customizer written in Rust (`Win32` + `GDI+` + `DWM`). Transform the Windows taskbar between **Mac Style**, **Android Style**, **Windows Glass**, **Native Glass**, and **Stock Windows** with one click.

## Highlights

- **1-Click Style Switching**:
  - **Mac Style**: Floating centered Liquid Glass dock with smooth neighbor-push wave hover magnification, elastic click bounce, native Windows minimize/restore, Launchpad app drawer (supports dragging apps straight onto the Dock to pin), custom **Mac Control Center** popup (animated Wi-Fi & Bluetooth toggles + direct orb controls, live Display Brightness, Volume & Dock Magnification sliders, inline **Wi-Fi** & **Bluetooth** sub-panels, Media Playback controls, **Liquid Glass Controller**, HQ Glass toggle, Focus/Alerts Notification Panel shortcut, Capture, Display, Lock PC), interactive Notification Bell badge, active running dots, and Recycle Bin.
  - **Android Style**: Tablet/Desktop-inspired floating glass bar with 9-dot App Drawer, Home / Overview navigation controls (clean two-button navigation), squircle app tiles, active pill underlines, separate Favorites and Recent Running Apps, and custom **Android Quick Settings Shade** (live Material You Brightness & Volume capsule sliders, animated Wi-Fi & Bluetooth radio toggles & sub-panels, Media controls, **Liquid Glass Controller**, HQ Glass toggle, Alerts notification shade button, Dock Size selector, and battery/time header).
  - **Windows Glass**: Full-width floating Liquid Glass taskbar with Windows 11 logo, Search (`Win+S`), Task View (`Win+Tab`), centered apps, and system tray pill.
  - **Native Glass**: Applies translucent acrylic glass styling directly to the native Windows `Shell_TrayWnd` (`TaskbarAl` centered or left).
  - **Stock Windows**: Instantly restores the stock Windows taskbar.
- **Fixed-Height Window Non-Overlap (`Reserve Screen Space`) & Smart Auto-Hide**:
  - Reserves a **fixed** desktop taskbar work-area height above the floating dock (never resizing maximized windows repeatedly on focus/hover switches), or enable **Smart Auto-Hide Dock** to slide the dock offscreen until your cursor touches the bottom edge.
- **Live Window Hover Preview Replicas & Multi-Window Chooser**:
  - Hovering any open app on the Dock displays frosted **Liquid Glass live miniature window replicas** (`DwmRegisterThumbnail` 60fps hardware compositor + `PrintWindow` fallback) directly above the Dock icon — so when multiple File Explorer or browser windows are open, you can visually pick any window, close individual windows with `×`, or click a replica card to restore & **maximize** it immediately.
- **Hidden Background Apps Tray (`^` Chevron Overflow Flyout)**:
  - Click the **up-chevron (`^`)** on the left side of the Status Pill (available in **Mac**, **Android**, and **Windows Glass** styles) — or select *Hidden Background Apps (`^`)* from the Dock/Tray context menu — to open a custom Liquid Glass overflow grid of running background/tray applications (discovered dynamically from `NotifyIconSettings` + live process snapshots).
  - Hover any tray icon for its name, left-click to open/focus it (or Shift+Click `^` / click **Win11 Tray** to summon Windows 11's native overflow menu), right-click for *Open*, *Open File Location*, *Close Background Window*, and *Refresh List*, or click **Settings** to jump straight to Windows Taskbar corner overflow settings.
- **Custom Liquid Glass Notification Panel**:
  - Open from the Dock's **Status Pill Bell** icon (with unread badge dot & Focus/DND amber indicator), Shift-clicking the Status Pill, Control Center's **Alerts** tile, or the Tray/Dock context menus (*Notification Center...*).
  - Displays live Windows notifications via WinRT `UserNotificationListener` plus local Dock/connectivity alerts with staggered card entrance animations, smooth Focus (Do Not Disturb) animated pill toggle, swipe-out Dismiss animations, Sync, Clear All, and direct handoff to Windows Action Center.
- **Drag-and-Add to Dock & Reorder**:
  - Drag `.exe` apps, desktop `.lnk` shortcuts, or folders from Windows Explorer onto the Dock (via native COM `IDropTarget` + `WM_DROPFILES` fallback) — or drag any app tile straight out of Launchpad / App Drawer — to open an animated glowing `+ Pin` insertion slot at the exact drop position.
  - Drag pinned icons horizontally along the Dock to reorder pins smoothly.
- **Interactive Liquid Glass Controller & Low-GPU See-Through Glass**:
  - Live floating **Liquid Glass Controller** (via Control Center's Glass card, Studio, or Dock/Tray right-click -> *Liquid Glass Controller...*) with real-time sliders for **See-Through Liquid Glass** (`30%–95%`), **Edge Shine & Specular Rim** (`0%–100%`), Material presets (`Crystal`, `Frosted`, `Obsidian`, `Aurora`), **Optical Shader** (`Standard` / `High Quality`), and **GPU Backdrop Composition** (`Acrylic`, `Light Blur`, `0% Pure Clear`).
  - Uses crystal-clear low-alpha **High Quality** analytical SDF refraction (Gaussian ambient shadows, curved meniscus specular dome light, Schlick Fresnel bevels, prismatic edge dispersion, and sub-LSB dithering) paired with lightweight hardware Windows DWM composition — `0%` GPU idle when animations settle.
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

- **Hover open Dock app icon**: Shows live miniature **Window Preview Replicas** (side-by-side cards when multiple windows such as File Explorers are open); click any card to restore & maximize it, or click `×` to close it.
- **Left-click app icon / Drag pinned icon**: Launch, focus, open the multi-window preview chooser, minimize single windows, or drag pinned icons horizontally to reorder the Dock.
- **Drag files, shortcuts, folders, or Drawer apps onto Dock**: Highlights an animated insertion gap (`+ Pin`) and pins the item right at the drop slot.
- **Click Status Pill / `^` Chevron / Bell icon**: Click the Status Pill clock/icons for Control Center, click the **`^` chevron** on the Status Pill (or Shift+Click `^` for native Windows overflow) to inspect & launch **Hidden Background Apps**, or click the Bell icon (or Shift+Click the Status Pill) to open the custom **Liquid Glass Notification Center**.
- **Middle-click / Shift+Click app icon**: Open a new instance.
- **Scroll wheel over Status Pill**: Adjust master volume smoothly.
- **Shift+Click Launcher**: Open the native Windows Start Menu.
- **Right-click app icon**: Focus, Minimize, Maximize / Restore, New Window, Pin / Unpin from Dock, or Close Window(s).
- **Right-click dock or tray icon**: Quick-switch styles, toggle High Quality Liquid Glass, open **Liquid Glass Controller...**, open **Notification Center...**, open Liquid Glass Studio, undo/rollback, or Exit & Restore.
