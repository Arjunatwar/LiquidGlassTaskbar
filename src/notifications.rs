use crate::apps::SystemStatus;
use crate::config::{AppConfig, TaskbarStyle};
use crate::glass::{
    argb, draw_glyph_battery_mini, draw_glyph_bell, draw_glyph_bluetooth, draw_glyph_close_x,
    draw_glyph_dock_bar, draw_glyph_sparkles, draw_glyph_wifi, draw_round_rect, draw_text,
    fill_round_rect, GlassAppearance, GpFontGuard, LayeredSurface,
};
use crate::system_hw::{dismiss_windows_toast_async, query_windows_toasts_sync, WinToastRecord};
use crate::win32::*;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

pub const NOTIF_FWD_BASE: u32 = WM_APP + 0x5000;
pub const WM_APP_NOTIFS_READY: u32 = WM_APP + 42;
const TIMER_NOTIF_ANIM: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NotifCategory {
    System,
    Connectivity,
    Battery,
    DockEvent,
    AppToast,
}

#[derive(Clone)]
pub struct NotifItem {
    pub id: u64,
    pub win_toast_id: Option<u32>,
    pub app: String,
    pub title: String,
    pub body: String,
    pub created_ms: u64,
    pub category: NotifCategory,
    pub slide_out: f32, // 0.0 = visible, 1.0 = swiped out cleanly
    pub removing: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum NotifAction {
    None,
    ToggleDnd,
    ClearAll,
    SyncNow,
    TestAlert,
    DismissCard(u64),
    OpenWindowsActionCenter,
}

#[derive(Clone)]
struct NZone {
    rect: RectF,
    action: NotifAction,
}

static FETCHED_TOASTS: OnceLock<Mutex<Vec<WinToastRecord>>> = OnceLock::new();
static TOAST_FETCH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn fetched_toasts_lock() -> &'static Mutex<Vec<WinToastRecord>> {
    FETCHED_TOASTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn refresh_windows_toasts_async(notify_hwnd: HWND) {
    if TOAST_FETCH_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd_raw = notify_hwnd as usize;
    std::thread::spawn(move || {
        let toasts = query_windows_toasts_sync();
        if let Ok(mut g) = fetched_toasts_lock().lock() {
            *g = toasts;
        }
        TOAST_FETCH_IN_FLIGHT.store(false, Ordering::SeqCst);
        let hw = hwnd_raw as HWND;
        if !hw.is_null() && unsafe { IsWindow(hw) } != 0 {
            unsafe { PostMessageW(hw, WM_APP_NOTIFS_READY, 0, 0) };
        }
    });
}

pub struct NotificationPanel {
    pub backdrop_hwnd: HWND,
    pub surface_hwnd: HWND,
    notify_hwnd: HWND,
    surface: LayeredSurface,
    visible: bool,
    scale: f32,
    mon_rect: RECT,
    anchor_x: i32,
    dock_top_y: i32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    pad: f32,
    open_anim: f32,
    card_anim: f32,
    dnd: bool,
    dnd_knob: f32,
    syncing: bool,
    pulse_phase: f32,
    anim_running: bool,
    hi_res_held: bool,
    last_anim_secs: f64,
    next_id: u64,
    items: Vec<NotifItem>,
    seen_unread: usize,
    zones: Vec<NZone>,
    hovered: Option<usize>,
    scroll_offset: usize,
    cfg_cache: AppConfig,
}

impl Drop for NotificationPanel {
    fn drop(&mut self) {
        self.stop_anim();
    }
}

impl NotificationPanel {
    pub fn new(hinstance: HINSTANCE, notify_hwnd: HWND) -> Box<Self> {
        let mut np = Box::new(Self {
            backdrop_hwnd: std::ptr::null_mut(),
            surface_hwnd: std::ptr::null_mut(),
            notify_hwnd,
            surface: LayeredSurface::new(),
            visible: false,
            scale: 1.0,
            mon_rect: RECT::default(),
            anchor_x: 0,
            dock_top_y: 0,
            win_x: 0,
            win_y: 0,
            win_w: 388,
            win_h: 452,
            pad: 16.0,
            open_anim: 1.0,
            card_anim: 1.0,
            dnd: false,
            dnd_knob: 0.0,
            syncing: false,
            pulse_phase: 0.0,
            anim_running: false,
            hi_res_held: false,
            last_anim_secs: 0.0,
            next_id: 1,
            items: Vec::new(),
            seen_unread: 0,
            zones: Vec::new(),
            hovered: None,
            scroll_offset: 0,
            cfg_cache: AppConfig::default(),
        });

        unsafe {
            let bd_cls = to_wide("LGNotifBackdrop");
            let sf_cls = to_wide("LGNotifSurface");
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
                100,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null_mut(),
            );
            dwm_set_attr_u32(bd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
            dwm_set_attr_u32(bd, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED);

            let ptr = &mut *np as *mut NotificationPanel as *mut c_void;
            let sf = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                sf_cls.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                100,
                100,
                bd,
                std::ptr::null_mut(),
                hinstance,
                ptr,
            );

            np.backdrop_hwnd = bd;
            np.surface_hwnd = sf;
        }

