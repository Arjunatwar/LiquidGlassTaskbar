use crate::apps::SystemStatus;
use crate::config::{AppConfig, DockSize, GlassBlurMode, GlassMaterial, TaskbarStyle};
use crate::glass::{
    argb, draw_glyph_audio_device, draw_glyph_back, draw_glyph_bluetooth,
    draw_glyph_brightness, draw_glyph_chevron, draw_glyph_dock_bar, draw_glyph_fullscreen,
    draw_glyph_lock, draw_glyph_media, draw_glyph_palette, draw_glyph_prism, draw_glyph_snip,
    draw_glyph_sparkles, draw_glyph_speaker, draw_glyph_wifi, draw_round_rect, draw_text,
    draw_win_taskview_icon, fill_round_rect, GlassAppearance, GpFontGuard, LayeredSurface,
};
use crate::system_hw::{
    query_bluetooth_status, query_wifi_status, BluetoothStatusInfo, WifiStatusInfo,
};
use crate::win32::*;
use std::ffi::c_void;

pub const CP_FWD_BASE: u32 = WM_APP + 0x3000;
const TIMER_CP_ANIM: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ControlPage {
    Main,
    Wifi,
    Bluetooth,
    LiquidGlass,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ControlAction {
    ShowPage(ControlPage),
    ToggleWifiRadio,
    ScanWifi,
    OpenWifiFlyout,
    OpenWifiSettings,
    ClickWifiNetwork(usize),
    ToggleBtPower,
    ToggleBtDiscovery,
    OpenBtPair,
    OpenSoundOutput,
    OpenBluetoothSettings,
    ClickBtDevice(usize),
    OpenDisplaySettings,
    SetMaterial(GlassMaterial),
    SetSeeThrough(f32),
    SetRimGlow(f32),
    SetBlurMode(GlassBlurMode),
    ResetGlassDefaults,
    OpenStudio,
    ClosePanel,
    CycleStyle,
    ToggleGlassQuality,
    SetDockSize(DockSize),
    ToggleAutoHideFullscreen,
    ToggleMute,
    SetVolume(f32),
    SetBrightness(f32),
    SetMagnification(f32),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    ScreenSnip,
    NotificationCenter,
    TaskView,
    LockScreen,
}

#[derive(Clone)]
struct CpZone {
    rect: RectF,
    action: ControlAction,
    slider_kind: Option<u8>, // 1=Volume, 2=Magnification, 3=Brightness, 4=SeeThrough, 5=RimGlow
}

pub struct ControlPanel {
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
    style: TaskbarStyle,
    material: GlassMaterial,
    page: ControlPage,
    zones: Vec<CpZone>,
    hovered: Option<usize>,
    dragging_slider: Option<u8>,
    open_anim: f32,
    page_anim: f32,
    page_dir: f32,
    busy_phase: f32,
    wifi_knob: f32,
    bt_knob: f32,
    anim_running: bool,
    hi_res_held: bool,
    last_anim_secs: f64,
    status: SystemStatus,
    wifi_info: WifiStatusInfo,
    bt_info: BluetoothStatusInfo,
    wifi_busy: bool,
    bt_busy: bool,
    cfg_cache: AppConfig,
}

impl Drop for ControlPanel {
    fn drop(&mut self) {
        if self.anim_running && !self.surface_hwnd.is_null() {
            unsafe { KillTimer(self.surface_hwnd, TIMER_CP_ANIM) };
            self.anim_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
    }
}

impl ControlPanel {
    pub fn new(hinstance: HINSTANCE, notify_hwnd: HWND) -> Box<Self> {
        let mut cp = Box::new(Self {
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
            win_w: 390,
            win_h: 410,
            pad: 16.0,
            style: TaskbarStyle::Mac,
            material: GlassMaterial::Crystal,
            page: ControlPage::Main,
            zones: Vec::new(),
            hovered: None,
            dragging_slider: None,
            open_anim: 1.0,
            page_anim: 1.0,
            page_dir: 1.0,
            busy_phase: 0.0,
            wifi_knob: 1.0,
            bt_knob: 0.0,
            anim_running: false,
            hi_res_held: false,
            last_anim_secs: 0.0,
            status: SystemStatus::query_fast(),
            wifi_info: WifiStatusInfo::default(),
            bt_info: BluetoothStatusInfo::default(),
            wifi_busy: false,
            bt_busy: false,
            cfg_cache: AppConfig::default(),
        });

        unsafe {
            let bd_cls = to_wide("LGControlBackdrop");
            let sf_cls = to_wide("LGControlSurface");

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

            let ptr = &mut *cp as *mut ControlPanel as *mut c_void;
            let sf = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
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

            cp.backdrop_hwnd = bd;
            cp.surface_hwnd = sf;
        }
        cp
    }

    #[allow(dead_code)]
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn wifi_network(&self, idx: usize) -> Option<&crate::system_hw::WifiNetworkInfo> {
        self.wifi_info.networks.get(idx)
    }

    pub fn bt_device(&self, idx: usize) -> Option<&crate::system_hw::BtDeviceInfo> {
        self.bt_info.devices.get(idx)
    }

    pub fn bt_is_discoverable(&self) -> bool {
        self.bt_info.discoverable
    }

    pub fn wifi_is_on(&self) -> bool {
        if self.page == ControlPage::Wifi {
            self.wifi_info.radio_on
        } else {
            self.status.wifi_on
        }
    }

    pub fn bt_is_on(&self) -> bool {
        if self.page == ControlPage::Bluetooth {
            self.bt_info.radio_on
        } else {
            self.status.bt_on
        }
    }

    pub fn set_wifi_busy(&mut self, busy: bool, cfg: &AppConfig) {
        self.wifi_busy = busy;
        if busy {
            self.start_anim();
        }
        if self.visible {
            self.redraw(cfg);
        }
    }

    pub fn set_bt_busy(&mut self, busy: bool, cfg: &AppConfig) {
        self.bt_busy = busy;
        if busy {
            self.start_anim();
        }
        if self.visible {
            self.redraw(cfg);
        }
    }

    pub fn set_page(&mut self, page: ControlPage, cfg: &AppConfig) {
        self.page_dir = if page == ControlPage::Main { -1.0 } else { 1.0 };
        self.page = page;
        self.hovered = None;
        self.dragging_slider = None;
        self.refresh_subpage_data();
        self.wifi_knob = if self.wifi_is_on() { 1.0 } else { 0.0 };
        self.bt_knob = if self.bt_is_on() { 1.0 } else { 0.0 };
        if self.visible {
            self.recompute_bounds(cfg);
            self.page_anim = 0.0;
            self.redraw(cfg);
            self.start_anim();
        }
    }

    pub fn reload_hardware_and_redraw(&mut self, cfg: &AppConfig) {
        self.wifi_busy = false;
        self.bt_busy = false;
        self.status = SystemStatus::query_fast();
        self.refresh_subpage_data();
        if self.visible {
            self.recompute_bounds(cfg);
            self.start_anim();
            self.redraw(cfg);
        }
    }

    fn refresh_subpage_data(&mut self) {
        match self.page {
            ControlPage::Wifi => {
                self.wifi_info = query_wifi_status();
            }
            ControlPage::Bluetooth => {
                self.bt_info = query_bluetooth_status();
            }
            ControlPage::Main | ControlPage::LiquidGlass => {}
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.dragging_slider = None;
        self.wifi_busy = false;
        self.bt_busy = false;
        if self.anim_running {
            unsafe { KillTimer(self.surface_hwnd, TIMER_CP_ANIM) };
            self.anim_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
        unsafe {
            ReleaseCapture();
            ShowWindow(self.surface_hwnd, SW_HIDE);
            ShowWindow(self.backdrop_hwnd, SW_HIDE);
        }
    }

    fn panel_dimensions(&self, cfg: &AppConfig) -> (f32, f32) {
        let s = self.scale;
        match self.page {
            ControlPage::Wifi | ControlPage::Bluetooth => match cfg.style {
                TaskbarStyle::Mac => (368.0 * s, 434.0 * s),
                _ => (388.0 * s, 438.0 * s),
            },
            ControlPage::LiquidGlass => match cfg.style {
                TaskbarStyle::Mac => (368.0 * s, 456.0 * s),
                _ => (388.0 * s, 456.0 * s),
            },
            ControlPage::Main => {
                let has_bri = self.status.brightness_pct.is_some();
                match cfg.style {
                    TaskbarStyle::Mac => {
                        let ph = if has_bri { 498.0 * s } else { 430.0 * s };
                        (356.0 * s, ph)
                    }
                    _ => {
                        let ph = if has_bri { 480.0 * s } else { 426.0 * s };
                        (388.0 * s, ph)
                    }
                }
            }
        }
    }

    fn recompute_bounds(&mut self, cfg: &AppConfig) {
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let (pw, ph) = self.panel_dimensions(cfg);
        self.win_w = (pw + self.pad * 2.0).round() as i32;
        self.win_h = (ph + self.pad * 2.0).round() as i32;
        if self.mon_rect.right > self.mon_rect.left {
            self.win_x = (self.anchor_x - self.win_w / 2)
                .clamp(self.mon_rect.left + 8, self.mon_rect.right - self.win_w - 8);
            self.win_y = (self.dock_top_y - self.win_h + (self.pad * 0.35) as i32)
                .max(self.mon_rect.top + 8);
        }
        self.sync_backdrop(cfg, pw.round() as i32, ph.round() as i32);
    }

    pub fn open_page(
        &mut self,
        page: ControlPage,
        mon_rect: RECT,
        anchor_x: i32,
        dock_top_y: i32,
        cfg: &AppConfig,
    ) {
        if self.visible && self.page == page {
            self.hide();
            return;
        }
        if self.visible {
            self.mon_rect = mon_rect;
            self.anchor_x = anchor_x;
            self.dock_top_y = dock_top_y;
            self.set_page(page, cfg);
            return;
        }
        self.show_at_page(page, mon_rect, anchor_x, dock_top_y, cfg);
    }

    pub fn toggle(&mut self, mon_rect: RECT, anchor_x: i32, dock_top_y: i32, cfg: &AppConfig) {
        if self.visible {
            self.hide();
            return;
        }
        self.show_at_page(ControlPage::Main, mon_rect, anchor_x, dock_top_y, cfg);
    }

    fn show_at_page(
        &mut self,
        page: ControlPage,
        mon_rect: RECT,
        anchor_x: i32,
        dock_top_y: i32,
        cfg: &AppConfig,
    ) {
        self.cfg_cache = cfg.clone();
        self.style = cfg.style;
        self.material = cfg.material;
        self.page = page;
        self.status = SystemStatus::query_fast();
        crate::apps::refresh_hw_summary_async(self.notify_hwnd);
        self.hovered = None;
        self.dragging_slider = None;
        self.wifi_busy = false;
        self.bt_busy = false;
        self.page_anim = 1.0;
        self.refresh_subpage_data();
        self.wifi_knob = if self.wifi_is_on() { 1.0 } else { 0.0 };
        self.bt_knob = if self.bt_is_on() { 1.0 } else { 0.0 };
        self.scale = window_dpi_scale(self.surface_hwnd);
        self.mon_rect = mon_rect;
        self.anchor_x = anchor_x;
        self.dock_top_y = dock_top_y;

        self.recompute_bounds(cfg);

        self.visible = true;
        self.open_anim = 0.0;
        self.redraw(cfg);

        unsafe {
            ShowWindow(self.backdrop_hwnd, SW_HIDE);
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
        self.start_anim();
    }

    pub fn refresh_with_cfg(&mut self, cfg: &AppConfig) {
        self.cfg_cache = cfg.clone();
        self.style = cfg.style;
        self.material = cfg.material;
        self.status = SystemStatus::query_fast();
        self.refresh_subpage_data();
        if self.visible {
            self.recompute_bounds(cfg);
            self.redraw(cfg);
        }
    }

    fn sync_backdrop(&self, cfg: &AppConfig, pill_w: i32, pill_h: i32) {
        let bw = (pill_w - 8).max(10);
        let bh = (pill_h - 8).max(10);
        let r = match self.style {
            TaskbarStyle::Mac => (20.5 * self.scale).round().max(4.0) as i32,
            _ => (24.5 * self.scale).round().max(4.0) as i32,
        };
        let palette = self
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

    fn start_anim(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            self.last_anim_secs = qpc_now_secs();
            if !self.hi_res_held {
                acquire_high_res_timer();
                self.hi_res_held = true;
            }
            unsafe {
                SetTimer(self.surface_hwnd, TIMER_CP_ANIM, 8, std::ptr::null());
            }
        }
    }

    pub fn handle_anim_tick(&mut self, cfg: &AppConfig) {
        if !self.visible {
            if self.anim_running {
                unsafe { KillTimer(self.surface_hwnd, TIMER_CP_ANIM) };
                self.anim_running = false;
            }
            if self.hi_res_held {
                release_high_res_timer();
                self.hi_res_held = false;
            }
            return;
        }
        let now_s = qpc_now_secs();
        let dt = if self.last_anim_secs > 0.0 {
            (now_s - self.last_anim_secs).clamp(0.002, 0.045) as f32
        } else {
            0.016
        };
        self.last_anim_secs = now_s;
        self.open_anim = (self.open_anim + dt / 0.16).min(1.0);
        self.page_anim = (self.page_anim + dt / 0.18).min(1.0);
        let wt = if self.wifi_is_on() { 1.0 } else { 0.0 };
        let bt = if self.bt_is_on() { 1.0 } else { 0.0 };
        let kfac = 1.0 - (-20.0 * dt).exp();
        self.wifi_knob += (wt - self.wifi_knob) * kfac;
        self.bt_knob += (bt - self.bt_knob) * kfac;
        let busy_any = self.wifi_busy || self.bt_busy;
        if busy_any {
            self.busy_phase = (self.busy_phase + dt * 6.5) % std::f32::consts::TAU;
        }

        let need_redraw = self.page_anim < 1.0
            || busy_any
            || (self.wifi_knob - wt).abs() > 0.015
            || (self.bt_knob - bt).abs() > 0.015;
        if need_redraw {
            self.redraw(cfg);
        } else {
            self.present_animated();
        }

        let still_active = self.open_anim < 1.0 || need_redraw;
        if !still_active {
            self.open_anim = 1.0;
            self.page_anim = 1.0;
            self.wifi_knob = wt;
            self.bt_knob = bt;
            self.redraw(cfg);
            if self.anim_running {
                unsafe { KillTimer(self.surface_hwnd, TIMER_CP_ANIM) };
                self.anim_running = false;
            }
            if self.hi_res_held {
                release_high_res_timer();
                self.hi_res_held = false;
            }
        }
    }

    fn present_animated(&self) {
        let t = self.open_anim.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let dy = ((1.0 - ease) * 18.0 * self.scale).round() as i32;
        let alpha = (ease * 255.0).round().clamp(12.0, 255.0) as u8;
        let pw = (self.win_w as f32 - self.pad * 2.0).round() as i32;
        let ph = (self.win_h as f32 - self.pad * 2.0).round() as i32;
        let bw = (pw - 8).max(10);
        let bh = (ph - 8).max(10);
        let bx = self.win_x + self.pad as i32 + 4;
        let by = self.win_y + dy + self.pad as i32 + 4;
        self.surface
            .present_to_layered_window_alpha(self.surface_hwnd, self.win_x, self.win_y + dy, alpha);
        let show_bd = t >= 0.999 && dy == 0 && self.page_anim >= 0.999;
        place_glass_backdrop_behind(self.backdrop_hwnd, self.surface_hwnd, bx, by, bw, bh, show_bd);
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
        let status = self.status.clone();
        let wifi_info = self.wifi_info.clone();
        let bt_info = self.bt_info.clone();
        let wifi_busy = self.wifi_busy;
        let bt_busy = self.bt_busy;
        let busy_phase = self.busy_phase;
        let wifi_knob = self.wifi_knob;
        let bt_knob = self.bt_knob;
        let pad = self.pad;
        let pease = 1.0 - (1.0 - self.page_anim.clamp(0.0, 1.0)).powi(3);
        let slide_dx = (1.0 - pease) * self.page_dir * 26.0 * s;
        let style = cfg.style;
        let page = self.page;

        self.surface.render_with_glass(
            self.win_w,
            self.win_h,
            pill_rect,
            radius,
            GlassAppearance::from_cfg(cfg),
            style,
            s,
            None,
            |gfx| unsafe {
                let clip_path = crate::glass::create_round_rect_path(pad, pad, pill_w, pill_h, radius);
                if let Some(ref cp) = clip_path {
                    (gdip().set_clip_path)(gfx, cp.0, COMBINE_MODE_REPLACE);
                }
                match page {
                    ControlPage::Main => match style {
                        TaskbarStyle::Mac => draw_mac_control_center(
                            gfx,
                            pad + slide_dx,
                            pad,
                            pill_w,
                            pill_h,
                            s,
                            cfg,
                            &status,
                            wifi_busy,
                            bt_busy,
                            busy_phase,
                            hovered,
                            &mut zones,
                        ),
                        _ => draw_android_control_shade(
                            gfx,
                            pad + slide_dx,
                            pad,
                            pill_w,
                            pill_h,
                            s,
                            cfg,
                            &status,
                            wifi_busy,
                            bt_busy,
                            busy_phase,
                            hovered,
                            &mut zones,
                        ),
                    },
                    ControlPage::Wifi => draw_wifi_subpanel(
                        gfx,
                        pad + slide_dx,
                        pad,
                        pill_w,
                        pill_h,
                        s,
                        cfg,
                        &wifi_info,
                        wifi_busy,
                        wifi_knob,
                        busy_phase,
                        hovered,
                        &mut zones,
                    ),
                    ControlPage::Bluetooth => draw_bluetooth_subpanel(
                        gfx,
                        pad + slide_dx,
                        pad,
                        pill_w,
                        pill_h,
                        s,
                        cfg,
                        &bt_info,
                        bt_busy,
                        bt_knob,
                        busy_phase,
                        hovered,
                        &mut zones,
                    ),
                    ControlPage::LiquidGlass => draw_liquid_glass_controller(
                        gfx,
                        pad + slide_dx,
                        pad,
                        pill_w,
                        pill_h,
                        s,
                        cfg,
                        hovered,
                        &mut zones,
                    ),
                }
                if clip_path.is_some() {
                    (gdip().reset_clip)(gfx);
                }
            },
        );

        self.zones = zones;
        self.present_animated();
    }

    pub fn render_preview_bmp_page(&mut self, cfg: &AppConfig, page: ControlPage, path: &str) {
        self.cfg_cache = cfg.clone();
        self.style = cfg.style;
        self.material = cfg.material;
        self.page = page;
        self.status = SystemStatus::query();
        self.refresh_subpage_data();
        self.page_anim = 1.0;
        self.wifi_knob = if self.wifi_is_on() { 1.0 } else { 0.0 };
        self.bt_knob = if self.bt_is_on() { 1.0 } else { 0.0 };
        self.scale = 1.25;
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let (pw, ph) = self.panel_dimensions(cfg);
        self.win_w = (pw + self.pad * 2.0).round() as i32;
        self.win_h = (ph + self.pad * 2.0).round() as i32;
        self.open_anim = 1.0;
        self.visible = true;
        self.redraw(cfg);
        self.visible = false;
        self.page = ControlPage::Main;
        self.surface.save_preview_bmp(path);
    }

    pub fn render_preview_bmp(&mut self, cfg: &AppConfig, path: &str) {
        self.render_preview_bmp_page(cfg, ControlPage::Main, path);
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

    pub fn handle_mouse_move(
        &mut self,
        px: i32,
        py: i32,
        cfg: &mut AppConfig,
    ) -> Option<ControlAction> {
        if let Some(sk) = self.dragging_slider {
            return self.slider_action_for_pos(sk, px, cfg);
        }
        let hit = self.hit_test(px, py);
        if hit != self.hovered {
            self.hovered = hit;
            self.redraw(cfg);
        }
        None
    }

    pub fn handle_mouse_down(
        &mut self,
        px: i32,
        py: i32,
        cfg: &mut AppConfig,
    ) -> Option<ControlAction> {
        if let Some(idx) = self.hit_test(px, py) {
            if let Some(sk) = self.zones[idx].slider_kind {
                self.dragging_slider = Some(sk);
                unsafe { SetCapture(self.surface_hwnd) };
                return self.slider_action_for_pos(sk, px, cfg);
            }
        }
        None
    }

    pub fn handle_mouse_up(&mut self, px: i32, py: i32) -> Option<ControlAction> {
        if self.dragging_slider.is_some() {
            self.dragging_slider = None;
            unsafe { ReleaseCapture() };
            return None;
        }
        let idx = self.hit_test(px, py)?;
        Some(self.zones[idx].action)
    }

    fn slider_action_for_pos(
        &mut self,
        slider_kind: u8,
        px: i32,
        _cfg: &mut AppConfig,
    ) -> Option<ControlAction> {
        let z = self.zones.iter().find(|z| z.slider_kind == Some(slider_kind))?;
        let frac = ((px as f32 - z.rect.X) / z.rect.Width.max(1.0)).clamp(0.0, 1.0);
        match slider_kind {
            1 => {
                let pct = (frac * 100.0).round() as u32;
                self.status.volume_pct = pct;
                self.status.muted = pct == 0;
                Some(ControlAction::SetVolume(frac))
            }
            3 => {
                let pct = (frac * 100.0).round() as u32;
                if self.status.brightness_pct != Some(pct) {
                    self.status.brightness_pct = Some(pct);
                    Some(ControlAction::SetBrightness(frac))
                } else {
                    self.redraw(_cfg);
                    None
                }
            }
            4 => Some(ControlAction::SetSeeThrough((0.30 + frac * 0.65).clamp(0.30, 0.95))),
            5 => Some(ControlAction::SetRimGlow(frac.clamp(0.0, 1.0))),
            _ => Some(ControlAction::SetMagnification((frac * 0.40 * 100.0).round() / 100.0)),
        }
    }
}

fn wifi_subtitle_text(status: &SystemStatus) -> String {
    if !status.wifi_on && !status.online {
        "Off • More".to_string()
    } else if !status.wifi_ssid.is_empty() {
        format!("{} • {}%", status.wifi_ssid, status.wifi_signal)
    } else if status.online {
        "Connected".to_string()
    } else {
        "On • Networks".to_string()
    }
}

fn bt_subtitle_text(status: &SystemStatus) -> String {
    if !status.bt_on {
        "Off • Settings".to_string()
    } else if !status.bt_connected_name.is_empty() {
        status.bt_connected_name.clone()
    } else {
        "On • Devices".to_string()
    }
}

unsafe fn draw_mac_control_center(
    gfx: *mut GpGraphics,
    px: f32,
    pad: f32,
    pw: f32,
    _ph: f32,
    s: f32,
    cfg: &AppConfig,
    status: &SystemStatus,
    wifi_busy: bool,
    bt_busy: bool,
    busy_phase: f32,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let palette = cfg.material.glass_colors();
    let x0 = px + 16.0 * s;
    let y0 = pad + 16.0 * s;
    let gap = 10.0 * s;
    let inner_w = pw - 32.0 * s;
    let half_w = (inner_w - gap) * 0.5;

    // Header Title + Battery/Clock
    let hfont = GpFontGuard::new(
        "Segoe UI Variable Display",
        13.5 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        "Control Center",
        &hfont,
        RectF {
            X: x0 + 2.0 * s,
            Y: y0,
            Width: 160.0 * s,
            Height: 22.0 * s,
        },
        palette.text_primary,
    );
    let rfont = GpFontGuard::new(
        "Segoe UI Variable Text",
        11.5 * s,
        false,
        STRING_ALIGNMENT_FAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    let bat_txt = match status.battery_pct {
        Some(b) => format!("{}  •  {}%", status.time_str, b),
        None => status.time_str.clone(),
    };
    draw_text(
        gfx,
        &bat_txt,
        &rfont,
        RectF {
            X: x0 + 130.0 * s,
            Y: y0,
            Width: inner_w - 132.0 * s,
            Height: 22.0 * s,
        },
        palette.text_secondary,
    );

    // Top Bento Row
    let row1_y = y0 + 28.0 * s;
    let bento_h = 144.0 * s;

    let wifi_sub = wifi_subtitle_text(status);
    let bt_sub = bt_subtitle_text(status);
    draw_subcard(gfx, x0, row1_y, half_w, bento_h, 18.0 * s, false, false);
    let conn_items = [
        (
            "Wi-Fi",
            wifi_sub.as_str(),
            status.wifi_on || status.online,
            ControlAction::ShowPage(ControlPage::Wifi),
            0u8,
            true,
        ),
        (
            "Bluetooth",
            bt_sub.as_str(),
            status.bt_on,
            ControlAction::ShowPage(ControlPage::Bluetooth),
            1,
            true,
        ),
        (
            "Alerts",
            "Notification Panel",
            false,
            ControlAction::NotificationCenter,
            2,
            true,
        ),
    ];
    for (i, (title, sub, active, action, icon_k, show_chev)) in conn_items.iter().enumerate() {
        let iy = row1_y + 10.0 * s + i as f32 * 43.0 * s;
        let zrect = RectF {
            X: x0 + 8.0 * s,
            Y: iy,
            Width: half_w - 16.0 * s,
            Height: 38.0 * s,
        };
        let zidx = zones.len();
        zones.push(CpZone {
            rect: zrect,
            action: *action,
            slider_kind: None,
        });
        let orb_sz = 30.0 * s;
        let ox = zrect.X + 4.0 * s;
        let oy = zrect.Y + 4.0 * s;
        let orb_idx = if *icon_k == 0 || *icon_k == 1 {
            let oid = zones.len();
            zones.push(CpZone {
                rect: RectF {
                    X: ox - 2.0 * s,
                    Y: oy - 2.0 * s,
                    Width: orb_sz + 4.0 * s,
                    Height: orb_sz + 4.0 * s,
                },
                action: if *icon_k == 0 {
                    ControlAction::ToggleWifiRadio
                } else {
                    ControlAction::ToggleBtPower
                },
                slider_kind: None,
            });
            Some(oid)
        } else {
            None
        };
        let is_orb_hov = orb_idx.is_some() && hovered == orb_idx;
        if hovered == Some(zidx) || is_orb_hov {
            fill_round_rect(
                gfx,
                zrect.X,
                zrect.Y,
                zrect.Width,
                zrect.Height,
                12.0 * s,
                argb(44, 255, 255, 255),
            );
        }
        let busy_this = (*icon_k == 0 && wifi_busy) || (*icon_k == 1 && bt_busy);
        if busy_this {
            let pa = (80.0 + busy_phase.sin().abs() * 140.0).round() as u8;
            draw_round_rect(
                gfx,
                ox - 2.0 * s,
                oy - 2.0 * s,
                orb_sz + 4.0 * s,
                orb_sz + 4.0 * s,
                (orb_sz + 4.0 * s) * 0.5,
                argb(pa, 120, 215, 255),
                1.8 * s,
            );
        } else if is_orb_hov {
            draw_round_rect(
                gfx,
                ox - 1.5 * s,
                oy - 1.5 * s,
                orb_sz + 3.0 * s,
                orb_sz + 3.0 * s,
                (orb_sz + 3.0 * s) * 0.5,
                argb(180, 255, 255, 255),
                1.2 * s,
            );
        }
        fill_round_rect(
            gfx,
            ox,
            oy,
            orb_sz,
            orb_sz,
            orb_sz * 0.5,
            if *active {
                argb(245, 59, 130, 246)
            } else {
                argb(56, 255, 255, 255)
            },
        );
        let cx = ox + orb_sz * 0.5;
        let cy = oy + orb_sz * 0.5;
        match icon_k {
            0 => draw_glyph_wifi(gfx, cx, cy, s * 0.88, argb(255, 255, 255, 255)),
            1 => draw_glyph_bluetooth(gfx, cx, cy, s * 0.9, argb(255, 255, 255, 255)),
            _ => crate::glass::draw_glyph_bell(gfx, cx, cy, s * 0.92, argb(255, 255, 255, 255)),
        }
        let text_w = zrect.Width - orb_sz - if *show_chev { 24.0 * s } else { 14.0 * s };
        let tf = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.8 * s,
            true,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            title,
            &tf,
            RectF {
                X: ox + orb_sz + 8.0 * s,
                Y: oy,
                Width: text_w,
                Height: 16.0 * s,
            },
            palette.text_primary,
        );
        let sf = GpFontGuard::new(
            "Segoe UI Variable Text",
            9.6 * s,
            false,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            sub,
            &sf,
            RectF {
                X: ox + orb_sz + 8.0 * s,
                Y: oy + 15.0 * s,
                Width: text_w,
                Height: 15.0 * s,
            },
            palette.text_secondary,
        );
        if *show_chev {
            draw_glyph_chevron(
                gfx,
                zrect.X + zrect.Width - 8.0 * s,
                zrect.Y + zrect.Height * 0.5,
                s * 0.85,
                argb(185, 224, 236, 255),
            );
        }
    }

    // Right Column: Style Card + Material + Capture
    let rx = x0 + half_w + gap;
    let style_rect = RectF {
        X: rx,
        Y: row1_y,
        Width: half_w,
        Height: 67.0 * s,
    };
    let sidx = zones.len();
    zones.push(CpZone {
        rect: style_rect,
        action: ControlAction::CycleStyle,
        slider_kind: None,
    });
    draw_subcard(
        gfx,
        rx,
        row1_y,
        half_w,
        67.0 * s,
        18.0 * s,
        hovered == Some(sidx),
        false,
    );
    let tf = GpFontGuard::new(
        "Segoe UI Variable Text",
        11.8 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    let sf = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.2 * s,
        false,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        "Taskbar Style",
        &tf,
        RectF {
            X: rx + 12.0 * s,
            Y: row1_y + 12.0 * s,
            Width: half_w - 24.0 * s,
            Height: 18.0 * s,
        },
        palette.text_primary,
    );
    draw_text(
        gfx,
        &format!("{}  ▸  Switch", cfg.style.label()),
        &sf,
        RectF {
            X: rx + 12.0 * s,
            Y: row1_y + 33.0 * s,
            Width: half_w - 24.0 * s,
            Height: 18.0 * s,
        },
        argb(245, 220, 244, 255),
    );

    let mini_y = row1_y + 77.0 * s;
    let mini_w = (half_w - gap * 0.8) * 0.5;
    let mini_h = 67.0 * s;

    let mat_r = RectF {
        X: rx,
        Y: mini_y,
        Width: mini_w,
        Height: mini_h,
    };
    let midx = zones.len();
    zones.push(CpZone {
        rect: mat_r,
        action: ControlAction::ShowPage(ControlPage::LiquidGlass),
        slider_kind: None,
    });
    draw_subcard(gfx, rx, mini_y, mini_w, mini_h, 16.0 * s, hovered == Some(midx), false);
    draw_glyph_prism(gfx, rx + mini_w * 0.5, mini_y + 23.0 * s, s * 0.95, argb(255, 110, 210, 255));
    let mf = GpFontGuard::new(
        "Segoe UI Variable Text",
        9.4 * s,
        true,
        STRING_ALIGNMENT_CENTER,
        STRING_ALIGNMENT_CENTER,
        true,
    );
    draw_text(
        gfx,
        &format!("Glass {}%", (cfg.glass_see_through * 100.0).round() as i32),
        &mf,
        RectF {
            X: rx + 3.0 * s,
            Y: mini_y + 40.0 * s,
            Width: mini_w - 6.0 * s,
            Height: 18.0 * s,
        },
        palette.text_primary,
    );

    let sx = rx + mini_w + gap * 0.8;
    let snip_r = RectF {
        X: sx,
        Y: mini_y,
        Width: mini_w,
        Height: mini_h,
    };
    let snidx = zones.len();
    zones.push(CpZone {
        rect: snip_r,
        action: ControlAction::ScreenSnip,
        slider_kind: None,
    });
    draw_subcard(gfx, sx, mini_y, mini_w, mini_h, 16.0 * s, hovered == Some(snidx), false);
    draw_glyph_snip(gfx, sx + mini_w * 0.5, mini_y + 23.0 * s, s * 0.95, argb(255, 255, 255, 255));
    draw_text(
        gfx,
        "Capture",
        &mf,
        RectF {
            X: sx + 4.0 * s,
            Y: mini_y + 40.0 * s,
            Width: mini_w - 8.0 * s,
            Height: 18.0 * s,
        },
        palette.text_primary,
    );

    let mut cur_y = row1_y + bento_h + gap;

    // Display Brightness Slider (shown only on supported hardware)
    if let Some(bri_pct) = status.brightness_pct {
        draw_mac_slider_card(
            gfx,
            x0,
            cur_y,
            inner_w,
            58.0 * s,
            s,
            "Display Brightness",
            &format!("{}%", bri_pct),
            (bri_pct as f32 / 100.0).clamp(0.0, 1.0),
            3,
            false,
            hovered,
            zones,
        );
        cur_y += 58.0 * s + gap;
    }

    // Sound Volume Slider
    let vol_lbl = if status.muted {
        "Muted".to_string()
    } else {
        format!("{}%", status.volume_pct)
    };
    draw_mac_slider_card(
        gfx,
        x0,
        cur_y,
        inner_w,
        58.0 * s,
        s,
        "Sound",
        &vol_lbl,
        if status.muted {
            0.0
        } else {
            (status.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
        },
        1,
        status.muted,
        hovered,
        zones,
    );
    cur_y += 58.0 * s + gap;

    // Dock Magnification Slider
    let mag_frac = (cfg.magnification / 0.40).clamp(0.0, 1.0);
    let mag_pct = (cfg.magnification * 100.0).round() as i32;
    let mag_lbl = if mag_pct == 0 {
        "Off".to_string()
    } else {
        format!("{}%", mag_pct)
    };
    draw_mac_slider_card(
        gfx,
        x0,
        cur_y,
        inner_w,
        58.0 * s,
        s,
        "Dock Magnification",
        &mag_lbl,
        mag_frac,
        2,
        false,
        hovered,
        zones,
    );
    cur_y += 58.0 * s + gap;

    // Media Controls + HQ Liquid Glass Strip
    let media_w = (inner_w - gap) * 0.66;
    let hq_w = inner_w - gap - media_w;
    let media_h = 36.0 * s;
    draw_subcard(gfx, x0, cur_y, media_w, media_h, 14.0 * s, false, false);
    let slot_mw = media_w / 3.0;
    for (mi, (mkind, mact)) in [
        (0u8, ControlAction::MediaPrev),
        (1u8, ControlAction::MediaPlayPause),
        (2u8, ControlAction::MediaNext),
    ]
    .iter()
    .enumerate()
    {
        let mr = RectF {
            X: x0 + mi as f32 * slot_mw + 3.0 * s,
            Y: cur_y + 3.0 * s,
            Width: slot_mw - 6.0 * s,
            Height: media_h - 6.0 * s,
        };
        let midx = zones.len();
        zones.push(CpZone {
            rect: mr,
            action: *mact,
            slider_kind: None,
        });
        if hovered == Some(midx) {
            fill_round_rect(
                gfx,
                mr.X,
                mr.Y,
                mr.Width,
                mr.Height,
                11.0 * s,
                argb(46, 255, 255, 255),
            );
        }
        draw_glyph_media(
            gfx,
            mr.X + mr.Width * 0.5,
            mr.Y + mr.Height * 0.5,
            s * 0.92,
            *mkind,
            palette.text_primary,
        );
    }

    let hq_x = x0 + media_w + gap;
    let hq_r = RectF {
        X: hq_x,
        Y: cur_y,
        Width: hq_w,
        Height: media_h,
    };
    let hq_idx = zones.len();
    zones.push(CpZone {
        rect: hq_r,
        action: ControlAction::ToggleGlassQuality,
        slider_kind: None,
    });
    let hq_on = cfg.glass_quality.is_high();
    draw_subcard(gfx, hq_x, cur_y, hq_w, media_h, 14.0 * s, hovered == Some(hq_idx), hq_on);
    let hqf = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.5 * s,
        true,
        STRING_ALIGNMENT_CENTER,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        if hq_on { "HQ Glass" } else { "Std Glass" },
        &hqf,
        hq_r,
        if hq_on {
            argb(255, 10, 16, 30)
        } else {
            palette.text_primary
        },
    );
    cur_y += media_h + gap;

    // Bottom Quick Strip
    let btn_w = (inner_w - gap * 2.0) / 3.0;
    let bot_items = [
        ("Display", ControlAction::OpenDisplaySettings),
        ("Lock PC", ControlAction::LockScreen),
        ("Task View", ControlAction::TaskView),
    ];
    for (i, (lbl, act)) in bot_items.iter().enumerate() {
        let bx = x0 + i as f32 * (btn_w + gap);
        let r = RectF {
            X: bx,
            Y: cur_y,
            Width: btn_w,
            Height: 34.0 * s,
        };
        let bidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: *act,
            slider_kind: None,
        });
        draw_subcard(gfx, bx, cur_y, btn_w, 34.0 * s, 14.0 * s, hovered == Some(bidx), false);
        let bf = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.2 * s,
            true,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(gfx, lbl, &bf, r, palette.text_primary);
    }
}

unsafe fn draw_mac_slider_card(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    title: &str,
    val_label: &str,
    frac: f32,
    slider_kind: u8, // 1=Volume, 2=Magnification, 3=Brightness
    muted: bool,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    draw_subcard(gfx, x, y, w, h, 16.0 * s, false, false);
    let tf = GpFontGuard::new(
        "Segoe UI Variable Text",
        11.2 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        title,
        &tf,
        RectF {
            X: x + 12.0 * s,
            Y: y + 6.0 * s,
            Width: w * 0.65,
            Height: 16.0 * s,
        },
        argb(245, 255, 255, 255),
    );
    let vf = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.5 * s,
        false,
        STRING_ALIGNMENT_FAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        val_label,
        &vf,
        RectF {
            X: x + w * 0.5,
            Y: y + 6.0 * s,
            Width: w * 0.5 - 12.0 * s,
            Height: 16.0 * s,
        },
        argb(200, 224, 236, 255),
    );

    let track_x = x + 38.0 * s;
    let track_w = x + w - 12.0 * s - track_x;
    let track_h = 20.0 * s;
    let track_y = y + 28.0 * s;

    if slider_kind == 1 {
        let mrect = RectF {
            X: x + 8.0 * s,
            Y: track_y - 2.0 * s,
            Width: 24.0 * s,
            Height: 24.0 * s,
        };
        let midx = zones.len();
        zones.push(CpZone {
            rect: mrect,
            action: ControlAction::ToggleMute,
            slider_kind: None,
        });
        if hovered == Some(midx) {
            fill_round_rect(
                gfx,
                mrect.X,
                mrect.Y,
                mrect.Width,
                mrect.Height,
                12.0 * s,
                argb(46, 255, 255, 255),
            );
        }
        draw_glyph_speaker(
            gfx,
            mrect.X + 12.0 * s,
            mrect.Y + 12.0 * s,
            s * 0.85,
            muted,
            argb(245, 255, 255, 255),
        );
    } else if slider_kind == 3 {
        draw_glyph_brightness(
            gfx,
            x + 20.0 * s,
            track_y + track_h * 0.5,
            s * 0.88,
            argb(245, 255, 236, 168),
        );
    } else if slider_kind == 4 {
        draw_glyph_prism(
            gfx,
            x + 20.0 * s,
            track_y + track_h * 0.5,
            s * 0.88,
            argb(245, 130, 224, 255),
        );
    } else if slider_kind == 5 {
        draw_glyph_sparkles(
            gfx,
            x + 20.0 * s,
            track_y + track_h * 0.5,
            s * 0.88,
            argb(245, 220, 242, 255),
        );
    } else {
        draw_glyph_prism(
            gfx,
            x + 20.0 * s,
            track_y + track_h * 0.5,
            s * 0.85,
            argb(245, 160, 224, 255),
        );
    }

    let action = match slider_kind {
        1 => ControlAction::SetVolume(frac),
        3 => ControlAction::SetBrightness(frac),
        4 => ControlAction::SetSeeThrough((0.30 + frac * 0.65).clamp(0.30, 0.95)),
        5 => ControlAction::SetRimGlow(frac.clamp(0.0, 1.0)),
        _ => ControlAction::SetMagnification(frac * 0.40),
    };
    let sl_rect = RectF {
        X: track_x,
        Y: track_y,
        Width: track_w,
        Height: track_h,
    };
    zones.push(CpZone {
        rect: sl_rect,
        action,
        slider_kind: Some(slider_kind),
    });

    fill_round_rect(
        gfx,
        track_x,
        track_y,
        track_w,
        track_h,
        track_h * 0.5,
        argb(48, 0, 0, 0),
    );
    draw_round_rect(
        gfx,
        track_x,
        track_y,
        track_w,
        track_h,
        track_h * 0.5,
        argb(72, 255, 255, 255),
        0.9 * s,
    );

    let fill_w = (track_w * frac.clamp(0.0, 1.0)).max(track_h);
    fill_round_rect(
        gfx,
        track_x,
        track_y,
        fill_w,
        track_h,
        track_h * 0.5,
        argb(215, 114, 210, 255),
    );
    let knob_r = 7.5 * s;
    let kx = (track_x + fill_w - track_h * 0.5).clamp(track_x + knob_r, track_x + track_w - knob_r);
    fill_round_rect(
        gfx,
        kx - knob_r - 1.0 * s,
        track_y + track_h * 0.5 - knob_r - 1.0 * s,
        knob_r * 2.0 + 2.0 * s,
        knob_r * 2.0 + 2.0 * s,
        knob_r + 1.0 * s,
        argb(46, 0, 0, 0),
    );
    fill_round_rect(
        gfx,
        kx - knob_r,
        track_y + track_h * 0.5 - knob_r,
        knob_r * 2.0,
        knob_r * 2.0,
        knob_r,
        argb(255, 255, 255, 255),
    );
}

unsafe fn draw_android_control_shade(
    gfx: *mut GpGraphics,
    px: f32,
    pad: f32,
    pw: f32,
    _ph: f32,
    s: f32,
    cfg: &AppConfig,
    status: &SystemStatus,
    wifi_busy: bool,
    bt_busy: bool,
    busy_phase: f32,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let palette = cfg.material.glass_colors();
    let x0 = px + 18.0 * s;
    let y0 = pad + 18.0 * s;
    let gap = 10.0 * s;
    let inner_w = pw - 36.0 * s;

    let tfont = GpFontGuard::new(
        "Segoe UI Variable Display",
        18.0 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        &status.time_str,
        &tfont,
        RectF {
            X: x0,
            Y: y0,
            Width: 130.0 * s,
            Height: 24.0 * s,
        },
        palette.text_primary,
    );
    let dfont = GpFontGuard::new(
        "Segoe UI Variable Text",
        11.2 * s,
        false,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    let sub_hdr = match status.battery_pct {
        Some(b) => format!("{}  •  {}%", status.date_str, b),
        None => status.date_str.clone(),
    };
    draw_text(
        gfx,
        &sub_hdr,
        &dfont,
        RectF {
            X: x0,
            Y: y0 + 24.0 * s,
            Width: 165.0 * s,
            Height: 16.0 * s,
        },
        palette.text_secondary,
    );

    let csz = 34.0 * s;
    let hdr_btns = [
        (0u8, ControlAction::NotificationCenter),
        (1, ControlAction::TaskView),
        (2, ControlAction::LockScreen),
    ];
    for (i, (kind, act)) in hdr_btns.iter().enumerate() {
        let bx = x0 + inner_w - (3 - i) as f32 * (csz + 6.0 * s) + 6.0 * s;
        let by = y0 + 4.0 * s;
        let r = RectF {
            X: bx,
            Y: by,
            Width: csz,
            Height: csz,
        };
        let zidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: *act,
            slider_kind: None,
        });
        fill_round_rect(
            gfx,
            bx,
            by,
            csz,
            csz,
            csz * 0.5,
            if hovered == Some(zidx) {
                argb(72, 255, 255, 255)
            } else {
                argb(38, 255, 255, 255)
            },
        );
        draw_round_rect(gfx, bx, by, csz, csz, csz * 0.5, argb(95, 255, 255, 255), 1.0 * s);
        match kind {
            0 => crate::glass::draw_glyph_bell(
                gfx,
                bx + csz * 0.5,
                by + csz * 0.5,
                s * 0.92,
                argb(255, 255, 255, 255),
            ),
            1 => draw_win_taskview_icon(gfx, bx + 5.0 * s, by + 5.0 * s, csz - 10.0 * s),
            _ => draw_glyph_lock(
                gfx,
                bx + csz * 0.5,
                by + csz * 0.5,
                s * 0.85,
                argb(255, 255, 255, 255),
            ),
        }
    }

    let mut cur_y = y0 + 52.0 * s;
    let sl_h = 44.0 * s;

    // Optional Material You Brightness Capsule Slider on supported devices
    if let Some(bri_pct) = status.brightness_pct {
        draw_android_capsule_slider(
            gfx,
            x0,
            cur_y,
            inner_w,
            sl_h,
            s,
            (bri_pct as f32 / 100.0).clamp(0.0, 1.0),
            &format!("{}%", bri_pct),
            3,
            false,
            zones,
        );
        cur_y += sl_h + 10.0 * s;
    }

    // Material You Volume Capsule Slider
    let vtxt = if status.muted {
        "Muted".to_string()
    } else {
        format!("{}%", status.volume_pct)
    };
    let vol_frac = if status.muted {
        0.0
    } else {
        (status.volume_pct as f32 / 100.0).clamp(0.0, 1.0)
    };
    draw_android_capsule_slider(
        gfx,
        x0,
        cur_y,
        inner_w,
        sl_h,
        s,
        vol_frac,
        &vtxt,
        1,
        status.muted,
        zones,
    );

    // 2x3 Android Quick Setting Pill Tiles
    let grid_y = cur_y + sl_h + 14.0 * s;
    let tile_w = (inner_w - gap) * 0.5;
    let tile_h = 58.0 * s;
    let wifi_sub = wifi_subtitle_text(status);
    let bt_sub = bt_subtitle_text(status);
    let tiles = [
        (
            "Internet",
            wifi_sub.as_str(),
            status.wifi_on || status.online,
            0u8,
            ControlAction::ShowPage(ControlPage::Wifi),
            true,
        ),
        (
            "Bluetooth",
            bt_sub.as_str(),
            status.bt_on,
            1,
            ControlAction::ShowPage(ControlPage::Bluetooth),
            true,
        ),
        (
            "Liquid Glass",
            &format!("{} • {}%", cfg.material.short_label(), (cfg.glass_see_through * 100.0).round() as i32),
            true,
            2,
            ControlAction::ShowPage(ControlPage::LiquidGlass),
            true,
        ),
        (
            "Taskbar Style",
            cfg.style.label(),
            false,
            3,
            ControlAction::CycleStyle,
            false,
        ),
        (
            "Fullscreen Hide",
            if cfg.auto_hide_fullscreen {
                "Auto-Hide On"
            } else {
                "Off"
            },
            cfg.auto_hide_fullscreen,
            4,
            ControlAction::ToggleAutoHideFullscreen,
            false,
        ),
        (
            "Screen Snip",
            "Quick Capture",
            false,
            5,
            ControlAction::ScreenSnip,
            false,
        ),
    ];

    for (i, (title, sub, active, icon_k, act, has_more)) in tiles.iter().enumerate() {
        let row = i / 2;
        let col = i % 2;
        let tx = x0 + col as f32 * (tile_w + gap);
        let ty = grid_y + row as f32 * (tile_h + gap);
        let r = RectF {
            X: tx,
            Y: ty,
            Width: tile_w,
            Height: tile_h,
        };
        let zidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: *act,
            slider_kind: None,
        });
        let orb_zidx = if *icon_k == 0 || *icon_k == 1 {
            let oid = zones.len();
            zones.push(CpZone {
                rect: RectF {
                    X: tx + 6.0 * s,
                    Y: ty + 8.0 * s,
                    Width: 32.0 * s,
                    Height: tile_h - 16.0 * s,
                },
                action: if *icon_k == 0 {
                    ControlAction::ToggleWifiRadio
                } else {
                    ControlAction::ToggleBtPower
                },
                slider_kind: None,
            });
            Some(oid)
        } else {
            None
        };

        let hov = hovered == Some(zidx) || (orb_zidx.is_some() && hovered == orb_zidx);
        let busy_this = (*icon_k == 0 && wifi_busy) || (*icon_k == 1 && bt_busy);
        let bg = if *active {
            if hov {
                argb(225, 120, 212, 255)
            } else {
                argb(195, 96, 196, 252)
            }
        } else if hov {
            argb(58, 255, 255, 255)
        } else {
            argb(30, 255, 255, 255)
        };
        fill_round_rect(gfx, tx, ty, tile_w, tile_h, 24.0 * s, bg);
        let border_col = if busy_this {
            let pa = (120.0 + busy_phase.sin().abs() * 130.0).round() as u8;
            argb(pa, 130, 224, 255)
        } else if *active {
            argb(220, 210, 244, 255)
        } else {
            argb(72, 255, 255, 255)
        };
        draw_round_rect(
            gfx,
            tx,
            ty,
            tile_w,
            tile_h,
            24.0 * s,
            border_col,
            if busy_this { 1.8 * s } else { 1.0 * s },
        );

        let fg_col = if *active {
            argb(255, 10, 16, 30)
        } else {
            palette.text_primary
        };
        let sub_col = if *active {
            argb(215, 16, 28, 48)
        } else {
            palette.text_secondary
        };

        let icx = tx + 22.0 * s;
        let icy = ty + tile_h * 0.5;
        match icon_k {
            0 => draw_glyph_wifi(gfx, icx, icy, s * 0.9, fg_col),
            1 => draw_glyph_bluetooth(gfx, icx, icy, s * 0.9, fg_col),
            2 => draw_glyph_palette(gfx, icx, icy, s * 0.88, fg_col),
            3 => draw_glyph_dock_bar(gfx, icx, icy, s * 0.88, fg_col),
            4 => draw_glyph_fullscreen(gfx, icx, icy, s * 0.88, fg_col),
            _ => draw_glyph_snip(gfx, icx, icy, s * 0.9, fg_col),
        }

        let text_w = tile_w - if *has_more { 58.0 * s } else { 46.0 * s };
        let tf = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.5 * s,
            true,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            title,
            &tf,
            RectF {
                X: tx + 38.0 * s,
                Y: ty + 11.0 * s,
                Width: text_w,
                Height: 18.0 * s,
            },
            fg_col,
        );
        let sf = GpFontGuard::new(
            "Segoe UI Variable Text",
            9.6 * s,
            false,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            sub,
            &sf,
            RectF {
                X: tx + 38.0 * s,
                Y: ty + 29.0 * s,
                Width: text_w,
                Height: 16.0 * s,
            },
            sub_col,
        );
        if *has_more {
            draw_glyph_chevron(
                gfx,
                tx + tile_w - 14.0 * s,
                ty + tile_h * 0.5,
                s * 0.9,
                sub_col,
            );
        }
    }

    // Media Controls + HQ Glass Toggle Strip
    let med_y = grid_y + 3.0 * (tile_h + gap) + 2.0 * s;
    let med_h = 34.0 * s;
    let media_w = (inner_w - gap) * 0.65;
    let hq_w = inner_w - gap - media_w;
    draw_subcard(gfx, x0, med_y, media_w, med_h, 17.0 * s, false, false);
    let slot_mw = media_w / 3.0;
    for (mi, (mkind, mact)) in [
        (0u8, ControlAction::MediaPrev),
        (1u8, ControlAction::MediaPlayPause),
        (2u8, ControlAction::MediaNext),
    ]
    .iter()
    .enumerate()
    {
        let mr = RectF {
            X: x0 + mi as f32 * slot_mw + 3.0 * s,
            Y: med_y + 3.0 * s,
            Width: slot_mw - 6.0 * s,
            Height: med_h - 6.0 * s,
        };
        let midx = zones.len();
        zones.push(CpZone {
            rect: mr,
            action: *mact,
            slider_kind: None,
        });
        if hovered == Some(midx) {
            fill_round_rect(
                gfx,
                mr.X,
                mr.Y,
                mr.Width,
                mr.Height,
                14.0 * s,
                argb(50, 255, 255, 255),
            );
        }
        draw_glyph_media(
            gfx,
            mr.X + mr.Width * 0.5,
            mr.Y + mr.Height * 0.5,
            s * 0.92,
            *mkind,
            palette.text_primary,
        );
    }
    let hq_x = x0 + media_w + gap;
    let hq_r = RectF {
        X: hq_x,
        Y: med_y,
        Width: hq_w,
        Height: med_h,
    };
    let hq_idx = zones.len();
    zones.push(CpZone {
        rect: hq_r,
        action: ControlAction::ToggleGlassQuality,
        slider_kind: None,
    });
    let hq_on = cfg.glass_quality.is_high();
    draw_subcard(gfx, hq_x, med_y, hq_w, med_h, 17.0 * s, hovered == Some(hq_idx), hq_on);
    let hqf = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.5 * s,
        true,
        STRING_ALIGNMENT_CENTER,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        if hq_on { "HQ Glass" } else { "Std Glass" },
        &hqf,
        hq_r,
        if hq_on {
            argb(255, 10, 16, 30)
        } else {
            palette.text_primary
        },
    );

    // Bottom Dock Size Segmented Strip
    let seg_y = med_y + med_h + 10.0 * s;
    let seg_w = (inner_w - gap * 1.4) / 3.0;
    for (i, ds) in [DockSize::Compact, DockSize::Balanced, DockSize::Large]
        .iter()
        .enumerate()
    {
        let bx = x0 + i as f32 * (seg_w + gap * 0.7);
        let r = RectF {
            X: bx,
            Y: seg_y,
            Width: seg_w,
            Height: 30.0 * s,
        };
        let zidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: ControlAction::SetDockSize(*ds),
            slider_kind: None,
        });
        let active = cfg.dock_size == *ds;
        draw_subcard(gfx, bx, seg_y, seg_w, 30.0 * s, 15.0 * s, hovered == Some(zidx), active);
        let sf = GpFontGuard::new(
            "Segoe UI Variable Text",
            10.8 * s,
            active,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(
            gfx,
            ds.label(),
            &sf,
            r,
            if active {
                argb(255, 10, 16, 30)
            } else {
                palette.text_primary
            },
        );
    }
}

