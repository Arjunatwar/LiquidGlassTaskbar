use crate::apps::{launch_app, normalize_app_id, IconBitmap, IconCache, InstalledApp};
use crate::config::{AppConfig, GlassBlurMode, GlassMaterial, GlassQuality, PinnedApp, TaskbarStyle};
use crate::glass::{
    argb, draw_app_icon, draw_round_rect, draw_search_icon, draw_text, fill_round_rect,
    GlassAppearance, GpFontGuard, LayeredSurface,
};
use crate::win32::*;
use std::ffi::c_void;
use std::sync::Arc;

pub const WM_APP_DRAWER_PIN_CHANGED: u32 = WM_APP + 20;
pub const DRAWER_FWD_BASE: u32 = WM_APP + 0x1000;
const TIMER_DRAWER_ANIM: usize = 2;

const COLS: usize = 6;

pub enum DrawerMouseEvent {
    None,
    DragMove { label: String, sx: i32, sy: i32 },
    DragEnd { app: PinnedApp, sx: i32, sy: i32 },
    DragCancel,
}

pub struct AppDrawer {
    pub backdrop_hwnd: HWND,
    pub surface_hwnd: HWND,
    surface: LayeredSurface,
    visible: bool,
    all_apps: Vec<InstalledApp>,
    filtered: Vec<usize>,
    query: String,
    scroll_row: usize,
    hovered_idx: Option<usize>,
    drag_item: Option<(usize, f32, f32, bool)>,
    scale: f32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    pad: f32,
    open_anim: f32,
    anim_running: bool,
    hi_res_held: bool,
    last_anim_secs: f64,
    material: GlassMaterial,
    quality: GlassQuality,
    blur_mode: GlassBlurMode,
    see_through: f32,
    rim_glow: f32,
    style: TaskbarStyle,
    notify_hwnd: HWND,
    pinned_ids: Vec<String>,
}

impl Drop for AppDrawer {
    fn drop(&mut self) {
        if self.anim_running && !self.surface_hwnd.is_null() {
            unsafe { KillTimer(self.surface_hwnd, TIMER_DRAWER_ANIM) };
            self.anim_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
    }
}

impl AppDrawer {
    pub fn new(hinstance: HINSTANCE, notify_hwnd: HWND) -> Box<Self> {
        let mut drawer = Box::new(Self {
            backdrop_hwnd: std::ptr::null_mut(),
            surface_hwnd: std::ptr::null_mut(),
            surface: LayeredSurface::new(),
            visible: false,
            all_apps: Vec::new(),
            filtered: Vec::new(),
            query: String::new(),
            scroll_row: 0,
            hovered_idx: None,
            drag_item: None,
            scale: 1.0,
            win_x: 0,
            win_y: 0,
            win_w: 640,
            win_h: 480,
            pad: 16.0,
            open_anim: 1.0,
            anim_running: false,
            hi_res_held: false,
            last_anim_secs: 0.0,
            material: GlassMaterial::Crystal,
            quality: GlassQuality::High,
            blur_mode: GlassBlurMode::Acrylic,
            see_through: 0.80,
            rim_glow: 0.88,
            style: TaskbarStyle::Android,
            notify_hwnd,
            pinned_ids: Vec::new(),
        });

        unsafe {
            let bd_cls = to_wide("LGDrawerBackdrop");
            let sf_cls = to_wide("LGDrawerSurface");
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

            let ptr = &mut *drawer as *mut AppDrawer as *mut c_void;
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

            drawer.backdrop_hwnd = bd;
            drawer.surface_hwnd = sf;
        }
        drawer
    }

    pub fn set_catalog(&mut self, apps: Vec<InstalledApp>) {
        self.all_apps = apps;
        self.apply_filter();
    }

