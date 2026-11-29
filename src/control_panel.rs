use crate::apps::SystemStatus;
use crate::config::{AppConfig, DockSize, GlassMaterial, TaskbarStyle};
use crate::glass::{
    argb, draw_glyph_bluetooth, draw_glyph_lock, draw_glyph_snip, draw_glyph_sparkles,
    draw_glyph_speaker, draw_glyph_wifi, draw_round_rect, draw_text, draw_win_taskview_icon,
    fill_round_rect, GpFontGuard, LayeredSurface,
};
use crate::win32::*;
use std::ffi::c_void;

pub const CP_FWD_BASE: u32 = WM_APP + 0x3000;
const TIMER_CP_ANIM: usize = 3;

#[derive(Clone, Copy, PartialEq)]
pub enum ControlAction {
    OpenWifi,
    OpenBluetooth,
    OpenDisplaySettings,
    CycleMaterial,
    CycleStyle,
    SetDockSize(DockSize),
    ToggleAutoHideFullscreen,
    ToggleMute,
    SetVolume(f32),
    SetMagnification(f32),
    ScreenSnip,
    NotificationCenter,
    TaskView,
    LockScreen,
}

#[derive(Clone)]
struct CpZone {
    rect: RectF,
    action: ControlAction,
    slider_kind: Option<u8>, // Some(1) = Volume, Some(2) = Magnification
}