unsafe fn draw_android_capsule_slider(
    gfx: *mut GpGraphics,
    x0: f32,
    y: f32,
    w: f32,
    h: f32,
    s: f32,
    frac: f32,
    val_txt: &str,
    slider_kind: u8, // 1=Volume, 3=Brightness
    muted: bool,
    zones: &mut Vec<CpZone>,
) {
    let act = if slider_kind == 3 {
        ControlAction::SetBrightness(frac)
    } else {
        ControlAction::SetVolume(frac)
    };
    let sl_r = RectF {
        X: x0 + 42.0 * s,
        Y: y,
        Width: w - 42.0 * s,
        Height: h,
    };
    fill_round_rect(gfx, x0, y, w, h, h * 0.5, argb(36, 0, 0, 0));
    draw_round_rect(gfx, x0, y, w, h, h * 0.5, argb(82, 255, 255, 255), 1.0 * s);

    let fill_w = (w * frac.clamp(0.0, 1.0)).max(h);
    fill_round_rect(gfx, x0, y, fill_w, h, h * 0.5, argb(215, 96, 200, 255));
    fill_round_rect(gfx, x0, y, h, h, h * 0.5, argb(245, 118, 212, 255));

    zones.push(CpZone {
        rect: sl_r,
        action: act,
        slider_kind: Some(slider_kind),
    });

    if slider_kind == 1 {
        let mute_r = RectF {
            X: x0,
            Y: y,
            Width: h,
            Height: h,
        };
        zones.push(CpZone {
            rect: mute_r,
            action: ControlAction::ToggleMute,
            slider_kind: None,
        });
        draw_glyph_speaker(
            gfx,
            x0 + h * 0.5,
            y + h * 0.5,
            s * 0.95,
            muted,
            argb(255, 12, 18, 32),
        );
    } else {
        draw_glyph_brightness(
            gfx,
            x0 + h * 0.5,
            y + h * 0.5,
            s * 0.95,
            argb(255, 12, 18, 32),
        );
    }

    let vf = GpFontGuard::new(
        "Segoe UI Variable Text",
        11.5 * s,
        true,
        STRING_ALIGNMENT_FAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        val_txt,
        &vf,
        RectF {
            X: x0 + w - 72.0 * s,
            Y: y,
            Width: 56.0 * s,
            Height: h,
        },
        if frac > 0.78 {
            argb(255, 10, 16, 30)
        } else {
            argb(245, 255, 255, 255)
        },
    );
}

