use crate::apps::{
    activate_background_tray_app, close_background_tray_app, launch_app, BackgroundTrayApp,
};
use crate::config::{AppConfig, GlassMaterial, TaskbarStyle};
use crate::glass::{
    argb, draw_app_icon, draw_glyph_chevron_up, draw_round_rect, draw_text, fill_round_rect,
    GlassAppearance, GpFontGuard, LayeredSurface,
};
use crate::win32::*;
use std::ffi::c_void;

pub const BG_TRAY_FWD_BASE: u32 = WM_APP + 0x7000;
pub const WM_APP_BG_TRAY_CLOSED: u32 = WM_APP + 27;
const TIMER_BGTRAY_ANIM: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayPopupAction {
    None,
    ActivateApp(usize),
    OpenStudio,
    OpenNativeOverflow,
    OpenTraySettings,
    RefreshApps,
}

#[derive(Clone, Copy)]
enum ZoneTarget {
    AppTile(usize),
    NativeOverflow,
    TraySettings,
}

struct TrayZone {
    rect: RectF,
    target: ZoneTarget,
}

pub struct BackgroundTrayPopup {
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
    apps: Vec<BackgroundTrayApp>,
    zones: Vec<TrayZone>,
    hovered: Option<usize>,
    scroll_row: usize,
    open_anim: f32,
    anim_running: bool,
    hi_res_held: bool,
    last_anim_secs: f64,
    cfg_cache: AppConfig,
}

impl Drop for BackgroundTrayPopup {
    fn drop(&mut self) {
        self.stop_anim();
    }
}

impl BackgroundTrayPopup {
    pub fn new(hinstance: HINSTANCE, notify_hwnd: HWND) -> Box<Self> {
        let mut p = Box::new(Self {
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
            win_w: 340,
            win_h: 260,
            pad: 16.0,
            apps: Vec::new(),
            zones: Vec::new(),
            hovered: None,
            scroll_row: 0,
            open_anim: 1.0,
            anim_running: false,
            hi_res_held: false,
            last_anim_secs: 0.0,
            cfg_cache: AppConfig::default(),
        });

        unsafe {
            let bd_cls = to_wide("LGBgTrayBackdrop");
            let sf_cls = to_wide("LGBgTraySurface");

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

            let ptr = &mut *p as *mut BackgroundTrayPopup as *mut c_void;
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

            p.backdrop_hwnd = bd;
            p.surface_hwnd = sf;
        }
        p
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    #[allow(dead_code)]
    pub fn app_at(&self, idx: usize) -> Option<&BackgroundTrayApp> {
        self.apps.get(idx)
    }

    pub fn set_apps_and_redraw(&mut self, apps: Vec<BackgroundTrayApp>, cfg: &AppConfig) {
        self.apps = apps;
        self.scroll_row = 0;
        self.hovered = None;
        if self.visible {
            self.recompute_bounds(cfg);
            self.redraw(cfg);
        }
    }

    pub fn toggle(
        &mut self,
        apps: Vec<BackgroundTrayApp>,
        mon_rect: RECT,
        anchor_x: i32,
        dock_top_y: i32,
        cfg: &AppConfig,
    ) -> bool {
        if self.visible {
            self.hide();
            return false;
        }
        self.show(apps, mon_rect, anchor_x, dock_top_y, cfg);
        true
    }

    pub fn show(
        &mut self,
        apps: Vec<BackgroundTrayApp>,
        mon_rect: RECT,
        anchor_x: i32,
        dock_top_y: i32,
        cfg: &AppConfig,
    ) {
        self.apps = apps;
        self.mon_rect = mon_rect;
        self.anchor_x = anchor_x;
        self.dock_top_y = dock_top_y;
        self.cfg_cache = cfg.clone();
        self.scale = window_dpi_scale(self.surface_hwnd);
        self.hovered = None;
        self.scroll_row = 0;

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
        self.ensure_anim();
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.hovered = None;
        self.stop_anim();
        unsafe {
            ShowWindow(self.surface_hwnd, SW_HIDE);
            ShowWindow(self.backdrop_hwnd, SW_HIDE);
        }
    }

    pub fn refresh_with_cfg(&mut self, cfg: &AppConfig) {
        self.cfg_cache = cfg.clone();
        if self.visible {
            self.recompute_bounds(cfg);
            self.redraw(cfg);
        }
    }

    fn grid_dims(&self) -> (usize, usize, usize, f32, f32) {
        let s = self.scale;
        let count = self.apps.len();
        let cols = if count <= 3 { count.max(2) } else { 4 };
        let total_rows = if count == 0 { 1 } else { (count + cols - 1) / cols };
        let vis_rows = total_rows.clamp(1, 3);
        let pill_w = 342.0 * s;
        let header_h = 40.0 * s;
        let footer_h = 34.0 * s;
        let cell_h = 72.0 * s;
        let pill_h = 26.0 * s + header_h + vis_rows as f32 * cell_h + footer_h;
        (cols, total_rows, vis_rows, pill_w, pill_h)
    }

    fn recompute_bounds(&mut self, cfg: &AppConfig) {
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let (_, _, _, pill_w, pill_h) = self.grid_dims();
        self.win_w = (pill_w + self.pad * 2.0).round() as i32;
        self.win_h = (pill_h + self.pad * 2.0).round() as i32;
        if self.mon_rect.right > self.mon_rect.left {
            self.win_x = (self.anchor_x - self.win_w / 2)
                .clamp(self.mon_rect.left + 8, self.mon_rect.right - self.win_w - 8);
            self.win_y = (self.dock_top_y - self.win_h + (self.pad * 0.38) as i32)
                .max(self.mon_rect.top + 8);
        }
        self.sync_backdrop(cfg, pill_w.round() as i32, pill_h.round() as i32);
    }

    fn sync_backdrop(&self, cfg: &AppConfig, pill_w: i32, pill_h: i32) {
        let bw = (pill_w - 8).max(10);
        let bh = (pill_h - 8).max(10);
        let r = match cfg.style {
            TaskbarStyle::Mac => (20.5 * self.scale).round().max(4.0) as i32,
            _ => (22.5 * self.scale).round().max(4.0) as i32,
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
                SetTimer(self.surface_hwnd, TIMER_BGTRAY_ANIM, 8, std::ptr::null());
            }
        }
    }