pub struct ControlPanel {
    pub backdrop_hwnd: HWND,
    pub surface_hwnd: HWND,
    notify_hwnd: HWND,
    surface: LayeredSurface,
    visible: bool,
    scale: f32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    pad: f32,
    style: TaskbarStyle,
    material: GlassMaterial,
    zones: Vec<CpZone>,
    hovered: Option<usize>,
    dragging_slider: Option<u8>,
    open_anim: f32,
    anim_running: bool,
    status: SystemStatus,
    cfg_cache: AppConfig,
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
            win_x: 0,
            win_y: 0,
            win_w: 390,
            win_h: 410,
            pad: 16.0,
            style: TaskbarStyle::Mac,
            material: GlassMaterial::Crystal,
            zones: Vec::new(),
            hovered: None,
            dragging_slider: None,
            open_anim: 1.0,
            anim_running: false,
            status: SystemStatus::query(),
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
                bd,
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

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.dragging_slider = None;
        if self.anim_running {
            unsafe { KillTimer(self.surface_hwnd, TIMER_CP_ANIM) };
            self.anim_running = false;
        }
        unsafe {
            ReleaseCapture();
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
        self.style = cfg.style;
        self.material = cfg.material;
        self.status = SystemStatus::query();
        self.hovered = None;
        self.dragging_slider = None;
        self.scale = window_dpi_scale(self.surface_hwnd);
        let s = self.scale;
        self.pad = (16.0 * s).round();

        let (pw, ph) = match cfg.style {
            TaskbarStyle::Mac => (356.0 * s, 384.0 * s),
            _ => (388.0 * s, 408.0 * s),
        };
        self.win_w = (pw + self.pad * 2.0).round() as i32;
        self.win_h = (ph + self.pad * 2.0).round() as i32;
        self.win_x = (anchor_x - self.win_w / 2)
            .clamp(mon_rect.left + 8, mon_rect.right - self.win_w - 8);
        self.win_y = (dock_top_y - self.win_h + (self.pad * 0.35) as i32).max(mon_rect.top + 8);

        self.sync_backdrop(pw.round() as i32, ph.round() as i32);
        self.visible = true;
        self.open_anim = 0.0;
        self.redraw(cfg);

        unsafe {
            SetWindowPos(
                self.backdrop_hwnd,
                HWND_TOPMOST,
                self.win_x + self.pad as i32 + 2,
                self.win_y + self.pad as i32 + 2,
                pw.round() as i32 - 4,
                ph.round() as i32 - 4,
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
        self.start_anim();
    }

    pub fn refresh_with_cfg(&mut self, cfg: &AppConfig) {
        self.cfg_cache = cfg.clone();
        self.style = cfg.style;
        self.material = cfg.material;
        self.status = SystemStatus::query();
        if self.visible {
            let s = self.scale;
            let (pw, ph) = match cfg.style {
                TaskbarStyle::Mac => (356.0 * s, 384.0 * s),
                _ => (388.0 * s, 408.0 * s),
            };
            self.sync_backdrop(pw.round() as i32, ph.round() as i32);
            self.redraw(cfg);
        }
    }

    fn sync_backdrop(&self, pill_w: i32, pill_h: i32) {
        let bw = (pill_w - 4).max(10);
        let bh = (pill_h - 4).max(10);
        let r = match self.style {
            TaskbarStyle::Mac => (24.0 * self.scale).round() as i32,
            _ => (28.0 * self.scale).round() as i32,
        };
        let palette = self.material.glass_colors();
        unsafe {
            let rgn = CreateRoundRectRgn(0, 0, bw + 1, bh + 1, r * 2, r * 2);
            SetWindowRgn(self.backdrop_hwnd, rgn, TRUE);
            set_window_composition_accent(
                self.backdrop_hwnd,
                ACCENT_ENABLE_ACRYLICBLURBEHIND,
                0,
                palette.dwm_abgr,
            );
        }
    }

    fn start_anim(&mut self) {
        if !self.anim_running {
            self.anim_running = true;
            unsafe {
                SetTimer(self.surface_hwnd, TIMER_CP_ANIM, 16, std::ptr::null());
            }
        }
    }

    pub fn handle_anim_tick(&mut self, cfg: &AppConfig) {
        if !self.visible {
            if self.anim_running {
                unsafe { KillTimer(self.surface_hwnd, TIMER_CP_ANIM) };
                self.anim_running = false;
            }
            return;
        }
        self.open_anim = (self.open_anim + 0.14).min(1.0);
        self.present_animated();
        if self.open_anim >= 1.0 {
            self.open_anim = 1.0;
            self.present_animated();
            if self.anim_running {
                unsafe { KillTimer(self.surface_hwnd, TIMER_CP_ANIM) };
                self.anim_running = false;
            }
            let pw = self.win_w - (self.pad * 2.0).round() as i32;
            let ph = self.win_h - (self.pad * 2.0).round() as i32;
            unsafe {
                SetWindowPos(
                    self.backdrop_hwnd,
                    HWND_TOPMOST,
                    self.win_x + self.pad as i32 + 2,
                    self.win_y + self.pad as i32 + 2,
                    (pw - 4).max(10),
                    (ph - 4).max(10),
                    SWP_NOACTIVATE,
                );
            }
        }
        let _ = cfg;
    }

    fn present_animated(&self) {
        let t = self.open_anim.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let dy = ((1.0 - ease) * 20.0 * self.scale).round() as i32;
        let alpha = (ease * 255.0).round().clamp(12.0, 255.0) as u8;
        unsafe {
            let pw = self.win_w - (self.pad * 2.0).round() as i32;
            let ph = self.win_h - (self.pad * 2.0).round() as i32;
            SetWindowPos(
                self.backdrop_hwnd,
                HWND_TOPMOST,
                self.win_x + self.pad as i32 + 2,
                self.win_y + dy + self.pad as i32 + 2,
                (pw - 4).max(10),
                (ph - 4).max(10),
                SWP_NOACTIVATE,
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
        let status = self.status.clone();
        let pad = self.pad;
        let style = cfg.style;
        let material = cfg.material;

        self.surface.render_with_cached_pill(
            self.win_w,
            self.win_h,
            pill_rect,
            radius,
            material,
            style,
            s,
            None,
            |gfx| unsafe {
                match style {
                    TaskbarStyle::Mac => {
                        draw_mac_control_center(
                            gfx,
                            pad,
                            pill_w,
                            pill_h,
                            s,
                            cfg,
                            &status,
                            hovered,
                            &mut zones,
                        );
                    }
                    _ => {
                        draw_android_control_shade(
                            gfx,
                            pad,
                            pill_w,
                            pill_h,
                            s,
                            cfg,
                            &status,
                            hovered,
                            &mut zones,
                        );
                    }
                }
            },
        );

        self.zones = zones;
        self.present_animated();
    }

    pub fn render_preview_bmp(&mut self, cfg: &AppConfig, path: &str) {
        self.cfg_cache = cfg.clone();
        self.style = cfg.style;
        self.material = cfg.material;
        self.status = SystemStatus::query();
        self.scale = 1.25;
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let (pw, ph) = match cfg.style {
            TaskbarStyle::Mac => (356.0 * s, 384.0 * s),
            _ => (388.0 * s, 408.0 * s),
        };
        self.win_w = (pw + self.pad * 2.0).round() as i32;
        self.win_h = (ph + self.pad * 2.0).round() as i32;
        self.open_anim = 1.0;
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

    pub fn handle_mouse_move(&mut self, px: i32, py: i32, cfg: &mut AppConfig) -> Option<ControlAction> {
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

    pub fn handle_mouse_down(&mut self, px: i32, py: i32, cfg: &mut AppConfig) -> Option<ControlAction> {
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
        if slider_kind == 1 {
            let pct = (frac * 100.0).round() as u32;
            self.status.volume_pct = pct;
            self.status.muted = pct == 0;
            Some(ControlAction::SetVolume(frac))
        } else {
            Some(ControlAction::SetMagnification((frac * 0.40 * 100.0).round() / 100.0))
        }
    }
}

unsafe fn draw_mac_control_center(
    gfx: *mut GpGraphics,
    pad: f32,
    pw: f32,
    _ph: f32,
    s: f32,
    cfg: &AppConfig,
    status: &SystemStatus,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let palette = cfg.material.glass_colors();
    let x0 = pad + 16.0 * s;
    let y0 = pad + 16.0 * s;
    let gap = 10.0 * s;
    let inner_w = pw - 32.0 * s;
    let half_w = (inner_w - gap) * 0.5;

    // Header Title + Battery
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

    // Top Bento Row (y = y0 + 28*s)
    let row1_y = y0 + 28.0 * s;
    let bento_h = 144.0 * s;

    // Left Connectivity Glass Card (Wi-Fi, Bluetooth, Focus)
    draw_subcard(gfx, x0, row1_y, half_w, bento_h, 18.0 * s, false, false);
    let conn_items = [
        (
            "Wi-Fi",
            if status.online { "Connected" } else { "Offline" },
            status.online,
            ControlAction::OpenWifi,
            0u8,
        ),
        ("Bluetooth", "Devices", true, ControlAction::OpenBluetooth, 1),
        ("Focus", "Notifications", false, ControlAction::NotificationCenter, 2),
    ];
    for (i, (title, sub, active, action, icon_k)) in conn_items.iter().enumerate() {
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
        if hovered == Some(zidx) {
            fill_round_rect(
                gfx,
                zrect.X,
                zrect.Y,
                zrect.Width,
                zrect.Height,
                12.0 * s,
                argb(38, 255, 255, 255),
            );
        }
        let orb_sz = 30.0 * s;
        let ox = zrect.X + 4.0 * s;
        let oy = zrect.Y + 4.0 * s;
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
            _ => draw_glyph_sparkles(gfx, cx, cy, s * 0.9, argb(255, 255, 255, 255)),
        }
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
                Width: zrect.Width - orb_sz - 14.0 * s,
                Height: 16.0 * s,
            },
            palette.text_primary,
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
            sub,
            &sf,
            RectF {
                X: ox + orb_sz + 8.0 * s,
                Y: oy + 15.0 * s,
                Width: zrect.Width - orb_sz - 14.0 * s,
                Height: 15.0 * s,
            },
            palette.text_secondary,
        );
    }

    // Right Column: Style Card + 2 Mini Bento Cards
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

    // Mini tiles row (Material + Capture)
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
        action: ControlAction::CycleMaterial,
        slider_kind: None,
    });
    draw_subcard(gfx, rx, mini_y, mini_w, mini_h, 16.0 * s, hovered == Some(midx), false);
    draw_glyph_sparkles(gfx, rx + mini_w * 0.5, mini_y + 22.0 * s, s, palette.accent);
    let cf = GpFontGuard::new(
        "Segoe UI Variable Text",
        10.0 * s,
        true,
        STRING_ALIGNMENT_CENTER,
        STRING_ALIGNMENT_CENTER,
        true,
    );
    draw_text(
        gfx,
        cfg.material.label().split_whitespace().next().unwrap_or("Glass"),
        &cf,
        RectF {
            X: rx + 4.0 * s,
            Y: mini_y + 40.0 * s,
            Width: mini_w - 8.0 * s,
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
    draw_glyph_snip(gfx, sx + mini_w * 0.5, mini_y + 22.0 * s, s, argb(245, 255, 255, 255));
    draw_text(
        gfx,
        "Capture",
        &cf,
        RectF {
            X: sx + 4.0 * s,
            Y: mini_y + 40.0 * s,
            Width: mini_w - 8.0 * s,
            Height: 18.0 * s,
        },
        palette.text_primary,
    );

    // Sound Slider Card
    let sl1_y = row1_y + bento_h + gap;
    draw_mac_slider_card(
        gfx,
        x0,
        sl1_y,
        inner_w,
        58.0 * s,
        s,
        "Sound",
        &if status.muted {
            "Muted".to_string()
        } else {
            format!("{}%", status.volume_pct)
        },
        status.volume_pct as f32 / 100.0,
        true,
        status.muted,
        hovered,
        zones,
    );

    // Magnification Slider Card
    let sl2_y = sl1_y + 58.0 * s + gap;
    let mag_frac = (cfg.magnification / 0.40).clamp(0.0, 1.0);
    draw_mac_slider_card(
        gfx,
        x0,
        sl2_y,
        inner_w,
        58.0 * s,
        s,
        "Dock Magnification",
        &if cfg.magnification < 0.03 {
            "Off".to_string()
        } else {
            format!("{}%", (cfg.magnification * 100.0).round() as u32)
        },
        mag_frac,
        false,
        false,
        hovered,
        zones,
    );

    // Bottom Quick Strip
    let bot_y = sl2_y + 58.0 * s + gap;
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
            Y: bot_y,
            Width: btn_w,
            Height: 34.0 * s,
        };
        let bidx = zones.len();
        zones.push(CpZone {
            rect: r,
            action: *act,
            slider_kind: None,
        });
        draw_subcard(gfx, bx, bot_y, btn_w, 34.0 * s, 14.0 * s, hovered == Some(bidx), false);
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
    is_volume: bool,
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

    let track_x = if is_volume { x + 38.0 * s } else { x + 12.0 * s };
    let track_w = x + w - 12.0 * s - track_x;
    let track_h = 20.0 * s;
    let track_y = y + 28.0 * s;

    if is_volume {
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
    }

    let sl_rect = RectF {
        X: track_x,
        Y: track_y,
        Width: track_w,
        Height: track_h,
    };
    zones.push(CpZone {
        rect: sl_rect,
        action: if is_volume {
            ControlAction::SetVolume(frac)
        } else {
            ControlAction::SetMagnification(frac * 0.40)
        },
        slider_kind: Some(if is_volume { 1 } else { 2 }),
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
        argb(235, 255, 255, 255),
    );
    let knob_r = 7.5 * s;
    let kx = (track_x + fill_w - track_h * 0.5).clamp(track_x + knob_r, track_x + track_w - knob_r);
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
    pad: f32,
    pw: f32,
    _ph: f32,
    s: f32,
    cfg: &AppConfig,
    status: &SystemStatus,
    hovered: Option<usize>,
    zones: &mut Vec<CpZone>,
) {
    let palette = cfg.material.glass_colors();
    let x0 = pad + 18.0 * s;
    let y0 = pad + 18.0 * s;
    let gap = 10.0 * s;
    let inner_w = pw - 36.0 * s;

    // Header: Large Android Time + Date & Battery + circular action buttons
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

    // 3 Circular Header Buttons: Notifications, Overview, Lock Screen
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
            0 => draw_glyph_sparkles(gfx, bx + csz * 0.5, by + csz * 0.5, s * 0.85, argb(255, 255, 255, 255)),
            1 => draw_win_taskview_icon(gfx, bx + 5.0 * s, by + 5.0 * s, csz - 10.0 * s),
            _ => draw_glyph_lock(gfx, bx + csz * 0.5, by + csz * 0.5, s * 0.85, argb(255, 255, 255, 255)),
        }
    }

    // Thick Material You Volume Pill Slider
    let sl_y = y0 + 52.0 * s;
    let sl_h = 44.0 * s;
    let mute_r = RectF {
        X: x0,
        Y: sl_y,
        Width: 44.0 * s,
        Height: sl_h,
    };
    let sl_r = RectF {
        X: x0 + 42.0 * s,
        Y: sl_y,
        Width: inner_w - 42.0 * s,
        Height: sl_h,
    };
    fill_round_rect(gfx, x0, sl_y, inner_w, sl_h, sl_h * 0.5, argb(46, 0, 0, 0));
    draw_round_rect(gfx, x0, sl_y, inner_w, sl_h, sl_h * 0.5, argb(82, 255, 255, 255), 1.0 * s);

    let vol_frac = (status.volume_pct as f32 / 100.0).clamp(0.0, 1.0);
    let fill_w = (inner_w * vol_frac).max(sl_h);
    fill_round_rect(
        gfx,
        x0,
        sl_y,
        fill_w,
        sl_h,
        sl_h * 0.5,
        palette.accent,
    );
    zones.push(CpZone {
        rect: sl_r,
        action: ControlAction::SetVolume(vol_frac),
        slider_kind: Some(1),
    });
    zones.push(CpZone {
        rect: mute_r,
        action: ControlAction::ToggleMute,
        slider_kind: None,
    });
    draw_glyph_speaker(
        gfx,
        x0 + 22.0 * s,
        sl_y + sl_h * 0.5,
        s * 0.95,
        status.muted,
        argb(255, 12, 18, 32),
    );
    let vtxt = if status.muted {
        "Muted".to_string()
    } else {
        format!("{}%", status.volume_pct)
    };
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
        &vtxt,
        &vf,
        RectF {
            X: x0 + inner_w - 72.0 * s,
            Y: sl_y,
            Width: 56.0 * s,
            Height: sl_h,
        },
        argb(245, 255, 255, 255),
    );