unsafe fn draw_subpanel_header(
    gfx: *mut GpGraphics,
    x0: f32,
    y0: f32,
    inner_w: f32,
    s: f32,
    title: &str,
    toggle_on: bool,
    toggle_present: bool,
    toggle_label: &str,
    toggle_action: ControlAction,
    knob_anim: Option<f32>,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) -> f32 {
    // Back pill
    let bk_r = RectF {
        X: x0,
        Y: y0,
        Width: 32.0 * s,
        Height: 30.0 * s,
    };
    let bidx = zones.len();
    zones.push(CpZone {
        rect: bk_r,
        action: ControlAction::ShowPage(ControlPage::Main),
        slider_kind: None,
    });
    draw_subcard(gfx, bk_r.X, bk_r.Y, bk_r.Width, bk_r.Height, 15.0 * s, hovered == Some(bidx), false);
    draw_glyph_back(
        gfx,
        bk_r.X + bk_r.Width * 0.5,
        bk_r.Y + bk_r.Height * 0.5,
        s * 0.95,
        argb(255, 255, 255, 255),
    );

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
        title,
        &hfont,
        RectF {
            X: x0 + 42.0 * s,
            Y: y0,
            Width: inner_w - 132.0 * s,
            Height: 30.0 * s,
        },
        argb(255, 255, 255, 255),
    );

    if toggle_present {
        if let Some(knob) = knob_anim {
            let tw = 74.0 * s;
            let tr = RectF {
                X: x0 + inner_w - tw,
                Y: y0 + 2.0 * s,
                Width: tw,
                Height: 26.0 * s,
            };
            let tidx = zones.len();
            zones.push(CpZone {
                rect: tr,
                action: toggle_action,
                slider_kind: None,
            });
            let hov = hovered == Some(tidx);
            let k = knob.clamp(0.0, 1.0);
            let track_col = if toggle_on {
                if hov { argb(235, 96, 198, 255) } else { argb(220, 72, 178, 250) }
            } else if hov {
                argb(66, 255, 255, 255)
            } else {
                argb(38, 255, 255, 255)
            };
            fill_round_rect(gfx, tr.X, tr.Y, tr.Width, tr.Height, 13.0 * s, track_col);
            draw_round_rect(gfx, tr.X, tr.Y, tr.Width, tr.Height, 13.0 * s, argb(110, 255, 255, 255), 1.0 * s);
            let kx = tr.X + 4.0 * s + k * (tw - 26.0 * s);
            fill_round_rect(gfx, kx, tr.Y + 4.0 * s, 18.0 * s, 18.0 * s, 9.0 * s, argb(255, 255, 255, 255));
            let tf = GpFontGuard::new(
                "Segoe UI Variable Text",
                10.0 * s,
                true,
                if k > 0.5 { STRING_ALIGNMENT_NEAR } else { STRING_ALIGNMENT_FAR },
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                toggle_label,
                &tf,
                RectF {
                    X: tr.X + 10.0 * s,
                    Y: tr.Y,
                    Width: tr.Width - 20.0 * s,
                    Height: tr.Height,
                },
                if toggle_on { argb(255, 10, 18, 32) } else { argb(245, 255, 255, 255) },
            );
        } else {
            let tw = 74.0 * s;
            let tr = RectF {
                X: x0 + inner_w - tw,
                Y: y0 + 2.0 * s,
                Width: tw,
                Height: 26.0 * s,
            };
            let tidx = zones.len();
            zones.push(CpZone {
                rect: tr,
                action: toggle_action,
                slider_kind: None,
            });
            draw_subcard(gfx, tr.X, tr.Y, tr.Width, tr.Height, 13.0 * s, hovered == Some(tidx), toggle_on);
            let tf = GpFontGuard::new(
                "Segoe UI Variable Text",
                10.8 * s,
                true,
                STRING_ALIGNMENT_CENTER,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                toggle_label,
                &tf,
                tr,
                if toggle_on {
                    argb(255, 10, 16, 30)
                } else {
                    argb(245, 255, 255, 255)
                },
            );
        }
    }
    y0 + 38.0 * s
}

