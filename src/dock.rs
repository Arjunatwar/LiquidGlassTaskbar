use crate::apps::{
    build_dock_entries, close_window, enumerate_live_windows, is_fullscreen_active_on_monitor,
    launch_app, primary_monitor_rects, DockAppEntry, IconCache, SystemStatus,
};
use crate::config::{AppConfig, DockSize, GlassQuality, PinnedApp, TaskbarStyle};
use crate::glass::{
    argb, draw_android_drawer_icon, draw_android_nav_icon, draw_app_icon,
    draw_mac_launchpad_icon, draw_mac_trash_icon, draw_round_rect, draw_search_icon,
    draw_status_cluster_icons, draw_text, draw_win_taskview_icon, draw_windows_logo_icon,
    fill_round_rect, measure_text_width, GpBrushGuard, GpFontGuard, LayeredSurface,
};
use crate::win32::*;
use std::ffi::c_void;

pub const TIMER_ANIM: usize = 1;
pub const WM_APP_OPEN_STUDIO: u32 = WM_APP + 10;
pub const WM_APP_TOGGLE_DRAWER: u32 = WM_APP + 11;
pub const WM_APP_SET_STYLE_ID: u32 = WM_APP + 12;
pub const WM_APP_EXIT_APP: u32 = WM_APP + 13;
pub const WM_APP_UNDO_CHANGE: u32 = WM_APP + 14;
pub const WM_APP_FULL_ROLLBACK: u32 = WM_APP + 15;
pub const WM_APP_TOGGLE_CONTROL_PANEL: u32 = WM_APP + 16;
pub const WM_APP_DOCK_APP_CLICK: u32 = WM_APP + 17; // wparam=idx, lparam: 0=focus/toggle, 1=minimize, 2=max/restore
pub const WM_APP_TOGGLE_GLASS_QUALITY: u32 = WM_APP + 18;
pub const WM_APP_VOLUME_DELTA: u32 = WM_APP + 19;
pub const DOCK_FWD_BASE: u32 = WM_APP + 0x2000;

#[derive(Clone)]
pub enum DockItemKind {
    Launcher,
    AndroidHome,
    AndroidOverview,
    WinSearch,
    WinTaskView,
    App(usize),
    Divider,
    StatusPill,
    Trash,
}

#[derive(Clone)]
struct LayoutItem {
    kind: DockItemKind,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    tooltip: String,
    hover: f32,
    bounce: f32,
}

pub struct DockController {
    pub backdrop_hwnd: HWND,
    pub surface_hwnd: HWND,
    notify_hwnd: HWND,
    surface: LayeredSurface,
    entries: Vec<DockAppEntry>,
    items: Vec<LayoutItem>,
    scale: f32,
    mon_rect: RECT,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    pill_rect: RectF,
    pill_radius: f32,
    hovered_item: Option<usize>,
    mouse_inside: bool,
    mouse_x: f32,
    mouse_y: f32,
    anim_running: bool,
    hi_res_held: bool,
    last_anim_secs: f64,
    enter_anim: f32,
    spot_x: f32,
    spot_w: f32,
    spot_alpha: f32,
    tip_alpha: f32,
    hidden_for_fullscreen: bool,
    auto_hide_progress: f32, // 0.0 = visible, 1.0 = tucked offscreen
    last_leave_ms: u64,
    visible: bool,
    status: SystemStatus,
    last_cfg_style: TaskbarStyle,
    last_pill_sig: (i32, i32, i32, i32, bool),
    last_shown_rect: (i32, i32, i32, i32),
    last_bd_offset: i32,
}

impl Drop for DockController {
    fn drop(&mut self) {
        self.stop_anim_timer();
    }
}

