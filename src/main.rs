#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod bg_tray;
mod config;
mod control_panel;
mod dock;
mod drawer;
mod glass;
mod notifications;
mod preview;
mod studio;
mod system_hw;
mod win32;

use apps::{
    activate_background_tray_app, activate_hwnd, default_pinned_apps,
    discover_background_tray_apps, discover_installed_apps, enumerate_live_windows, launch_app,
    maximize_and_activate_hwnd, open_native_windows_tray_overflow, primary_monitor_rects,
    resolve_dropped_path, IconCache, InstalledApp, SystemStatus,
};
use bg_tray::{BackgroundTrayPopup, TrayPopupAction, BG_TRAY_FWD_BASE, WM_APP_BG_TRAY_CLOSED};
use config::{
    AppConfig, GlassBlurMode, GlassMaterial, GlassQuality, PinnedApp, SystemSnapshot, TaskbarStyle,
};
use control_panel::{ControlAction, ControlPage, ControlPanel, CP_FWD_BASE};
use dock::{
    peek_ole_drag_preview, take_pending_dock_drops, DockController, DOCK_FWD_BASE,
    WM_APP_DOCK_APP_CLICK, WM_APP_DOCK_DROP_PIN, WM_APP_DOCK_OLE_DRAG_OVER,
    WM_APP_DOCK_REORDER, WM_APP_EXIT_APP, WM_APP_FULL_ROLLBACK,
    WM_APP_OPEN_GLASS_CONTROLLER, WM_APP_OPEN_STUDIO, WM_APP_SET_STYLE_ID,
    WM_APP_TOGGLE_CONTROL_PANEL, WM_APP_TOGGLE_DRAWER, WM_APP_TOGGLE_GLASS_QUALITY,
    WM_APP_TOGGLE_BG_TRAY, WM_APP_TOGGLE_NOTIFICATIONS, WM_APP_UNDO_CHANGE,
    WM_APP_VOLUME_DELTA,
};
use drawer::{AppDrawer, DrawerMouseEvent, DRAWER_FWD_BASE, WM_APP_DRAWER_PIN_CHANGED};
use glass::LayeredSurface;
use notifications::{NotifAction, NotifCategory, NotificationPanel, NOTIF_FWD_BASE, WM_APP_NOTIFS_READY};
use preview::{
    PreviewAction, WindowPreviewStrip, PREVIEW_FWD_BASE, TIMER_PREVIEW_ANIM, TIMER_PREVIEW_TRACK,
};
use std::sync::atomic::{AtomicIsize, Ordering};
use studio::{
    StudioAction, StudioWindow, WM_APP_SHOW_STUDIO_IPC, WM_APP_STUDIO_CLICK, WM_APP_TRAY,
};
use system_hw::WM_APP_HW_REFRESH;
use win32::*;

const TIMER_DEBOUNCE_REFRESH: usize = 10;
const TIMER_STATUS_SYNC: usize = 11;
const TIMER_AUTO_HIDE_EDGE: usize = 12;
const WM_APP_WINEVENT_DIRTY: u32 = WM_APP + 40;

static CTRL_HWND_RAW: AtomicIsize = AtomicIsize::new(0);

struct AppState {
    cfg: AppConfig,
    snapshot: SystemSnapshot,
    history: Vec<AppConfig>,
    icons: IconCache,
    installed: Vec<InstalledApp>,
    dock: Box<DockController>,
    drawer: Box<AppDrawer>,
    control_panel: Box<ControlPanel>,
    notif_panel: Box<NotificationPanel>,
    preview: Box<WindowPreviewStrip>,
    bg_tray: Box<BackgroundTrayPopup>,
    studio: Box<StudioWindow>,
    pending_refresh: bool,
}

unsafe extern "system" fn console_ctrl_handler(_ctrl_type: u32) -> BOOL {
    restore_stock_taskbar();
    FALSE
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    // Only care about top-level window events (OBJID_WINDOW = 0, CHILDID_SELF = 0)
    if id_object != 0 || id_child != 0 || hwnd.is_null() {
        return;
    }
    if event == EVENT_OBJECT_SHOW {
        let mut cls = [0u16; 32];
        let len = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
        if len > 0 {
            let name = from_wide_slice(&cls[..len as usize]);
            if name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd" {
                enforce_native_taskbar_hidden_if_needed();
                return;
            }
        }
    }
    let ctrl = CTRL_HWND_RAW.load(Ordering::Relaxed) as HWND;
    if !ctrl.is_null() {
        PostMessageW(ctrl, WM_APP_WINEVENT_DIRTY, event as usize, hwnd as isize);
    }
}

fn run_self_test() -> i32 {
    enable_dpi_awareness();
    let _gdip = GdiPlusGuard::init();
    unsafe {
        CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
    }

    let t0 = unsafe { GetTickCount64() };
    let (mon, work) = primary_monitor_rects();
    let installed = discover_installed_apps();
    let pinned = default_pinned_apps(&installed);
    let live = enumerate_live_windows();
    let mut icons = IconCache::new();
    let entries = apps::build_dock_entries(&pinned, &live, &mut icons);
    let status = SystemStatus::query();

    // Benchmark offscreen Liquid Glass cached pill render (Standard + High Quality)
    let mut surf = LayeredSurface::new();
    let pill = RectF {
        X: 16.0,
        Y: 36.0,
        Width: 680.0,
        Height: 62.0,
    };
    let mut cfg = AppConfig::default();
    cfg.glass_quality = GlassQuality::Standard;
    surf.render_with_cached_pill_q(
        712,
        112,
        pill,
        24.0,
        cfg.material,
        cfg.glass_quality,
        cfg.style,
        1.25,
        None,
        |gfx| unsafe {
            for (i, e) in entries.iter().take(6).enumerate() {
                let x = 32.0 + i as f32 * 56.0;
                glass::draw_app_icon(gfx, e.icon.as_deref(), &e.name, x, 46.0, 42.0, None);
            }
        },
    );
    let t1 = unsafe { GetTickCount64() };
    // High Quality Liquid Glass build + second frame cached fast-path
    surf.render_with_cached_pill_q(
        712,
        112,
        pill,
        24.0,
        cfg.material,
        GlassQuality::High,
        cfg.style,
        1.25,
        None,
        |_| {},
    );
    let thq = unsafe { GetTickCount64() };
    surf.render_with_cached_pill_q(
        712,
        112,
        pill,
        24.0,
        cfg.material,
        GlassQuality::High,
        cfg.style,
        1.25,
        None,
        |_| {},
    );
    let t2 = unsafe { GetTickCount64() };

    let mut cfg_rt = AppConfig::default();
    cfg_rt.style = TaskbarStyle::Android;
    cfg_rt.glass_quality = GlassQuality::High;
    cfg_rt.glass_blur_mode = GlassBlurMode::Acrylic;
    cfg_rt.glass_see_through = 0.85;
    cfg_rt.glass_rim_glow = 0.90;
    let json = serde_json::to_string(&cfg_rt).unwrap_or_default();
    let parsed: Result<AppConfig, _> = serde_json::from_str(&json);
    let snap = SystemSnapshot {
        original_taskbar_al: Some(1),
        original_autostart: false,
        original_work_area: Some([0, 0, 1920, 1020]),
    };
    let snap_rt: Result<SystemSnapshot, _> =
        serde_json::from_str(&serde_json::to_string(&snap).unwrap_or_default());
    let winfo = system_hw::query_wifi_status();
    let binfo = system_hw::query_bluetooth_status();

    println!("Monitor: {:?}, Work: {:?}", (mon.right - mon.left, mon.bottom - mon.top), (work.right - work.left, work.bottom - work.top));
    println!("Installed apps discovered: {}", installed.len());
    println!("Default pinned count: {}", pinned.len());
    println!("Live top-level windows: {}", live.len());
    println!("Dock entries built: {}", entries.len());
    println!(
        "System status: time={}, date={}, bat={:?}, vol={}%, bri={:?}, wifi={}({}%), bt={:?}, online={}",
        status.time_str,
        status.date_str,
        status.battery_pct,
        status.volume_pct,
        status.brightness_pct,
        status.wifi_ssid,
        status.wifi_signal,
        status.bt_connected_name,
        status.online
    );
    println!(
        "HW details: wifi_present={} radio_on={} nets={}, bt_present={} radio_on={} devs={}",
        winfo.present,
        winfo.radio_on,
        winfo.networks.len(),
        binfo.present,
        binfo.radio_on,
        binfo.devices.len()
    );
    let thumb_struct_bytes = std::mem::size_of::<DWM_THUMBNAIL_PROPERTIES>();
    println!(
        "Render timings: std={}ms, hq_build={}ms, cached_fastpath={}ms, config_roundtrip={}, thumb_struct_bytes={}",
        t1.saturating_sub(t0),
        thq.saturating_sub(t1),
        t2.saturating_sub(thq),
        parsed.is_ok(),
        thumb_struct_bytes
    );

    system_hw::shutdown_hardware_com();
    unsafe { CoUninitialize() };
    if installed.is_empty()
        || entries.is_empty()
        || parsed.is_err()
        || snap_rt.is_err()
        || thumb_struct_bytes != 45
    {
        1
    } else {
        0
    }
}