unsafe fn draw_footer_actions(
    gfx: *mut GpGraphics,
    x0: f32,
    y: f32,
    inner_w: f32,
    s: f32,
    items: [(&str, ControlAction); 3],
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let gap = 8.0 * s;
    let bw = (inner_w - gap * 2.0) / 3.0;
    for (i, (lbl, act)) in items.iter().enumerate() {
        let bx = x0 + i as f32 * (bw + gap);
        let r = RectF {
            X: bx,
            Y: y,
            Width: bw,
            Height: 34.0 * s,
        };
        let zidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: *act,
            slider_kind: None,
        });
        draw_subcard(gfx, bx, y, bw, 34.0 * s, 14.0 * s, hovered == Some(zidx), false);
        let bf = GpFontGuard::new(
            "Segoe UI Variable Text",
            10.6 * s,
            true,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(gfx, lbl, &bf, r, argb(255, 255, 255, 255));
    }
}

unsafe fn draw_wifi_subpanel(
    gfx: *mut GpGraphics,
    px: f32,
    pad: f32,
    pw: f32,
    ph: f32,
    s: f32,
    cfg: &AppConfig,
    wifi: &WifiStatusInfo,
    wifi_busy: bool,
    wifi_knob: f32,
    busy_phase: f32,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let palette = cfg.material.glass_colors();
    let x0 = px + 16.0 * s;
    let y0 = pad + 16.0 * s;
    let inner_w = pw - 32.0 * s;

    let toggle_lbl = if wifi_busy {
        "..."
    } else if wifi.radio_on {
        "On"
    } else {
        "Off"
    };
    let mut cur_y = draw_subpanel_header(
        gfx,
        x0,
        y0,
        inner_w,
        s,
        "Wi-Fi Settings",
        wifi.radio_on,
        wifi.present,
        toggle_lbl,
        ControlAction::ToggleWifiRadio,
        Some(wifi_knob),
        hovered,
        zones,
    );

    // Adapter status card
    let card_h = 60.0 * s;
    draw_subcard(gfx, x0, cur_y, inner_w, card_h, 16.0 * s, false, false);
    if wifi_busy {
        let pa = (80.0 + busy_phase.sin().abs() * 150.0).round() as u8;
        draw_round_rect(
            gfx,
            x0 + 8.0 * s,
            cur_y + 11.0 * s,
            38.0 * s,
            38.0 * s,
            19.0 * s,
            argb(pa, 120, 215, 255),
            1.8 * s,
        );
    }
    fill_round_rect(
        gfx,
        x0 + 10.0 * s,
        cur_y + 13.0 * s,
        34.0 * s,
        34.0 * s,
        17.0 * s,
        if wifi.radio_on {
            argb(245, 59, 130, 246)
        } else {
            argb(56, 255, 255, 255)
        },
    );
    draw_glyph_wifi(
        gfx,
        x0 + 27.0 * s,
        cur_y + 30.0 * s,
        s * 0.92,
        argb(255, 255, 255, 255),
    );
    let head_txt = if !wifi.present {
        "No Wi-Fi Adapter Found".to_string()
    } else if !wifi.radio_on {
        "Wi-Fi Turned Off".to_string()
    } else if !wifi.connected_ssid.is_empty() {
        format!("Connected: {}", wifi.connected_ssid)
    } else {
        "Wi-Fi On — Not Connected".to_string()
    };
    let sub_txt = if !wifi.present {
        "Check hardware switch or adapter".to_string()
    } else if wifi.radio_on && !wifi.connected_ssid.is_empty() {
        format!(
            "{}  •  {} Mbps  •  {}%",
            wifi.phy_label,
            wifi.rx_mbps.max(1),
            wifi.signal_pct
        )
    } else {
        wifi.interface_desc.clone()
    };

    let tf = GpFontGuard::new(
        "Segoe UI Variable Text",
        11.8 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        true,
    );
    let sf = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.0 * s,
        false,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        true,
    );
    draw_text(
        gfx,
        &head_txt,
        &tf,
        RectF {
            X: x0 + 54.0 * s,
            Y: cur_y + 11.0 * s,
            Width: inner_w - 66.0 * s,
            Height: 19.0 * s,
        },
        palette.text_primary,
    );
    draw_text(
        gfx,
        &sub_txt,
        &sf,
        RectF {
            X: x0 + 54.0 * s,
            Y: cur_y + 31.0 * s,
            Width: inner_w - 66.0 * s,
            Height: 17.0 * s,
        },
        palette.text_secondary,
    );

    cur_y += card_h + 10.0 * s;

    // Networks Section Title
    let sec_f = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.5 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        "NEARBY & SAVED NETWORKS",
        &sec_f,
        RectF {
            X: x0 + 4.0 * s,
            Y: cur_y,
            Width: inner_w - 8.0 * s,
            Height: 16.0 * s,
        },
        argb(200, 210, 230, 255),
    );
    cur_y += 20.0 * s;

    let row_h = 46.0 * s;
    let row_gap = 7.0 * s;
    if !wifi.radio_on {
        draw_subcard(gfx, x0, cur_y, inner_w, 52.0 * s, 14.0 * s, false, false);
        let cf = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.0 * s,
            false,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            "Turn Wi-Fi On to view nearby networks",
            &cf,
            RectF {
                X: x0,
                Y: cur_y,
                Width: inner_w,
                Height: 52.0 * s,
            },
            palette.text_secondary,
        );
    } else if wifi.networks.is_empty() {
        draw_subcard(gfx, x0, cur_y, inner_w, 52.0 * s, 14.0 * s, false, false);
        let cf = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.0 * s,
            false,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            "No networks cached — click Scan below",
            &cf,
            RectF {
                X: x0,
                Y: cur_y,
                Width: inner_w,
                Height: 52.0 * s,
            },
            palette.text_secondary,
        );
    } else {
        for (i, net) in wifi.networks.iter().take(4).enumerate() {
            let ry = cur_y + i as f32 * (row_h + row_gap);
            let r = RectF {
                X: x0,
                Y: ry,
                Width: inner_w,
                Height: row_h,
            };
            let zidx = zones.len();
            zones.push(CpZone {
                rect: r,
                action: ControlAction::ClickWifiNetwork(i),
                slider_kind: None,
            });
            let hov = hovered == Some(zidx);
            draw_subcard(gfx, x0, ry, inner_w, row_h, 14.0 * s, hov, net.connected);
            let tcol = if net.connected {
                argb(255, 10, 16, 30)
            } else {
                palette.text_primary
            };
            let scol = if net.connected {
                argb(215, 16, 28, 48)
            } else {
                palette.text_secondary
            };

            draw_glyph_wifi(gfx, x0 + 22.0 * s, ry + row_h * 0.5, s * 0.85, tcol);
            draw_text(
                gfx,
                &net.ssid,
                &tf,
                RectF {
                    X: x0 + 42.0 * s,
                    Y: ry + 5.0 * s,
                    Width: inner_w - 118.0 * s,
                    Height: 18.0 * s,
                },
                tcol,
            );
            let sec_str = if net.secured { "Secured" } else { "Open" };
            let st_str = if net.connected {
                if hov {
                    format!("{} • Click to Disconnect", sec_str)
                } else {
                    format!("Connected • {}", sec_str)
                }
            } else if net.saved {
                format!("Saved • {} • Click to Connect", sec_str)
            } else {
                format!("{} • Click for Windows Flyout", sec_str)
            };
            draw_text(
                gfx,
                &st_str,
                &sf,
                RectF {
                    X: x0 + 42.0 * s,
                    Y: ry + 23.0 * s,
                    Width: inner_w - 118.0 * s,
                    Height: 16.0 * s,
                },
                scol,
            );

            let pf = GpFontGuard::new(
                "Segoe UI Variable Text",
                10.5 * s,
                true,
                STRING_ALIGNMENT_FAR,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                &format!("{}%", net.signal_pct),
                &pf,
                RectF {
                    X: x0 + inner_w - 68.0 * s,
                    Y: ry,
                    Width: 56.0 * s,
                    Height: row_h,
                },
                tcol,
            );
        }
    }

    let foot_y = pad + ph - 50.0 * s;
    draw_footer_actions(
        gfx,
        x0,
        foot_y,
        inner_w,
        s,
        [
            ("Scan", ControlAction::ScanWifi),
            ("Flyout", ControlAction::OpenWifiFlyout),
            ("All Settings", ControlAction::OpenWifiSettings),
        ],
        hovered,
        zones,
    );
}