    fn stop_anim(&mut self) {
        if self.anim_running && !self.surface_hwnd.is_null() {
            unsafe { KillTimer(self.surface_hwnd, TIMER_BGTRAY_ANIM) };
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
        self.open_anim = (self.open_anim + dt / 0.14).min(1.0);
        self.present_animated();
        if self.open_anim >= 1.0 {
            self.open_anim = 1.0;
            self.redraw(cfg);
            self.stop_anim();
        }
    }

    fn present_animated(&self) {
        let t = self.open_anim.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let dy = ((1.0 - ease) * 16.0 * self.scale).round() as i32;
        let alpha = (ease * 255.0).round().clamp(16.0, 255.0) as u8;
        let pw = (self.win_w as f32 - self.pad * 2.0).round() as i32;
        let ph = (self.win_h as f32 - self.pad * 2.0).round() as i32;
        let bw = (pw - 8).max(10);
        let bh = (ph - 8).max(10);
        let bx = self.win_x + self.pad as i32 + 4;
        let by = self.win_y + dy + self.pad as i32 + 4;
        self.surface
            .present_to_layered_window_alpha(self.surface_hwnd, self.win_x, self.win_y + dy, alpha);
        place_glass_backdrop_behind(
            self.backdrop_hwnd,
            self.surface_hwnd,
            bx,
            by,
            bw,
            bh,
            t >= 0.999 && dy == 0,
        );
    }

    pub fn redraw(&mut self, cfg: &AppConfig) {
        if !self.visible {
            return;
        }
        self.cfg_cache = cfg.clone();
        let s = self.scale;
        let palette = cfg
            .material
            .glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
        let (cols, total_rows, vis_rows, pill_w, pill_h) = self.grid_dims();
        let pill_rect = RectF {
            X: self.pad,
            Y: self.pad,
            Width: pill_w,
            Height: pill_h,
        };
        let radius = match cfg.style {
            TaskbarStyle::Mac => 22.0 * s,
            _ => 24.0 * s,
        };
        let pad = self.pad;
        let hovered = self.hovered;
        let apps = &self.apps;
        let scroll_row = self.scroll_row;
        let is_dark = cfg.material == GlassMaterial::Obsidian;
        let mut zones: Vec<TrayZone> = Vec::new();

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
                let x0 = pad + 14.0 * s;
                let y0 = pad + 12.0 * s;
                let inner_w = pill_w - 28.0 * s;

                // Header
                fill_round_rect(gfx, x0, y0 + 2.0 * s, 26.0 * s, 26.0 * s, 13.0 * s, palette.accent);
                draw_glyph_chevron_up(
                    gfx,
                    x0 + 13.0 * s,
                    y0 + 15.0 * s,
                    s * 0.95,
                    argb(255, 10, 16, 30),
                    false,
                );
                let hf = GpFontGuard::new(
                    "Segoe UI Variable Display",
                    13.2 * s,
                    true,
                    STRING_ALIGNMENT_NEAR,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );
                draw_text(
                    gfx,
                    "Background Apps",
                    &hf,
                    RectF {
                        X: x0 + 34.0 * s,
                        Y: y0,
                        Width: 130.0 * s,
                        Height: 30.0 * s,
                    },
                    palette.text_primary,
                );

                // Right header buttons: "Win11 Tray" and Gear/Settings
                let btn_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    9.4 * s,
                    true,
                    STRING_ALIGNMENT_CENTER,
                    STRING_ALIGNMENT_CENTER,
                    false,
                );
                let settings_w = 56.0 * s;
                let settings_r = RectF {
                    X: x0 + inner_w - settings_w,
                    Y: y0 + 3.0 * s,
                    Width: settings_w,
                    Height: 24.0 * s,
                };
                let s_idx = zones.len();
                zones.push(TrayZone {
                    rect: settings_r,
                    target: ZoneTarget::TraySettings,
                });
                let s_hov = hovered == Some(s_idx);
                fill_round_rect(
                    gfx,
                    settings_r.X,
                    settings_r.Y,
                    settings_r.Width,
                    settings_r.Height,
                    12.0 * s,
                    if s_hov { argb(72, 255, 255, 255) } else { argb(34, 255, 255, 255) },
                );
                draw_round_rect(
                    gfx,
                    settings_r.X,
                    settings_r.Y,
                    settings_r.Width,
                    settings_r.Height,
                    12.0 * s,
                    argb(95, 255, 255, 255),
                    0.9 * s,
                );
                draw_text(gfx, "Settings", &btn_font, settings_r, palette.text_primary);

                let win_w = 74.0 * s;
                let win_r = RectF {
                    X: settings_r.X - win_w - 6.0 * s,
                    Y: y0 + 3.0 * s,
                    Width: win_w,
                    Height: 24.0 * s,
                };
                let w_idx = zones.len();
                zones.push(TrayZone {
                    rect: win_r,
                    target: ZoneTarget::NativeOverflow,
                });
                let w_hov = hovered == Some(w_idx);
                fill_round_rect(
                    gfx,
                    win_r.X,
                    win_r.Y,
                    win_r.Width,
                    win_r.Height,
                    12.0 * s,
                    if w_hov { argb(72, 255, 255, 255) } else { argb(34, 255, 255, 255) },
                );
                draw_round_rect(
                    gfx,
                    win_r.X,
                    win_r.Y,
                    win_r.Width,
                    win_r.Height,
                    12.0 * s,
                    argb(95, 255, 255, 255),
                    0.9 * s,
                );
                draw_text(gfx, "Win11 Tray", &btn_font, win_r, palette.text_primary);

                // Grid of running background tray apps
                let gx = x0;
                let gy = y0 + 38.0 * s;
                let cell_w = inner_w / cols as f32;
                let cell_h = 72.0 * s;
                let icon_sz = 34.0 * s;
                let lbl_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    9.8 * s,
                    false,
                    STRING_ALIGNMENT_CENTER,
                    STRING_ALIGNMENT_NEAR,
                    true,
                );