fn run_preview_export(out_dir: &str) -> i32 {
    enable_dpi_awareness();
    let _gdip = GdiPlusGuard::init();
    unsafe {
        CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
    }
    let _ = std::fs::create_dir_all(out_dir);
    let installed = discover_installed_apps();
    let mut cfg = AppConfig::default();
    cfg.pinned_apps = default_pinned_apps(&installed);
    let mut icons = IconCache::new();

    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let mut dock = DockController::new(hinstance, std::ptr::null_mut());
    let mut drawer = AppDrawer::new(hinstance, std::ptr::null_mut());
    drawer.set_catalog(installed);
    let mut cp = ControlPanel::new(hinstance, std::ptr::null_mut());
    let mut notif = NotificationPanel::new(hinstance, std::ptr::null_mut());
    let mut win_preview = WindowPreviewStrip::new(hinstance, std::ptr::null_mut());
    let mut bg_tray = BackgroundTrayPopup::new(hinstance, std::ptr::null_mut());
    let mut studio = StudioWindow::new(hinstance, std::ptr::null_mut(), cfg.clone(), false);

    cfg.style = TaskbarStyle::Mac;
    dock.set_notif_badge(notif.unread_count(), notif.is_dnd(), &cfg);
    dock.render_preview_bmp(&cfg, &mut icons, Some(3), &format!("{}\\preview_mac.bmp", out_dir));
    cp.render_preview_bmp(&cfg, &format!("{}\\preview_cp_mac.bmp", out_dir));
    cp.render_preview_bmp_page(&cfg, ControlPage::LiquidGlass, &format!("{}\\preview_cp_glass.bmp", out_dir));
    cp.render_preview_bmp_page(&cfg, ControlPage::Wifi, &format!("{}\\preview_cp_wifi.bmp", out_dir));
    cp.render_preview_bmp_page(&cfg, ControlPage::Bluetooth, &format!("{}\\preview_cp_bt.bmp", out_dir));
    notif.render_preview_bmp(&cfg, &format!("{}\\preview_notif.bmp", out_dir));
    if let Some(first_entry) = dock.entries().first() {
        win_preview.render_preview_bmp(first_entry, &cfg, &format!("{}\\preview_win_cards.bmp", out_dir));
    }
    let sample_bg_apps = discover_background_tray_apps(&mut icons, &enumerate_live_windows());
    bg_tray.render_preview_bmp(
        sample_bg_apps,
        &cfg,
        &format!("{}\\preview_bg_tray.bmp", out_dir),
    );

    cfg.style = TaskbarStyle::Android;
    dock.render_preview_bmp(
        &cfg,
        &mut icons,
        Some(4),
        &format!("{}\\preview_android.bmp", out_dir),
    );
    cp.render_preview_bmp(&cfg, &format!("{}\\preview_cp_android.bmp", out_dir));

    cfg.style = TaskbarStyle::WindowsGlass;
    dock.render_preview_bmp(
        &cfg,
        &mut icons,
        Some(3),
        &format!("{}\\preview_windows.bmp", out_dir),
    );

    cfg.style = TaskbarStyle::Mac;
    drawer.render_preview_bmp(&cfg, &mut icons, &format!("{}\\preview_drawer.bmp", out_dir));
    studio.render_preview_bmp(&cfg, &format!("{}\\preview_studio.bmp", out_dir));

    system_hw::shutdown_hardware_com();
    unsafe { CoUninitialize() };
    println!("Previews written to {}", out_dir);
    0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--restore" || a == "--rollback") {
        let snap = SystemSnapshot::load_or_default();
        snap.rollback_system();
        let mut cfg = AppConfig::load();
        cfg.style = TaskbarStyle::Stock;
        cfg.save();
        return;
    }
    if args.iter().any(|a| a == "--test-render") {
        std::process::exit(run_self_test());
    }
    if let Some(pos) = args.iter().position(|a| a == "--preview") {
        let dir = args
            .get(pos + 1)
            .map(|s| s.as_str())
            .unwrap_or("preview_out");
        std::process::exit(run_preview_export(dir));
    }

    enable_dpi_awareness();
    let _gdip = GdiPlusGuard::init();
    let _safety = TaskbarSafetyGuard;

    std::panic::set_hook(Box::new(|_| {
        restore_stock_taskbar();
    }));

    unsafe {
        SetConsoleCtrlHandler(Some(console_ctrl_handler), TRUE);
        let ole_hr = OleInitialize(std::ptr::null_mut());
        let ole_ok = ole_hr == 0 || ole_hr == 1;

        let is_autostart = args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--autostart" | "--background" | "--silent" | "--minimized"
            )
        });
        ensure_autostart_flag_migrated();

        let mutex_name = to_wide("Local\\LiquidGlassTaskbar_SingleInstance_v1");
        let hmutex = CreateMutexW(std::ptr::null_mut(), TRUE, mutex_name.as_ptr());
        if GetLastError() == 183 {
            // ERROR_ALREADY_EXISTS: wake up existing studio window unless launched silently at startup
            if !is_autostart {
                let cls = to_wide("LGStudioWindow");
                let existing = FindWindowW(cls.as_ptr(), std::ptr::null());
                if !existing.is_null() {
                    PostMessageW(existing, WM_APP_SHOW_STUDIO_IPC, 0, 0);
                }
            }
            if !hmutex.is_null() {
                CloseHandle(hmutex);
            }
            if ole_ok {
                OleUninitialize();
            }
            return;
        }

        let hinstance = GetModuleHandleW(std::ptr::null());
        let ctrl_cls = to_wide("LGControllerWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(ctrl_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: ctrl_cls.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let ctrl_hwnd = CreateWindowExW(
            0,
            ctrl_cls.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            (-3isize) as HWND, // HWND_MESSAGE
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null_mut(),
        );
        CTRL_HWND_RAW.store(ctrl_hwnd as isize, Ordering::SeqCst);

        let snapshot = SystemSnapshot::capture_if_missing();
        let mut cfg = AppConfig::load();
        // Allow optional CLI --style override for quick launching
        if let Some(pos) = args.iter().position(|a| a == "--style") {
            if let Some(val) = args.get(pos + 1) {
                cfg.style = match val.to_lowercase().as_str() {
                    "mac" => TaskbarStyle::Mac,
                    "android" => TaskbarStyle::Android,
                    "windows" | "win" => TaskbarStyle::WindowsGlass,
                    "native" => TaskbarStyle::NativeGlass,
                    "stock" | "default" => TaskbarStyle::Stock,
                    _ => cfg.style,
                };
                cfg.save();
            }
        }

        let installed = discover_installed_apps();
        if cfg.pinned_apps.is_empty() {
            cfg.pinned_apps = default_pinned_apps(&installed);
            cfg.save();
        }

        let icons = IconCache::new();
        let dock = DockController::new(hinstance, ctrl_hwnd);
        let mut drawer = AppDrawer::new(hinstance, ctrl_hwnd);
        drawer.set_catalog(installed.clone());
        let control_panel = ControlPanel::new(hinstance, ctrl_hwnd);
        let notif_panel = NotificationPanel::new(hinstance, ctrl_hwnd);
        let preview = WindowPreviewStrip::new(hinstance, ctrl_hwnd);
        let bg_tray = BackgroundTrayPopup::new(hinstance, ctrl_hwnd);
        let show_studio_on_start = !is_autostart || args.iter().any(|a| a == "--studio");
        let studio = StudioWindow::new(hinstance, ctrl_hwnd, cfg.clone(), show_studio_on_start);

        let mut state = Box::new(AppState {
            cfg,
            snapshot,
            history: Vec::new(),
            icons,
            installed,
            dock,
            drawer,
            control_panel,
            notif_panel,
            preview,
            bg_tray,
            studio,
            pending_refresh: false,
        });

        SetWindowLongPtrW(
            ctrl_hwnd,
            GWLP_USERDATA,
            &mut *state as *mut AppState as isize,
        );

        let state_ref = &mut *state;
        state_ref
            .dock
            .set_notif_badge(state_ref.notif_panel.unread_count(), state_ref.notif_panel.is_dnd(), &state_ref.cfg);
        state_ref
            .dock
            .apply_style_and_refresh(&state_ref.cfg, &mut state_ref.icons);
        apps::refresh_hw_summary_async(ctrl_hwnd);
        notifications::refresh_windows_toasts_async(ctrl_hwnd);

        let hook_fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            std::ptr::null_mut(),
            win_event_proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_min = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            std::ptr::null_mut(),
            win_event_proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_obj = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_HIDE,
            std::ptr::null_mut(),
            win_event_proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        SetTimer(ctrl_hwnd, TIMER_STATUS_SYNC, 4000, std::ptr::null());
        if state_ref.cfg.auto_hide_always {
            SetTimer(ctrl_hwnd, TIMER_AUTO_HIDE_EDGE, 140, std::ptr::null());
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        KillTimer(ctrl_hwnd, TIMER_STATUS_SYNC);
        KillTimer(ctrl_hwnd, TIMER_AUTO_HIDE_EDGE);
        if !hook_fg.is_null() {
            UnhookWinEvent(hook_fg);
        }
        if !hook_min.is_null() {
            UnhookWinEvent(hook_min);
        }
        if !hook_obj.is_null() {
            UnhookWinEvent(hook_obj);
        }
        restore_stock_taskbar();
        if !hmutex.is_null() {
            CloseHandle(hmutex);
        }
        system_hw::shutdown_hardware_com();
        if ole_ok {
            OleUninitialize();
        }
    }
}