unsafe fn draw_bluetooth_subpanel(
    gfx: *mut GpGraphics,
    px: f32,
    pad: f32,
    pw: f32,
    ph: f32,
    s: f32,
    cfg: &AppConfig,
    bt: &BluetoothStatusInfo,
    bt_busy: bool,
    bt_knob: f32,
    busy_phase: f32,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let palette = cfg.material.glass_colors();
    let x0 = px + 16.0 * s;
    let y0 = pad + 16.0 * s;
    let inner_w = pw - 32.0 * s;

    let pwr_lbl = if bt_busy {
        "..."
    } else if bt.radio_on {
        "On"
    } else {
        "Off"
    };
    let mut cur_y = draw_subpanel_header(
        gfx,
        x0,
        y0,
        inner_w,
        s,
        "Bluetooth",
        bt.radio_on,
        bt.present || !bt.devices.is_empty(),
        pwr_lbl,
        ControlAction::ToggleBtPower,
        Some(bt_knob),
        hovered,
        zones,
    );

    // Radio Card + Discoverable Quick Toggle
    let card_h = 60.0 * s;
    draw_subcard(gfx, x0, cur_y, inner_w, card_h, 16.0 * s, false, false);
    if bt_busy {
        let pa = (80.0 + busy_phase.sin().abs() * 150.0).round() as u8;
        draw_round_rect(
            gfx,
            x0 + 8.0 * s,
            cur_y + 11.0 * s,
            38.0 * s,
            38.0 * s,
            19.0 * s,
            argb(pa, 120, 215, 255),
            1.8 * s,
        );
    }
    fill_round_rect(
        gfx,
        x0 + 10.0 * s,
        cur_y + 13.0 * s,
        34.0 * s,
        34.0 * s,
        17.0 * s,
        if bt.radio_on {
            argb(245, 59, 130, 246)
        } else {
            argb(56, 255, 255, 255)
        },
    );
    draw_glyph_bluetooth(
        gfx,
        x0 + 27.0 * s,
        cur_y + 30.0 * s,
        s * 0.92,
        argb(255, 255, 255, 255),
    );

    let r_title = if !bt.present {
        "No Bluetooth Radio".to_string()
    } else if bt.radio_name.is_empty() {
        "Bluetooth Adapter".to_string()
    } else {
        bt.radio_name.clone()
    };
    let r_sub = if !bt.present {
        "No adapter detected".to_string()
    } else if !bt.radio_on {
        "Radio Off — toggle switch above".to_string()
    } else if bt.discoverable {
        "Visible to nearby devices".to_string()
    } else {
        format!("Ready • {} paired devices", bt.devices.len())
    };
    let tf = GpFontGuard::new(
        "Segoe UI Variable Text",
        11.5 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        true,
    );
    let sf = GpFontGuard::new(
        "Segoe UI Variable Text",
        9.8 * s,
        false,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        true,
    );
    draw_text(
        gfx,
        &r_title,
        &tf,
        RectF {
            X: x0 + 52.0 * s,
            Y: cur_y + 11.0 * s,
            Width: inner_w - 152.0 * s,
            Height: 18.0 * s,
        },
        palette.text_primary,
    );
    draw_text(
        gfx,
        &r_sub,
        &sf,
        RectF {
            X: x0 + 52.0 * s,
            Y: cur_y + 31.0 * s,
            Width: inner_w - 152.0 * s,
            Height: 17.0 * s,
        },
        palette.text_secondary,
    );

    if bt.present && bt.radio_on {
        let dr = RectF {
            X: x0 + inner_w - 94.0 * s,
            Y: cur_y + 15.0 * s,
            Width: 84.0 * s,
            Height: 30.0 * s,
        };
        let didx = zones.len();
        zones.push(CpZone {
            rect: dr,
            action: ControlAction::ToggleBtDiscovery,
            slider_kind: None,
        });
        draw_subcard(gfx, dr.X, dr.Y, dr.Width, dr.Height, 15.0 * s, hovered == Some(didx), bt.discoverable);
        let df = GpFontGuard::new(
            "Segoe UI Variable Text",
            9.8 * s,
            true,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(
            gfx,
            if bt.discoverable { "Visible" } else { "Discovery" },
            &df,
            dr,
            if bt.discoverable {
                argb(255, 10, 16, 30)
            } else {
                argb(245, 255, 255, 255)
            },
        );
    }

    cur_y += card_h + 10.0 * s;

    let sec_f = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.5 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        "MY DEVICES",
        &sec_f,
        RectF {
            X: x0 + 4.0 * s,
            Y: cur_y,
            Width: inner_w - 8.0 * s,
            Height: 16.0 * s,
        },
        argb(200, 210, 230, 255),
    );
    cur_y += 20.0 * s;

    let row_h = 46.0 * s;
    let row_gap = 7.0 * s;
    if bt.devices.is_empty() {
        draw_subcard(gfx, x0, cur_y, inner_w, 52.0 * s, 14.0 * s, false, false);
        let cf = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.0 * s,
            false,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            "No paired Bluetooth devices found",
            &cf,
            RectF {
                X: x0,
                Y: cur_y,
                Width: inner_w,
                Height: 52.0 * s,
            },
            palette.text_secondary,
        );
    } else {
        for (i, dev) in bt.devices.iter().take(4).enumerate() {
            let ry = cur_y + i as f32 * (row_h + row_gap);
            let r = RectF {
                X: x0,
                Y: ry,
                Width: inner_w,
                Height: row_h,
            };
            let zidx = zones.len();
            zones.push(CpZone {
                rect: r,
                action: ControlAction::ClickBtDevice(i),
                slider_kind: None,
            });
            let hov = hovered == Some(zidx);
            draw_subcard(gfx, x0, ry, inner_w, row_h, 14.0 * s, hov, dev.connected);
            let tcol = if dev.connected {
                argb(255, 10, 16, 30)
            } else {
                palette.text_primary
            };
            let scol = if dev.connected {
                argb(215, 16, 28, 48)
            } else {
                palette.text_secondary
            };

            draw_glyph_audio_device(
                gfx,
                x0 + 22.0 * s,
                ry + row_h * 0.5,
                s * 0.88,
                dev.is_audio(),
                tcol,
            );
            draw_text(
                gfx,
                &dev.name,
                &tf,
                RectF {
                    X: x0 + 42.0 * s,
                    Y: ry + 5.0 * s,
                    Width: inner_w - 118.0 * s,
                    Height: 18.0 * s,
                },
                tcol,
            );
            let dsub = if dev.connected {
                format!(
                    "{} • Connected{}",
                    dev.category_label(),
                    if dev.is_audio() && hov {
                        " (Click to Disconnect)"
                    } else {
                        ""
                    }
                )
            } else if dev.is_audio() {
                format!("{} • Click to Connect Audio", dev.category_label())
            } else {
                format!("{} • Paired", dev.category_label())
            };
            draw_text(
                gfx,
                &dsub,
                &sf,
                RectF {
                    X: x0 + 42.0 * s,
                    Y: ry + 23.0 * s,
                    Width: inner_w - 118.0 * s,
                    Height: 16.0 * s,
                },
                scol,
            );

            let pf = GpFontGuard::new(
                "Segoe UI Variable Text",
                9.8 * s,
                true,
                STRING_ALIGNMENT_FAR,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                if dev.connected { "Connected" } else { "Paired" },
                &pf,
                RectF {
                    X: x0 + inner_w - 86.0 * s,
                    Y: ry,
                    Width: 74.0 * s,
                    Height: row_h,
                },
                tcol,
            );
        }
    }

    let foot_y = pad + ph - 50.0 * s;
    draw_footer_actions(
        gfx,
        x0,
        foot_y,
        inner_w,
        s,
        [
            ("+ Pair Device", ControlAction::OpenBtPair),
            ("Sound Output", ControlAction::OpenSoundOutput),
            ("All Settings", ControlAction::OpenBluetoothSettings),
        ],
        hovered,
        zones,
    );
}