                let mut hovered_tip: Option<&str> = None;

                if apps.is_empty() {
                    let ef = GpFontGuard::new(
                        "Segoe UI Variable Text",
                        11.0 * s,
                        false,
                        STRING_ALIGNMENT_CENTER,
                        STRING_ALIGNMENT_CENTER,
                        true,
                    );
                    draw_text(
                        gfx,
                        "No hidden background tray apps detected",
                        &ef,
                        RectF {
                            X: gx,
                            Y: gy,
                            Width: inner_w,
                            Height: cell_h,
                        },
                        palette.text_secondary,
                    );
                } else {
                    let max_scroll = total_rows.saturating_sub(vis_rows);
                    let srow = scroll_row.min(max_scroll);
                    let start = srow * cols;
                    let end = (start + vis_rows * cols).min(apps.len());
                    for (local_i, app_i) in (start..end).enumerate() {
                        let app = &apps[app_i];
                        let row = local_i / cols;
                        let col = local_i % cols;
                        let cx = gx + col as f32 * cell_w + 3.0 * s;
                        let cy = gy + row as f32 * cell_h + 2.0 * s;
                        let cw = cell_w - 6.0 * s;
                        let ch = cell_h - 4.0 * s;

                        let tile_r = RectF {
                            X: cx,
                            Y: cy,
                            Width: cw,
                            Height: ch,
                        };
                        let tidx = zones.len();
                        zones.push(TrayZone {
                            rect: tile_r,
                            target: ZoneTarget::AppTile(app_i),
                        });
                        let is_hov = hovered == Some(tidx);
                        if is_hov {
                            hovered_tip = Some(app.tooltip.as_str());
                        }
                        fill_round_rect(
                            gfx,
                            cx,
                            cy,
                            cw,
                            ch,
                            14.0 * s,
                            if is_hov {
                                if is_dark { argb(78, 255, 255, 255) } else { argb(66, 255, 255, 255) }
                            } else {
                                argb(24, 255, 255, 255)
                            },
                        );
                        draw_round_rect(
                            gfx,
                            cx,
                            cy,
                            cw,
                            ch,
                            14.0 * s,
                            if is_hov { palette.accent } else { argb(66, 255, 255, 255) },
                            if is_hov { 1.3 * s } else { 0.8 * s },
                        );

                        let ix = cx + (cw - icon_sz) * 0.5;
                        let iy = cy + 8.0 * s;
                        draw_app_icon(gfx, app.icon.as_deref(), &app.name, ix, iy, icon_sz, None);

                        // Green dot for quiet background-only service vs cyan dot if also open
                        let dot_col = if app.has_visible_window {
                            argb(235, 110, 200, 255)
                        } else {
                            argb(245, 74, 222, 128)
                        };
                        fill_round_rect(
                            gfx,
                            ix + icon_sz - 5.0 * s,
                            iy + icon_sz - 5.0 * s,
                            7.0 * s,
                            7.0 * s,
                            3.5 * s,
                            dot_col,
                        );

                        draw_text(
                            gfx,
                            &app.name,
                            &lbl_font,
                            RectF {
                                X: cx + 2.0 * s,
                                Y: iy + icon_sz + 4.0 * s,
                                Width: cw - 4.0 * s,
                                Height: 18.0 * s,
                            },
                            palette.text_primary,
                        );
                    }
                }