unsafe extern "system" fn ctrl_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_APP_WINEVENT_DIRTY => {
            let ev = wparam as u32;
            let thwnd = lparam as HWND;
            if !thwnd.is_null() && ev == EVENT_SYSTEM_MINIMIZEEND {
                st.dock.trigger_bounce_for_hwnd(thwnd, &st.cfg);
            }
            if st.cfg.style.is_custom_dock()
                && st.cfg.avoid_window_overlap
                && !st.cfg.auto_hide_always
                && !thwnd.is_null()
                && (ev == EVENT_OBJECT_SHOW || ev == EVENT_SYSTEM_MINIMIZEEND)
            {
                let own = [
                    st.dock.surface_hwnd,
                    st.dock.backdrop_hwnd,
                    st.drawer.surface_hwnd,
                    st.drawer.backdrop_hwnd,
                    st.control_panel.surface_hwnd,
                    st.control_panel.backdrop_hwnd,
                    st.notif_panel.surface_hwnd,
                    st.notif_panel.backdrop_hwnd,
                    st.preview.surface_hwnd,
                    st.preview.backdrop_hwnd,
                    st.preview.thumb_hwnd,
                    st.bg_tray.surface_hwnd,
                    st.bg_tray.backdrop_hwnd,
                    st.studio.hwnd,
                ];
                system_hw::fit_newly_shown_window(thwnd, &own);
            }
            if !st.pending_refresh {
                st.pending_refresh = true;
                SetTimer(hwnd, TIMER_DEBOUNCE_REFRESH, 65, std::ptr::null());
            }
            0
        }
        WM_APP_HW_REFRESH => {
            st.control_panel.reload_hardware_and_redraw(&st.cfg);
            st.dock.refresh_status_if_changed(&st.cfg);
            0
        }
        WM_TIMER => {
            if wparam == TIMER_DEBOUNCE_REFRESH {
                KillTimer(hwnd, TIMER_DEBOUNCE_REFRESH);
                st.pending_refresh = false;
                st.dock
                    .refresh_windows_and_redraw(&st.cfg, &mut st.icons, false);
                if st.preview.is_visible() {
                    if let Some(pid) = st.preview.current_app_id().map(|s| s.to_string()) {
                        let matched = st
                            .dock
                            .entries()
                            .iter()
                            .enumerate()
                            .find(|(_, e)| e.id == pid)
                            .map(|(i, e)| (i, e.clone()));
                        if let Some((eidx, entry)) = matched {
                            if !entry.windows.is_empty() {
                                if let Some((ax, _)) = st.dock.app_anchor_for_idx(eidx) {
                                    st.preview.show_for_entry(
                                        &entry,
                                        ax,
                                        st.dock.dock_pill_top_screen_y(),
                                        st.dock.monitor_rect(),
                                        &st.cfg,
                                    );
                                }
                            } else {
                                st.preview.hide();
                            }
                        } else {
                            st.preview.hide();
                        }
                    }
                }
            } else if wparam == TIMER_STATUS_SYNC {
                st.dock.check_fullscreen_state(&st.cfg);
                st.dock.refresh_status_if_changed(&st.cfg);
                apps::refresh_hw_summary_async(hwnd);
            } else if wparam == TIMER_AUTO_HIDE_EDGE {
                let popup_open = st.control_panel.is_visible()
                    || st.notif_panel.is_visible()
                    || st.bg_tray.is_visible()
                    || st.preview.is_visible();
                st.dock.poll_auto_hide_edge(&st.cfg, popup_open);
            }
            0
        }
        WM_APP_DOCK_APP_CLICK => {
            let eidx = wparam;
            let mode = lparam;
            if let Some(entry) = st.dock.entries().get(eidx).cloned() {
                if entry.windows.is_empty() {
                    launch_app(&entry.target, entry.is_aumid);
                } else if mode == 1 {
                    if let Some(w) = entry
                        .windows
                        .iter()
                        .find(|w| IsIconic(w.hwnd) == 0)
                        .or_else(|| entry.windows.first())
                    {
                        ShowWindow(w.hwnd, SW_MINIMIZE);
                    }
                } else if mode == 2 {
                    if let Some(w) = entry
                        .windows
                        .iter()
                        .find(|w| w.is_foreground)
                        .or_else(|| entry.windows.first())
                    {
                        if IsIconic(w.hwnd) != 0 {
                            ShowWindow(w.hwnd, SW_RESTORE);
                        }
                        let cmd = if IsZoomed(w.hwnd) != 0 {
                            SW_RESTORE
                        } else {
                            SW_SHOWMAXIMIZED
                        };
                        ShowWindow(w.hwnd, cmd);
                        activate_hwnd(w.hwnd);
                    }
                } else if entry.windows.len() == 1 {
                    let w = &entry.windows[0];
                    if w.is_foreground && IsIconic(w.hwnd) == 0 {
                        ShowWindow(w.hwnd, SW_MINIMIZE);
                        st.preview.hide();
                    } else {
                        st.preview.hide();
                        activate_hwnd(w.hwnd);
                    }
                } else {
                    // Multiple windows open: show the Liquid Glass Live Preview Strip chooser above the Dock icon
                    if let Some((ax, _)) = st.dock.app_anchor_for_idx(eidx) {
                        st.drawer.hide();
                        st.control_panel.hide();
                        st.notif_panel.hide();
                        st.bg_tray.hide();
                        st.dock.set_bg_tray_open(false, &st.cfg);
                        st.preview.show_for_entry(
                            &entry,
                            ax,
                            st.dock.dock_pill_top_screen_y(),
                            st.dock.monitor_rect(),
                            &st.cfg,
                        );
                    }
                }
            }
            0
        }
        WM_APP_TOGGLE_GLASS_QUALITY => {
            toggle_glass_quality(st);
            0
        }
        WM_APP_VOLUME_DELTA => {
            let (cur_pct, _) = read_master_volume();
            let next_pct = (cur_pct as i32 + lparam as i32).clamp(0, 100) as f32 / 100.0;
            set_master_volume(next_pct);
            st.dock.refresh_status_if_changed(&st.cfg);
            st.control_panel.refresh_with_cfg(&st.cfg);
            0
        }
        WM_APP_OPEN_STUDIO => {
            st.studio.show_and_focus();
            0
        }
        WM_APP_OPEN_GLASS_CONTROLLER => {
            st.drawer.hide();
            st.notif_panel.hide();
            st.preview.hide();
            st.bg_tray.hide();
            st.dock.set_bg_tray_open(false, &st.cfg);
            st.control_panel.open_page(
                ControlPage::LiquidGlass,
                st.dock.monitor_rect(),
                st.dock.status_pill_center_x(),
                st.dock.dock_pill_top_screen_y(),
                &st.cfg,
            );
            0
        }
        WM_APP_TOGGLE_DRAWER => {
            st.control_panel.hide();
            st.notif_panel.hide();
            st.preview.hide();
            st.bg_tray.hide();
            st.dock.set_bg_tray_open(false, &st.cfg);
            st.drawer.toggle(
                st.dock.monitor_rect(),
                st.dock.dock_pill_top_screen_y(),
                &st.cfg,
                &mut st.icons,
            );
            0
        }
        WM_APP_TOGGLE_CONTROL_PANEL => {
            st.drawer.hide();
            st.notif_panel.hide();
            st.preview.hide();
            st.bg_tray.hide();
            st.dock.set_bg_tray_open(false, &st.cfg);
            st.control_panel.toggle(
                st.dock.monitor_rect(),
                st.dock.status_pill_center_x(),
                st.dock.dock_pill_top_screen_y(),
                &st.cfg,
            );
            0
        }
        WM_APP_TOGGLE_NOTIFICATIONS => {
            st.drawer.hide();
            st.control_panel.hide();
            st.preview.hide();
            st.bg_tray.hide();
            st.dock.set_bg_tray_open(false, &st.cfg);
            st.notif_panel.toggle(
                st.dock.monitor_rect(),
                st.dock.status_pill_center_x(),
                st.dock.dock_pill_top_screen_y(),
                &st.cfg,
            );
            sync_notif_badge(st);
            0
        }
        WM_APP_TOGGLE_BG_TRAY => {
            if wparam == 1 {
                st.bg_tray.hide();
                st.dock.set_bg_tray_open(false, &st.cfg);
                open_native_windows_tray_overflow();
            } else {
                st.drawer.hide();
                st.control_panel.hide();
                st.notif_panel.hide();
                st.preview.hide();
                let live = enumerate_live_windows();
                let tray_apps = discover_background_tray_apps(&mut st.icons, &live);
                let open = st.bg_tray.toggle(
                    tray_apps,
                    st.dock.monitor_rect(),
                    st.dock.tray_btn_center_x(),
                    st.dock.dock_pill_top_screen_y(),
                    &st.cfg,
                );
                st.dock.set_bg_tray_open(open, &st.cfg);
            }
            0
        }
        WM_APP_BG_TRAY_CLOSED => {
            st.dock.set_bg_tray_open(false, &st.cfg);
            0
        }
        WM_APP_NOTIFS_READY => {
            st.notif_panel.ingest_fetched_toasts(&st.cfg);
            sync_notif_badge(st);
            0
        }
        WM_APP_DOCK_OLE_DRAG_OVER => {
            if wparam != 0 {
                if let Some((sx, sy, lbl)) = peek_ole_drag_preview() {
                    let _ = st.dock.set_drag_hover_screen(sx, sy, Some(&lbl), &st.cfg);
                }
            } else {
                st.dock.clear_drag_hover(&st.cfg);
            }
            0
        }
        WM_APP_DOCK_DROP_PIN => {
            st.dock.clear_drag_hover(&st.cfg);
            let drops = take_pending_dock_drops();
            for (raw_path, opt_pt) in drops {
                if let Some(app) = resolve_dropped_path(&raw_path) {
                    let slot = opt_pt.and_then(|(sx, sy)| st.dock.pin_slot_at_screen(sx, sy));
                    pin_app_to_dock_at(st, app, slot, false);
                }
            }
            0
        }
        WM_APP_DOCK_REORDER => {
            let from = wparam;
            let to = lparam as usize;
            if from < st.cfg.pinned_apps.len() && to < st.cfg.pinned_apps.len() && from != to {
                push_history(st);
                let item = st.cfg.pinned_apps.remove(from);
                st.cfg.pinned_apps.insert(to, item);
                st.cfg.save();
                st.drawer.sync_pinned_ids(&st.cfg, &mut st.icons);
                st.studio
                    .sync_state_and_repaint(&st.cfg, st.history.len(), None);
                st.dock
                    .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
            }
            0
        }
        WM_APP_SET_STYLE_ID => {
            let style = match wparam {
                0 => TaskbarStyle::Mac,
                1 => TaskbarStyle::Android,
                2 => TaskbarStyle::WindowsGlass,
                3 => TaskbarStyle::NativeGlass,
                _ => TaskbarStyle::Stock,
            };
            set_style(st, style);
            0
        }
        WM_APP_UNDO_CHANGE => {
            undo_last_change(st);
            0
        }
        WM_APP_FULL_ROLLBACK => {
            perform_full_rollback(st);
            0
        }
        WM_APP_DRAWER_PIN_CHANGED => {
            st.dock
                .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
            0
        }
        WM_APP_EXIT_APP => {
            restore_stock_taskbar();
            PostQuitMessage(0);
            0
        }
        WM_APP_TRAY => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == 0x0203 {
                st.studio.show_and_focus();
            } else if ev == WM_RBUTTONUP {
                if let Some(cmd) = st.studio.show_tray_menu(&st.cfg) {
                    match cmd {
                        1 => st.studio.show_and_focus(),
                        2 => {
                            st.drawer.hide();
                            st.notif_panel.hide();
                            st.preview.hide();
                            st.bg_tray.hide();
                            st.dock.set_bg_tray_open(false, &st.cfg);
                            st.control_panel.open_page(
                                ControlPage::LiquidGlass,
                                st.dock.monitor_rect(),
                                st.dock.status_pill_center_x(),
                                st.dock.dock_pill_top_screen_y(),
                                &st.cfg,
                            );
                        }
                        3 => {
                            st.drawer.hide();
                            st.control_panel.hide();
                            st.preview.hide();
                            st.bg_tray.hide();
                            st.dock.set_bg_tray_open(false, &st.cfg);
                            st.notif_panel.toggle(
                                st.dock.monitor_rect(),
                                st.dock.status_pill_center_x(),
                                st.dock.dock_pill_top_screen_y(),
                                &st.cfg,
                            );
                            sync_notif_badge(st);
                        }
                        4 => {
                            st.drawer.hide();
                            st.control_panel.hide();
                            st.notif_panel.hide();
                            st.preview.hide();
                            let live = enumerate_live_windows();
                            let tray_apps = discover_background_tray_apps(&mut st.icons, &live);
                            let open = st.bg_tray.toggle(
                                tray_apps,
                                st.dock.monitor_rect(),
                                st.dock.tray_btn_center_x(),
                                st.dock.dock_pill_top_screen_y(),
                                &st.cfg,
                            );
                            st.dock.set_bg_tray_open(open, &st.cfg);
                        }
                        10 => set_style(st, TaskbarStyle::Mac),
                        11 => set_style(st, TaskbarStyle::Android),
                        12 => set_style(st, TaskbarStyle::WindowsGlass),
                        13 => set_style(st, TaskbarStyle::NativeGlass),
                        14 => set_style(st, TaskbarStyle::Stock),
                        15 => undo_last_change(st),
                        16 => perform_full_rollback(st),
                        99 => {
                            restore_stock_taskbar();
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                }
            }
            0
        }
        WM_APP_STUDIO_CLICK => {
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            if let Some(action) = st.studio.handle_click(x, y) {
                match action {
                    StudioAction::HideToTray => st.studio.hide_to_tray(),
                    StudioAction::Minimize => {
                        ShowWindow(st.studio.hwnd, SW_MINIMIZE);
                    }
                    StudioAction::QuitRestore => {
                        restore_stock_taskbar();
                        PostQuitMessage(0);
                    }
                    StudioAction::SetStyle(style) => set_style(st, style),
                    StudioAction::SetMaterial(mat) => {
                        push_history(st);
                        st.cfg.material = mat;
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
                        st.control_panel.refresh_with_cfg(&st.cfg);
                        st.notif_panel.refresh_with_cfg(&st.cfg);
                    }
                    StudioAction::SetGlassQuality(q) => {
                        if st.cfg.glass_quality != q {
                            push_history(st);
                            st.cfg.glass_quality = q;
                            st.cfg.save();
                            st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                            st.dock.refresh_glass_backdrop(&st.cfg);
                            st.control_panel.refresh_with_cfg(&st.cfg);
                            st.notif_panel.refresh_with_cfg(&st.cfg);
                        }
                    }
                    StudioAction::SetBlurMode(bm) => {
                        if st.cfg.glass_blur_mode != bm {
                            push_history(st);
                            st.cfg.glass_blur_mode = bm;
                            st.cfg.save();
                            st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                            st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
                            st.control_panel.refresh_with_cfg(&st.cfg);
                            st.notif_panel.refresh_with_cfg(&st.cfg);
                        }
                    }
                    StudioAction::SetSeeThroughPreset(v) => {
                        push_history(st);
                        st.cfg.glass_see_through = v.clamp(0.25, 0.96);
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock.refresh_glass_backdrop(&st.cfg);
                        st.control_panel.refresh_with_cfg(&st.cfg);
                        st.notif_panel.refresh_with_cfg(&st.cfg);
                    }
                    StudioAction::OpenGlassController => {
                        st.drawer.hide();
                        st.notif_panel.hide();
                        st.control_panel.open_page(
                            ControlPage::LiquidGlass,
                            st.dock.monitor_rect(),
                            st.dock.status_pill_center_x(),
                            st.dock.dock_pill_top_screen_y(),
                            &st.cfg,
                        );
                    }
                    StudioAction::SetDockSize(sz) => {
                        push_history(st);
                        st.cfg.dock_size = sz;
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock
                            .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
                    }
                    StudioAction::SetMagnification(m) => {
                        push_history(st);
                        st.cfg.magnification = match m {
                            0 => 0.0,
                            1 => 0.22,
                            _ => 0.34,
                        };
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock.render(&st.cfg);
                    }
                    StudioAction::ToggleAvoidOverlap => {
                        push_history(st);
                        st.cfg.avoid_window_overlap = !st.cfg.avoid_window_overlap;
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock
                            .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
                    }
                    StudioAction::ToggleAutoHideDock => {
                        push_history(st);
                        st.cfg.auto_hide_always = !st.cfg.auto_hide_always;
                        st.cfg.save();
                        if st.cfg.auto_hide_always {
                            SetTimer(hwnd, TIMER_AUTO_HIDE_EDGE, 140, std::ptr::null());
                        } else {
                            KillTimer(hwnd, TIMER_AUTO_HIDE_EDGE);
                        }
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock
                            .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
                    }
                    StudioAction::ToggleFullscreenAutoHide => {
                        push_history(st);
                        st.cfg.auto_hide_fullscreen = !st.cfg.auto_hide_fullscreen;
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock.check_fullscreen_state(&st.cfg);
                    }
                    StudioAction::ToggleStatusPill => {
                        push_history(st);
                        st.cfg.show_status_pill = !st.cfg.show_status_pill;
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        st.dock
                            .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
                    }
                    StudioAction::ToggleNativeCenter => {
                        push_history(st);
                        st.cfg.native_center_icons = !st.cfg.native_center_icons;
                        st.cfg.save();
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                        if st.cfg.style == TaskbarStyle::NativeGlass {
                            st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
                        }
                    }
                    StudioAction::ToggleAutostart => {
                        set_autostart(!is_autostart_enabled());
                        st.studio.sync_state_and_repaint(&st.cfg, st.history.len(), None);
                    }
                    StudioAction::OpenDrawer => {
                        if !st.cfg.style.is_custom_dock() {
                            set_style(st, TaskbarStyle::Android);
                        }
                        st.bg_tray.hide();
                        st.dock.set_bg_tray_open(false, &st.cfg);
                        st.drawer.toggle(
                            st.dock.monitor_rect(),
                            st.dock.dock_pill_top_screen_y(),
                            &st.cfg,
                            &mut st.icons,
                        );
                    }
                    StudioAction::ResetPins => {
                        push_history(st);
                        st.installed = discover_installed_apps();
                        st.cfg.pinned_apps = default_pinned_apps(&st.installed);
                        st.cfg.save();
                        st.drawer.set_catalog(st.installed.clone());
                        st.drawer.sync_pinned_ids(&st.cfg, &mut st.icons);
                        st.studio.sync_state_and_repaint(
                            &st.cfg,
                            st.history.len(),
                            Some(("Pinned apps reset to defaults".to_string(), true)),
                        );
                        st.dock
                            .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
                    }
                    StudioAction::UndoChange => undo_last_change(st),
                    StudioAction::RollbackAll => perform_full_rollback(st),
                }
            }
            0
        }
        m if m >= DOCK_FWD_BASE && m < DOCK_FWD_BASE + 0x400 => {
            let orig = m - DOCK_FWD_BASE;
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            match orig {
                WM_MOUSEMOVE => {
                    st.dock.handle_mouse_move(x, y, &st.cfg);
                    sync_dock_hover_preview(st);
                }
                WM_MOUSELEAVE => st.dock.handle_mouse_leave(&st.cfg),
                WM_LBUTTONDOWN => {
                    st.dock.handle_mouse_down(x, y, &st.cfg);
                }
                WM_LBUTTONUP => st.dock.handle_mouse_up(x, y, &st.cfg),
                WM_CAPTURECHANGED => st.dock.handle_capture_changed(&st.cfg),
                WM_MBUTTONUP => st.dock.handle_click(x, y, true, &st.cfg),
                WM_RBUTTONUP => {
                    st.preview.hide();
                    st.bg_tray.hide();
                    st.dock.set_bg_tray_open(false, &st.cfg);
                    st.dock
                        .handle_right_click(x, y, &mut st.cfg, &mut st.icons);
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam >> 16) as u16) as i16;
                    let mut pt = POINT { x, y };
                    ScreenToClient(st.dock.surface_hwnd, &mut pt);
                    st.dock.handle_scroll(pt.x, pt.y, delta);
                }
                WM_TIMER if wparam == dock::TIMER_ANIM => st.dock.handle_anim_tick(&st.cfg),
                _ => {}
            }
            0
        }
        m if m >= PREVIEW_FWD_BASE && m < PREVIEW_FWD_BASE + 0x400 => {
            let orig = m - PREVIEW_FWD_BASE;
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            match orig {
                WM_MOUSEMOVE => st.preview.handle_mouse_move(x, y, &st.cfg),
                WM_LBUTTONUP => match st.preview.handle_click(x, y) {
                    PreviewAction::ActivateMaximize(whwnd) => {
                        st.preview.hide();
                        maximize_and_activate_hwnd(whwnd);
                    }
                    PreviewAction::CloseWindow(whwnd) => {
                        apps::close_window(whwnd);
                    }
                    PreviewAction::None => {}
                },
                WM_TIMER if wparam == TIMER_PREVIEW_ANIM => {
                    st.preview.handle_anim_tick(&st.cfg);
                }
                WM_TIMER if wparam == TIMER_PREVIEW_TRACK => {
                    let dock_id = st
                        .dock
                        .hovered_app_anchor()
                        .and_then(|(eidx, _, _)| st.dock.entries().get(eidx).map(|e| e.id.as_str()));
                    st.preview.poll_hover_cursor(dock_id);
                }
                _ => {}
            }
            0
        }
        m if m >= DRAWER_FWD_BASE && m < DRAWER_FWD_BASE + 0x400 => {
            let orig = m - DRAWER_FWD_BASE;
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            match orig {
                WM_LBUTTONDOWN => st.drawer.handle_mouse_down(x, y),
                WM_MOUSEMOVE => match st.drawer.handle_mouse_move(x, y, &mut st.icons) {
                    DrawerMouseEvent::DragMove { label, sx, sy } => {
                        let _ = st.dock.set_drag_hover_screen(sx, sy, Some(&label), &st.cfg);
                    }
                    _ => {}
                },
                WM_LBUTTONUP => match st.drawer.handle_mouse_up(x, y, &mut st.icons) {
                    DrawerMouseEvent::DragEnd { app, sx, sy } => {
                        st.dock.clear_drag_hover(&st.cfg);
                        if let Some(slot) = st.dock.pin_slot_at_screen(sx, sy) {
                            pin_app_to_dock_at(st, app, Some(slot), false);
                            st.drawer.sync_pinned_ids(&st.cfg, &mut st.icons);
                        }
                    }
                    DrawerMouseEvent::DragCancel => st.dock.clear_drag_hover(&st.cfg),
                    _ => {}
                },
                WM_CAPTURECHANGED => {
                    if matches!(
                        st.drawer.handle_capture_changed(&mut st.icons),
                        DrawerMouseEvent::DragCancel
                    ) {
                        st.dock.clear_drag_hover(&st.cfg);
                    }
                }
                WM_RBUTTONUP => st
                    .drawer
                    .handle_right_click(x, y, &mut st.cfg, &mut st.icons),
                WM_MOUSEWHEEL => {
                    let delta = ((wparam >> 16) as u16) as i16;
                    st.drawer.handle_scroll(delta, &mut st.icons);
                }
                WM_CHAR => st.drawer.handle_char(wparam as u16, &mut st.icons),
                WM_KEYDOWN if wparam == VK_ESCAPE as usize => st.drawer.hide(),
                WM_TIMER => st.drawer.handle_anim_tick(),
                _ => {}
            }
            0
        }
        m if m >= NOTIF_FWD_BASE && m < NOTIF_FWD_BASE + 0x400 => {
            let orig = m - NOTIF_FWD_BASE;
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            match orig {
                WM_MOUSEMOVE => st.notif_panel.handle_mouse_move(x, y, &st.cfg),
                WM_LBUTTONUP => {
                    let act = st.notif_panel.handle_click(x, y, &st.cfg);
                    if act == NotifAction::OpenWindowsActionCenter {
                        st.notif_panel.hide();
                        send_win_combo(VK_N);
                    }
                    sync_notif_badge(st);
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam >> 16) as u16) as i16;
                    st.notif_panel.handle_scroll(delta, &st.cfg);
                }
                WM_TIMER => {
                    st.notif_panel.handle_anim_tick(&st.cfg);
                    sync_notif_badge(st);
                }
                _ => {}
            }
            0
        }
        m if m >= BG_TRAY_FWD_BASE && m < BG_TRAY_FWD_BASE + 0x400 => {
            let orig = m - BG_TRAY_FWD_BASE;
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            let mut action = TrayPopupAction::None;
            match orig {
                WM_MOUSEMOVE => st.bg_tray.handle_mouse_move(x, y, &st.cfg),
                WM_LBUTTONUP => action = st.bg_tray.handle_click(x, y),
                WM_RBUTTONUP => action = st.bg_tray.handle_right_click(x, y),
                WM_MOUSEWHEEL => {
                    let delta = ((wparam >> 16) as u16) as i16;
                    st.bg_tray.handle_scroll(delta, &st.cfg);
                }
                WM_TIMER => st.bg_tray.handle_anim_tick(&st.cfg),
                _ => {}
            }
            match action {
                TrayPopupAction::ActivateApp(idx) => {
                    if let Some(app) = st.bg_tray.app_at(idx).cloned() {
                        st.bg_tray.hide();
                        st.dock.set_bg_tray_open(false, &st.cfg);
                        if app.pids.contains(&std::process::id()) {
                            st.studio.show_and_focus();
                        } else {
                            activate_background_tray_app(&app);
                        }
                    }
                }
                TrayPopupAction::OpenStudio => {
                    st.bg_tray.hide();
                    st.dock.set_bg_tray_open(false, &st.cfg);
                    st.studio.show_and_focus();
                }
                TrayPopupAction::OpenNativeOverflow => {
                    st.bg_tray.hide();
                    st.dock.set_bg_tray_open(false, &st.cfg);
                    open_native_windows_tray_overflow();
                }
                TrayPopupAction::OpenTraySettings => {
                    st.bg_tray.hide();
                    st.dock.set_bg_tray_open(false, &st.cfg);
                    open_uri("ms-settings:taskbar");
                }
                TrayPopupAction::RefreshApps => {
                    let live = enumerate_live_windows();
                    let tray_apps = discover_background_tray_apps(&mut st.icons, &live);
                    st.bg_tray.set_apps_and_redraw(tray_apps, &st.cfg);
                }
                TrayPopupAction::None => {}
            }
            0
        }
        m if m >= CP_FWD_BASE && m < CP_FWD_BASE + 0x400 => {
            let orig = m - CP_FWD_BASE;
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            let mut action_to_run: Option<ControlAction> = None;
            match orig {
                WM_MOUSEMOVE => {
                    action_to_run = st.control_panel.handle_mouse_move(x, y, &mut st.cfg);
                }
                WM_LBUTTONDOWN => {
                    action_to_run = st.control_panel.handle_mouse_down(x, y, &mut st.cfg);
                }
                WM_LBUTTONUP => {
                    action_to_run = st.control_panel.handle_mouse_up(x, y);
                }
                WM_TIMER => st.control_panel.handle_anim_tick(&st.cfg),
                _ => {}
            }
            if let Some(act) = action_to_run {
                handle_control_action(st, act, hwnd);
            }
            0
        }
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            restore_stock_taskbar();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn push_history(st: &mut AppState) {
    if st.history.last() != Some(&st.cfg) {
        if st.history.len() >= 30 {
            st.history.remove(0);
        }
        st.history.push(st.cfg.clone());
    }
}

