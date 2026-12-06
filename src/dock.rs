use crate::apps::{
    build_dock_entries, close_window, enumerate_live_windows, is_fullscreen_active_on_monitor,
    launch_app, primary_monitor_rects, DockAppEntry, IconCache, SystemStatus,
};
use crate::config::{AppConfig, DockSize, GlassQuality, PinnedApp, TaskbarStyle};
use crate::glass::{
    argb, draw_android_drawer_icon, draw_android_nav_icon, draw_app_icon, draw_glyph_bell,
    draw_glyph_chevron_up, draw_mac_launchpad_icon, draw_mac_trash_icon, draw_round_rect,
    draw_search_icon, draw_status_cluster_icons, draw_text, draw_win_taskview_icon,
    draw_windows_logo_icon, fill_round_rect, measure_text_width, GlassAppearance, GpBrushGuard,
    GpFontGuard, LayeredSurface,
};
use crate::win32::*;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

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
pub const WM_APP_OPEN_GLASS_CONTROLLER: u32 = WM_APP + 21;
pub const WM_APP_TOGGLE_NOTIFICATIONS: u32 = WM_APP + 22;
pub const WM_APP_DOCK_DROP_PIN: u32 = WM_APP + 23;
pub const WM_APP_DOCK_REORDER: u32 = WM_APP + 24;
pub const WM_APP_DOCK_OLE_DRAG_OVER: u32 = WM_APP + 25;
pub const WM_APP_TOGGLE_BG_TRAY: u32 = WM_APP + 26;
pub const DOCK_FWD_BASE: u32 = WM_APP + 0x2000;

static DOCK_PENDING_DROPS: OnceLock<Mutex<Vec<(String, Option<(i32, i32)>)>>> = OnceLock::new();
static DOCK_OLE_DRAG_PREVIEW: OnceLock<Mutex<Option<(i32, i32, String)>>> = OnceLock::new();

pub fn take_pending_dock_drops() -> Vec<(String, Option<(i32, i32)>)> {
    let lock = DOCK_PENDING_DROPS.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *guard)
}

pub fn peek_ole_drag_preview() -> Option<(i32, i32, String)> {
    let lock = DOCK_OLE_DRAG_PREVIEW.get_or_init(|| Mutex::new(None));
    lock.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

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
    drag_shift: f32,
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
    tray_btn_rect: RectF,
    bell_rect: RectF,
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
    notif_unread: usize,
    notif_dnd: bool,
    bg_tray_open: bool,
    drag_drop_x: Option<f32>,
    last_drag_drop_x: f32,
    drag_drop_label: Option<String>,
    drag_anim: f32,
    drag_press: Option<(usize, f32, f32, bool)>,
    drag_current_x: f32,
    drag_target_slot: usize,
    drop_target_ptr: *mut c_void,
    last_cfg_style: TaskbarStyle,
    last_pill_sig: (i32, i32, i32, i32, bool),
    last_shown_rect: (i32, i32, i32, i32),
    last_bd_offset: i32,
}

impl Drop for DockController {
    fn drop(&mut self) {
        self.stop_anim_timer();
        if !self.drop_target_ptr.is_null() {
            unsafe {
                if !self.surface_hwnd.is_null() {
                    let _ = RevokeDragDrop(self.surface_hwnd);
                }
                let dt = self.drop_target_ptr as *mut DockDropTarget;
                let _ = dt_release(dt);
            }
            self.drop_target_ptr = std::ptr::null_mut();
        }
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
            tray_btn_rect: RectF::default(),
            bell_rect: RectF::default(),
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
            notif_unread: 0,
            notif_dnd: false,
            bg_tray_open: false,
            drag_drop_x: None,
            last_drag_drop_x: 200.0,
            drag_drop_label: None,
            drag_anim: 0.0,
            drag_press: None,
            drag_current_x: 0.0,
            drag_target_slot: 0,
            drop_target_ptr: std::ptr::null_mut(),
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
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                ptr,
            );

            dock.backdrop_hwnd = bd;
            dock.surface_hwnd = sf;