    pub fn sync_pinned_ids(&mut self, cfg: &AppConfig, icons: &mut IconCache) {
        self.pinned_ids = cfg.pinned_apps.iter().map(|p| p.id.clone()).collect();
        if self.visible {
            self.redraw(icons);
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        if self.anim_running {
            unsafe { KillTimer(self.surface_hwnd, TIMER_DRAWER_ANIM) };
            self.anim_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
        unsafe {
            ShowWindow(self.surface_hwnd, SW_HIDE);
            ShowWindow(self.backdrop_hwnd, SW_HIDE);
        }
    }

    pub fn toggle(
        &mut self,
        mon_rect: RECT,
        dock_top_y: i32,
        cfg: &AppConfig,
        icons: &mut IconCache,
    ) {
        if self.visible {
            self.hide();
            return;
        }
        self.material = cfg.material;
        self.quality = cfg.glass_quality;
        self.blur_mode = cfg.glass_blur_mode;
        self.see_through = cfg.glass_see_through;
        self.rim_glow = cfg.glass_rim_glow;
        self.style = cfg.style;
        self.pinned_ids = cfg.pinned_apps.iter().map(|p| p.id.clone()).collect();
        self.query.clear();
        self.scroll_row = 0;
        self.hovered_idx = None;
        self.apply_filter();

        self.scale = window_dpi_scale(self.surface_hwnd);
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let pill_w = (680.0 * s).min((mon_rect.right - mon_rect.left) as f32 - 48.0 * s);
        let pill_h = (470.0 * s).min((dock_top_y - mon_rect.top) as f32 - 28.0 * s);
        self.win_w = (pill_w + self.pad * 2.0).round() as i32;
        self.win_h = (pill_h + self.pad * 2.0).round() as i32;
        self.win_x = mon_rect.left + ((mon_rect.right - mon_rect.left) - self.win_w) / 2;
        self.win_y = (dock_top_y - self.win_h + (self.pad * 0.4) as i32).max(mon_rect.top + 8);

        self.sync_backdrop(pill_w.round() as i32, pill_h.round() as i32);
        self.open_anim = 0.0;
        self.visible = true;
        self.redraw(icons);

        unsafe {
            SetWindowPos(
                self.backdrop_hwnd,
                HWND_TOPMOST,
                self.win_x + self.pad as i32 + 3,
                self.win_y + self.pad as i32 + 3,
                pill_w.round() as i32 - 6,
                pill_h.round() as i32 - 6,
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
        if !self.anim_running {
            self.anim_running = true;
            self.last_anim_secs = qpc_now_secs();
            if !self.hi_res_held {
                acquire_high_res_timer();
                self.hi_res_held = true;
            }
            unsafe { SetTimer(self.surface_hwnd, TIMER_DRAWER_ANIM, 8, std::ptr::null()) };
        }
    }

    pub fn handle_anim_tick(&mut self) {
        if !self.visible {
            if self.anim_running {
                unsafe { KillTimer(self.surface_hwnd, TIMER_DRAWER_ANIM) };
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
        self.open_anim = (self.open_anim + dt / 0.17).min(1.0);
        self.present_animated();
        if self.open_anim >= 1.0 {
            self.open_anim = 1.0;
            self.present_animated();
            if self.anim_running {
                unsafe { KillTimer(self.surface_hwnd, TIMER_DRAWER_ANIM) };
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
        let dy = ((1.0 - ease) * 20.0 * self.scale).round() as i32;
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
        self.surface.present_to_layered_window_alpha(
            self.surface_hwnd,
            self.win_x,
            self.win_y + dy,
            alpha,
        );
    }

    pub fn render_preview_bmp(&mut self, cfg: &AppConfig, icons: &mut IconCache, path: &str) {
        self.material = cfg.material;
        self.quality = cfg.glass_quality;
        self.blur_mode = cfg.glass_blur_mode;
        self.see_through = cfg.glass_see_through;
        self.rim_glow = cfg.glass_rim_glow;
        self.style = cfg.style;
        self.pinned_ids = cfg.pinned_apps.iter().map(|p| p.id.clone()).collect();
        self.scale = 1.25;
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let pill_w = 680.0 * s;
        let pill_h = 470.0 * s;
        self.win_w = (pill_w + self.pad * 2.0).round() as i32;
        self.win_h = (pill_h + self.pad * 2.0).round() as i32;
        self.hovered_idx = Some(1);
        self.open_anim = 1.0;
        self.visible = true;
        self.redraw(icons);
        self.visible = false;
        self.surface.save_preview_bmp(path);
    }

    fn sync_backdrop(&self, pill_w: i32, pill_h: i32) {
        let bw = (pill_w - 6).max(10);
        let bh = (pill_h - 6).max(10);
        let radius = (23.5 * self.scale).round().max(4.0) as i32;
        let palette = self.material.glass_palette(self.see_through, self.rim_glow);
        sync_rounded_glass_backdrop(
            self.backdrop_hwnd,
            bw,
            bh,
            radius,
            self.blur_mode,
            palette.dwm_abgr,
        );
    }

    fn apply_filter(&mut self) {
        let q = self.query.trim().to_lowercase();
        self.filtered.clear();
        for (i, app) in self.all_apps.iter().enumerate() {
            if q.is_empty() || app.name.to_lowercase().contains(&q) {
                self.filtered.push(i);
            }
        }
        self.scroll_row = 0;
        self.hovered_idx = None;
    }

    fn grid_metrics(&self) -> (f32, f32, f32, f32, f32, f32, usize) {
        let s = self.scale;
        let pill_w = self.win_w as f32 - self.pad * 2.0;
        let pill_h = self.win_h as f32 - self.pad * 2.0;
        let gx = self.pad + 22.0 * s;
        let gy = self.pad + 68.0 * s;
        let gw = pill_w - 44.0 * s;
        let gh = pill_h - 88.0 * s;
        let cell_w = gw / COLS as f32;
        let cell_h = 92.0 * s;
        let visible_rows = (gh / cell_h).floor().max(1.0) as usize;
        (gx, gy, cell_w, cell_h, gw, gh, visible_rows)
    }

    pub fn redraw(&mut self, icons: &mut IconCache) {
        if !self.visible {
            return;
        }
        let s = self.scale;
        let pill_w = self.win_w as f32 - self.pad * 2.0;
        let pill_h = self.win_h as f32 - self.pad * 2.0;
        let pill_rect = RectF {
            X: self.pad,
            Y: self.pad,
            Width: pill_w,
            Height: pill_h,
        };
        let radius = 26.0 * s;
        let palette = self.material.glass_colors();

        let (gx, gy, cell_w, cell_h, _gw, _gh, visible_rows) = self.grid_metrics();
        let total_rows = (self.filtered.len() + COLS - 1) / COLS;
        let max_scroll = total_rows.saturating_sub(visible_rows);
        if self.scroll_row > max_scroll {
            self.scroll_row = max_scroll;
        }

        let start_idx = self.scroll_row * COLS;
        let end_idx = (start_idx + visible_rows * COLS).min(self.filtered.len());

        // Preload icons ONLY for visible items (lazy & ultra-low memory/CPU!)
        let mut visible_items: Vec<(usize, String, String, bool, Option<Arc<IconBitmap>>)> =
            Vec::with_capacity(end_idx.saturating_sub(start_idx));
        for fi in start_idx..end_idx {
            let app = &self.all_apps[self.filtered[fi]];
            let id = normalize_app_id(&app.target, app.is_aumid);
            let icon = icons.get_or_load(&id, &app.target, app.is_aumid, None);
            visible_items.push((
                fi,
                app.name.clone(),
                id,
                self.pinned_ids.iter().any(|p| p == &normalize_app_id(&app.target, app.is_aumid)),
                icon,
            ));
        }

        let query = self.query.clone();
        let hovered = self.hovered_idx;
        let title = match self.style {
            TaskbarStyle::Mac => "Launchpad",
            TaskbarStyle::Android => "App Drawer",
            _ => "All Apps",
        };
        let total_count = self.filtered.len();
        let scroll_row = self.scroll_row;
        let drag_active = match self.drag_item {
            Some((fi, _, _, true)) => self
                .filtered
                .get(fi)
                .and_then(|&ai| self.all_apps.get(ai))
                .map(|app| (fi, app.name.as_str())),
            _ => None,
        };

        self.surface.render_with_glass(
            self.win_w,
            self.win_h,
            pill_rect,
            radius,
            GlassAppearance {
                material: self.material,
                quality: self.quality,
                see_through: self.see_through,
                rim_glow: self.rim_glow,
            },
            self.style,
            s,
            None,
            |gfx| unsafe {
                // Header + Search pill
                let title_font = GpFontGuard::new(
                    "Segoe UI Variable Display",
                    16.0 * s,
                    true,
                    STRING_ALIGNMENT_NEAR,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );
                draw_text(
                    gfx,
                    title,
                    &title_font,
                    RectF {
                        X: self.pad + 24.0 * s,
                        Y: self.pad + 18.0 * s,
                        Width: 132.0 * s,
                        Height: 28.0 * s,
                    },
                    palette.text_primary,
                );

                // Search bar pill (aligned symmetrically between Title and Hint)
                let sx = self.pad + 152.0 * s;
                let sy = self.pad + 15.0 * s;
                let sw = (pill_w - 376.0 * s).max(160.0 * s);
                let sh = 34.0 * s;
                fill_round_rect(gfx, sx, sy, sw, sh, sh * 0.5, argb(46, 255, 255, 255));
                draw_round_rect(gfx, sx, sy, sw, sh, sh * 0.5, argb(120, 255, 255, 255), 1.0 * s);
                draw_search_icon(gfx, sx + 10.0 * s, sy + 7.0 * s, 20.0 * s);

                let search_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    13.0 * s,
                    false,
                    STRING_ALIGNMENT_NEAR,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );
                let (stext, scol) = if query.is_empty() {
                    ("Type to search apps...", argb(165, 235, 242, 255))
                } else {
                    (query.as_str(), palette.text_primary)
                };
                draw_text(
                    gfx,
                    stext,
                    &search_font,
                    RectF {
                        X: sx + 36.0 * s,
                        Y: sy,
                        Width: sw - 46.0 * s,
                        Height: sh,
                    },
                    scol,
                );

                // Inline right count/hint pill
                let hint_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    10.6 * s,
                    false,
                    STRING_ALIGNMENT_FAR,
                    STRING_ALIGNMENT_CENTER,
                    false,
                );
                draw_text(
                    gfx,
                    &format!("{} apps • Drag or Right-click to Pin", total_count),
                    &hint_font,
                    RectF {
                        X: self.pad + pill_w - 240.0 * s,
                        Y: sy,
                        Width: 216.0 * s,
                        Height: sh,
                    },
                    palette.text_secondary,
                );

                // App Grid
                let label_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    11.5 * s,
                    false,
                    STRING_ALIGNMENT_CENTER,
                    STRING_ALIGNMENT_NEAR,
                    true,
                );
                let icon_sz = 44.0 * s;

                for (local_i, (fi, name, _id, is_pinned, icon)) in visible_items.iter().enumerate()
                {
                    let row = local_i / COLS;
                    let col = local_i % COLS;
                    let cx = gx + col as f32 * cell_w;
                    let cy = gy + row as f32 * cell_h;

                    let is_drag_tile = drag_active.map_or(false, |(dfi, _)| dfi == *fi);
                    if hovered == Some(*fi) || is_drag_tile {
                        fill_round_rect(
                            gfx,
                            cx + 4.0 * s,
                            cy + 2.0 * s,
                            cell_w - 8.0 * s,
                            cell_h - 4.0 * s,
                            16.0 * s,
                            if is_drag_tile {
                                argb(88, 255, 255, 255)
                            } else {
                                argb(60, 255, 255, 255)
                            },
                        );
                        draw_round_rect(
                            gfx,
                            cx + 4.0 * s,
                            cy + 2.0 * s,
                            cell_w - 8.0 * s,
                            cell_h - 4.0 * s,
                            16.0 * s,
                            if is_drag_tile {
                                palette.accent
                            } else {
                                argb(130, 255, 255, 255)
                            },
                            if is_drag_tile { 1.6 * s } else { 1.0 * s },
                        );
                    }

                    let ix = cx + (cell_w - icon_sz) * 0.5;
                    let iy = cy + 10.0 * s;
                    draw_app_icon(gfx, icon.as_deref(), name, ix, iy, icon_sz, None);

                    if *is_pinned {
                        fill_round_rect(
                            gfx,
                            ix + icon_sz - 6.0 * s,
                            iy - 2.0 * s,
                            8.0 * s,
                            8.0 * s,
                            4.0 * s,
                            palette.accent,
                        );
                    }

                    draw_text(
                        gfx,
                        name,
                        &label_font,
                        RectF {
                            X: cx + 4.0 * s,
                            Y: iy + icon_sz + 6.0 * s,
                            Width: cell_w - 8.0 * s,
                            Height: 22.0 * s,
                        },
                        palette.text_primary,
                    );
                }

                // Scrollbar pill if scrollable
                if total_rows > visible_rows {
                    let track_x = self.pad + pill_w - 11.0 * s;
                    let track_y = gy;
                    let track_h = visible_rows as f32 * cell_h - 8.0 * s;
                    fill_round_rect(
                        gfx,
                        track_x,
                        track_y,
                        4.0 * s,
                        track_h,
                        2.0 * s,
                        argb(40, 255, 255, 255),
                    );
                    let thumb_h = (track_h * (visible_rows as f32 / total_rows as f32)).max(26.0 * s);
                    let frac = scroll_row as f32 / max_scroll.max(1) as f32;
                    let thumb_y = track_y + (track_h - thumb_h) * frac;
                    fill_round_rect(
                        gfx,
                        track_x,
                        thumb_y,
                        4.0 * s,
                        thumb_h,
                        2.0 * s,
                        argb(180, 255, 255, 255),
                    );
                }

                if let Some((_, drag_name)) = drag_active {
                    let bw = (pill_w - 48.0 * s).min(360.0 * s);
                    let bh = 28.0 * s;
                    let bx = self.pad + (pill_w - bw) * 0.5;
                    let by = self.pad + pill_h - bh - 10.0 * s;
                    fill_round_rect(gfx, bx, by, bw, bh, bh * 0.5, argb(226, 20, 26, 40));
                    draw_round_rect(gfx, bx, by, bw, bh, bh * 0.5, palette.accent, 1.3 * s);
                    let df = GpFontGuard::new(
                        "Segoe UI Variable Text",
                        11.0 * s,
                        true,
                        STRING_ALIGNMENT_CENTER,
                        STRING_ALIGNMENT_CENTER,
                        true,
                    );
                    draw_text(
                        gfx,
                        &format!("Drag down onto Dock to Pin • {}", drag_name),
                        &df,
                        RectF {
                            X: bx + 8.0 * s,
                            Y: by,
                            Width: bw - 16.0 * s,
                            Height: bh,
                        },
                        argb(255, 255, 255, 255),
                    );
                }
            },
        );

        self.present_animated();
    }

    fn hit_test_item(&self, px: i32, py: i32) -> Option<usize> {
        let (gx, gy, cell_w, cell_h, gw, gh, visible_rows) = self.grid_metrics();
        let fx = px as f32;
        let fy = py as f32;
        if fx < gx || fx > gx + gw || fy < gy || fy > gy + gh {
            return None;
        }
        let col = ((fx - gx) / cell_w).floor() as usize;
        let row = ((fy - gy) / cell_h).floor() as usize;
        if col >= COLS || row >= visible_rows {
            return None;
        }
        let fi = (self.scroll_row + row) * COLS + col;
        if fi < self.filtered.len() {
            Some(fi)
        } else {
            None
        }
    }

    pub fn handle_mouse_down(&mut self, px: i32, py: i32) {
        self.drag_item = self.hit_test_item(px, py).map(|fi| (fi, px as f32, py as f32, false));
    }

    pub fn handle_mouse_move(&mut self, px: i32, py: i32, icons: &mut IconCache) -> DrawerMouseEvent {
        if let Some((fi, sx, sy, mut active)) = self.drag_item {
            if !active && (px as f32 - sx).hypot(py as f32 - sy) > 7.0 * self.scale {
                active = true;
                if let Some(ref mut slot) = self.drag_item {
                    slot.3 = true;
                }
                unsafe { SetCapture(self.surface_hwnd) };
                self.redraw(icons);
            }
            if active {
                let mut pt = POINT { x: px, y: py };
                unsafe { ClientToScreen(self.surface_hwnd, &mut pt) };
                let label = self
                    .filtered
                    .get(fi)
                    .and_then(|&ai| self.all_apps.get(ai))
                    .map(|a| format!("Pin: {}", a.name))
                    .unwrap_or_else(|| "Pin to Dock".to_string());
                return DrawerMouseEvent::DragMove {
                    label,
                    sx: pt.x,
                    sy: pt.y,
                };
            }
        }
        let hit = self.hit_test_item(px, py);
        if hit != self.hovered_idx {
            self.hovered_idx = hit;
            self.redraw(icons);
        }
        DrawerMouseEvent::None
    }

    pub fn handle_mouse_up(&mut self, px: i32, py: i32, icons: &mut IconCache) -> DrawerMouseEvent {
        if let Some((fi, _, _, active)) = self.drag_item.take() {
            if active {
                unsafe { ReleaseCapture() };
                self.redraw(icons);
                let mut pt = POINT { x: px, y: py };
                unsafe { ClientToScreen(self.surface_hwnd, &mut pt) };
                if let Some(&ai) = self.filtered.get(fi) {
                    if let Some(app) = self.all_apps.get(ai) {
                        return DrawerMouseEvent::DragEnd {
                            app: PinnedApp {
                                id: normalize_app_id(&app.target, app.is_aumid),
                                name: app.name.clone(),
                                target: app.target.clone(),
                                is_aumid: app.is_aumid,
                            },
                            sx: pt.x,
                            sy: pt.y,
                        };
                    }
                }
                return DrawerMouseEvent::DragCancel;
            }
        }
        self.handle_click(px, py);
        DrawerMouseEvent::None
    }

    pub fn handle_capture_changed(&mut self, icons: &mut IconCache) -> DrawerMouseEvent {
        if self.drag_item.take().is_some() {
            self.redraw(icons);
            DrawerMouseEvent::DragCancel
        } else {
            DrawerMouseEvent::None
        }
    }

    pub fn handle_click(&mut self, px: i32, py: i32) {
        if let Some(fi) = self.hit_test_item(px, py) {
            let app = &self.all_apps[self.filtered[fi]];
            let target = app.target.clone();
            let is_aumid = app.is_aumid;
            self.hide();
            launch_app(&target, is_aumid);
        }
    }

    pub fn handle_right_click(&mut self, px: i32, py: i32, cfg: &mut AppConfig, icons: &mut IconCache) {
        let Some(fi) = self.hit_test_item(px, py) else {
            return;
        };
        let app = self.all_apps[self.filtered[fi]].clone();
        let id = normalize_app_id(&app.target, app.is_aumid);
        let is_pinned = cfg.pinned_apps.iter().any(|p| p.id == id);

        unsafe {
            let hmenu = CreatePopupMenu();
            let open_lbl = to_wide("Open App");
            let pin_lbl = to_wide(if is_pinned {
                "Unpin from Dock"
            } else {
                "Pin to Dock"
            });
            AppendMenuW(hmenu, MF_STRING, 1, open_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 2, pin_lbl.as_ptr());

            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                self.surface_hwnd,
                std::ptr::null(),
            );
            DestroyMenu(hmenu);

            if cmd == 1 {
                self.hide();
                launch_app(&app.target, app.is_aumid);
            } else if cmd == 2 {
                if is_pinned {
                    cfg.pinned_apps.retain(|p| p.id != id);
                } else {
                    cfg.pinned_apps.push(PinnedApp {
                        id: id.clone(),
                        name: app.name,
                        target: app.target,
                        is_aumid: app.is_aumid,
                    });
                }
                cfg.save();
                self.pinned_ids = cfg.pinned_apps.iter().map(|p| p.id.clone()).collect();
                self.redraw(icons);
                PostMessageW(self.notify_hwnd, WM_APP_DRAWER_PIN_CHANGED, 0, 0);
            }
        }
    }

    pub fn handle_scroll(&mut self, delta: i16, icons: &mut IconCache) {
        let (_, _, _, _, _, _, visible_rows) = self.grid_metrics();
        let total_rows = (self.filtered.len() + COLS - 1) / COLS;
        let max_scroll = total_rows.saturating_sub(visible_rows);
        if delta < 0 && self.scroll_row < max_scroll {
            self.scroll_row += 1;
            self.redraw(icons);
        } else if delta > 0 && self.scroll_row > 0 {
            self.scroll_row -= 1;
            self.redraw(icons);
        }
    }

    pub fn handle_char(&mut self, ch: u16, icons: &mut IconCache) {
        match ch {
            0x08 => {
                if self.query.pop().is_some() {
                    self.apply_filter();
                    self.redraw(icons);
                }
            }
            0x1B => self.hide(),
            0x0D => {
                if let Some(&first_idx) = self.filtered.first() {
                    let app = &self.all_apps[first_idx];
                    let target = app.target.clone();
                    let is_aumid = app.is_aumid;
                    self.hide();
                    launch_app(&target, is_aumid);
                }
            }
            c if c >= 0x20 => {
                if let Some(ch_rust) = char::from_u32(c as u32) {
                    if !ch_rust.is_control() && self.query.len() < 40 {
                        self.query.push(ch_rust);
                        self.apply_filter();
                        self.redraw(icons);
                    }
                }
            }
            _ => {}
        }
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

// Stored in GWLP_USERDATA on drawer surface, forwarded to app controller via WM_APP
unsafe extern "system" fn surface_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ACTIVATE && (wparam & 0xFFFF) == 0 {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppDrawer;
        if !ptr.is_null() {
            (*ptr).drag_item = None;
            (*ptr).hide();
        }
        return 0;
    }
    if msg == 0x0081 {
        // WM_NCCREATE
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return TRUE as LRESULT;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppDrawer;
    if !ptr.is_null() {
        let drawer = &*ptr;
        let notify = drawer.notify_hwnd;
        if msg == WM_SETCURSOR {
            let cur = if drawer.hovered_idx.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            return TRUE as LRESULT;
        }
        match msg {
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL
            | WM_CHAR | WM_KEYDOWN | WM_TIMER | WM_CAPTURECHANGED => {
                PostMessageW(
                    notify,
                    DRAWER_FWD_BASE + (msg & 0x3FF),
                    wparam,
                    lparam,
                );
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[allow(non_snake_case)]
#[repr(C)]
pub struct CREATESTRUCTW {
    pub lpCreateParams: *mut c_void,
    pub hInstance: HINSTANCE,
    pub hMenu: HMENU,
    pub hwndParent: HWND,
    pub cy: i32,
    pub cx: i32,
    pub y: i32,
    pub x: i32,
    pub style: i32,
    pub lpszName: *const u16,
    pub lpszClass: *const u16,
    pub dwExStyle: u32,
}