fn set_style(st: &mut AppState, style: TaskbarStyle) {
    if st.cfg.style != style {
        push_history(st);
    }
    st.cfg.style = style;
    st.cfg.save();
    st.studio
        .sync_state_and_repaint(&st.cfg, st.history.len(), None);
    st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
    st.control_panel.refresh_with_cfg(&st.cfg);
    st.notif_panel.refresh_with_cfg(&st.cfg);
    st.preview.hide();
    st.bg_tray.hide();
    st.dock.set_bg_tray_open(false, &st.cfg);
}

fn undo_last_change(st: &mut AppState) {
    if let Some(prev) = st.history.pop() {
        st.cfg = prev;
        st.cfg.save();
        st.drawer.sync_pinned_ids(&st.cfg, &mut st.icons);
        st.studio.sync_state_and_repaint(
            &st.cfg,
            st.history.len(),
            Some(("Reverted to previous configuration".to_string(), true)),
        );
        st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
        st.control_panel.refresh_with_cfg(&st.cfg);
        st.notif_panel.refresh_with_cfg(&st.cfg);
        st.preview.refresh_with_cfg(&st.cfg);
        st.bg_tray.refresh_with_cfg(&st.cfg);
    } else {
        st.studio.sync_state_and_repaint(
            &st.cfg,
            0,
            Some(("Nothing to undo — use 'Rollback to Stock' to revert Windows settings".to_string(), false)),
        );
    }
}