        np.seed_initial_status_alerts();
        np
    }

    fn seed_initial_status_alerts(&mut self) {
        let st = SystemStatus::query_fast();
        if st.wifi_on && !st.wifi_ssid.is_empty() {
            self.push_internal(
                NotifCategory::Connectivity,
                None,
                "Wi-Fi Connected",
                &format!("{} ({}% signal)", st.wifi_ssid, st.wifi_signal),
                "Active wireless link ready",
                false,
            );
        }
        if st.bt_on && !st.bt_connected_name.is_empty() {
            self.push_internal(
                NotifCategory::Connectivity,
                None,
                "Bluetooth Audio",
                &st.bt_connected_name,
                "Paired device connected and ready",
                false,
            );
        }
        if let Some(pct) = st.battery_pct {
            if pct <= 25 && !st.battery_charging {
                self.push_internal(
                    NotifCategory::Battery,
                    None,
                    "Power",
                    &format!("Battery at {}%", pct),
                    "Connect charger soon for uninterrupted use",
                    true,
                );
            }
        }
        self.push_internal(
            NotifCategory::System,
            None,
            "Liquid Glass",
            "Dock Ready",
            "Drag apps from Launchpad or Explorer straight onto your dock to pin",
            false,
        );
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_dnd(&self) -> bool {
        self.dnd
    }

    pub fn unread_count(&self) -> usize {
        if self.dnd {
            0
        } else {
            self.seen_unread
        }
    }

    pub fn push_local(&mut self, category: NotifCategory, app: &str, title: &str, body: &str) {
        self.push_internal(category, None, app, title, body, true);
        if self.visible {
            self.card_anim = 0.25;
            self.ensure_anim();
            let cfg = self.cfg_cache.clone();
            self.redraw(&cfg);
        }
    }

    fn push_internal(
        &mut self,
        category: NotifCategory,
        win_toast_id: Option<u32>,
        app: &str,
        title: &str,
        body: &str,
        count_unread: bool,
    ) {
        if let Some(wid) = win_toast_id {
            if self.items.iter().any(|it| it.win_toast_id == Some(wid)) {
                return;
            }
        }
        if self.items.len() >= 18 {
            self.items.pop();
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.items.insert(
            0,
            NotifItem {
                id,
                win_toast_id,
                app: app.to_string(),
                title: title.to_string(),
                body: body.to_string(),
                created_ms: unsafe { GetTickCount64() },
                category,
                slide_out: 0.0,
                removing: false,
            },
        );
        if count_unread && !self.visible && !self.dnd {
            self.seen_unread = (self.seen_unread + 1).min(99);
        }
    }

    pub fn ingest_fetched_toasts(&mut self, cfg: &AppConfig) {
        self.syncing = false;
        let toasts = fetched_toasts_lock()
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        for t in toasts.into_iter().rev() {
            self.push_internal(
                NotifCategory::AppToast,
                Some(t.win_id),
                if t.app.is_empty() { "Windows" } else { &t.app },
                &t.title,
                &t.body,
                true,
            );
        }
        if self.visible {
            self.redraw(cfg);
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.stop_anim();
        unsafe {
            ShowWindow(self.surface_hwnd, SW_HIDE);
            ShowWindow(self.backdrop_hwnd, SW_HIDE);
        }
    }

    pub fn toggle(&mut self, mon_rect: RECT, anchor_x: i32, dock_top_y: i32, cfg: &AppConfig) {
        if self.visible {
            self.hide();
            return;
        }
        self.cfg_cache = cfg.clone();
        self.scale = window_dpi_scale(self.surface_hwnd);
        self.mon_rect = mon_rect;
        self.anchor_x = anchor_x;
        self.dock_top_y = dock_top_y;
        self.hovered = None;
        self.scroll_offset = 0;
        self.seen_unread = 0;

        let s = self.scale;
        self.pad = (16.0 * s).round();
        let pill_w = 368.0 * s;
        let pill_h = 446.0 * s;
        self.win_w = (pill_w + self.pad * 2.0).round() as i32;
        self.win_h = (pill_h + self.pad * 2.0).round() as i32;
        if self.mon_rect.right > self.mon_rect.left {
            self.win_x = (self.anchor_x - self.win_w / 2)
                .clamp(self.mon_rect.left + 8, self.mon_rect.right - self.win_w - 8);
            self.win_y = (self.dock_top_y - self.win_h + (self.pad * 0.35) as i32)
                .max(self.mon_rect.top + 8);
        }
        self.sync_backdrop(cfg, pill_w.round() as i32, pill_h.round() as i32);

        self.syncing = true;
        refresh_windows_toasts_async(self.notify_hwnd);

        self.visible = true;
        self.open_anim = 0.0;
        self.card_anim = 0.0;
        self.redraw(cfg);

        unsafe {
            SetWindowPos(
                self.backdrop_hwnd,
                HWND_TOPMOST,
                self.win_x + self.pad as i32 + 3,
                self.win_y + self.pad as i32 + 3,
                (pill_w.round() as i32 - 6).max(10),
                (pill_h.round() as i32 - 6).max(10),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            SetWindowPos(
                self.surface_hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                self.win_w,
                self.win_h,
                SWP_SHOWWINDOW,
            );
            SetForegroundWindow(self.surface_hwnd);
        }
        self.ensure_anim();
    }

    pub fn refresh_with_cfg(&mut self, cfg: &AppConfig) {
        self.cfg_cache = cfg.clone();
        if self.visible {
            let s = self.scale;
            let pill_w = (self.win_w as f32 - self.pad * 2.0).round() as i32;
            let pill_h = (self.win_h as f32 - self.pad * 2.0).round() as i32;
            let _ = s;
            self.sync_backdrop(cfg, pill_w, pill_h);
            self.redraw(cfg);
        }
    }

    fn sync_backdrop(&self, cfg: &AppConfig, pill_w: i32, pill_h: i32) {
        let bw = (pill_w - 6).max(10);
        let bh = (pill_h - 6).max(10);
        let r = match cfg.style {
            TaskbarStyle::Mac => (21.5 * self.scale).round().max(4.0) as i32,
            _ => (25.5 * self.scale).round().max(4.0) as i32,
        };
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
    }

    fn ensure_anim(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_anim_secs = qpc_now_secs();
            if !self.hi_res_held {
                acquire_high_res_timer();
                self.hi_res_held = true;
            }
            unsafe {
                SetTimer(self.surface_hwnd, TIMER_NOTIF_ANIM, 8, std::ptr::null());
            }
        }
    }

    fn stop_anim(&mut self) {
        if self.anim_running && !self.surface_hwnd.is_null() {
            unsafe { KillTimer(self.surface_hwnd, TIMER_NOTIF_ANIM) };
            self.anim_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
    }

    pub fn handle_anim_tick(&mut self, cfg: &AppConfig) {
        if !self.visible {
            self.stop_anim();
            return;
        }
        let now_s = qpc_now_secs();
        let dt = if self.last_anim_secs > 0.0 {
            (now_s - self.last_anim_secs).clamp(0.002, 0.045) as f32
        } else {
            0.016
        };
        self.last_anim_secs = now_s;

        self.open_anim = (self.open_anim + dt / 0.17).min(1.0);
        self.card_anim = (self.card_anim + dt / 0.24).min(1.0);
        let dnd_target = if self.dnd { 1.0 } else { 0.0 };
        let k_factor = 1.0 - (-22.0 * dt).exp();
        self.dnd_knob += (dnd_target - self.dnd_knob) * k_factor;
        if self.syncing {
            self.pulse_phase = (self.pulse_phase + dt * 6.5) % std::f32::consts::TAU;
        }

        let mut removed_any = false;
        for it in &mut self.items {
            if it.removing {
                it.slide_out = (it.slide_out + dt / 0.16).min(1.0);
                if it.slide_out >= 1.0 {
                    removed_any = true;
                }
            }
        }
        if removed_any {
            self.items.retain(|it| !(it.removing && it.slide_out >= 1.0));
        }

        let needs_redraw = self.card_anim < 1.0
            || (self.dnd_knob - dnd_target).abs() > 0.015
            || self.syncing
            || self.items.iter().any(|it| it.removing);
        if needs_redraw {
            self.redraw(cfg);
        } else {
            self.present_animated();
        }

        let still_active = self.open_anim < 1.0
            || self.card_anim < 1.0
            || (self.dnd_knob - dnd_target).abs() > 0.015
            || self.syncing
            || self.items.iter().any(|it| it.removing);
        if !still_active {
            self.open_anim = 1.0;
            self.card_anim = 1.0;
            self.dnd_knob = dnd_target;
            self.redraw(cfg);
            self.stop_anim();
        }
    }

    fn present_animated(&self) {
        let t = self.open_anim.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let dy = ((1.0 - ease) * 18.0 * self.scale).round() as i32;
        let alpha = (ease * 255.0).round().clamp(12.0, 255.0) as u8;
        unsafe {
            SetWindowPos(
                self.backdrop_hwnd,
                HWND_TOPMOST,
                self.win_x + self.pad as i32 + 3,
                self.win_y + dy + self.pad as i32 + 3,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE,
            );
        }
        self.surface
            .present_to_layered_window_alpha(self.surface_hwnd, self.win_x, self.win_y + dy, alpha);
    }

    pub fn redraw(&mut self, cfg: &AppConfig) {
        if !self.visible {
            return;
        }
        self.cfg_cache = cfg.clone();
        let s = self.scale;
        let pill_w = self.win_w as f32 - self.pad * 2.0;
        let pill_h = self.win_h as f32 - self.pad * 2.0;
        let pill_rect = RectF {
            X: self.pad,
            Y: self.pad,
            Width: pill_w,
            Height: pill_h,
        };
        let radius = match cfg.style {
            TaskbarStyle::Mac => 24.0 * s,
            _ => 28.0 * s,
        };

        let mut zones = Vec::new();
        let hovered = self.hovered;
        let items = self.items.clone();
        let pad = self.pad;
        let card_anim = self.card_anim;
        let dnd = self.dnd;
        let dnd_knob = self.dnd_knob;
        let syncing = self.syncing;
        let pulse = self.pulse_phase;
        let scroll_off = self.scroll_offset;

        self.surface.render_with_glass(
            self.win_w,
            self.win_h,
            pill_rect,
            radius,
            GlassAppearance::from_cfg(cfg),
            cfg.style,
            s,
            None,
            |gfx| unsafe {
                let palette = cfg
                    .material
                    .glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
                let x0 = pad + 16.0 * s;
                let y0 = pad + 16.0 * s;
                let inner_w = pill_w - 32.0 * s;

                // Header: Bell Orb + Title + DND Animated Pill + Clear All
                fill_round_rect(gfx, x0, y0 + 2.0 * s, 26.0 * s, 26.0 * s, 13.0 * s, argb(235, 59, 130, 246));
                draw_glyph_bell(gfx, x0 + 13.0 * s, y0 + 15.0 * s, s * 0.85, argb(255, 255, 255, 255));

                let hfont = GpFontGuard::new(
                    "Segoe UI Variable Display",
                    14.0 * s,
                    true,
                    STRING_ALIGNMENT_NEAR,
                    STRING_ALIGNMENT_CENTER,
                    false,
                );
                draw_text(
                    gfx,
                    "Notifications",
                    &hfont,
                    RectF {
                        X: x0 + 34.0 * s,
                        Y: y0,
                        Width: 120.0 * s,
                        Height: 30.0 * s,
                    },
                    palette.text_primary,
                );

                // Animated Focus / DND Switch Pill
                let dnd_r = RectF {
                    X: x0 + inner_w - 152.0 * s,
                    Y: y0 + 3.0 * s,
                    Width: 78.0 * s,
                    Height: 24.0 * s,
                };
                let dnd_idx = zones.len();
                zones.push(NZone {
                    rect: dnd_r,
                    action: NotifAction::ToggleDnd,
                });
                let hov_dnd = hovered == Some(dnd_idx);
                let dnd_bg = if dnd {
                    argb(215, 139, 92, 246)
                } else if hov_dnd {
                    argb(56, 255, 255, 255)
                } else {
                    argb(30, 255, 255, 255)
                };
                fill_round_rect(gfx, dnd_r.X, dnd_r.Y, dnd_r.Width, dnd_r.Height, 12.0 * s, dnd_bg);
                draw_round_rect(
                    gfx,
                    dnd_r.X,
                    dnd_r.Y,
                    dnd_r.Width,
                    dnd_r.Height,
                    12.0 * s,
                    argb(85, 255, 255, 255),
                    1.0 * s,
                );
                let kx = dnd_r.X + 4.0 * s + dnd_knob * 12.0 * s;
                fill_round_rect(gfx, kx, dnd_r.Y + 6.0 * s, 12.0 * s, 12.0 * s, 6.0 * s, argb(245, 255, 255, 255));
                let df = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    9.8 * s,
                    true,
                    STRING_ALIGNMENT_FAR,
                    STRING_ALIGNMENT_CENTER,
                    false,
                );
                draw_text(
                    gfx,
                    if dnd { "Focus" } else { "Alerts" },
                    &df,
                    RectF {
                        X: dnd_r.X + 26.0 * s,
                        Y: dnd_r.Y,
                        Width: dnd_r.Width - 34.0 * s,
                        Height: dnd_r.Height,
                    },
                    argb(255, 255, 255, 255),
                );

                // Clear All button
                let clr_r = RectF {
                    X: x0 + inner_w - 68.0 * s,
                    Y: y0 + 3.0 * s,
                    Width: 68.0 * s,
                    Height: 24.0 * s,
                };
                let clr_idx = zones.len();
                zones.push(NZone {
                    rect: clr_r,
                    action: NotifAction::ClearAll,
                });
                let hov_clr = hovered == Some(clr_idx);
                fill_round_rect(
                    gfx,
                    clr_r.X,
                    clr_r.Y,
                    clr_r.Width,
                    clr_r.Height,
                    12.0 * s,
                    if hov_clr { argb(62, 255, 255, 255) } else { argb(30, 255, 255, 255) },
                );
                draw_round_rect(gfx, clr_r.X, clr_r.Y, clr_r.Width, clr_r.Height, 12.0 * s, argb(76, 255, 255, 255), 1.0 * s);
                let bf = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    9.8 * s,
                    true,
                    STRING_ALIGNMENT_CENTER,
                    STRING_ALIGNMENT_CENTER,
                    false,
                );
                draw_text(gfx, "Clear All", &bf, clr_r, palette.text_primary);

                // Subtle syncing indicator strip
                let cur_y = y0 + 38.0 * s;
                if syncing {
                    let pulse_a = (45.0 + pulse.sin().abs() * 55.0).round() as u8;
                    fill_round_rect(gfx, x0, cur_y, inner_w, 3.0 * s, 1.5 * s, argb(pulse_a, 100, 210, 255));
                }

                let foot_y = pad + pill_h - 48.0 * s;
                let list_h = foot_y - cur_y - 8.0 * s;
                let card_h = 74.0 * s;
                let gap = 9.0 * s;
                let visible_cards = ((list_h / (card_h + gap)).floor().max(1.0)) as usize;

                if items.is_empty() {
                    fill_round_rect(gfx, x0, cur_y + 18.0 * s, inner_w, 168.0 * s, 18.0 * s, argb(26, 255, 255, 255));
                    draw_round_rect(
                        gfx,
                        x0,
                        cur_y + 18.0 * s,
                        inner_w,
                        168.0 * s,
                        18.0 * s,
                        argb(66, 255, 255, 255),
                        1.0 * s,
                    );
                    fill_round_rect(
                        gfx,
                        x0 + inner_w * 0.5 - 22.0 * s,
                        cur_y + 42.0 * s,
                        44.0 * s,
                        44.0 * s,
                        22.0 * s,
                        argb(55, 100, 210, 255),
                    );
                    draw_glyph_bell(
                        gfx,
                        x0 + inner_w * 0.5,
                        cur_y + 64.0 * s,
                        s * 1.25,
                        argb(245, 224, 244, 255),
                    );
                    let ef = GpFontGuard::new(
                        "Segoe UI Variable Display",
                        13.5 * s,
                        true,
                        STRING_ALIGNMENT_CENTER,
                        STRING_ALIGNMENT_CENTER,
                        false,
                    );
                    draw_text(
                        gfx,
                        if dnd { "Focus Mode Active" } else { "All Caught Up" },
                        &ef,
                        RectF {
                            X: x0,
                            Y: cur_y + 96.0 * s,
                            Width: inner_w,
                            Height: 22.0 * s,
                        },
                        palette.text_primary,
                    );
                    let sf = GpFontGuard::new(
                        "Segoe UI Variable Text",
                        10.5 * s,
                        false,
                        STRING_ALIGNMENT_CENTER,
                        STRING_ALIGNMENT_CENTER,
                        true,
                    );
                    draw_text(
                        gfx,
                        "No pending alerts — sync Windows or send a test notification",
                        &sf,
                        RectF {
                            X: x0 + 16.0 * s,
                            Y: cur_y + 120.0 * s,
                            Width: inner_w - 32.0 * s,
                            Height: 36.0 * s,
                        },
                        palette.text_secondary,
                    );
                } else {
                    let now_ms = GetTickCount64();
                    let tf = GpFontGuard::new(
                        "Segoe UI Variable Text",
                        11.6 * s,
                        true,
                        STRING_ALIGNMENT_NEAR,
                        STRING_ALIGNMENT_CENTER,
                        true,
                    );
                    let af = GpFontGuard::new(
                        "Segoe UI Variable Text",
                        9.4 * s,
                        false,
                        STRING_ALIGNMENT_NEAR,
                        STRING_ALIGNMENT_CENTER,
                        true,
                    );
                    let bf_body = GpFontGuard::new(
                        "Segoe UI Variable Text",
                        10.2 * s,
                        false,
                        STRING_ALIGNMENT_NEAR,
                        STRING_ALIGNMENT_NEAR,
                        true,
                    );
                    let tm_f = GpFontGuard::new(
                        "Segoe UI Variable Text",
                        9.2 * s,
                        false,
                        STRING_ALIGNMENT_FAR,
                        STRING_ALIGNMENT_CENTER,
                        false,
                    );

                    for (slot, item) in items.iter().skip(scroll_off).take(visible_cards).enumerate() {
                        // Staggered entrance animation + horizontal slide-out on dismiss
                        let stag = ((card_anim - slot as f32 * 0.12) / 0.64).clamp(0.0, 1.0);
                        let sease = 1.0 - (1.0 - stag).powi(3);
                        let dy_stagger = (1.0 - sease) * 14.0 * s;
                        let dx_dismiss = item.slide_out * item.slide_out * 90.0 * s;
                        let cy = cur_y + slot as f32 * (card_h + gap) + dy_stagger;
                        let cx = x0 + dx_dismiss;

                        let card_r = RectF {
                            X: cx,
                            Y: cy,
                            Width: inner_w,
                            Height: card_h,
                        };
                        let alpha_scale = (1.0 - item.slide_out).clamp(0.08, 1.0) * sease;
                        let bg_a = (34.0 * alpha_scale).round() as u8;
                        let bd_a = (74.0 * alpha_scale).round() as u8;
                        fill_round_rect(gfx, card_r.X, card_r.Y, card_r.Width, card_r.Height, 16.0 * s, argb(bg_a, 255, 255, 255));
                        draw_round_rect(
                            gfx,
                            card_r.X,
                            card_r.Y,
                            card_r.Width,
                            card_r.Height,
                            16.0 * s,
                            argb(bd_a, 255, 255, 255),
                            1.0 * s,
                        );

                        // Category Orb
                        let orb_col = match item.category {
                            NotifCategory::Connectivity => argb(235, 59, 130, 246),
                            NotifCategory::Battery => argb(235, 245, 158, 11),
                            NotifCategory::DockEvent => argb(235, 56, 189, 248),
                            NotifCategory::AppToast => argb(235, 139, 92, 246),
                            NotifCategory::System => argb(235, 74, 222, 128),
                        };
                        fill_round_rect(gfx, cx + 10.0 * s, cy + 12.0 * s, 30.0 * s, 30.0 * s, 15.0 * s, orb_col);
                        let gx = cx + 25.0 * s;
                        let gy = cy + 27.0 * s;
                        match item.category {
                            NotifCategory::Connectivity if item.app.to_lowercase().contains("blue") => {
                                draw_glyph_bluetooth(gfx, gx, gy, s * 0.85, argb(255, 255, 255, 255));
                            }
                            NotifCategory::Connectivity => {
                                draw_glyph_wifi(gfx, gx, gy, s * 0.85, argb(255, 255, 255, 255));
                            }
                            NotifCategory::Battery => {
                                draw_glyph_battery_mini(gfx, gx, gy, s * 0.9, argb(255, 255, 255, 255));
                            }
                            NotifCategory::DockEvent => {
                                draw_glyph_dock_bar(gfx, gx, gy, s * 0.85, argb(255, 255, 255, 255));
                            }
                            NotifCategory::AppToast => {
                                draw_glyph_bell(gfx, gx, gy, s * 0.85, argb(255, 255, 255, 255));
                            }
                            NotifCategory::System => {
                                draw_glyph_sparkles(gfx, gx, gy, s * 0.85, argb(255, 255, 255, 255));
                            }
                        }

                        // Dismiss X button
                        let x_btn = RectF {
                            X: cx + inner_w - 28.0 * s,
                            Y: cy + 8.0 * s,
                            Width: 20.0 * s,
                            Height: 20.0 * s,
                        };
                        let didx = zones.len();
                        zones.push(NZone {
                            rect: x_btn,
                            action: NotifAction::DismissCard(item.id),
                        });
                        if hovered == Some(didx) {
                            fill_round_rect(
                                gfx,
                                x_btn.X,
                                x_btn.Y,
                                x_btn.Width,
                                x_btn.Height,
                                10.0 * s,
                                argb(66, 255, 255, 255),
                            );
                        }
                        draw_glyph_close_x(
                            gfx,
                            x_btn.X + x_btn.Width * 0.5,
                            x_btn.Y + x_btn.Height * 0.5,
                            s * 0.85,
                            argb(220, 235, 245, 255),
                        );

                        // App badge + Age
                        let mins = now_ms.saturating_sub(item.created_ms) / 60_000;
                        let age = if mins == 0 {
                            "Just now".to_string()
                        } else if mins < 60 {
                            format!("{}m ago", mins)
                        } else {
                            format!("{}h ago", mins / 60)
                        };
                        draw_text(
                            gfx,
                            &item.app,
                            &af,
                            RectF {
                                X: cx + 48.0 * s,
                                Y: cy + 8.0 * s,
                                Width: inner_w - 134.0 * s,
                                Height: 14.0 * s,
                            },
                            argb(200, 180, 218, 255),
                        );
                        draw_text(
                            gfx,
                            &age,
                            &tm_f,
                            RectF {
                                X: cx + inner_w - 94.0 * s,
                                Y: cy + 8.0 * s,
                                Width: 60.0 * s,
                                Height: 14.0 * s,
                            },
                            argb(185, 200, 218, 245),
                        );

                        draw_text(
                            gfx,
                            &item.title,
                            &tf,
                            RectF {
                                X: cx + 48.0 * s,
                                Y: cy + 23.0 * s,
                                Width: inner_w - 60.0 * s,
                                Height: 18.0 * s,
                            },
                            palette.text_primary,
                        );
                        draw_text(
                            gfx,
                            &item.body,
                            &bf_body,
                            RectF {
                                X: cx + 48.0 * s,
                                Y: cy + 43.0 * s,
                                Width: inner_w - 60.0 * s,
                                Height: 24.0 * s,
                            },
                            palette.text_secondary,
                        );
                    }
                }

                // Footer strip: Sync Windows / Send Test Alert / Win Center
                let fgap = 8.0 * s;
                let bw = (inner_w - fgap * 2.0) / 3.0;
                for (i, (lbl, act)) in [
                    ("Sync Windows", NotifAction::SyncNow),
                    ("Test Alert", NotifAction::TestAlert),
                    ("Win Center", NotifAction::OpenWindowsActionCenter),
                ]
                .iter()
                .enumerate()
                {
                    let bx = x0 + i as f32 * (bw + fgap);
                    let r = RectF {
                        X: bx,
                        Y: foot_y,
                        Width: bw,
                        Height: 32.0 * s,
                    };
                    let zidx = zones.len();
                    zones.push(NZone {
                        rect: r,
                        action: *act,
                    });
                    let hov = hovered == Some(zidx);
                    fill_round_rect(
                        gfx,
                        bx,
                        foot_y,
                        bw,
                        32.0 * s,
                        13.0 * s,
                        if hov { argb(58, 255, 255, 255) } else { argb(30, 255, 255, 255) },
                    );
                    draw_round_rect(gfx, bx, foot_y, bw, 32.0 * s, 13.0 * s, argb(72, 255, 255, 255), 1.0 * s);
                    draw_text(gfx, lbl, &bf, r, palette.text_primary);
                }
            },
        );

        self.zones = zones;
        self.present_animated();
    }

    pub fn render_preview_bmp(&mut self, cfg: &AppConfig, path: &str) {
        self.cfg_cache = cfg.clone();
        self.scale = 1.25;
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let pill_w = 368.0 * s;
        let pill_h = 446.0 * s;
        self.win_w = (pill_w + self.pad * 2.0).round() as i32;
        self.win_h = (pill_h + self.pad * 2.0).round() as i32;
        self.open_anim = 1.0;
        self.card_anim = 1.0;
        self.dnd_knob = if self.dnd { 1.0 } else { 0.0 };
        self.visible = true;
        self.redraw(cfg);
        self.visible = false;
        self.surface.save_preview_bmp(path);
    }

    fn hit_test(&self, px: i32, py: i32) -> Option<usize> {
        let fx = px as f32;
        let fy = py as f32;
        for (i, z) in self.zones.iter().enumerate().rev() {
            if fx >= z.rect.X
                && fx <= z.rect.X + z.rect.Width
                && fy >= z.rect.Y
                && fy <= z.rect.Y + z.rect.Height
            {
                return Some(i);
            }
        }
        None
    }

    pub fn handle_mouse_move(&mut self, px: i32, py: i32, cfg: &AppConfig) {
        let hit = self.hit_test(px, py);
        if hit != self.hovered {
            self.hovered = hit;
            self.redraw(cfg);
        }
    }

    pub fn handle_scroll(&mut self, delta: i16, cfg: &AppConfig) {
        if delta < 0 && self.scroll_offset + 3 < self.items.len() {
            self.scroll_offset += 1;
            self.redraw(cfg);
        } else if delta > 0 && self.scroll_offset > 0 {
            self.scroll_offset -= 1;
            self.redraw(cfg);
        }
    }

    pub fn handle_click(&mut self, px: i32, py: i32, cfg: &AppConfig) -> NotifAction {
        let Some(idx) = self.hit_test(px, py) else {
            return NotifAction::None;
        };
        let act = self.zones[idx].action;
        match act {
            NotifAction::ToggleDnd => {
                self.dnd = !self.dnd;
                self.seen_unread = 0;
                self.ensure_anim();
                self.redraw(cfg);
            }
            NotifAction::DismissCard(id) => {
                if let Some(it) = self.items.iter_mut().find(|x| x.id == id) {
                    it.removing = true;
                    if let Some(wid) = it.win_toast_id {
                        dismiss_windows_toast_async(Some(wid));
                    }
                    self.ensure_anim();
                }
            }
            NotifAction::ClearAll => {
                for it in &mut self.items {
                    it.removing = true;
                }
                dismiss_windows_toast_async(None);
                self.seen_unread = 0;
                if !self.items.is_empty() {
                    self.ensure_anim();
                }
            }
            NotifAction::SyncNow => {
                self.syncing = true;
                self.ensure_anim();
                refresh_windows_toasts_async(self.notify_hwnd);
                self.redraw(cfg);
            }
            NotifAction::TestAlert => {
                self.push_internal(
                    NotifCategory::DockEvent,
                    None,
                    "Liquid Glass",
                    "Test Notification",
                    "Custom Liquid Glass Notification Center is active and responsive!",
                    false,
                );
                self.card_anim = 0.25;
                self.ensure_anim();
                self.redraw(cfg);
            }
            _ => {}
        }
        act
    }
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
    if msg == WM_ACTIVATE && (wparam & 0xFFFF) == 0 {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NotificationPanel;
        if !ptr.is_null() {
            (*ptr).hide();
        }
        return 0;
    }
    if msg == 0x0081 {
        let cs = &*(lparam as *const crate::drawer::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return TRUE as LRESULT;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NotificationPanel;
    if !ptr.is_null() {
        let np = &*ptr;
        let notify = np.notify_hwnd;
        if msg == WM_SETCURSOR {
            let cur = if np.hovered.is_some() { IDC_HAND } else { IDC_ARROW };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            return TRUE as LRESULT;
        }
        match msg {
            WM_MOUSEMOVE | WM_LBUTTONUP | WM_MOUSEWHEEL | WM_TIMER => {
                PostMessageW(notify, NOTIF_FWD_BASE + (msg & 0x3FF), wparam, lparam);
                return 0;
            }
            WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
                (*ptr).hide();
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