    // 2x3 Android Quick Setting Pill Tiles
    let grid_y = sl_y + sl_h + 14.0 * s;
    let tile_w = (inner_w - gap) * 0.5;
    let tile_h = 58.0 * s;
    let tiles = [
        (
            "Internet",
            if status.online { "Wi-Fi Connected" } else { "Offline" },
            status.online,
            0u8,
            ControlAction::OpenWifi,
        ),
        ("Bluetooth", "Connected devices", true, 1, ControlAction::OpenBluetooth),
        (
            "Glass Theme",
            cfg.material.label(),
            true,
            2,
            ControlAction::CycleMaterial,
        ),
        (
            "Taskbar Style",
            cfg.style.label(),
            false,
            3,
            ControlAction::CycleStyle,
        ),
        (
            "Fullscreen Hide",
            if cfg.auto_hide_fullscreen { "Auto-Hide On" } else { "Off" },
            cfg.auto_hide_fullscreen,
            4,
            ControlAction::ToggleAutoHideFullscreen,
        ),
        ("Screen Snip", "Quick Capture", false, 5, ControlAction::ScreenSnip),
    ];

    for (i, (title, sub, active, icon_k, act)) in tiles.iter().enumerate() {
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

        let hov = hovered == Some(zidx);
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
        draw_round_rect(
            gfx,
            tx,
            ty,
            tile_w,
            tile_h,
            24.0 * s,
            if *active {
                argb(220, 210, 244, 255)
            } else {
                argb(72, 255, 255, 255)
            },
            1.0 * s,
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
            2 | 3 | 4 => draw_glyph_sparkles(gfx, icx, icy, s * 0.85, fg_col),
            _ => draw_glyph_snip(gfx, icx, icy, s * 0.9, fg_col),
        }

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
                Width: tile_w - 46.0 * s,
                Height: 18.0 * s,
            },
            fg_col,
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
            sub,
            &sf,
            RectF {
                X: tx + 38.0 * s,
                Y: ty + 29.0 * s,
                Width: tile_w - 46.0 * s,
                Height: 16.0 * s,
            },
            sub_col,
        );
    }

    // Bottom Dock Size Segmented Strip
    let seg_y = grid_y + 3.0 * (tile_h + gap) + 4.0 * s;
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
                (*ptr).hide();
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