fn toggle_glass_quality(st: &mut AppState) {
    push_history(st);
    st.cfg.glass_quality = if st.cfg.glass_quality.is_high() {
        GlassQuality::Standard
    } else {
        GlassQuality::High
    };
    st.cfg.save();
    st.studio
        .sync_state_and_repaint(&st.cfg, st.history.len(), None);
    st.dock
        .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
    st.control_panel.refresh_with_cfg(&st.cfg);
    st.notif_panel.refresh_with_cfg(&st.cfg);
    st.preview.refresh_with_cfg(&st.cfg);
    st.bg_tray.refresh_with_cfg(&st.cfg);
}

fn handle_control_action(st: &mut AppState, act: ControlAction, notify_hwnd: HWND) {
    match act {
        ControlAction::ShowPage(page) => {
            st.control_panel.set_page(page, &st.cfg);
        }
        ControlAction::ToggleWifiRadio => {
            let next = !st.control_panel.wifi_is_on();
            st.control_panel.set_wifi_busy(true, &st.cfg);
            system_hw::set_wifi_radio_async(next, notify_hwnd);
            st.notif_panel.push_local(
                NotifCategory::Connectivity,
                "Wi-Fi",
                if next { "Turning Wi-Fi On" } else { "Turning Wi-Fi Off" },
                if next {
                    "Enabling wireless adapter radio..."
                } else {
                    "Wireless radio switched off via Control Center."
                },
            );
            sync_notif_badge(st);
        }
        ControlAction::ScanWifi => {
            system_hw::trigger_wifi_scan();
            st.control_panel.reload_hardware_and_redraw(&st.cfg);
        }
        ControlAction::ClickWifiNetwork(idx) => {
            if let Some(net) = st.control_panel.wifi_network(idx).cloned() {
                if net.connected {
                    system_hw::connect_or_disconnect_wifi("", true);
                    st.control_panel.reload_hardware_and_redraw(&st.cfg);
                    st.dock.refresh_status_if_changed(&st.cfg);
                } else if net.saved && !net.profile_name.is_empty() {
                    system_hw::connect_or_disconnect_wifi(&net.profile_name, false);
                    st.control_panel.reload_hardware_and_redraw(&st.cfg);
                    st.dock.refresh_status_if_changed(&st.cfg);
                } else {
                    st.control_panel.hide();
                    open_uri("ms-availablenetworks:");
                }
            }
        }
        ControlAction::OpenWifiFlyout => {
            st.control_panel.hide();
            open_uri("ms-availablenetworks:");
        }
        ControlAction::OpenWifiSettings => {
            st.control_panel.hide();
            open_uri("ms-settings:network-wifi");
        }
        ControlAction::ToggleBtPower => {
            let next = !st.control_panel.bt_is_on();
            st.control_panel.set_bt_busy(true, &st.cfg);
            system_hw::set_bt_radio_power_async(next, notify_hwnd);
            st.notif_panel.push_local(
                NotifCategory::Connectivity,
                "Bluetooth",
                if next {
                    "Turning Bluetooth On"
                } else {
                    "Turning Bluetooth Off"
                },
                if next {
                    "Powering up Bluetooth radio & ready to pair..."
                } else {
                    "Bluetooth radio powered off via Control Center."
                },
            );
            sync_notif_badge(st);
        }
        ControlAction::ToggleBtDiscovery => {
            let next = !st.control_panel.bt_is_discoverable();
            system_hw::set_bluetooth_discoverable(next);
            st.control_panel.reload_hardware_and_redraw(&st.cfg);
        }
        ControlAction::ClickBtDevice(idx) => {
            if let Some(dev) = st.control_panel.bt_device(idx).cloned() {
                if dev.is_audio() {
                    system_hw::toggle_bt_device_audio(dev.address, !dev.connected);
                    st.control_panel.reload_hardware_and_redraw(&st.cfg);
                    st.dock.refresh_status_if_changed(&st.cfg);
                } else {
                    st.control_panel.hide();
                    open_uri("ms-settings:bluetooth");
                }
            }
        }
        ControlAction::OpenBtPair => {
            st.control_panel.hide();
            open_uri("ms-settings-connectabledevices:devicediscovery");
        }
        ControlAction::OpenSoundOutput => {
            st.control_panel.hide();
            open_uri("ms-settings:sound");
        }
        ControlAction::OpenBluetoothSettings => {
            st.control_panel.hide();
            open_uri("ms-settings:bluetooth");
        }
        ControlAction::OpenDisplaySettings => {
            st.control_panel.hide();
            open_uri("ms-settings:display");
        }
        ControlAction::NotificationCenter => {
            st.control_panel.hide();
            st.drawer.hide();
            st.bg_tray.hide();
            st.dock.set_bg_tray_open(false, &st.cfg);
            st.notif_panel.toggle(
                st.dock.monitor_rect(),
                st.dock.status_pill_center_x(),
                st.dock.dock_pill_top_screen_y(),
                &st.cfg,
            );
            sync_notif_badge(st);
        }
        ControlAction::ScreenSnip => {
            st.control_panel.hide();
            send_win_shift_s();
        }
        ControlAction::LockScreen => {
            st.control_panel.hide();
            unsafe { LockWorkStation() };
        }
        ControlAction::TaskView => {
            st.control_panel.hide();
            send_win_combo(VK_TAB);
        }
        ControlAction::SetMaterial(mat) => {
            if st.cfg.material != mat {
                push_history(st);
                st.cfg.material = mat;
                st.cfg.save();
                st.studio
                    .sync_state_and_repaint(&st.cfg, st.history.len(), None);
                st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
                st.control_panel.refresh_with_cfg(&st.cfg);
                st.notif_panel.refresh_with_cfg(&st.cfg);
                st.preview.refresh_with_cfg(&st.cfg);
                st.bg_tray.refresh_with_cfg(&st.cfg);
            }
        }
        ControlAction::SetSeeThrough(v) => {
            let quantized = (v.clamp(0.25, 0.96) * 100.0).round() / 100.0;
            if (st.cfg.glass_see_through - quantized).abs() >= 0.005 {
                st.cfg.glass_see_through = quantized;
                st.cfg.save();
                st.studio
                    .sync_state_and_repaint(&st.cfg, st.history.len(), None);
                st.dock.refresh_glass_backdrop(&st.cfg);
                st.control_panel.refresh_with_cfg(&st.cfg);
                st.notif_panel.refresh_with_cfg(&st.cfg);
                st.preview.refresh_with_cfg(&st.cfg);
                st.bg_tray.refresh_with_cfg(&st.cfg);
            }
        }
        ControlAction::SetRimGlow(v) => {
            let quantized = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0;
            if (st.cfg.glass_rim_glow - quantized).abs() >= 0.005 {
                st.cfg.glass_rim_glow = quantized;
                st.cfg.save();
                st.dock.render(&st.cfg);
                st.control_panel.redraw(&st.cfg);
                st.notif_panel.refresh_with_cfg(&st.cfg);
                st.preview.refresh_with_cfg(&st.cfg);
                st.bg_tray.refresh_with_cfg(&st.cfg);
            }
        }
        ControlAction::SetBlurMode(bm) => {
            if st.cfg.glass_blur_mode != bm {
                push_history(st);
                st.cfg.glass_blur_mode = bm;
                st.cfg.save();
                st.studio
                    .sync_state_and_repaint(&st.cfg, st.history.len(), None);
                st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
                st.control_panel.refresh_with_cfg(&st.cfg);
                st.notif_panel.refresh_with_cfg(&st.cfg);
                st.preview.refresh_with_cfg(&st.cfg);
                st.bg_tray.refresh_with_cfg(&st.cfg);
            }
        }
        ControlAction::ResetGlassDefaults => {
            push_history(st);
            st.cfg.material = GlassMaterial::Crystal;
            st.cfg.glass_quality = GlassQuality::High;
            st.cfg.glass_blur_mode = GlassBlurMode::Acrylic;
            st.cfg.glass_see_through = 0.80;
            st.cfg.glass_rim_glow = 0.88;
            st.cfg.save();
            st.studio
                .sync_state_and_repaint(&st.cfg, st.history.len(), None);
            st.dock.apply_style_and_refresh(&st.cfg, &mut st.icons);
            st.control_panel.refresh_with_cfg(&st.cfg);
            st.notif_panel.refresh_with_cfg(&st.cfg);
            st.preview.refresh_with_cfg(&st.cfg);
            st.bg_tray.refresh_with_cfg(&st.cfg);
        }
        ControlAction::OpenStudio => {
            st.control_panel.hide();
            st.studio.show_and_focus();
        }
        ControlAction::ClosePanel => {
            st.control_panel.hide();
        }
        ControlAction::CycleStyle => {
            let next = match st.cfg.style {
                TaskbarStyle::Mac => TaskbarStyle::Android,
                TaskbarStyle::Android => TaskbarStyle::WindowsGlass,
                _ => TaskbarStyle::Mac,
            };
            set_style(st, next);
            st.control_panel.refresh_with_cfg(&st.cfg);
        }
        ControlAction::ToggleGlassQuality => {
            toggle_glass_quality(st);
        }
        ControlAction::MediaPrev => {
            send_single_key(VK_MEDIA_PREV_TRACK);
        }
        ControlAction::MediaPlayPause => {
            send_single_key(VK_MEDIA_PLAY_PAUSE);
        }
        ControlAction::MediaNext => {
            send_single_key(VK_MEDIA_NEXT_TRACK);
        }
        ControlAction::SetDockSize(sz) => {
            push_history(st);
            st.cfg.dock_size = sz;
            st.cfg.save();
            st.studio
                .sync_state_and_repaint(&st.cfg, st.history.len(), None);
            st.dock
                .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
            st.control_panel.refresh_with_cfg(&st.cfg);
        }
        ControlAction::ToggleAutoHideFullscreen => {
            push_history(st);
            st.cfg.auto_hide_fullscreen = !st.cfg.auto_hide_fullscreen;
            st.cfg.save();
            st.studio
                .sync_state_and_repaint(&st.cfg, st.history.len(), None);
            st.dock.check_fullscreen_state(&st.cfg);
            st.control_panel.refresh_with_cfg(&st.cfg);
        }
        ControlAction::ToggleMute => {
            toggle_master_mute();
            st.control_panel.refresh_with_cfg(&st.cfg);
            st.dock.refresh_status_if_changed(&st.cfg);
        }
        ControlAction::SetVolume(v) => {
            set_master_volume(v);
            st.control_panel.redraw(&st.cfg);
            st.dock.refresh_status_if_changed(&st.cfg);
        }
        ControlAction::SetBrightness(f) => {
            let pct = (f.clamp(0.0, 1.0) * 100.0).round() as u32;
            system_hw::set_display_brightness(pct);
            st.control_panel.redraw(&st.cfg);
        }
        ControlAction::SetMagnification(m) => {
            st.cfg.magnification = m.clamp(0.0, 0.40);
            st.cfg.save();
            st.studio
                .sync_state_and_repaint(&st.cfg, st.history.len(), None);
            st.dock.render(&st.cfg);
            st.control_panel.redraw(&st.cfg);
        }
    }
}