            allow_drag_drop_messages(sf);
            let dt = DockDropTarget::new_raw(notify_hwnd, sf);
            if RegisterDragDrop(sf, dt as *mut c_void) == 0 {
                dock.drop_target_ptr = dt as *mut c_void;
            } else {
                let _ = dt_release(dt);
                DragAcceptFiles(sf, TRUE);
            }
        }
        dock
    }

    pub fn set_notif_badge(&mut self, unread: usize, dnd: bool, cfg: &AppConfig) {
        if self.notif_unread != unread || self.notif_dnd != dnd {
            self.notif_unread = unread;
            self.notif_dnd = dnd;
            if self.visible && cfg.style.is_custom_dock() {
                self.render(cfg);
            }
        }
    }

    pub fn set_bg_tray_open(&mut self, open: bool, cfg: &AppConfig) {
        if self.bg_tray_open != open {
            self.bg_tray_open = open;
            if self.visible && cfg.style.is_custom_dock() {
                self.render(cfg);
            }
        }
    }

    pub fn tray_btn_center_x(&self) -> i32 {
        if self.tray_btn_rect.Width > 2.0 {
            self.win_x + (self.tray_btn_rect.X + self.tray_btn_rect.Width * 0.5).round() as i32
        } else {
            self.status_pill_center_x()
        }
    }

    fn pinned_items_info(&self) -> Vec<(usize, usize, f32, f32)> {
        let mut out = Vec::new();
        let mut ord = 0usize;
        for (i, it) in self.items.iter().enumerate() {
            if let DockItemKind::App(eidx) = it.kind {
                if self.entries.get(eidx).map_or(false, |e| e.is_pinned) {
                    out.push((i, ord, it.x, it.w));
                    ord += 1;
                }
            }
        }
        out
    }

    pub fn compute_drop_insert_slot(&self, px_local: f32) -> (usize, f32) {
        let pinned = self.pinned_items_info();
        if pinned.is_empty() {
            let fallback_x = self
                .items
                .iter()
                .find(|it| matches!(it.kind, DockItemKind::Divider | DockItemKind::StatusPill))
                .map(|it| it.x + 2.0 * self.scale)
                .unwrap_or(self.pill_rect.X + self.pill_rect.Width * 0.45);
            return (0, fallback_x);
        }
        for (idx, (_, ord, x, w)) in pinned.iter().enumerate() {
            let cx = x + w * 0.5;
            if px_local < cx {
                let slot_x = if idx == 0 {
                    (*x - 7.0 * self.scale).max(self.pill_rect.X + 18.0 * self.scale)
                } else {
                    let (_, _, px0, pw0) = pinned[idx - 1];
                    0.5 * ((px0 + pw0) + *x)
                };
                return (*ord, slot_x);
            }
        }
        let (_, _, lx, lw) = pinned[pinned.len() - 1];
        (pinned.len(), lx + lw + 7.0 * self.scale)
    }

    fn is_screen_in_drop_corridor(&self, sx: i32, sy: i32) -> bool {
        if !self.visible {
            return false;
        }
        let pad_x = (28.0 * self.scale).round() as i32;
        let top = self.win_y + self.pill_rect.Y.round() as i32 - (44.0 * self.scale).round() as i32;
        let bottom = self.mon_rect.bottom.max(self.win_y + self.win_h) + 10;
        sx >= self.win_x - pad_x
            && sx <= self.win_x + self.win_w + pad_x
            && sy >= top
            && sy <= bottom
    }

    pub fn pin_slot_at_screen(&self, sx: i32, sy: i32) -> Option<usize> {
        if !self.is_screen_in_drop_corridor(sx, sy) {
            return None;
        }
        let local_x = (sx - self.win_x) as f32;
        Some(self.compute_drop_insert_slot(local_x).0)
    }

    pub fn set_drag_hover_screen(
        &mut self,
        sx: i32,
        sy: i32,
        label: Option<&str>,
        cfg: &AppConfig,
    ) -> bool {
        if !self.is_screen_in_drop_corridor(sx, sy) {
            self.clear_drag_hover(cfg);
            return false;
        }
        let local_x = (sx - self.win_x) as f32;
        let (_, slot_x) = self.compute_drop_insert_slot(local_x);
        self.drag_drop_x = Some(slot_x);
        self.last_drag_drop_x = slot_x;
        self.drag_drop_label = label.map(|s| s.to_string());
        self.ensure_anim_timer();
        self.render(cfg);
        true
    }

    pub fn clear_drag_hover(&mut self, cfg: &AppConfig) {
        if self.drag_drop_x.is_some() || self.drag_drop_label.is_some() {
            self.drag_drop_x = None;
            self.drag_drop_label = None;
            self.ensure_anim_timer();
            self.render(cfg);
        }
    }

    pub fn dock_pill_top_screen_y(&self) -> i32 {
        self.win_y + self.pill_rect.Y.round() as i32
    }

    pub fn entries(&self) -> &[DockAppEntry] {
        &self.entries
    }

    pub fn hovered_app_anchor(&self) -> Option<(usize, i32, RECT)> {
        if !self.visible || !self.mouse_inside || matches!(self.drag_press, Some((_, _, _, true))) {
            return None;
        }
        let hi = self.hovered_item?;
        let item = self.items.get(hi)?;
        if let DockItemKind::App(eidx) = item.kind {
            let cx = self.win_x + (item.x + item.w * 0.5).round() as i32;
            let rc = RECT {
                left: self.win_x + item.x.round() as i32,
                top: self.win_y + item.y.round() as i32,
                right: self.win_x + (item.x + item.w).round() as i32,
                bottom: self.win_y + (item.y + item.h).round() as i32,
            };
            Some((eidx, cx, rc))
        } else {
            None
        }
    }

    pub fn is_mouse_on_non_app_item(&self) -> bool {
        if !self.visible || !self.mouse_inside {
            return false;
        }
        self.hovered_item
            .and_then(|i| self.items.get(i))
            .map_or(false, |it| !matches!(it.kind, DockItemKind::App(_)))
    }

    pub fn app_anchor_for_idx(&self, eidx: usize) -> Option<(i32, RECT)> {
        for item in &self.items {
            if let DockItemKind::App(i) = item.kind {
                if i == eidx {
                    let cx = self.win_x + (item.x + item.w * 0.5).round() as i32;
                    let rc = RECT {
                        left: self.win_x + item.x.round() as i32,
                        top: self.win_y + item.y.round() as i32,
                        right: self.win_x + (item.x + item.w).round() as i32,
                        bottom: self.win_y + (item.y + item.h).round() as i32,
                    };
                    return Some((cx, rc));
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
                let palette = cfg
                    .material
                    .glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
                let use_acrylic = cfg.glass_blur_mode != crate::config::GlassBlurMode::SoftBlur;
                let abgr = if cfg.glass_blur_mode == crate::config::GlassBlurMode::PureClear {
                    0x04_20_18_14
                } else {
                    palette.dwm_abgr
                };
                apply_native_taskbar_glass(abgr, use_acrylic, cfg.native_center_icons);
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
        let bx = self.win_x + self.pill_rect.X.round() as i32 + 4;
        let by = self.win_y + self.pill_rect.Y.round() as i32 + 4;
        let bw = (self.pill_rect.Width.round() as i32 - 8).max(12);
        let bh = (self.pill_rect.Height.round() as i32 - 8).max(12);
        let cur_rect = (self.win_x, self.win_y, self.win_w, self.win_h);
        if self.visible && cur_rect == self.last_shown_rect {
            return;
        }
        self.last_shown_rect = cur_rect;
        unsafe {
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
        let settled = self.enter_anim >= 0.999 && self.auto_hide_progress <= 0.001;
        place_glass_backdrop_behind(self.backdrop_hwnd, self.surface_hwnd, bx, by, bw, bh, settled);
        self.last_bd_offset = if settled { 0 } else { i32::MIN };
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
            (108.0 * s + extra_bat + clock_w).round()
        } else {
            0.0
        };
        self.tray_btn_rect = RectF::default();
        self.bell_rect = RectF::default();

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
                    drag_shift: 0.0,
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
                    drag_shift: 0.0,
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
                        drag_shift: 0.0,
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
                    drag_shift: 0.0,
                });
                cx += 14.0 * s;

                if cfg.show_status_pill {
                    let st_y = top_headroom + 9.0 * s;
                    let st_h = bar_h - 18.0 * s;
                    self.tray_btn_rect = RectF {
                        X: cx + 2.0 * s,
                        Y: st_y + 2.0 * s,
                        Width: 21.0 * s,
                        Height: st_h - 4.0 * s,
                    };
                    self.bell_rect = RectF {
                        X: cx + status_w - 26.0 * s,
                        Y: st_y + 2.0 * s,
                        Width: 22.0 * s,
                        Height: st_h - 4.0 * s,
                    };
                    items.push(LayoutItem {
                        kind: DockItemKind::StatusPill,
                        x: cx,
                        y: st_y,
                        w: status_w,
                        h: st_h,
                        tooltip: "Quick Settings & Notifications".to_string(),
                        hover: 0.0,
                        bounce: 0.0,
                        drag_shift: 0.0,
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
                    drag_shift: 0.0,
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
                    drag_shift: 0.0,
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
                        drag_shift: 0.0,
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
                    drag_shift: 0.0,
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
                            drag_shift: 0.0,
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
                        drag_shift: 0.0,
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
                        drag_shift: 0.0,
                    });
                    cx += 14.0 * s;

                    let st_y = top_headroom + 9.0 * s;
                    let st_h = bar_h - 18.0 * s;
                    self.tray_btn_rect = RectF {
                        X: cx + 2.0 * s,
                        Y: st_y + 2.0 * s,
                        Width: 21.0 * s,
                        Height: st_h - 4.0 * s,
                    };
                    self.bell_rect = RectF {
                        X: cx + status_w - 26.0 * s,
                        Y: st_y + 2.0 * s,
                        Width: 22.0 * s,
                        Height: st_h - 4.0 * s,
                    };
                    items.push(LayoutItem {
                        kind: DockItemKind::StatusPill,
                        x: cx,
                        y: st_y,
                        w: status_w,
                        h: st_h,
                        tooltip: "Quick Settings".to_string(),
                        hover: 0.0,
                        bounce: 0.0,
                        drag_shift: 0.0,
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
                    drag_shift: 0.0,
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
                    drag_shift: 0.0,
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
                    drag_shift: 0.0,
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
                        drag_shift: 0.0,
                    });
                    cx += slot;
                }

                // Right system tray pill
                if cfg.show_status_pill {
                    let st_x = side_pad + pill_w - status_w - 12.0 * s;
                    let st_y = top_headroom + 9.0 * s;
                    let st_h = bar_h - 18.0 * s;
                    self.tray_btn_rect = RectF {
                        X: st_x + 2.0 * s,
                        Y: st_y + 2.0 * s,
                        Width: 21.0 * s,
                        Height: st_h - 4.0 * s,
                    };
                    self.bell_rect = RectF {
                        X: st_x + status_w - 26.0 * s,
                        Y: st_y + 2.0 * s,
                        Width: 22.0 * s,
                        Height: st_h - 4.0 * s,
                    };
                    items.push(LayoutItem {
                        kind: DockItemKind::StatusPill,
                        x: st_x,
                        y: st_y,
                        w: status_w,
                        h: st_h,
                        tooltip: "Quick Settings & Notifications".to_string(),
                        hover: 0.0,
                        bounce: 0.0,
                        drag_shift: 0.0,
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

    pub fn refresh_glass_backdrop(&mut self, cfg: &AppConfig) {
        if cfg.style.is_custom_dock() && self.visible {
            self.sync_backdrop_window(cfg);
            self.render(cfg);
        }
    }

    fn sync_backdrop_window(&mut self, cfg: &AppConfig) {
        let bw = (self.pill_rect.Width.round() as i32 - 8).max(12);
        let bh = (self.pill_rect.Height.round() as i32 - 8).max(12);
        let r = (self.pill_radius - 3.5 * self.scale).round().max(4.0) as i32;
        let palette = cfg
            .material
            .glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
        sync_rounded_glass_backdrop(
            self.backdrop_hwnd,
            bw,
            bh,
            r,
            cfg.glass_blur_mode,
            palette.dwm_abgr,
        );
        let settled = self.visible && self.enter_anim >= 0.999 && self.auto_hide_progress <= 0.001;
        let bx = self.win_x + self.pill_rect.X.round() as i32 + 4;
        let by = self.win_y + self.pill_rect.Y.round() as i32 + 4;
        place_glass_backdrop_behind(self.backdrop_hwnd, self.surface_hwnd, bx, by, bw, bh, settled);
        self.last_bd_offset = if settled { 0 } else { i32::MIN };
    }

    pub fn render(&mut self, cfg: &AppConfig) {
        if !cfg.style.is_custom_dock() {
            return;
        }
        let s = self.scale;
        let palette = cfg
            .material
            .glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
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
        let bell_rect = self.bell_rect;
        let tray_btn_rect = self.tray_btn_rect;
        let notif_unread = self.notif_unread;
        let notif_dnd = self.notif_dnd;
        let bg_tray_open = self.bg_tray_open;
        let drag_anim = self.drag_anim;
        let drop_slot_x = self.drag_drop_x.unwrap_or(self.last_drag_drop_x);
        let drop_label = self.drag_drop_label.as_deref();
        let drag_press = self.drag_press;
        let drag_current_x = self.drag_current_x;
        let mouse_inside = self.mouse_inside;
        let mouse_x = self.mouse_x;
        let mouse_y = self.mouse_y;

        let (dragged_item_idx, dragged_dx) = if let Some((deidx, px0, _, true)) = drag_press {
            let item_i = items
                .iter()
                .position(|it| matches!(it.kind, DockItemKind::App(e) if e == deidx));
            (item_i, drag_current_x - px0)
        } else {
            (None, 0.0)
        };

        // Compute gentle horizontal wave push for Mac style inside static pill padding
        // so neighboring icons part cleanly WITHOUT mutating the backdrop/glass pill size.
        let n = items.len();
        let mut pushes = vec![0.0f32; n];
        if style == TaskbarStyle::Mac && dragged_item_idx.is_none() {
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

        self.surface.render_with_glass(
            self.win_w,
            self.win_h,
            pill,
            radius,
            GlassAppearance::from_cfg(cfg),
            style,
            s,
            None,
            |gfx| unsafe {
                let mut hovered_tip: Option<(f32, f32, &str)> = None;

                // Subtle gliding spotlight behind hovered Mac item (follows horizontal wave push!)
                if spot_alpha > 0.02
                    && spot_w > 4.0
                    && style == TaskbarStyle::Mac
                    && dragged_item_idx.is_none()
                    && drag_anim < 0.05
                {
                    let spot_shift = hovered_idx
                        .and_then(|hi| pushes.get(hi).copied())
                        .unwrap_or(0.0);
                    let sa = (spot_alpha * 30.0).round() as u8;
                    let sy = pill.Y + 8.0 * s;
                    let sh = pill.Height - 16.0 * s;
                    fill_round_rect(
                        gfx,
                        spot_x + spot_shift - 5.0 * s,
                        sy,
                        spot_w + 10.0 * s,
                        sh,
                        18.0 * s,
                        argb(sa, 255, 255, 255),
                    );
                }

                // Glowing Liquid Glass Drop Insertion Slot when dragging a file or drawer app onto Dock
                if drag_anim > 0.02 {
                    let slot_w = (30.0 * s * drag_anim).max(4.0);
                    let slot_h = pill.Height - 18.0 * s;
                    let sx0 = (drop_slot_x - slot_w * 0.5)
                        .clamp(pill.X + 8.0 * s, pill.X + pill.Width - slot_w - 8.0 * s);
                    let sy0 = pill.Y + 9.0 * s;
                    let slot_r = (13.0 * s).min(slot_w * 0.48);
                    let ac_r = (palette.accent >> 16) & 0xFF;
                    let ac_g = (palette.accent >> 8) & 0xFF;
                    let ac_b = palette.accent & 0xFF;
                    fill_round_rect(
                        gfx,
                        sx0,
                        sy0,
                        slot_w,
                        slot_h,
                        slot_r,
                        argb((drag_anim * 68.0).round() as u8, ac_r as u8, ac_g as u8, ac_b as u8),
                    );
                    draw_round_rect(
                        gfx,
                        sx0,
                        sy0,
                        slot_w,
                        slot_h,
                        slot_r,
                        argb((drag_anim * 220.0).round() as u8, ac_r as u8, ac_g as u8, ac_b as u8),
                        (1.5 * s).max(1.1),
                    );
                    if drag_anim > 0.25 {
                        let plus_cx = sx0 + slot_w * 0.5;
                        let plus_cy = sy0 + slot_h * 0.5;
                        let arm = 5.0 * s * drag_anim;
                        let mut pen: *mut GpPen = std::ptr::null_mut();
                        let pcol = argb((drag_anim * 245.0).round() as u8, 255, 255, 255);
                        if (gdip().create_pen1)(pcol, (1.8 * s).max(1.2), UNIT_PIXEL, &mut pen) == 0
                            && !pen.is_null()
                        {
                            let _p = crate::glass::GpPenGuard(pen);
                            (gdip().draw_line)(gfx, pen, plus_cx - arm, plus_cy, plus_cx + arm, plus_cy);
                            (gdip().draw_line)(gfx, pen, plus_cx, plus_cy - arm, plus_cx, plus_cy + arm);
                        }
                        hovered_tip = Some((
                            plus_cx,
                            sy0 - 8.0 * s,
                            drop_label.unwrap_or("Drop to Pin on Dock"),
                        ));
                    }
                }

                for pass in 0..2 {
                    for (idx, item) in items.iter().enumerate() {
                        let is_dragged = dragged_item_idx == Some(idx);
                        if (pass == 0 && is_dragged) || (pass == 1 && !is_dragged) {
                            continue;
                        }
                        let h = item.hover;
                        let bounce = item.bounce;
                        let mut ix = item.x + pushes[idx] + item.drag_shift;
                        if is_dragged {
                            ix = (item.x + dragged_dx).clamp(
                                pill.X + 8.0 * s,
                                pill.X + pill.Width - item.w - 8.0 * s,
                            );
                        }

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

                            let has_tray_btn = tray_btn_rect.Width > 2.0;
                            let tray_reserve = if has_tray_btn { 23.0 * s } else { 0.0 };
                            if has_tray_btn {
                                let t_cx = ix + 13.5 * s;
                                let t_cy = item.y + item.h * 0.5;
                                let tray_hov = mouse_inside
                                    && mouse_x >= tray_btn_rect.X - 2.0 * s
                                    && mouse_x <= tray_btn_rect.X + tray_btn_rect.Width + 2.0 * s
                                    && mouse_y >= item.y
                                    && mouse_y <= item.y + item.h;
                                if tray_hov || bg_tray_open {
                                    fill_round_rect(
                                        gfx,
                                        t_cx - 9.5 * s,
                                        t_cy - 10.0 * s,
                                        19.0 * s,
                                        20.0 * s,
                                        9.5 * s,
                                        if bg_tray_open {
                                            palette.accent
                                        } else {
                                            argb(56, 255, 255, 255)
                                        },
                                    );
                                }
                                let chev_col = if bg_tray_open {
                                    argb(255, 10, 16, 30)
                                } else {
                                    palette.text_primary
                                };
                                draw_glyph_chevron_up(
                                    gfx,
                                    t_cx,
                                    t_cy,
                                    s * 0.90,
                                    chev_col,
                                    bg_tray_open,
                                );
                                fill_round_rect(
                                    gfx,
                                    ix + tray_reserve + 1.0 * s,
                                    item.y + 7.0 * s,
                                    1.2 * s,
                                    item.h - 14.0 * s,
                                    0.6 * s,
                                    argb(72, 255, 255, 255),
                                );
                            }

                            let icons_start = ix + 11.0 * s + tray_reserve;
                            let icons_w = draw_status_cluster_icons(
                                gfx,
                                icons_start,
                                item.y,
                                item.h,
                                s,
                                status.online,
                                status.volume_pct,
                                status.muted,
                                status.battery_pct,
                                status.battery_charging,
                            );
                            let tx = icons_start + icons_w + 4.0 * s;
                            let has_bell = bell_rect.Width > 2.0;
                            let bell_reserve = if has_bell { 24.0 * s } else { 0.0 };
                            let tw = (ix + item.w - bell_reserve - 7.0 * s - tx).max(20.0 * s);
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
                            if has_bell {
                                let bx0 = ix + item.w - bell_reserve - 2.0 * s;
                                fill_round_rect(
                                    gfx,
                                    bx0,
                                    item.y + 7.0 * s,
                                    1.2 * s,
                                    item.h - 14.0 * s,
                                    0.6 * s,
                                    argb(72, 255, 255, 255),
                                );
                                let bell_cx = ix + item.w - 14.0 * s;
                                let bell_cy = item.y + item.h * 0.5;
                                let bell_hov = mouse_inside
                                    && mouse_x >= bell_rect.X - 2.0 * s
                                    && mouse_x <= bell_rect.X + bell_rect.Width + 2.0 * s
                                    && mouse_y >= item.y
                                    && mouse_y <= item.y + item.h;
                                if bell_hov {
                                    fill_round_rect(
                                        gfx,
                                        bell_cx - 10.5 * s,
                                        bell_cy - 10.5 * s,
                                        21.0 * s,
                                        21.0 * s,
                                        10.5 * s,
                                        argb(56, 255, 255, 255),
                                    );
                                }
                                let bell_col = if notif_dnd {
                                    argb(235, 255, 198, 118)
                                } else {
                                    palette.text_primary
                                };
                                draw_glyph_bell(gfx, bell_cx, bell_cy, s * 0.88, bell_col);
                                if notif_dnd {
                                    fill_round_rect(
                                        gfx,
                                        bell_cx + 2.6 * s,
                                        bell_cy - 6.2 * s,
                                        5.4 * s,
                                        5.4 * s,
                                        2.7 * s,
                                        argb(245, 255, 168, 72),
                                    );
                                } else if notif_unread > 0 {
                                    fill_round_rect(
                                        gfx,
                                        bell_cx + 2.4 * s,
                                        bell_cy - 6.4 * s,
                                        6.2 * s,
                                        6.2 * s,
                                        3.1 * s,
                                        palette.accent,
                                    );
                                    draw_round_rect(
                                        gfx,
                                        bell_cx + 2.4 * s,
                                        bell_cy - 6.4 * s,
                                        6.2 * s,
                                        6.2 * s,
                                        3.1 * s,
                                        argb(230, 255, 255, 255),
                                        0.9 * s,
                                    );
                                }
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
                            let extra_drag_mag = if is_dragged { 0.11 } else { 0.0 };
                            let extra_drag_lift = if is_dragged { 6.5 * s } else { 0.0 };
                            let draw_sz = item.w * (1.0 + mag + extra_drag_mag);
                            let cx = ix + item.w * 0.5;
                            let dx = cx - draw_sz * 0.5;
                            let dy = item.y + (item.h - draw_sz) - (lift + extra_drag_lift)
                                + (draw_sz - item.h) * 0.35;

                            if is_dragged {
                                fill_round_rect(
                                    gfx,
                                    dx - 3.0 * s,
                                    dy - 3.0 * s,
                                    draw_sz + 6.0 * s,
                                    draw_sz + 6.0 * s,
                                    12.0 * s,
                                    argb(58, 255, 255, 255),
                                );
                                draw_round_rect(
                                    gfx,
                                    dx - 3.0 * s,
                                    dy - 3.0 * s,
                                    draw_sz + 6.0 * s,
                                    draw_sz + 6.0 * s,
                                    12.0 * s,
                                    palette.accent,
                                    1.3 * s,
                                );
                            }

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
                                let raw_py0 = (dy - pad_p * 0.9).min(item.y - pad_p * 0.7);
                                let py0 = raw_py0.max(pill.Y + 4.0 * s);
                                let max_bot = pill.Y + pill.Height - 4.0 * s;
                                let pw0 = (draw_sz + pad_p * 2.0).max(item.w + pad_p * 2.0);
                                let ph0 = (draw_sz + pad_p * 1.8)
                                    .max(item.h + pad_p * 1.4)
                                    .min((max_bot - py0).max(16.0 * s));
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
                                let bx = dx + draw_sz - bw * 0.72;
                                let by = (dy - 2.0 * s).max(pill.Y + 3.0 * s);
                                fill_round_rect(gfx, bx, by, bw, bh, bh * 0.5, palette.accent);
                                draw_round_rect(
                                    gfx,
                                    bx,
                                    by,
                                    bw,
                                    bh,
                                    bh * 0.5,
                                    argb(210, 255, 255, 255),
                                    0.9 * s,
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
                                        X: bx,
                                        Y: by,
                                        Width: bw,
                                        Height: bh,
                                    },
                                    argb(255, 10, 14, 24),
                                );
                            }

                            if hovered_idx == Some(idx)
                                && !is_running
                                && !item.tooltip.is_empty()
                                && dragged_item_idx.is_none()
                                && drag_anim < 0.25
                            {
                                hovered_tip = Some((cx, dy - 8.0 * s, item.tooltip.as_str()));
                            }
                        }
                    }
                    }
                }

                // Floating Liquid Glass Tooltip Pill above hovered item (smooth rise + fade)
                if let Some((cx, tip_bottom, text)) = hovered_tip {
                    let ta = if drag_anim > 0.25 {
                        drag_anim.clamp(0.0, 1.0)
                    } else {
                        tip_alpha.clamp(0.0, 1.0)
                    };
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

        let show_bd = self.visible && dy == 0 && alpha == 255;
        let bd_state = if show_bd { dy } else { i32::MIN };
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
        if bd_state != self.last_bd_offset {
            let bx = self.win_x + pill.X.round() as i32 + 4;
            let by = self.win_y + dy + pill.Y.round() as i32 + 4;
            let bw = (pill.Width.round() as i32 - 8).max(12);
            let bh = (pill.Height.round() as i32 - 8).max(12);
            place_glass_backdrop_behind(self.backdrop_hwnd, self.surface_hwnd, bx, by, bw, bh, show_bd);
            self.last_bd_offset = bd_state;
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

        let drag_target = if self.drag_drop_x.is_some() { 1.0 } else { 0.0 };
        self.drag_anim = damp(self.drag_anim, drag_target, 22.0, dt);

        // Compute target drag_shift values for pinned reorder & external drop gap parting
        let mut target_shifts = vec![0.0f32; self.items.len()];
        if let Some((from_eidx, _, _, true)) = self.drag_press {
            let pinned = self.pinned_items_info();
            if pinned.len() >= 2 {
                let step = pinned[1].2 - pinned[0].2;
                if let Some(&(_, from_ord, _, _)) = pinned.iter().find(|&&(ii, _, _, _)| {
                    matches!(self.items.get(ii).map(|x| &x.kind), Some(DockItemKind::App(e)) if *e == from_eidx)
                }) {
                    let target_ord = self.drag_target_slot.min(pinned.len() - 1);
                    for &(ii, ord, _, _) in &pinned {
                        if ord != from_ord {
                            if from_ord < target_ord && ord > from_ord && ord <= target_ord {
                                target_shifts[ii] = -step;
                            } else if from_ord > target_ord && ord >= target_ord && ord < from_ord {
                                target_shifts[ii] = step;
                            }
                        }
                    }
                }
            }
        } else if let Some(drop_x) = self.drag_drop_x {
            let push = 14.0 * self.scale;
            for (ii, it) in self.items.iter().enumerate() {
                if matches!(it.kind, DockItemKind::App(_)) {
                    let cx = it.x + it.w * 0.5;
                    target_shifts[ii] = if cx < drop_x { -push } else { push };
                }
            }
        }

        let bounce_decay = (-8.5 * dt).exp();
        for (idx, item) in self.items.iter_mut().enumerate() {
            item.drag_shift = damp(item.drag_shift, target_shifts[idx], 24.0, dt);
            if matches!(item.kind, DockItemKind::Divider) {
                continue;
            }
            item.bounce *= bounce_decay;
            if !self.mouse_inside || matches!(self.drag_press, Some((_, _, _, true))) {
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
        let drag_target = if self.drag_drop_x.is_some() { 1.0 } else { 0.0 };
        if (self.drag_anim - drag_target).abs() > 0.015 {
            return true;
        }
        if matches!(self.drag_press, Some((_, _, _, true))) {
            return true;
        }
        for (idx, item) in self.items.iter().enumerate() {
            if item.drag_shift.abs() > 0.35 && self.drag_drop_x.is_none() {
                return true;
            }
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

    pub fn handle_mouse_down(&mut self, px: i32, py: i32, _cfg: &AppConfig) {
        self.drag_press = None;
        let pinned_count = self.entries.iter().filter(|e| e.is_pinned).count();
        if pinned_count < 2 {
            return;
        }
        if let Some(idx) = self.hit_test(px, py) {
            if let DockItemKind::App(eidx) = self.items[idx].kind {
                if self.entries.get(eidx).map_or(false, |e| e.is_pinned) {
                    self.drag_press = Some((eidx, px as f32, py as f32, false));
                    self.drag_current_x = px as f32;
                }
            }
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

        if let Some((from_eidx, sx, sy, mut active)) = self.drag_press {
            self.drag_current_x = px as f32;
            if !active && (px as f32 - sx).hypot(py as f32 - sy) > 7.0 * self.scale {
                active = true;
                if let Some(ref mut slot) = self.drag_press {
                    slot.3 = true;
                }
                self.hovered_item = None;
                unsafe { SetCapture(self.surface_hwnd) };
                self.ensure_anim_timer();
            }
            if active {
                let pinned = self.pinned_items_info();
                if !pinned.is_empty() {
                    let mut best_ord = 0usize;
                    let mut best_dist = f32::MAX;
                    for &(_, ord, ix, iw) in &pinned {
                        let d = ((ix + iw * 0.5) - self.drag_current_x).abs();
                        if d < best_dist {
                            best_dist = d;
                            best_ord = ord;
                        }
                    }
                    let _ = from_eidx;
                    self.drag_target_slot = best_ord;
                }
                if !self.anim_running {
                    self.update_hover_targets(cfg, 0.016);
                    self.render(cfg);
                    self.ensure_anim_timer();
                } else {
                    self.render(cfg);
                }
                return;
            }
        }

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

    pub fn handle_mouse_up(&mut self, px: i32, py: i32, cfg: &AppConfig) {
        if let Some((from_eidx, _sx, _sy, active)) = self.drag_press.take() {
            if active {
                unsafe { ReleaseCapture() };
                let pinned = self.pinned_items_info();
                let from_ord = pinned
                    .iter()
                    .find(|&&(ii, _, _, _)| {
                        matches!(self.items.get(ii).map(|x| &x.kind), Some(DockItemKind::App(e)) if *e == from_eidx)
                    })
                    .map(|x| x.1);
                let to_ord = self.drag_target_slot;
                for it in &mut self.items {
                    it.drag_shift = 0.0;
                }
                if let Some(from) = from_ord {
                    if !pinned.is_empty() && from != to_ord.min(pinned.len() - 1) {
                        unsafe {
                            PostMessageW(
                                self.notify_hwnd,
                                WM_APP_DOCK_REORDER,
                                from,
                                to_ord.min(pinned.len() - 1) as isize,
                            );
                        }
                        self.render(cfg);
                        return;
                    }
                }
                self.ensure_anim_timer();
                self.render(cfg);
                return;
            }
        }
        self.handle_click(px, py, false, cfg);
    }

    pub fn handle_capture_changed(&mut self, cfg: &AppConfig) {
        if self.drag_press.take().is_some() {
            self.ensure_anim_timer();
            self.render(cfg);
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
            self.drag_anim = if self.drag_drop_x.is_some() { 1.0 } else { 0.0 };
            for (idx, item) in self.items.iter_mut().enumerate() {
                item.bounce = 0.0;
                if self.drag_drop_x.is_none() {
                    item.drag_shift = 0.0;
                }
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
                if self.tray_btn_rect.Width > 2.0
                    && (px as f32)
                        <= self.tray_btn_rect.X + self.tray_btn_rect.Width + 3.0 * self.scale
                {
                    unsafe {
                        PostMessageW(
                            self.notify_hwnd,
                            WM_APP_TOGGLE_BG_TRAY,
                            if shift { 1 } else { 0 },
                            0,
                        );
                    }
                } else if shift
                    || (self.bell_rect.Width > 2.0
                        && (px as f32) >= self.bell_rect.X - 3.0 * self.scale)
                {
                    unsafe {
                        PostMessageW(self.notify_hwnd, WM_APP_TOGGLE_NOTIFICATIONS, 0, 0);
                    }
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
                    let min_lbl = to_wide("Minimize");
                    let max_lbl = to_wide("Maximize / Restore");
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
            let lg_lbl = to_wide("Liquid Glass Controller...");
            let nc_lbl = to_wide("Notification Center...");
            let tr_lbl = to_wide("Hidden Background Apps (^)");
            AppendMenuW(hmenu, MF_STRING, 303, lg_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 304, nc_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 305, tr_lbl.as_ptr());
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
                303 => {
                    PostMessageW(self.notify_hwnd, WM_APP_OPEN_GLASS_CONTROLLER, 0, 0);
                }
                304 => {
                    PostMessageW(self.notify_hwnd, WM_APP_TOGGLE_NOTIFICATIONS, 0, 0);
                }
                305 => {
                    PostMessageW(self.notify_hwnd, WM_APP_TOGGLE_BG_TRAY, 0, 0);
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
        if msg == WM_DROPFILES {
            let hdrop = wparam as HANDLE;
            let mut drop_pt = POINT::default();
            let has_pt = DragQueryPoint(hdrop, &mut drop_pt) != 0;
            let mut screen_pt = drop_pt;
            if has_pt {
                ClientToScreen(hwnd, &mut screen_pt);
            }
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0).min(16);
            if count > 0 {
                let lock = DOCK_PENDING_DROPS.get_or_init(|| Mutex::new(Vec::new()));
                if let Ok(mut queue) = lock.lock() {
                    for i in 0..count {
                        let mut buf = [0u16; 1024];
                        let len = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
                        if len > 0 {
                            let s = String::from_utf16_lossy(&buf[..len as usize]);
                            queue.push((s, if has_pt { Some((screen_pt.x, screen_pt.y)) } else { None }));
                        }
                    }
                }
                PostMessageW(notify, WM_APP_DOCK_DROP_PIN, 0, 0);
            }
            DragFinish(hdrop);
            return 0;
        }
        match msg {
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONUP
            | WM_RBUTTONUP | WM_MOUSEWHEEL | WM_TIMER | WM_CAPTURECHANGED => {
                PostMessageW(notify, DOCK_FWD_BASE + (msg & 0x3FF), wparam, lparam);
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// =====================================================================
// OLE IDropTarget COM Implementation for Explorer/Desktop Drag-to-Dock
// =====================================================================

#[repr(C)]
struct DropTargetVtbl {
    query_interface:
        unsafe extern "system" fn(*mut DockDropTarget, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut DockDropTarget) -> u32,
    release: unsafe extern "system" fn(*mut DockDropTarget) -> u32,
    drag_enter: unsafe extern "system" fn(
        *mut DockDropTarget,
        *mut c_void,
        u32,
        POINTL,
        *mut u32,
    ) -> HRESULT,
    drag_over: unsafe extern "system" fn(*mut DockDropTarget, u32, POINTL, *mut u32) -> HRESULT,
    drag_leave: unsafe extern "system" fn(*mut DockDropTarget) -> HRESULT,
    drop: unsafe extern "system" fn(
        *mut DockDropTarget,
        *mut c_void,
        u32,
        POINTL,
        *mut u32,
    ) -> HRESULT,
}

#[repr(C)]
struct DockDropTarget {
    vtbl: *const DropTargetVtbl,
    ref_count: AtomicU32,
    notify_hwnd: HWND,
    surface_hwnd: HWND,
    has_files: bool,
    preview_label: String,
}

static DOCK_DROP_VTBL: DropTargetVtbl = DropTargetVtbl {
    query_interface: dt_query_interface,
    add_ref: dt_add_ref,
    release: dt_release,
    drag_enter: dt_drag_enter,
    drag_over: dt_drag_over,
    drag_leave: dt_drag_leave,
    drop: dt_drop,
};

impl DockDropTarget {
    fn new_raw(notify_hwnd: HWND, surface_hwnd: HWND) -> *mut Self {
        Box::into_raw(Box::new(Self {
            vtbl: &DOCK_DROP_VTBL,
            ref_count: AtomicU32::new(1),
            notify_hwnd,
            surface_hwnd,
            has_files: false,
            preview_label: String::new(),
        }))
    }
}

unsafe fn extract_hdrop_paths(data_obj: *mut c_void) -> Option<Vec<String>> {
    if data_obj.is_null() {
        return None;
    }
    type GetDataFn =
        unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> HRESULT;
    let vtbl = *(data_obj as *const *const usize);
    let get_data: GetDataFn = std::mem::transmute(*vtbl.add(3));
    let fmt = FORMATETC {
        cfFormat: CF_HDROP,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL,
    };
    let mut stgm: STGMEDIUM = std::mem::zeroed();
    if get_data(data_obj, &fmt, &mut stgm) != 0 {
        return None;
    }
    let mut out = Vec::new();
    if stgm.tymed == TYMED_HGLOBAL && !stgm.hGlobal.is_null() {
        let count = DragQueryFileW(stgm.hGlobal, 0xFFFF_FFFF, std::ptr::null_mut(), 0).min(16);
        for i in 0..count {
            let mut buf = [0u16; 1024];
            let len = DragQueryFileW(stgm.hGlobal, i, buf.as_mut_ptr(), buf.len() as u32);
            if len > 0 {
                let s = String::from_utf16_lossy(&buf[..len as usize]);
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
    }
    ReleaseStgMedium(&mut stgm);
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

unsafe extern "system" fn dt_query_interface(
    this: *mut DockDropTarget,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return -2147467261i32; // E_POINTER
    }
    if *riid == IID_IUnknown || *riid == IID_IDropTarget {
        *ppv = this as *mut c_void;
        dt_add_ref(this);
        0 // S_OK
    } else {
        *ppv = std::ptr::null_mut();
        -2147467262i32 // E_NOINTERFACE
    }
}

unsafe extern "system" fn dt_add_ref(this: *mut DockDropTarget) -> u32 {
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn dt_release(this: *mut DockDropTarget) -> u32 {
    let prev = (*this).ref_count.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this));
        0
    } else {
        prev.saturating_sub(1)
    }
}

unsafe extern "system" fn dt_drag_enter(
    this: *mut DockDropTarget,
    p_data_obj: *mut c_void,
    _grf_key_state: u32,
    pt: POINTL,
    pdw_effect: *mut u32,
) -> HRESULT {
    let me = &mut *this;
    if let Some(paths) = extract_hdrop_paths(p_data_obj) {
        let stem = std::path::Path::new(&paths[0])
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| format!("Pin: {}", s))
            .unwrap_or_else(|| "Pin to Dock".to_string());
        me.has_files = true;
        me.preview_label = stem.clone();
        if let Ok(mut g) = DOCK_OLE_DRAG_PREVIEW.get_or_init(|| Mutex::new(None)).lock() {
            *g = Some((pt.x, pt.y, stem));
        }
        PostMessageW(me.notify_hwnd, WM_APP_DOCK_OLE_DRAG_OVER, 1, 0);
        if !pdw_effect.is_null() {
            *pdw_effect = DROPEFFECT_LINK;
        }
    } else {
        me.has_files = false;
        me.preview_label.clear();
        if !pdw_effect.is_null() {
            *pdw_effect = DROPEFFECT_NONE;
        }
    }
    0
}

unsafe extern "system" fn dt_drag_over(
    this: *mut DockDropTarget,
    _grf_key_state: u32,
    pt: POINTL,
    pdw_effect: *mut u32,
) -> HRESULT {
    let me = &mut *this;
    if me.has_files {
        if let Ok(mut g) = DOCK_OLE_DRAG_PREVIEW.get_or_init(|| Mutex::new(None)).lock() {
            *g = Some((pt.x, pt.y, me.preview_label.clone()));
        }
        PostMessageW(me.notify_hwnd, WM_APP_DOCK_OLE_DRAG_OVER, 1, 0);
        if !pdw_effect.is_null() {
            *pdw_effect = DROPEFFECT_LINK;
        }
    } else if !pdw_effect.is_null() {
        *pdw_effect = DROPEFFECT_NONE;
    }
    0
}

unsafe extern "system" fn dt_drag_leave(this: *mut DockDropTarget) -> HRESULT {
    let me = &mut *this;
    me.has_files = false;
    me.preview_label.clear();
    if let Ok(mut g) = DOCK_OLE_DRAG_PREVIEW.get_or_init(|| Mutex::new(None)).lock() {
        *g = None;
    }
    PostMessageW(me.notify_hwnd, WM_APP_DOCK_OLE_DRAG_OVER, 0, 0);
    0
}

unsafe extern "system" fn dt_drop(
    this: *mut DockDropTarget,
    p_data_obj: *mut c_void,
    _grf_key_state: u32,
    pt: POINTL,
    pdw_effect: *mut u32,
) -> HRESULT {
    let me = &mut *this;
    me.has_files = false;
    me.preview_label.clear();
    if let Ok(mut g) = DOCK_OLE_DRAG_PREVIEW.get_or_init(|| Mutex::new(None)).lock() {
        *g = None;
    }
    PostMessageW(me.notify_hwnd, WM_APP_DOCK_OLE_DRAG_OVER, 0, 0);

    if let Some(paths) = extract_hdrop_paths(p_data_obj) {
        if let Ok(mut q) = DOCK_PENDING_DROPS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
        {
            for p in paths {
                q.push((p, Some((pt.x, pt.y))));
            }
        }
        PostMessageW(me.notify_hwnd, WM_APP_DOCK_DROP_PIN, 0, 0);
        if !pdw_effect.is_null() {
            *pdw_effect = DROPEFFECT_LINK;
        }
    } else if !pdw_effect.is_null() {
        *pdw_effect = DROPEFFECT_NONE;
    }
    0
}