unsafe fn draw_liquid_glass_controller(
    gfx: *mut GpGraphics,
    px: f32,
    pad: f32,
    pw: f32,
    ph: f32,
    s: f32,
    cfg: &AppConfig,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let palette = cfg
        .material
        .glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
    let x0 = px + 16.0 * s;
    let y0 = pad + 16.0 * s;
    let inner_w = pw - 32.0 * s;
    let gap = 9.0 * s;

    let mut cur_y = draw_subpanel_header(
        gfx,
        x0,
        y0,
        inner_w,
        s,
        "Liquid Glass",
        cfg.glass_quality.is_high(),
        true,
        if cfg.glass_quality.is_high() { "HQ On" } else { "Std" },
        ControlAction::ToggleGlassQuality,
        None,
        hovered,
        zones,
    );

    // Subtle live GPU mode indicator row
    let badge_f = GpFontGuard::new(
        "Segoe UI Variable Text",
        9.5 * s,
        true,
        STRING_ALIGNMENT_CENTER,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    fill_round_rect(gfx, x0, cur_y, inner_w, 22.0 * s, 11.0 * s, argb(42, 72, 187, 255));
    draw_round_rect(
        gfx,
        x0,
        cur_y,
        inner_w,
        22.0 * s,
        11.0 * s,
        argb(95, 130, 220, 255),
        1.0 * s,
    );
    draw_text(
        gfx,
        &format!(
            "{}  •  {}% SEE-THROUGH",
            cfg.glass_blur_mode.gpu_badge(),
            (cfg.glass_see_through * 100.0).round() as i32
        ),
        &badge_f,
        RectF {
            X: x0,
            Y: cur_y,
            Width: inner_w,
            Height: 22.0 * s,
        },
        argb(245, 224, 245, 255),
    );
    cur_y += 30.0 * s;

    // 4-up Material preset strip
    let mat_gap = 7.0 * s;
    let mat_w = (inner_w - mat_gap * 3.0) / 4.0;
    let mat_h = 34.0 * s;
    for (i, mat) in [
        GlassMaterial::Crystal,
        GlassMaterial::Frosted,
        GlassMaterial::Obsidian,
        GlassMaterial::Aurora,
    ]
    .iter()
    .enumerate()
    {
        let mx = x0 + i as f32 * (mat_w + mat_gap);
        let r = RectF {
            X: mx,
            Y: cur_y,
            Width: mat_w,
            Height: mat_h,
        };
        let zidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: ControlAction::SetMaterial(*mat),
            slider_kind: None,
        });
        let active = cfg.material == *mat;
        draw_subcard(gfx, mx, cur_y, mat_w, mat_h, 13.0 * s, hovered == Some(zidx), active);
        let mf = GpFontGuard::new(
            "Segoe UI Variable Text",
            10.2 * s,
            active,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            mat.short_label(),
            &mf,
            r,
            if active {
                argb(255, 10, 16, 30)
            } else {
                palette.text_primary
            },
        );
    }
    cur_y += mat_h + gap;

    // Live Slider 1: See-Through Transparency (30%..95%)
    let see_frac = ((cfg.glass_see_through - 0.30) / 0.65).clamp(0.0, 1.0);
    let see_pct = (cfg.glass_see_through * 100.0).round() as i32;
    draw_mac_slider_card(
        gfx,
        x0,
        cur_y,
        inner_w,
        58.0 * s,
        s,
        "See-Through Liquid Glass",
        &format!("{}%", see_pct),
        see_frac,
        4,
        false,
        hovered,
        zones,
    );
    cur_y += 58.0 * s + gap;

    // Live Slider 2: Specular Rim & Surface Shine (0%..100%)
    let rim_frac = cfg.glass_rim_glow.clamp(0.0, 1.0);
    let rim_pct = (rim_frac * 100.0).round() as i32;
    draw_mac_slider_card(
        gfx,
        x0,
        cur_y,
        inner_w,
        58.0 * s,
        s,
        "Edge Shine & Specular Rim",
        &format!("{}%", rim_pct),
        rim_frac,
        5,
        false,
        hovered,
        zones,
    );
    cur_y += 58.0 * s + gap;

    // GPU Backdrop Composition Card
    let mode_card_h = 70.0 * s;
    draw_subcard(gfx, x0, cur_y, inner_w, mode_card_h, 16.0 * s, false, false);
    let title_f = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.6 * s,
        true,
        STRING_ALIGNMENT_NEAR,
        STRING_ALIGNMENT_CENTER,
        false,
    );
    draw_text(
        gfx,
        "GPU Backdrop Composition (Lower = Less GPU)",
        &title_f,
        RectF {
            X: x0 + 12.0 * s,
            Y: cur_y + 6.0 * s,
            Width: inner_w - 24.0 * s,
            Height: 16.0 * s,
        },
        palette.text_primary,
    );
    let seg_gap = 6.0 * s;
    let seg_w = (inner_w - 20.0 * s - seg_gap * 2.0) / 3.0;
    for (i, bm) in [
        GlassBlurMode::Acrylic,
        GlassBlurMode::SoftBlur,
        GlassBlurMode::PureClear,
    ]
    .iter()
    .enumerate()
    {
        let bx = x0 + 10.0 * s + i as f32 * (seg_w + seg_gap);
        let by = cur_y + 28.0 * s;
        let r = RectF {
            X: bx,
            Y: by,
            Width: seg_w,
            Height: 31.0 * s,
        };
        let zidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: ControlAction::SetBlurMode(*bm),
            slider_kind: None,
        });
        let active = cfg.glass_blur_mode == *bm;
        draw_subcard(gfx, bx, by, seg_w, 31.0 * s, 12.0 * s, hovered == Some(zidx), active);
        let bf = GpFontGuard::new(
            "Segoe UI Variable Text",
            10.0 * s,
            active,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            bm.label(),
            &bf,
            r,
            if active {
                argb(255, 10, 16, 30)
            } else {
                palette.text_primary
            },
        );
    }

    let foot_y = pad + ph - 50.0 * s;
    draw_footer_actions(
        gfx,
        x0,
        foot_y,
        inner_w,
        s,
        [
            ("Reset Glass", ControlAction::ResetGlassDefaults),
            ("Open Studio", ControlAction::OpenStudio),
            ("Done", ControlAction::ClosePanel),
        ],
        hovered,
        zones,
    );
}