fn sync_dock_hover_preview(st: &mut AppState) {
    if st.control_panel.is_visible()
        || st.notif_panel.is_visible()
        || st.bg_tray.is_visible()
        || st.drawer.is_visible()
    {
        st.preview.hide();
        return;
    }
    if let Some((eidx, ax, _)) = st.dock.hovered_app_anchor() {
        if let Some(entry) = st.dock.entries().get(eidx).cloned() {
            if !entry.windows.is_empty() {
                st.preview.show_for_entry(
                    &entry,
                    ax,
                    st.dock.dock_pill_top_screen_y(),
                    st.dock.monitor_rect(),
                    &st.cfg,
                );
                return;
            }
        }
        // Hovered a non-running app icon: close preview cleanly
        st.preview.hide();
    } else if st.dock.is_mouse_on_non_app_item() {
        st.preview.hide();
    }
}

fn sync_notif_badge(st: &mut AppState) {
    st.dock
        .set_notif_badge(st.notif_panel.unread_count(), st.notif_panel.is_dnd(), &st.cfg);
}

fn pin_app_to_dock_at(st: &mut AppState, app: PinnedApp, slot: Option<usize>, quiet: bool) {
    let app_name = app.name.clone();
    let app_id = app.id.clone();
    push_history(st);
    if let Some(existing_pos) = st.cfg.pinned_apps.iter().position(|p| p.id == app_id) {
        if let Some(target) = slot {
            let item = st.cfg.pinned_apps.remove(existing_pos);
            let adj = if existing_pos < target {
                target.saturating_sub(1)
            } else {
                target
            };
            let idx = adj.min(st.cfg.pinned_apps.len());
            st.cfg.pinned_apps.insert(idx, item);
        }
    } else {
        let idx = slot
            .map(|s| s.min(st.cfg.pinned_apps.len()))
            .unwrap_or(st.cfg.pinned_apps.len());
        st.cfg.pinned_apps.insert(idx, app);
    }
    st.cfg.save();
    st.drawer.sync_pinned_ids(&st.cfg, &mut st.icons);
    st.studio
        .sync_state_and_repaint(&st.cfg, st.history.len(), None);
    st.dock
        .refresh_windows_and_redraw(&st.cfg, &mut st.icons, true);
    if !quiet {
        st.notif_panel.push_local(
            NotifCategory::DockEvent,
            "Liquid Glass Dock",
            "Pinned to Dock",
            &format!("Added \"{}\" to your Dock.", app_name),
        );
        sync_notif_badge(st);
    }
}

fn perform_full_rollback(st: &mut AppState) {
    st.preview.hide();
    st.bg_tray.hide();
    st.control_panel.hide();
    st.notif_panel.hide();
    st.drawer.hide();
    st.dock.hide_windows();
    st.snapshot.rollback_system();
    st.history.clear();
    st.cfg.style = TaskbarStyle::Stock;
    st.cfg.save();
    st.studio.sync_state_and_repaint(
        &st.cfg,
        0,
        Some((
            "Rolled back Windows taskbar, alignment, and startup settings to original snapshot"
                .to_string(),
            true,
        )),
    );
}