impl DockController {
    pub fn new(hinstance: HINSTANCE, notify_hwnd: HWND) -> Box<Self> {
        let mut dock = Box::new(Self {
            backdrop_hwnd: std::ptr::null_mut(),
            surface_hwnd: std::ptr::null_mut(),
            notify_hwnd,
            surface: LayeredSurface::new(),
            entries: Vec::new(),
            items: Vec::new(),
            scale: 1.0,
            mon_rect: RECT::default(),
            win_x: 0,
            win_y: 0,
            win_w: 400,
            win_h: 110,
            pill_rect: RectF::default(),
            pill_radius: 22.0,
            hovered_item: None,
            mouse_inside: false,
            mouse_x: -1.0,
            mouse_y: -1.0,
            anim_running: false,
            hi_res_held: false,
            last_anim_secs: 0.0,
            enter_anim: 1.0,
            spot_x: 0.0,
            spot_w: 0.0,
            spot_alpha: 0.0,
            tip_alpha: 0.0,
            hidden_for_fullscreen: false,
            auto_hide_progress: 0.0,
            last_leave_ms: 0,
            visible: false,
            status: SystemStatus::query_fast(),
            last_cfg_style: TaskbarStyle::Stock,
            last_pill_sig: (0, 0, 0, 0, false),
            last_shown_rect: (0, 0, 0, 0),
            last_bd_offset: 0,
        });

        unsafe {
            let bd_cls = to_wide("LGDockBackdrop");
            let sf_cls = to_wide("LGDockSurface");

            let wc_bd = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(backdrop_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: bd_cls.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc_bd);

            let wc_sf = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(surface_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: sf_cls.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc_sf);

            let bd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                bd_cls.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                100,
                60,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null_mut(),
            );
            dwm_set_attr_u32(bd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
            dwm_set_attr_u32(bd, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED);

            let ptr = &mut *dock as *mut DockController as *mut c_void;
            let sf = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
                sf_cls.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                100,
                100,
                bd, // owned by backdrop so surface always stays directly above it
                std::ptr::null_mut(),
                hinstance,
                ptr,
            );

            dock.backdrop_hwnd = bd;
            dock.surface_hwnd = sf;
        }
        dock
    }

    pub fn dock_pill_top_screen_y(&self) -> i32 {
        self.win_y + self.pill_rect.Y.round() as i32
    }

    pub fn entries(&self) -> &[DockAppEntry] {
        &self.entries
    }

    pub fn live_hwnds(&self) -> Vec<HWND> {
        let mut out = Vec::new();
        for e in &self.entries {
            for w in &e.windows {
                out.push(w.hwnd);
            }
        }
        out
    }

    /// Returns screen-space rectangle of the Dock icon belonging to `target_hwnd`
    /// so Mac Genie/Scale minimize & restore animations aim straight into the icon!
    #[allow(dead_code)]
    pub fn icon_screen_rect_for_hwnd(&self, target_hwnd: HWND) -> Option<RECT> {
        for item in &self.items {
            if let DockItemKind::App(eidx) = item.kind {
                if let Some(entry) = self.entries.get(eidx) {
                    if entry.windows.iter().any(|w| w.hwnd == target_hwnd) {
                        let l = self.win_x + item.x.round() as i32;
                        let t = self.win_y + item.y.round() as i32;
                        return Some(RECT {
                            left: l,
                            top: t,
                            right: l + item.w.round() as i32,
                            bottom: t + item.h.round() as i32,
                        });
                    }
                }
            }
        }
        None
    }

    pub fn icon_screen_rect_for_entry(&self, eidx: usize) -> Option<RECT> {
        for item in &self.items {
            if let DockItemKind::App(i) = item.kind {
                if i == eidx {
                    let l = self.win_x + item.x.round() as i32;
                    let t = self.win_y + item.y.round() as i32;
                    return Some(RECT {
                        left: l,
                        top: t,
                        right: l + item.w.round() as i32,
                        bottom: t + item.h.round() as i32,
                    });
                }
            }
        }
        None
    }

    pub fn trigger_bounce_for_hwnd(&mut self, hwnd: HWND, cfg: &AppConfig) {
        if !self.visible {
            return;
        }
        for item in &mut self.items {
            if let DockItemKind::App(eidx) = item.kind {
                if let Some(entry) = self.entries.get(eidx) {
                    if entry.windows.iter().any(|w| w.hwnd == hwnd) {
                        item.bounce = 0.85;
                        self.ensure_anim_timer();
                        self.render(cfg);
                        break;
                    }
                }
            }
        }
    }

    pub fn status_pill_center_x(&self) -> i32 {
        for item in &self.items {
            if matches!(item.kind, DockItemKind::StatusPill) {
                return self.win_x + (item.x + item.w * 0.5).round() as i32;
            }
        }
        self.win_x + self.win_w - (140.0 * self.scale).round() as i32
    }

    pub fn monitor_rect(&self) -> RECT {
        self.mon_rect
    }

    pub fn apply_style_and_refresh(&mut self, cfg: &AppConfig, icons: &mut IconCache) {
        let style_changed = self.last_cfg_style != cfg.style;
        self.last_cfg_style = cfg.style;
        match cfg.style {
            TaskbarStyle::Mac | TaskbarStyle::Android | TaskbarStyle::WindowsGlass => {
                set_native_taskbar_hidden(true);
                if style_changed {
                    self.enter_anim = 0.0;
                    self.spot_alpha = 0.0;
                    self.tip_alpha = 0.0;
                }
                self.refresh_windows_and_redraw(cfg, icons, true);
                if style_changed && self.visible {
                    self.ensure_anim_timer();
                }
            }
            TaskbarStyle::NativeGlass => {
                self.hide_windows();
                let palette = cfg.material.glass_colors();
                apply_native_taskbar_glass(palette.dwm_abgr, true, cfg.native_center_icons);
            }
            TaskbarStyle::Stock => {
                self.hide_windows();
                restore_stock_taskbar();
            }
        }
    }

    pub fn render_preview_bmp(
        &mut self,
        cfg: &AppConfig,
        icons: &mut IconCache,
        hover_idx: Option<usize>,
        path: &str,
    ) {
        let live = enumerate_live_windows();
        self.entries = build_dock_entries(&cfg.pinned_apps, &live, icons);
        self.status = SystemStatus::query();
        self.rebuild_layout(cfg, false);
        self.enter_anim = 1.0;
        if let Some(hi) = hover_idx {
            if hi < self.items.len() {
                self.mouse_inside = true;
                self.hovered_item = Some(hi);
                self.mouse_x = self.items[hi].x + self.items[hi].w * 0.5;
                self.mouse_y = self.items[hi].y + self.items[hi].h * 0.5;
                self.spot_x = self.items[hi].x;
                self.spot_w = self.items[hi].w;
                self.spot_alpha = 1.0;
                self.tip_alpha = 1.0;
                for _ in 0..24 {
                    self.update_hover_targets(cfg, 0.02);
                }
            }
        } else {
            self.mouse_inside = false;
            self.hovered_item = None;
            self.spot_alpha = 0.0;
            self.tip_alpha = 0.0;
            for item in &mut self.items {
                item.hover = 0.0;
                item.bounce = 0.0;
            }
        }
        self.render(cfg);
        self.surface.save_preview_bmp(path);
    }

    pub fn hide_windows(&mut self) {
        self.stop_anim_timer();
        self.visible = false;
        crate::system_hw::release_reserved_work_area();
        unsafe {
            ShowWindow(self.surface_hwnd, SW_HIDE);
            ShowWindow(self.backdrop_hwnd, SW_HIDE);
        }
    }

    pub fn refresh_status_if_changed(&mut self, cfg: &AppConfig) {
        if !cfg.style.is_custom_dock() || !self.visible {
            return;
        }
        let next = SystemStatus::query_fast();
        if next != self.status {
            self.status = next;
            self.render(cfg);
        }
    }

    fn sync_work_area(&self, cfg: &AppConfig, force_fit_all: bool) {
        if cfg.avoid_window_overlap && !cfg.auto_hide_always && !self.hidden_for_fullscreen {
            // Fixed height reservation independent of icon size switches, styles, or animations
            let fixed_reserve = (DockSize::fixed_reserve_dp() * self.scale).round() as i32;
            let safe_bottom = self.mon_rect.bottom - fixed_reserve;
            crate::system_hw::reserve_work_area_and_fit_windows(
                self.mon_rect,
                safe_bottom,
                force_fit_all,
                &[self.surface_hwnd, self.backdrop_hwnd],
            );
        } else {
            crate::system_hw::release_reserved_work_area();
        }
    }

    pub fn poll_auto_hide_edge(&mut self, cfg: &AppConfig, popup_open: bool) {
        if !cfg.style.is_custom_dock() || self.hidden_for_fullscreen {
            return;
        }
        if !cfg.auto_hide_always {
            if self.auto_hide_progress > 0.001 {
                self.auto_hide_progress = 0.0;
                self.sync_work_area(cfg, true);
                self.render(cfg);
            }
            return;
        }
        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt) };
        let near_bottom = pt.y >= self.mon_rect.bottom - 5
            && pt.x >= self.win_x - 32
            && pt.x <= self.win_x + self.win_w + 32;
        let now = unsafe { GetTickCount64() };
        let keep_shown = self.mouse_inside
            || near_bottom
            || popup_open
            || (self.last_leave_ms != 0 && now.saturating_sub(self.last_leave_ms) < 600);
        let target = if keep_shown { 0.0 } else { 1.0 };
        if (self.auto_hide_progress - target).abs() > 0.02 {
            self.ensure_anim_timer();
        }
    }

    pub fn check_fullscreen_state(&mut self, cfg: &AppConfig) {
        if !cfg.style.is_custom_dock() {
            return;
        }
        if !cfg.auto_hide_fullscreen {
            if self.hidden_for_fullscreen {
                self.hidden_for_fullscreen = false;
                self.show_windows();
                self.render(cfg);
                self.sync_work_area(cfg, true);
            }
            return;
        }
        let fs = is_fullscreen_active_on_monitor(
            self.mon_rect,
            &[self.surface_hwnd, self.backdrop_hwnd],
        );
        if fs != self.hidden_for_fullscreen {
            self.hidden_for_fullscreen = fs;
            if fs {
                self.hide_windows();
            } else {
                self.enter_anim = 0.0;
                self.show_windows();
                self.render(cfg);
                self.sync_work_area(cfg, true);
                self.ensure_anim_timer();
            }
        }
    }

    pub fn refresh_windows_and_redraw(
        &mut self,
        cfg: &AppConfig,
        icons: &mut IconCache,
        force_layout: bool,
    ) {
        if !cfg.style.is_custom_dock() {
            return;
        }
        enforce_native_taskbar_hidden_if_needed();
        let live = enumerate_live_windows();
        self.entries = build_dock_entries(&cfg.pinned_apps, &live, icons);
        self.status = SystemStatus::query_fast();
        self.rebuild_layout(cfg, force_layout);

        if cfg.auto_hide_fullscreen
            && is_fullscreen_active_on_monitor(
                self.mon_rect,
                &[self.surface_hwnd, self.backdrop_hwnd],
            )
        {
            self.hidden_for_fullscreen = true;
            self.hide_windows();
            return;
        }
        self.hidden_for_fullscreen = false;
        self.show_windows();
        self.render(cfg);
        self.sync_work_area(cfg, force_layout);
    }

    fn show_windows(&mut self) {
        let bx = self.win_x + self.pill_rect.X.round() as i32 + 3;
        let by = self.win_y + self.pill_rect.Y.round() as i32 + 3;
        let bw = (self.pill_rect.Width.round() as i32 - 6).max(12);
        let bh = (self.pill_rect.Height.round() as i32 - 6).max(12);
        let cur_rect = (self.win_x, self.win_y, self.win_w, self.win_h);
        if self.visible && cur_rect == self.last_shown_rect {
            return;
        }
        self.last_shown_rect = cur_rect;
        unsafe {
            SetWindowPos(
                self.backdrop_hwnd,
                HWND_TOPMOST,
                bx,
                by,
                bw,
                bh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            SetWindowPos(
                self.surface_hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                self.win_w,
                self.win_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.visible = true;
    }

    fn rebuild_layout(&mut self, cfg: &AppConfig, force_backdrop: bool) {
        let (mon_rect, _) = primary_monitor_rects();
        self.mon_rect = mon_rect;
        self.scale = window_dpi_scale(self.surface_hwnd);
        let s = self.scale;

        let icon_sz = cfg.dock_size.icon_px() as f32 * s;
        let bar_h = cfg.dock_size.bar_height() as f32 * s;
        let top_headroom = 48.0 * s;
        let side_pad = if cfg.style == TaskbarStyle::Mac {
            34.0 * s
        } else {
            14.0 * s
        };
        let bottom_shadow = 14.0 * s;
        let bottom_margin = match cfg.style {
            TaskbarStyle::WindowsGlass => 6.0 * s,
            _ => 7.0 * s,
        };

        let old_hovers: Vec<f32> = self.items.iter().map(|i| i.hover).collect();
        let mut items: Vec<LayoutItem> = Vec::new();
        let mon_w = (mon_rect.right - mon_rect.left) as f32;

        let status_text = format!("{}", self.status.time_str);
        let status_w = if cfg.show_status_pill {
            let extra_bat = if self.status.battery_pct.is_some() {
                26.0 * s
            } else {
                0.0
            };
            let clock_w = if cfg.style == TaskbarStyle::WindowsGlass {
                82.0 * s
            } else {
                76.0 * s
            };
            (62.0 * s + extra_bat + clock_w).round()
        } else {
            0.0
        };

        match cfg.style {
            TaskbarStyle::Mac => {
                let fixed_overhead = 40.0 * s
                    + 28.0 * s
                    + (if cfg.show_status_pill {
                        status_w + 10.0 * s
                    } else {
                        0.0
                    });
                let count = 2 + self.entries.len();
                let raw_slot = icon_sz + 14.0 * s;
                let max_pill = (mon_w - 28.0 * s).max(320.0 * s);
                let avail_for_icons = (max_pill - fixed_overhead).max(120.0 * s);
                let fit = (avail_for_icons / (count as f32 * raw_slot)).min(1.0);
                let icon_sz = (icon_sz * fit).max(24.0 * s);
                let slot = icon_sz + 14.0 * s * fit;
                let mut cx = side_pad + 20.0 * s;
                let item_y = top_headroom + (bar_h - icon_sz) * 0.5 - 1.5 * s;

                items.push(LayoutItem {
                    kind: DockItemKind::Launcher,
                    x: cx,
                    y: item_y,
                    w: icon_sz,
                    h: icon_sz,
                    tooltip: "Launchpad (All Apps)".to_string(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += slot;

                items.push(LayoutItem {
                    kind: DockItemKind::Divider,
                    x: cx + 2.0 * s,
                    y: top_headroom + 12.0 * s,
                    w: 1.4 * s,
                    h: bar_h - 24.0 * s,
                    tooltip: String::new(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += 14.0 * s;

                for (idx, e) in self.entries.iter().enumerate() {
                    let tip = if e.windows.len() > 1 {
                        format!("{} ({})", e.name, e.windows.len())
                    } else {
                        e.name.clone()
                    };
                    items.push(LayoutItem {
                        kind: DockItemKind::App(idx),
                        x: cx,
                        y: item_y,
                        w: icon_sz,
                        h: icon_sz,
                        tooltip: tip,
                        hover: 0.0,
                        bounce: 0.0,
                    });
                    cx += slot;
                }

                items.push(LayoutItem {
                    kind: DockItemKind::Divider,
                    x: cx + 2.0 * s,
                    y: top_headroom + 12.0 * s,
                    w: 1.4 * s,
                    h: bar_h - 24.0 * s,
                    tooltip: String::new(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += 14.0 * s;

                if cfg.show_status_pill {
                    items.push(LayoutItem {
                        kind: DockItemKind::StatusPill,
                        x: cx,
                        y: top_headroom + 9.0 * s,
                        w: status_w,
                        h: bar_h - 18.0 * s,
                        tooltip: "Quick Settings & Clock".to_string(),
                        hover: 0.0,
                        bounce: 0.0,
                    });
                    cx += status_w + 10.0 * s;
                }

                items.push(LayoutItem {
                    kind: DockItemKind::Trash,
                    x: cx,
                    y: item_y,
                    w: icon_sz,
                    h: icon_sz,
                    tooltip: "Recycle Bin".to_string(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += icon_sz + 20.0 * s;

                let pill_w = (cx - side_pad).min(mon_w - 24.0 * s);
                self.pill_rect = RectF {
                    X: side_pad,
                    Y: top_headroom,
                    Width: pill_w,
                    Height: bar_h,
                };
                self.pill_radius = (22.0 * s).min(bar_h * 0.48);
                self.win_w = (pill_w + side_pad * 2.0).round() as i32;
                self.win_h = (top_headroom + bar_h + bottom_shadow).round() as i32;
                self.win_x = mon_rect.left + ((mon_rect.right - mon_rect.left) - self.win_w) / 2;
                self.win_y =
                    mon_rect.bottom - bottom_margin.round() as i32 - (top_headroom + bar_h).round() as i32;
            }

            TaskbarStyle::Android => {
                let nav_sz = 32.0 * s;
                let fixed_overhead = 28.0 * s
                    + (nav_sz + 4.0 * s) * 2.0
                    + 10.0 * s
                    + 30.0 * s
                    + (if cfg.show_status_pill {
                        status_w + 18.0 * s
                    } else {
                        0.0
                    });
                let count = 1 + self.entries.len();
                let raw_tile = icon_sz + 4.0 * s;
                let raw_slot = raw_tile + 11.0 * s;
                let max_pill = (mon_w - 28.0 * s).max(360.0 * s);
                let avail_for_icons = (max_pill - fixed_overhead).max(120.0 * s);
                let fit = (avail_for_icons / (count as f32 * raw_slot)).min(1.0);
                let icon_sz = (icon_sz * fit).max(24.0 * s);
                let tile_sz = icon_sz + 4.0 * s * fit;
                let slot = tile_sz + 11.0 * s * fit;
                let mut cx = side_pad + 14.0 * s;
                let item_y = top_headroom + (bar_h - icon_sz) * 0.5 - 2.0 * s;
                let nav_y = top_headroom + (bar_h - nav_sz) * 0.5;

                items.push(LayoutItem {
                    kind: DockItemKind::Launcher,
                    x: cx,
                    y: top_headroom + (bar_h - tile_sz) * 0.5,
                    w: tile_sz,
                    h: tile_sz,
                    tooltip: "App Drawer".to_string(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += tile_sz + 10.0 * s;

                for (kind, tip) in [
                    (DockItemKind::AndroidHome, "Home (Desktop)"),
                    (DockItemKind::AndroidOverview, "Overview"),
                ] {
                    items.push(LayoutItem {
                        kind,
                        x: cx,
                        y: nav_y,
                        w: nav_sz,
                        h: nav_sz,
                        tooltip: tip.to_string(),
                        hover: 0.0,
                        bounce: 0.0,
                    });
                    cx += nav_sz + 4.0 * s;
                }

                items.push(LayoutItem {
                    kind: DockItemKind::Divider,
                    x: cx + 4.0 * s,
                    y: top_headroom + 14.0 * s,
                    w: 1.4 * s,
                    h: bar_h - 28.0 * s,
                    tooltip: String::new(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += 16.0 * s;

                let mut added_recent_div = false;
                for (idx, e) in self.entries.iter().enumerate() {
                    if !e.is_pinned && !added_recent_div {
                        added_recent_div = true;
                        items.push(LayoutItem {
                            kind: DockItemKind::Divider,
                            x: cx + 2.0 * s,
                            y: top_headroom + 14.0 * s,
                            w: 1.4 * s,
                            h: bar_h - 28.0 * s,
                            tooltip: String::new(),
                            hover: 0.0,
                            bounce: 0.0,
                        });
                        cx += 14.0 * s;
                    }
                    let tip = if e.windows.len() > 1 {
                        format!("{} ({})", e.name, e.windows.len())
                    } else {
                        e.name.clone()
                    };
                    items.push(LayoutItem {
                        kind: DockItemKind::App(idx),
                        x: cx,
                        y: item_y,
                        w: icon_sz,
                        h: icon_sz,
                        tooltip: tip,
                        hover: 0.0,
                        bounce: 0.0,
                    });
                    cx += slot;
                }

                if cfg.show_status_pill {
                    items.push(LayoutItem {
                        kind: DockItemKind::Divider,
                        x: cx + 2.0 * s,
                        y: top_headroom + 14.0 * s,
                        w: 1.4 * s,
                        h: bar_h - 28.0 * s,
                        tooltip: String::new(),
                        hover: 0.0,
                        bounce: 0.0,
                    });
                    cx += 14.0 * s;

                    items.push(LayoutItem {
                        kind: DockItemKind::StatusPill,
                        x: cx,
                        y: top_headroom + 9.0 * s,
                        w: status_w,
                        h: bar_h - 18.0 * s,
                        tooltip: "Quick Settings".to_string(),
                        hover: 0.0,
                        bounce: 0.0,
                    });
                    cx += status_w + 14.0 * s;
                } else if !self.entries.is_empty() {
                    cx += 3.0 * s;
                }

                let pill_w = (cx - side_pad).min(mon_w - 24.0 * s);
                self.pill_rect = RectF {
                    X: side_pad,
                    Y: top_headroom,
                    Width: pill_w,
                    Height: bar_h,
                };
                self.pill_radius = bar_h * 0.46;
                self.win_w = (pill_w + side_pad * 2.0).round() as i32;
                self.win_h = (top_headroom + bar_h + bottom_shadow).round() as i32;
                self.win_x = mon_rect.left + ((mon_rect.right - mon_rect.left) - self.win_w) / 2;
                self.win_y =
                    mon_rect.bottom - bottom_margin.round() as i32 - (top_headroom + bar_h).round() as i32;
            }

            TaskbarStyle::WindowsGlass | TaskbarStyle::NativeGlass | TaskbarStyle::Stock => {
                let outer_margin = 10.0 * s;
                let pill_w = (mon_w - outer_margin * 2.0 - side_pad * 2.0).max(480.0 * s);

                // Center cluster: Start + Search + Task View + Apps
                let center_count = 3 + self.entries.len();
                let left_reserved = 18.0 * s;
                let right_reserved = if cfg.show_status_pill {
                    status_w + 26.0 * s
                } else {
                    18.0 * s
                };
                let avail_center = (pill_w - left_reserved - right_reserved).max(160.0 * s);
                let raw_slot = icon_sz + 12.0 * s;
                let fit = (avail_center / (center_count as f32 * raw_slot)).min(1.0);
                let icon_sz = (icon_sz * fit).max(24.0 * s);
                let slot = icon_sz + 12.0 * s * fit;
                let item_y = top_headroom + (bar_h - icon_sz) * 0.5 - 1.5 * s;
                let center_w = center_count as f32 * slot - 12.0 * s * fit;
                let mut cx = (side_pad + (pill_w - center_w) * 0.5)
                    .clamp(side_pad + left_reserved, side_pad + pill_w - right_reserved - center_w);

                items.push(LayoutItem {
                    kind: DockItemKind::Launcher,
                    x: cx,
                    y: item_y,
                    w: icon_sz,
                    h: icon_sz,
                    tooltip: "Apps / Start (Shift-click for Win11 Start)".to_string(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += slot;

                items.push(LayoutItem {
                    kind: DockItemKind::WinSearch,
                    x: cx,
                    y: item_y,
                    w: icon_sz,
                    h: icon_sz,
                    tooltip: "Search (Win+S)".to_string(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += slot;

                items.push(LayoutItem {
                    kind: DockItemKind::WinTaskView,
                    x: cx,
                    y: item_y,
                    w: icon_sz,
                    h: icon_sz,
                    tooltip: "Task View (Win+Tab)".to_string(),
                    hover: 0.0,
                    bounce: 0.0,
                });
                cx += slot;

                for (idx, e) in self.entries.iter().enumerate() {
                    let tip = if e.windows.len() > 1 {
                        format!("{} ({})", e.name, e.windows.len())
                    } else {
                        e.name.clone()
                    };
                    items.push(LayoutItem {
                        kind: DockItemKind::App(idx),
                        x: cx,
                        y: item_y,
                        w: icon_sz,
                        h: icon_sz,
                        tooltip: tip,
                        hover: 0.0,
                        bounce: 0.0,
                    });
                    cx += slot;
                }

                // Right system tray pill
                if cfg.show_status_pill {
                    items.push(LayoutItem {
                        kind: DockItemKind::StatusPill,
                        x: side_pad + pill_w - status_w - 12.0 * s,
                        y: top_headroom + 9.0 * s,
                        w: status_w,
                        h: bar_h - 18.0 * s,
                        tooltip: "Quick Settings & Clock".to_string(),
                        hover: 0.0,
                        bounce: 0.0,
                    });
                }

                let _ = status_text;
                self.pill_rect = RectF {
                    X: side_pad,
                    Y: top_headroom,
                    Width: pill_w,
                    Height: bar_h,
                };
                self.pill_radius = 18.0 * s;
                self.win_w = (pill_w + side_pad * 2.0).round() as i32;
                self.win_h = (top_headroom + bar_h + bottom_shadow).round() as i32;
                self.win_x = mon_rect.left + ((mon_rect.right - mon_rect.left) - self.win_w) / 2;
                self.win_y =
                    mon_rect.bottom - bottom_margin.round() as i32 - (top_headroom + bar_h).round() as i32;
            }
        }

        // Preserve smooth hover continuity when window count doesn't break indexing
        for (i, item) in items.iter_mut().enumerate() {
            if let Some(&old) = old_hovers.get(i) {
                item.hover = old;
            }
        }
        self.items = items;

        let new_sig = (
            self.win_x + self.pill_rect.X.round() as i32,
            self.win_y + self.pill_rect.Y.round() as i32,
            self.pill_rect.Width.round() as i32,
            self.pill_rect.Height.round() as i32,
            cfg.glass_quality.is_high(),
        );
        if force_backdrop || new_sig != self.last_pill_sig {
            self.last_pill_sig = new_sig;
            self.sync_backdrop_window(cfg);
        }
    }

    fn sync_backdrop_window(&mut self, cfg: &AppConfig) {
        self.last_bd_offset = 0;
        let bw = (self.pill_rect.Width.round() as i32 - 6).max(12);
        let bh = (self.pill_rect.Height.round() as i32 - 6).max(12);
        let r = (self.pill_radius - 2.5 * self.scale).round().max(4.0) as i32;
        let palette = cfg.material.glass_colors();
        unsafe {
            let rgn = CreateRoundRectRgn(0, 0, bw + 1, bh + 1, r * 2, r * 2);
            SetWindowRgn(self.backdrop_hwnd, rgn, TRUE);
            set_window_composition_accent(
                self.backdrop_hwnd,
                ACCENT_ENABLE_ACRYLICBLURBEHIND,
                0,
                palette.dwm_abgr,
            );
            SetWindowPos(
                self.backdrop_hwnd,
                HWND_TOPMOST,
                self.win_x + self.pill_rect.X.round() as i32 + 3,
                self.win_y + self.pill_rect.Y.round() as i32 + 3,
                bw,
                bh,
                SWP_NOACTIVATE,
            );
        }
    }

    pub fn render(&mut self, cfg: &AppConfig) {
        if !cfg.style.is_custom_dock() {
            return;
        }
        let s = self.scale;
        let palette = cfg.material.glass_colors();
        let base_pill = self.pill_rect;
        let radius = self.pill_radius;
        let style = cfg.style;
        let hovered_idx = self.hovered_item;
        let entries = &self.entries;
        let items = &self.items;
        let status = &self.status;
        let spot_x = self.spot_x;
        let spot_w = self.spot_w;
        let spot_alpha = self.spot_alpha;
        let tip_alpha = self.tip_alpha;

        // Compute gentle horizontal wave push for Mac style inside static pill padding
        // so neighboring icons part cleanly WITHOUT mutating the backdrop/glass pill size.
        let n = items.len();
        let mut pushes = vec![0.0f32; n];
        if style == TaskbarStyle::Mac {
            let mut extras = vec![0.0f32; n];
            for (i, it) in items.iter().enumerate() {
                if !matches!(it.kind, DockItemKind::Divider | DockItemKind::StatusPill) {
                    extras[i] = it.w * it.hover * 0.42;
                }
            }
            let raw_sum = extras.iter().sum::<f32>();
            let max_budget = 22.0 * s;
            let scale_push = if raw_sum > max_budget && raw_sum > 0.01 {
                max_budget / raw_sum
            } else {
                1.0
            };
            let clamped_sum = raw_sum * scale_push;
            let mut cum = 0.0f32;
            for i in 0..n {
                let ex = extras[i] * scale_push;
                pushes[i] = cum + ex * 0.5 - clamped_sum * 0.5;
                cum += ex;
            }
        }
        let pill = base_pill;

        self.surface.render_with_cached_pill_q(
            self.win_w,
            self.win_h,
            pill,
            radius,
            cfg.material,
            cfg.glass_quality,
            style,
            s,
            None,
            |gfx| unsafe {
                let mut hovered_tip: Option<(f32, f32, &str)> = None;

                // Subtle gliding spotlight behind hovered Mac item (follows horizontal wave push!)
                if spot_alpha > 0.02 && spot_w > 4.0 && style == TaskbarStyle::Mac {
                    let spot_shift = hovered_idx
                        .and_then(|hi| pushes.get(hi).copied())
                        .unwrap_or(0.0);
                    let sa = (spot_alpha * 30.0).round() as u8;
                    let sy = pill.Y + 8.0 * s;
                    let sh = pill.Height - 16.0 * s;
                    fill_round_rect(
                        gfx,
                        spot_x + spot_shift - 3.0 * s,
                        sy,
                        spot_w + 6.0 * s,
                        sh,
                        18.0 * s,
                        argb(sa, 255, 255, 255),
                    );
                }

                for (idx, item) in items.iter().enumerate() {
                    let h = item.hover;
                    let bounce = item.bounce;
                    let ix = item.x + pushes[idx];

                    match &item.kind {
                        DockItemKind::Divider => {
                            fill_round_rect(
                                gfx,
                                ix,
                                item.y,
                                item.w,
                                item.h,
                                item.w * 0.5,
                                argb(76, 255, 255, 255),
                            );
                        }
                        DockItemKind::StatusPill => {
                            let bg_a = 34 + (h * 34.0) as u8;
                            fill_round_rect(
                                gfx,
                                ix,
                                item.y,
                                item.w,
                                item.h,
                                item.h * 0.5,
                                argb(bg_a, 255, 255, 255),
                            );
                            draw_round_rect(
                                gfx,
                                ix,
                                item.y,
                                item.w,
                                item.h,
                                item.h * 0.5,
                                argb(96, 255, 255, 255),
                                1.0 * s,
                            );

                            let icons_w = draw_status_cluster_icons(
                                gfx,
                                ix + 11.0 * s,
                                item.y,
                                item.h,
                                s,
                                status.online,
                                status.volume_pct,
                                status.muted,
                                status.battery_pct,
                                status.battery_charging,
                            );
                            let tx = ix + 11.0 * s + icons_w + 4.0 * s;
                            let tw = (ix + item.w - 10.0 * s - tx).max(20.0 * s);
                            if style == TaskbarStyle::WindowsGlass {
                                let tfont = GpFontGuard::new(
                                    "Segoe UI Variable Text",
                                    11.0 * s,
                                    true,
                                    STRING_ALIGNMENT_FAR,
                                    STRING_ALIGNMENT_CENTER,
                                    false,
                                );
                                draw_text(
                                    gfx,
                                    &status.time_str,
                                    &tfont,
                                    RectF {
                                        X: tx,
                                        Y: item.y + 3.0 * s,
                                        Width: tw,
                                        Height: item.h * 0.48,
                                    },
                                    palette.text_primary,
                                );
                                let dfont = GpFontGuard::new(
                                    "Segoe UI Variable Text",
                                    9.8 * s,
                                    false,
                                    STRING_ALIGNMENT_FAR,
                                    STRING_ALIGNMENT_CENTER,
                                    false,
                                );
                                draw_text(
                                    gfx,
                                    &status.date_str,
                                    &dfont,
                                    RectF {
                                        X: tx,
                                        Y: item.y + item.h * 0.46,
                                        Width: tw,
                                        Height: item.h * 0.46,
                                    },
                                    palette.text_secondary,
                                );
                            } else {
                                let tfont = GpFontGuard::new(
                                    "Segoe UI Variable Text",
                                    11.5 * s,
                                    true,
                                    STRING_ALIGNMENT_FAR,
                                    STRING_ALIGNMENT_CENTER,
                                    false,
                                );
                                draw_text(
                                    gfx,
                                    &status.time_str,
                                    &tfont,
                                    RectF {
                                        X: tx,
                                        Y: item.y,
                                        Width: tw,
                                        Height: item.h,
                                    },
                                    palette.text_primary,
                                );
                            }
                        }
                        _ => {
                            // Interactive Icon Item
                            let bounce_lift = if bounce > 0.005 {
                                let phase = 1.0 - bounce;
                                (phase * std::f32::consts::PI * 2.5).sin().abs() * bounce * 15.0 * s
                            } else {
                                0.0
                            };
                            let (mag, lift) = match style {
                                TaskbarStyle::Mac => (h + bounce * 0.06, h * 15.0 * s + bounce_lift),
                                TaskbarStyle::Android => {
                                    (h * 0.06 + bounce * 0.06, h * 2.2 * s + bounce_lift * 0.6)
                                }
                                _ => (h * 0.05 + bounce * 0.06, h * 2.0 * s + bounce_lift * 0.6),
                            };
                            let draw_sz = item.w * (1.0 + mag);
                            let cx = ix + item.w * 0.5;
                            let dx = cx - draw_sz * 0.5;
                            let dy = item.y + (item.h - draw_sz) - lift + (draw_sz - item.h) * 0.35;

                            let mut is_running = false;
                            let mut is_focused = false;
                            let mut win_count = 0usize;
                            if let DockItemKind::App(eidx) = item.kind {
                                if let Some(entry) = entries.get(eidx) {
                                    win_count = entry.windows.len();
                                    is_running = win_count > 0;
                                    is_focused = entry.is_active;
                                }
                            }

                            // Unified single Hover / Active plate (follows subtle hover lift cleanly so icons never poke outside borders)
                            if style != TaskbarStyle::Mac {
                                let pad_p = 4.5 * s;
                                let plate_r = if style == TaskbarStyle::Android {
                                    13.5 * s
                                } else {
                                    11.5 * s
                                };
                                let px0 = (dx - pad_p).min(ix - pad_p);
                                let py0 = (dy - pad_p * 0.9).min(item.y - pad_p * 0.7);
                                let pw0 = (draw_sz + pad_p * 2.0).max(item.w + pad_p * 2.0);
                                let ph0 = (draw_sz + pad_p * 1.8).max(item.h + pad_p * 1.4);
                                let is_android_app =
                                    style == TaskbarStyle::Android && matches!(item.kind, DockItemKind::App(_));

                                if is_focused {
                                    fill_round_rect(gfx, px0, py0, pw0, ph0, plate_r, argb(56, 255, 255, 255));
                                    draw_round_rect(
                                        gfx,
                                        px0,
                                        py0,
                                        pw0,
                                        ph0,
                                        plate_r,
                                        argb(128, 255, 255, 255),
                                        1.0 * s,
                                    );
                                } else if h > 0.02 || is_android_app {
                                    let base_a = if is_android_app { 24.0 } else { 0.0 };
                                    let ha = (base_a + h * 42.0).round().clamp(0.0, 255.0) as u8;
                                    fill_round_rect(gfx, px0, py0, pw0, ph0, plate_r, argb(ha, 255, 255, 255));
                                    if h > 0.05 {
                                        let ba = (h * 98.0).round() as u8;
                                        draw_round_rect(
                                            gfx,
                                            px0,
                                            py0,
                                            pw0,
                                            ph0,
                                            plate_r,
                                            argb(ba, 255, 255, 255),
                                            1.0 * s,
                                        );
                                    }
                                }
                            }

                            match &item.kind {
                                DockItemKind::Launcher => match style {
                                    TaskbarStyle::Mac => draw_mac_launchpad_icon(gfx, dx, dy, draw_sz),
                                    TaskbarStyle::Android => {
                                        draw_android_drawer_icon(gfx, dx, dy, draw_sz)
                                    }
                                    _ => draw_windows_logo_icon(gfx, dx, dy, draw_sz),
                                },
                                DockItemKind::AndroidHome => {
                                    draw_android_nav_icon(gfx, 1, dx, dy, draw_sz)
                                }
                                DockItemKind::AndroidOverview => {
                                    draw_android_nav_icon(gfx, 2, dx, dy, draw_sz)
                                }
                                DockItemKind::WinSearch => draw_search_icon(gfx, dx, dy, draw_sz),
                                DockItemKind::WinTaskView => {
                                    draw_win_taskview_icon(gfx, dx, dy, draw_sz)
                                }
                                DockItemKind::Trash => draw_mac_trash_icon(gfx, dx, dy, draw_sz),
                                DockItemKind::App(eidx) => {
                                    if let Some(entry) = entries.get(*eidx) {
                                        draw_app_icon(
                                            gfx,
                                            entry.icon.as_deref(),
                                            &entry.name,
                                            dx,
                                            dy,
                                            draw_sz,
                                            None,
                                        );
                                    }
                                }
                                _ => {}
                            }

                            // Active & Running indicators
                            if is_running {
                                let ind_y = pill.Y + pill.Height - 7.0 * s;
                                match style {
                                    TaskbarStyle::Mac => {
                                        let dot_w = if is_focused { 6.0 * s } else { 4.2 * s };
                                        let col = if is_focused {
                                            palette.accent
                                        } else {
                                            argb(225, 240, 246, 255)
                                        };
                                        fill_round_rect(
                                            gfx,
                                            cx - dot_w * 0.5,
                                            ind_y,
                                            dot_w,
                                            4.2 * s,
                                            2.1 * s,
                                            col,
                                        );
                                    }
                                    TaskbarStyle::Android | TaskbarStyle::WindowsGlass => {
                                        let ind_w = if is_focused { 16.0 * s } else { 6.5 * s };
                                        let col = if is_focused {
                                            palette.accent
                                        } else {
                                            argb(190, 235, 244, 255)
                                        };
                                        fill_round_rect(
                                            gfx,
                                            cx - ind_w * 0.5,
                                            ind_y,
                                            ind_w,
                                            3.0 * s,
                                            1.5 * s,
                                            col,
                                        );
                                    }
                                    _ => {}
                                }
                            }

                            // Multi-window count pill badge
                            if win_count > 1 {
                                let bw = 15.0 * s;
                                let bh = 13.0 * s;
                                fill_round_rect(
                                    gfx,
                                    dx + draw_sz - bw * 0.75,
                                    dy - 2.0 * s,
                                    bw,
                                    bh,
                                    bh * 0.5,
                                    palette.accent,
                                );
                                let bfont = GpFontGuard::new(
                                    "Segoe UI Variable Text",
                                    9.0 * s,
                                    true,
                                    STRING_ALIGNMENT_CENTER,
                                    STRING_ALIGNMENT_CENTER,
                                    false,
                                );
                                draw_text(
                                    gfx,
                                    &win_count.min(9).to_string(),
                                    &bfont,
                                    RectF {
                                        X: dx + draw_sz - bw * 0.75,
                                        Y: dy - 2.0 * s,
                                        Width: bw,
                                        Height: bh,
                                    },
                                    argb(255, 10, 14, 24),
                                );
                            }

                            if hovered_idx == Some(idx) && !item.tooltip.is_empty() {
                                hovered_tip = Some((cx, dy - 8.0 * s, item.tooltip.as_str()));
                            }
                        }
                    }
                }

                // Floating Liquid Glass Tooltip Pill above hovered item (smooth rise + fade)
                if let Some((cx, tip_bottom, text)) = hovered_tip {
                    let ta = tip_alpha.clamp(0.0, 1.0);
                    if ta > 0.05 {
                        let tfont = GpFontGuard::new(
                            "Segoe UI Variable Text",
                            12.0 * s,
                            true,
                            STRING_ALIGNMENT_CENTER,
                            STRING_ALIGNMENT_CENTER,
                            true,
                        );
                        let tw = (measure_text_width(gfx, text, &tfont) + 22.0 * s)
                            .clamp(58.0 * s, 260.0 * s);
                        let th = 26.0 * s;
                        let tx = (cx - tw * 0.5).clamp(4.0 * s, self.win_w as f32 - tw - 4.0 * s);
                        let slide_dy = (1.0 - ta) * 7.0 * s;
                        let ty = (tip_bottom - th + slide_dy).max(2.0 * s);

                        let tip_rect = RectF {
                            X: tx,
                            Y: ty,
                            Width: tw,
                            Height: th,
                        };
                        let bg_a = (ta * 228.0).round() as u8;
                        let mut bg_brush: *mut GpLineGradient = std::ptr::null_mut();
                        if (gdip().create_line_brush_rect)(
                            &tip_rect,
                            argb(bg_a, 34, 40, 56),
                            argb(bg_a, 18, 22, 34),
                            LINEAR_GRADIENT_VERTICAL,
                            WRAP_MODE_TILE_FLIP_XY,
                            &mut bg_brush,
                        ) == 0
                            && !bg_brush.is_null()
                        {
                            if let Some(p) =
                                crate::glass::create_round_rect_path(tx, ty, tw, th, th * 0.5)
                            {
                                let _g = GpBrushGuard(bg_brush);
                                (gdip().fill_path)(gfx, bg_brush, p.0);
                            }
                        }
                        draw_round_rect(
                            gfx,
                            tx,
                            ty,
                            tw,
                            th,
                            th * 0.5,
                            argb((ta * 150.0).round() as u8, 255, 255, 255),
                            1.0 * s,
                        );
                        draw_text(
                            gfx,
                            text,
                            &tfont,
                            tip_rect,
                            argb((ta * 255.0).round() as u8, 255, 255, 255),
                        );
                    }
                }
            },
        );

        let et = self.enter_anim.clamp(0.0, 1.0);
        let hide_p = self.auto_hide_progress.clamp(0.0, 1.0);
        let enter_dy = if et < 0.999 {
            let ease = 1.0 - (1.0 - et).powi(3);
            ((1.0 - ease) * 24.0 * self.scale).round() as i32
        } else {
            0
        };
        let hide_dy = if hide_p > 0.001 {
            let hease = hide_p * hide_p * (3.0 - 2.0 * hide_p);
            (hease * (self.pill_rect.Height + 22.0 * self.scale)).round() as i32
        } else {
            0
        };
        let dy = enter_dy + hide_dy;
        let enter_a = if et < 0.999 {
            (1.0 - (1.0 - et).powi(3)).clamp(0.06, 1.0)
        } else {
            1.0
        };
        let hide_a = (1.0 - hide_p * 0.92).clamp(0.0, 1.0);
        let alpha = ((enter_a * hide_a) * 255.0).round().clamp(0.0, 255.0) as u8;

        if dy != self.last_bd_offset {
            unsafe {
                SetWindowPos(
                    self.backdrop_hwnd,
                    HWND_TOPMOST,
                    self.win_x + pill.X.round() as i32 + 3,
                    self.win_y + dy + pill.Y.round() as i32 + 3,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE,
                );
            }
            self.last_bd_offset = dy;
        }
        if dy != 0 || alpha < 255 {
            self.surface.present_to_layered_window_alpha(
                self.surface_hwnd,
                self.win_x,
                self.win_y + dy,
                alpha,
            );
        } else {
            self.surface
                .present_to_layered_window(self.surface_hwnd, self.win_x, self.win_y);
        }
    }

    fn hit_test(&self, px: i32, py: i32) -> Option<usize> {
        let fx = px as f32;
        let fy = py as f32;
        if fy < self.pill_rect.Y - 12.0 * self.scale
            || fy > self.pill_rect.Y + self.pill_rect.Height + 4.0 * self.scale
        {
            return None;
        }
        for (i, item) in self.items.iter().enumerate() {
            if matches!(item.kind, DockItemKind::Divider) {
                continue;
            }
            let pad = 5.0 * self.scale;
            if fx >= item.x - pad
                && fx <= item.x + item.w + pad
                && fy >= item.y - 10.0 * self.scale
                && fy <= self.pill_rect.Y + self.pill_rect.Height
            {
                return Some(i);
            }
        }
        None
    }

    fn update_hover_targets(&mut self, cfg: &AppConfig, dt: f32) {
        let max_mag = cfg.magnification;
        if self.enter_anim < 1.0 {
            self.enter_anim = (self.enter_anim + dt / 0.20).min(1.0);
        }
        if let Some(hi) = self.hovered_item {
            if let Some(item) = self.items.get(hi) {
                if !matches!(item.kind, DockItemKind::StatusPill | DockItemKind::Divider) {
                    if self.spot_alpha < 0.05 {
                        self.spot_x = item.x;
                        self.spot_w = item.w;
                    } else {
                        self.spot_x = damp(self.spot_x, item.x, 22.0, dt);
                        self.spot_w = damp(self.spot_w, item.w, 22.0, dt);
                    }
                    self.spot_alpha = damp(self.spot_alpha, 1.0, 22.0, dt);
                } else {
                    self.spot_alpha = damp(self.spot_alpha, 0.0, 18.0, dt);
                }
                self.tip_alpha = damp(self.tip_alpha, 1.0, 20.0, dt);
            }
        } else {
            self.spot_alpha = damp(self.spot_alpha, 0.0, 18.0, dt);
            self.tip_alpha = damp(self.tip_alpha, 0.0, 22.0, dt);
        }

        let bounce_decay = (-8.5 * dt).exp();
        for (idx, item) in self.items.iter_mut().enumerate() {
            if matches!(item.kind, DockItemKind::Divider) {
                continue;
            }
            item.bounce *= bounce_decay;
            if !self.mouse_inside {
                item.hover = damp(item.hover, 0.0, 20.0, dt);
                continue;
            }
            let target = match cfg.style {
                TaskbarStyle::Mac if !matches!(item.kind, DockItemKind::StatusPill) => {
                    if max_mag > 0.01 {
                        let cx = item.x + item.w * 0.5;
                        let dist = (self.mouse_x - cx).abs() / (item.w * 1.45);
                        if dist < 2.2 {
                            max_mag * (-dist * dist * 1.85).exp()
                        } else {
                            0.0
                        }
                    } else if self.hovered_item == Some(idx) {
                        0.12
                    } else {
                        0.0
                    }
                }
                _ => {
                    if self.hovered_item == Some(idx) {
                        1.0
                    } else {
                        0.0
                    }
                }
            };
            item.hover = damp(item.hover, target, 24.0, dt);
        }
    }

    fn any_anim_active(&self, cfg: &AppConfig) -> bool {
        if self.enter_anim < 0.999 {
            return true;
        }
        if cfg.auto_hide_always {
            let mut pt = POINT::default();
            unsafe { GetCursorPos(&mut pt) };
            let near_bottom = pt.y >= self.mon_rect.bottom - 5
                && pt.x >= self.win_x - 32
                && pt.x <= self.win_x + self.win_w + 32;
            let now = unsafe { GetTickCount64() };
            let keep = self.mouse_inside
                || near_bottom
                || (self.last_leave_ms != 0 && now.saturating_sub(self.last_leave_ms) < 600);
            let target_hide = if keep { 0.0 } else { 1.0 };
            if (self.auto_hide_progress - target_hide).abs() > 0.015 {
                return true;
            }
        } else if self.auto_hide_progress > 0.015 {
            return true;
        }
        let target_tip = if self.hovered_item.is_some() { 1.0 } else { 0.0 };
        if (self.tip_alpha - target_tip).abs() > 0.02 {
            return true;
        }
        let target_spot = match self.hovered_item.and_then(|i| self.items.get(i)) {
            Some(it) if !matches!(it.kind, DockItemKind::StatusPill | DockItemKind::Divider) => 1.0,
            _ => 0.0,
        };
        if (self.spot_alpha - target_spot).abs() > 0.02 {
            return true;
        }
        if target_spot > 0.5 {
            if let Some(it) = self.hovered_item.and_then(|i| self.items.get(i)) {
                if (self.spot_x - it.x).abs() > 0.5 {
                    return true;
                }
            }
        }
        for (idx, item) in self.items.iter().enumerate() {
            if matches!(item.kind, DockItemKind::Divider) {
                continue;
            }
            if item.bounce > 0.02 {
                return true;
            }
            let target = if !self.mouse_inside {
                0.0
            } else if cfg.style == TaskbarStyle::Mac
                && !matches!(item.kind, DockItemKind::StatusPill)
            {
                if cfg.magnification > 0.01 {
                    let cx = item.x + item.w * 0.5;
                    let dist = (self.mouse_x - cx).abs() / (item.w * 1.45);
                    if dist < 2.2 {
                        cfg.magnification * (-dist * dist * 1.85).exp()
                    } else {
                        0.0
                    }
                } else if self.hovered_item == Some(idx) {
                    0.12
                } else {
                    0.0
                }
            } else if self.hovered_item == Some(idx) {
                1.0
            } else {
                0.0
            };
            if (item.hover - target).abs() > 0.008 {
                return true;
            }
        }
        false
    }

    fn ensure_anim_timer(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_anim_secs = qpc_now_secs();
            if !self.hi_res_held {
                acquire_high_res_timer();
                self.hi_res_held = true;
            }
            unsafe {
                SetTimer(self.surface_hwnd, TIMER_ANIM, 8, std::ptr::null());
            }
        }
    }

    fn stop_anim_timer(&mut self) {
        if self.anim_running && !self.surface_hwnd.is_null() {
            unsafe { KillTimer(self.surface_hwnd, TIMER_ANIM) };
            self.anim_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
    }

    pub fn handle_mouse_move(&mut self, px: i32, py: i32, cfg: &AppConfig) {
        if !self.mouse_inside {
            self.mouse_inside = true;
            unsafe {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.surface_hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
        }
        self.mouse_x = px as f32;
        self.mouse_y = py as f32;
        let hit = self.hit_test(px, py);
        let hit_changed = hit != self.hovered_item;
        self.hovered_item = hit;
        if self.anim_running {
            // High-res timer drives every animation frame cleanly without 1000Hz mouse redraw storms.
            return;
        }
        if hit_changed || cfg.style == TaskbarStyle::Mac {
            self.update_hover_targets(cfg, 0.016);
            self.render(cfg);
            if self.any_anim_active(cfg) {
                self.ensure_anim_timer();
            }
        }
    }

    pub fn handle_mouse_leave(&mut self, cfg: &AppConfig) {
        self.mouse_inside = false;
        self.hovered_item = None;
        self.last_leave_ms = unsafe { GetTickCount64() };
        if self.anim_running {
            return;
        }
        self.update_hover_targets(cfg, 0.016);
        self.render(cfg);
        if self.any_anim_active(cfg) {
            self.ensure_anim_timer();
        }
    }

    pub fn handle_anim_tick(&mut self, cfg: &AppConfig) {
        let now_s = qpc_now_secs();
        let dt = if self.last_anim_secs > 0.0 {
            (now_s - self.last_anim_secs).clamp(0.002, 0.045) as f32
        } else {
            0.016
        };
        self.last_anim_secs = now_s;

        if cfg.auto_hide_always {
            let mut pt = POINT::default();
            unsafe { GetCursorPos(&mut pt) };
            let near_bottom = pt.y >= self.mon_rect.bottom - 5
                && pt.x >= self.win_x - 32
                && pt.x <= self.win_x + self.win_w + 32;
            let now = unsafe { GetTickCount64() };
            let target_hide = if self.mouse_inside
                || near_bottom
                || (self.last_leave_ms != 0 && now.saturating_sub(self.last_leave_ms) < 600)
            {
                0.0
            } else {
                1.0
            };
            self.auto_hide_progress = damp(self.auto_hide_progress, target_hide, 15.0, dt);
        } else {
            self.auto_hide_progress = damp(self.auto_hide_progress, 0.0, 18.0, dt);
        }
        self.update_hover_targets(cfg, dt);
        self.render(cfg);
        if !self.any_anim_active(cfg) {
            // Snap cleanly & sleep at 0% GPU!
            self.enter_anim = 1.0;
            if !cfg.auto_hide_always {
                self.auto_hide_progress = 0.0;
            } else {
                let target_hide = if self.mouse_inside { 0.0 } else { 1.0 };
                self.auto_hide_progress = target_hide;
            }
            self.tip_alpha = if self.hovered_item.is_some() { 1.0 } else { 0.0 };
            if self.hovered_item.is_none() {
                self.spot_alpha = 0.0;
            }
            for (idx, item) in self.items.iter_mut().enumerate() {
                item.bounce = 0.0;
                if !self.mouse_inside {
                    item.hover = 0.0;
                } else if cfg.style != TaskbarStyle::Mac {
                    item.hover = if self.hovered_item == Some(idx) {
                        1.0
                    } else {
                        0.0
                    };
                }
            }
            self.sync_backdrop_window(cfg);
            self.render(cfg);
            self.stop_anim_timer();
        }
    }

    pub fn handle_scroll(&mut self, px: i32, py: i32, delta: i16) {
        let Some(idx) = self.hit_test(px, py) else {
            return;
        };
        if matches!(self.items[idx].kind, DockItemKind::StatusPill) {
            let step = if delta > 0 { 4isize } else { -4isize };
            unsafe { PostMessageW(self.notify_hwnd, WM_APP_VOLUME_DELTA, 0, step) };
        }
    }

    pub fn handle_click(&mut self, px: i32, py: i32, middle: bool, cfg: &AppConfig) {
        let Some(idx) = self.hit_test(px, py) else {
            return;
        };
        if let Some(item) = self.items.get_mut(idx) {
            item.bounce = 1.0;
            self.ensure_anim_timer();
        }

        let shift = unsafe { (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 };
        let kind = self.items[idx].kind.clone();
        match kind {
            DockItemKind::Launcher => {
                if shift {
                    send_single_key(VK_LWIN);
                } else {
                    unsafe { PostMessageW(self.notify_hwnd, WM_APP_TOGGLE_DRAWER, 0, 0) };
                }
            }
            DockItemKind::AndroidHome => send_win_combo(VK_D),
            DockItemKind::AndroidOverview | DockItemKind::WinTaskView => send_win_combo(VK_TAB),
            DockItemKind::WinSearch => send_win_combo(VK_S),
            DockItemKind::StatusPill => {
                if shift {
                    send_win_combo(VK_N);
                } else {
                    unsafe {
                        PostMessageW(self.notify_hwnd, WM_APP_TOGGLE_CONTROL_PANEL, 0, 0);
                    }
                }
            }
            DockItemKind::Trash => launch_app("shell:RecycleBinFolder", false),
            DockItemKind::App(eidx) => {
                if let Some(entry) = self.entries.get(eidx) {
                    if middle || shift {
                        launch_app(&entry.target, entry.is_aumid);
                    } else {
                        unsafe { PostMessageW(self.notify_hwnd, WM_APP_DOCK_APP_CLICK, eidx, 0) };
                    }
                }
            }
            DockItemKind::Divider => {}
        }
        self.render(cfg);
    }

    pub fn handle_right_click(
        &mut self,
        px: i32,
        py: i32,
        cfg: &mut AppConfig,
        icons: &mut IconCache,
    ) {
        let hit = self.hit_test(px, py);
        let hit_entry_idx = hit.and_then(|idx| match self.items[idx].kind {
            DockItemKind::App(eidx) => Some(eidx),
            _ => None,
        });
        let app_entry = hit_entry_idx.and_then(|eidx| self.entries.get(eidx).cloned());

        unsafe {
            let hmenu = CreatePopupMenu();
            if let Some(ref e) = app_entry {
                let open_str = if e.windows.is_empty() {
                    format!("Open {}", e.name)
                } else {
                    format!("Focus {}", e.name)
                };
                let open_lbl = to_wide(&open_str);
                let new_lbl = to_wide("New Window");
                let pin_lbl = to_wide(if e.is_pinned {
                    "Unpin from Dock"
                } else {
                    "Pin to Dock"
                });
                AppendMenuW(hmenu, MF_STRING, 101, open_lbl.as_ptr());
                if !e.windows.is_empty() {
                    let min_lbl = to_wide("Minimize (Mac Animation)");
                    let max_lbl = to_wide("Maximize / Restore (Mac Animation)");
                    AppendMenuW(hmenu, MF_STRING, 105, min_lbl.as_ptr());
                    AppendMenuW(hmenu, MF_STRING, 106, max_lbl.as_ptr());
                }
                AppendMenuW(hmenu, MF_STRING, 102, new_lbl.as_ptr());
                AppendMenuW(hmenu, MF_STRING, 103, pin_lbl.as_ptr());
                if !e.windows.is_empty() {
                    let close_lbl = to_wide(if e.windows.len() > 1 {
                        "Close All Windows"
                    } else {
                        "Close Window"
                    });
                    AppendMenuW(hmenu, MF_STRING, 104, close_lbl.as_ptr());
                }
                AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
            }

            let add_style = |id: usize, name: &str, active: bool| {
                let w = to_wide(name);
                let flags = MF_STRING | if active { MF_CHECKED } else { 0 };
                AppendMenuW(hmenu, flags, id, w.as_ptr());
            };
            add_style(201, "Mac Style (Liquid Glass Dock)", cfg.style == TaskbarStyle::Mac);
            add_style(
                202,
                "Android Style (Liquid Glass Bar)",
                cfg.style == TaskbarStyle::Android,
            );
            add_style(
                203,
                "Windows Glass (Floating Bar)",
                cfg.style == TaskbarStyle::WindowsGlass,
            );
            add_style(
                204,
                "Native Windows Glass",
                cfg.style == TaskbarStyle::NativeGlass,
            );
            add_style(
                205,
                "Restore Stock Windows Taskbar",
                cfg.style == TaskbarStyle::Stock,
            );
            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
            add_style(
                208,
                "High Quality Liquid Glass",
                cfg.glass_quality == GlassQuality::High,
            );
            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
            let undo_lbl = to_wide("Undo Last Change");
            let rb_lbl = to_wide("Rollback to Original Windows");
            AppendMenuW(hmenu, MF_STRING, 206, undo_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 207, rb_lbl.as_ptr());
            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
            let st_lbl = to_wide("Open Liquid Glass Studio...");
            let ex_lbl = to_wide("Exit (Restore Taskbar)");
            AppendMenuW(hmenu, MF_STRING, 301, st_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 302, ex_lbl.as_ptr());

            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.surface_hwnd);
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.surface_hwnd,
                std::ptr::null(),
            );
            DestroyMenu(hmenu);

            match cmd {
                101 => {
                    if let Some(eidx) = hit_entry_idx {
                        PostMessageW(self.notify_hwnd, WM_APP_DOCK_APP_CLICK, eidx, 0);
                    }
                }
                105 => {
                    if let Some(eidx) = hit_entry_idx {
                        PostMessageW(self.notify_hwnd, WM_APP_DOCK_APP_CLICK, eidx, 1);
                    }
                }
                106 => {
                    if let Some(eidx) = hit_entry_idx {
                        PostMessageW(self.notify_hwnd, WM_APP_DOCK_APP_CLICK, eidx, 2);
                    }
                }
                102 => {
                    if let Some(ref e) = app_entry {
                        launch_app(&e.target, e.is_aumid);
                    }
                }
                103 => {
                    if let Some(ref e) = app_entry {
                        if e.is_pinned {
                            cfg.pinned_apps.retain(|p| p.id != e.id);
                        } else {
                            cfg.pinned_apps.push(PinnedApp {
                                id: e.id.clone(),
                                name: e.name.clone(),
                                target: e.target.clone(),
                                is_aumid: e.is_aumid,
                            });
                        }
                        cfg.save();
                        self.refresh_windows_and_redraw(cfg, icons, true);
                    }
                }
                104 => {
                    if let Some(ref e) = app_entry {
                        for w in &e.windows {
                            close_window(w.hwnd);
                        }
                    }
                }
                201..=205 => {
                    PostMessageW(self.notify_hwnd, WM_APP_SET_STYLE_ID, (cmd - 201) as usize, 0);
                }
                206 => {
                    PostMessageW(self.notify_hwnd, WM_APP_UNDO_CHANGE, 0, 0);
                }
                207 => {
                    PostMessageW(self.notify_hwnd, WM_APP_FULL_ROLLBACK, 0, 0);
                }
                208 => {
                    PostMessageW(self.notify_hwnd, WM_APP_TOGGLE_GLASS_QUALITY, 0, 0);
                }
                301 => {
                    PostMessageW(self.notify_hwnd, WM_APP_OPEN_STUDIO, 0, 0);
                }
                302 => {
                    PostMessageW(self.notify_hwnd, WM_APP_EXIT_APP, 0, 0);
                }
                _ => {}
            }
        }
    }
}

fn damp(cur: f32, target: f32, lambda: f32, dt: f32) -> f32 {
    let factor = 1.0 - (-lambda * dt.max(0.0005)).exp();
    cur + (target - cur) * factor
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn surface_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE;
    }
    if msg == 0x0081 {
        let cs = &*(lparam as *const crate::drawer::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return TRUE as LRESULT;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockController;
    if !ptr.is_null() {
        let dock = &*ptr;
        let notify = dock.notify_hwnd;
        if msg == WM_SETCURSOR {
            let cur = if dock.hovered_item.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            return TRUE as LRESULT;
        }
        match msg {
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP
            | WM_MOUSEWHEEL | WM_TIMER => {
                PostMessageW(notify, DOCK_FWD_BASE + (msg & 0x3FF), wparam, lparam);
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