                // Footer strip: hovered tooltip or summary count
                let foot_y = pad + pill_h - 36.0 * s;
                fill_round_rect(
                    gfx,
                    x0,
                    foot_y,
                    inner_w,
                    24.0 * s,
                    12.0 * s,
                    argb(28, 0, 0, 0),
                );
                let ff = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    9.8 * s,
                    false,
                    STRING_ALIGNMENT_CENTER,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );
                let status_line = match hovered_tip {
                    Some(tip) => tip.to_string(),
                    None => format!(
                        "{} background apps active • Click to open or right-click",
                        apps.len()
                    ),
                };
                draw_text(
                    gfx,
                    &status_line,
                    &ff,
                    RectF {
                        X: x0 + 8.0 * s,
                        Y: foot_y,
                        Width: inner_w - 16.0 * s,
                        Height: 24.0 * s,
                    },
                    palette.text_secondary,
                );
            },
        );

        self.zones = zones;
        self.present_animated();
    }

    pub fn render_preview_bmp(
        &mut self,
        sample_apps: Vec<BackgroundTrayApp>,
        cfg: &AppConfig,
        path: &str,
    ) {
        self.apps = sample_apps;
        self.cfg_cache = cfg.clone();
        self.scale = 1.25;
        self.recompute_bounds(cfg);
        self.hovered = if self.apps.is_empty() { None } else { Some(2) };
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

    pub fn handle_mouse_move(&mut self, px: i32, py: i32, cfg: &AppConfig) {
        let hit = self.hit_test(px, py);
        if hit != self.hovered {
            self.hovered = hit;
            self.redraw(cfg);
        }
    }

    pub fn handle_scroll(&mut self, delta: i16, cfg: &AppConfig) {
        let (cols, total_rows, vis_rows, _, _) = self.grid_dims();
        let _ = cols;
        let max_scroll = total_rows.saturating_sub(vis_rows);
        if delta < 0 && self.scroll_row < max_scroll {
            self.scroll_row += 1;
            self.redraw(cfg);
        } else if delta > 0 && self.scroll_row > 0 {
            self.scroll_row -= 1;
            self.redraw(cfg);
        }
    }

    pub fn handle_click(&mut self, px: i32, py: i32) -> TrayPopupAction {
        let Some(idx) = self.hit_test(px, py) else {
            return TrayPopupAction::None;
        };
        match self.zones[idx].target {
            ZoneTarget::AppTile(app_idx) => {
                if let Some(app) = self.apps.get(app_idx) {
                    if app.pids.contains(&std::process::id()) {
                        self.hide();
                        return TrayPopupAction::OpenStudio;
                    }
                    let _ = activate_background_tray_app(app);
                    self.hide();
                    return TrayPopupAction::ActivateApp(app_idx);
                }
                TrayPopupAction::None
            }
            ZoneTarget::NativeOverflow => {
                self.hide();
                TrayPopupAction::OpenNativeOverflow
            }
            ZoneTarget::TraySettings => {
                self.hide();
                TrayPopupAction::OpenTraySettings
            }
        }
    }

    pub fn handle_right_click(&mut self, px: i32, py: i32) -> TrayPopupAction {
        let Some(idx) = self.hit_test(px, py) else {
            return TrayPopupAction::None;
        };
        let ZoneTarget::AppTile(app_idx) = self.zones[idx].target else {
            return TrayPopupAction::None;
        };
        let Some(app) = self.apps.get(app_idx).cloned() else {
            return TrayPopupAction::None;
        };
        unsafe {
            let hmenu = CreatePopupMenu();
            let open_lbl = to_wide(&format!("Open {}", app.name));
            let loc_lbl = to_wide("Open File Location");
            let close_lbl = to_wide("Close Background Window");
            let ref_lbl = to_wide("Refresh List");
            AppendMenuW(hmenu, MF_STRING, 1, open_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 2, loc_lbl.as_ptr());
            if !app.pids.contains(&std::process::id()) {
                AppendMenuW(hmenu, MF_STRING, 3, close_lbl.as_ptr());
            }
            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(hmenu, MF_STRING, 4, ref_lbl.as_ptr());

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
                1 => {
                    if app.pids.contains(&std::process::id()) {
                        self.hide();
                        return TrayPopupAction::OpenStudio;
                    }
                    let _ = activate_background_tray_app(&app);
                    self.hide();
                }
                2 => {
                    if let Some(dir) = std::path::Path::new(&app.exe_path).parent() {
                        launch_app(&dir.to_string_lossy(), false);
                    }
                    self.hide();
                }
                3 => {
                    close_background_tray_app(&app);
                    self.hide();
                }
                4 => {
                    return TrayPopupAction::RefreshApps;
                }
                _ => {}
            }
        }
        TrayPopupAction::None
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
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut BackgroundTrayPopup;
        if !ptr.is_null() {
            let notify = (*ptr).notify_hwnd;
            (*ptr).hide();
            PostMessageW(notify, WM_APP_BG_TRAY_CLOSED, 0, 0);
        }
        return 0;
    }
    if msg == 0x0081 {
        let cs = &*(lparam as *const crate::drawer::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return TRUE as LRESULT;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut BackgroundTrayPopup;
    if !ptr.is_null() {
        let bt = &*ptr;
        let notify = bt.notify_hwnd;
        if msg == WM_SETCURSOR {
            let cur = if bt.hovered.is_some() { IDC_HAND } else { IDC_ARROW };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            return TRUE as LRESULT;
        }
        match msg {
            WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL | WM_TIMER => {
                PostMessageW(notify, BG_TRAY_FWD_BASE + (msg & 0x3FF), wparam, lparam);
                return 0;
            }
            WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
                (*ptr).hide();
                PostMessageW(notify, WM_APP_BG_TRAY_CLOSED, 0, 0);
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