unsafe fn draw_subcard(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    hovered: bool,
    active: bool,
) {
    let bg = if active {
        argb(215, 110, 205, 255)
    } else if hovered {
        argb(56, 255, 255, 255)
    } else {
        argb(30, 255, 255, 255)
    };
    let border = if active {
        argb(230, 210, 245, 255)
    } else if hovered {
        argb(125, 255, 255, 255)
    } else {
        argb(66, 255, 255, 255)
    };
    fill_round_rect(gfx, x, y, w, h, r, bg);
    draw_round_rect(gfx, x, y, w, h, r, border, 1.0);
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
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ControlPanel;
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ControlPanel;
    if !ptr.is_null() {
        let cp = &*ptr;
        let notify = cp.notify_hwnd;
        if msg == WM_SETCURSOR {
            let cur = if cp.hovered.is_some() || cp.dragging_slider.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            return TRUE as LRESULT;
        }
        match msg {
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_TIMER => {
                PostMessageW(notify, CP_FWD_BASE + (msg & 0x3FF), wparam, lparam);
                return 0;
            }
            WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
                if (*ptr).page != ControlPage::Main {
                    let cfg = (*ptr).cfg_cache.clone();
                    (*ptr).set_page(ControlPage::Main, &cfg);
                } else {
                    (*ptr).hide();
                }
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
