use crate::apps::{
    capture_window_snapshot_bitmap, DockAppEntry, IconBitmap, LiveWindow,
};
use crate::config::{AppConfig, GlassMaterial, TaskbarStyle};
use crate::glass::{
    argb, draw_app_icon, draw_glyph_close_x, draw_round_rect, draw_text, fill_round_rect,
    GlassAppearance, GpFontGuard, LayeredSurface,
};
use crate::win32::*;
use std::ffi::c_void;
use std::sync::Arc;

pub const PREVIEW_FWD_BASE: u32 = WM_APP + 0x6000;
pub const TIMER_PREVIEW_ANIM: usize = 6;
pub const TIMER_PREVIEW_TRACK: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewAction {
    None,
    ActivateMaximize(HWND),
    CloseWindow(HWND),
}

struct PreviewCard {
    hwnd: HWND,
    title: String,
    is_minimized: bool,
    is_foreground: bool,
    thumb: HTHUMBNAIL,
    src_w: i32,
    src_h: i32,
    fallback_bmp: Option<IconBitmap>,
    card_rect: RectF,
    thumb_well_rect: RectF,
    thumb_dst_rect: RECT,
    close_rect: RectF,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ZoneKind {
    Card(usize),
    Close(usize),
}

struct PZone {
    rect: RectF,
    kind: ZoneKind,
}

pub struct WindowPreviewStrip {
    pub backdrop_hwnd: HWND,
    pub surface_hwnd: HWND,
    pub thumb_hwnd: HWND,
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
    app_id: String,
    app_name: String,
    app_icon: Option<Arc<IconBitmap>>,
    cards: Vec<PreviewCard>,
    zones: Vec<PZone>,
    hovered: Option<usize>,
    open_anim: f32,
    anim_running: bool,
    hi_res_held: bool,
    last_anim_secs: f64,
    leave_started_ms: u64,
    cfg_cache: AppConfig,
}

impl Drop for WindowPreviewStrip {
    fn drop(&mut self) {
        self.unregister_all_thumbs();
        self.stop_anim();
        self.stop_track();
    }
}

impl WindowPreviewStrip {
    pub fn new(hinstance: HINSTANCE, notify_hwnd: HWND) -> Box<Self> {
        let mut p = Box::new(Self {
            backdrop_hwnd: std::ptr::null_mut(),
            surface_hwnd: std::ptr::null_mut(),
            thumb_hwnd: std::ptr::null_mut(),
            notify_hwnd,
            surface: LayeredSurface::new(),
            visible: false,
            scale: 1.0,
            mon_rect: RECT::default(),
            anchor_x: 0,
            dock_top_y: 0,
            win_x: 0,
            win_y: 0,
            win_w: 280,
            win_h: 200,
            pad: 16.0,
            app_id: String::new(),
            app_name: String::new(),
            app_icon: None,
            cards: Vec::new(),
            zones: Vec::new(),
            hovered: None,
            open_anim: 1.0,
            anim_running: false,
            hi_res_held: false,
            last_anim_secs: 0.0,
            leave_started_ms: 0,
            cfg_cache: AppConfig::default(),
        });

        unsafe {
            let bd_cls = to_wide("LGPreviewBackdrop");
            let sf_cls = to_wide("LGPreviewSurface");
            let th_cls = to_wide("LGPreviewThumb");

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
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_HAND),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: sf_cls.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc_sf);

            let wc_th = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(thumb_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: th_cls.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc_th);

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

            let ptr = &mut *p as *mut WindowPreviewStrip as *mut c_void;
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

            let th = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                th_cls.as_ptr(),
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
            dwm_set_attr_u32(th, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
            dwm_set_attr_u32(th, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED);

            p.backdrop_hwnd = bd;
            p.surface_hwnd = sf;
            p.thumb_hwnd = th;
        }
        p
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn current_app_id(&self) -> Option<&str> {
        if self.visible && !self.app_id.is_empty() {
            Some(&self.app_id)
        } else {
            None
        }
    }

    fn unregister_all_thumbs(&mut self) {
        for card in &mut self.cards {
            if card.thumb != 0 {
                dwm_unregister_thumbnail(card.thumb);
                card.thumb = 0;
            }
        }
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
                SetTimer(self.surface_hwnd, TIMER_PREVIEW_ANIM, 8, std::ptr::null());
            }
        }
    }

    fn stop_anim(&mut self) {
        if self.anim_running && !self.surface_hwnd.is_null() {
            unsafe { KillTimer(self.surface_hwnd, TIMER_PREVIEW_ANIM) };
            self.anim_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
    }

    fn start_track(&mut self) {
        if !self.surface_hwnd.is_null() {
            unsafe {
                SetTimer(self.surface_hwnd, TIMER_PREVIEW_TRACK, 55, std::ptr::null());
            }
        }
    }

    fn stop_track(&mut self) {
        if !self.surface_hwnd.is_null() {
            unsafe { KillTimer(self.surface_hwnd, TIMER_PREVIEW_TRACK) };
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.hovered = None;
        self.leave_started_ms = 0;
        self.stop_anim();
        self.stop_track();
        self.unregister_all_thumbs();
        self.cards.clear();
        self.app_id.clear();
        unsafe {
            ShowWindow(self.thumb_hwnd, SW_HIDE);
            ShowWindow(self.surface_hwnd, SW_HIDE);
            ShowWindow(self.backdrop_hwnd, SW_HIDE);
        }
    }

    pub fn refresh_with_cfg(&mut self, cfg: &AppConfig) {
        if !self.visible {
            return;
        }
        self.cfg_cache = cfg.clone();
        self.redraw(cfg);
    }

    pub fn show_for_entry(
        &mut self,
        entry: &DockAppEntry,
        anchor_x: i32,
        dock_top_y: i32,
        mon_rect: RECT,
        cfg: &AppConfig,
    ) {
        if entry.windows.is_empty() {
            self.hide();
            return;
        }
        let max_cards = entry.windows.len().min(8);
        let hwnds_new: Vec<HWND> = entry.windows[..max_cards].iter().map(|w| w.hwnd).collect();
        let hwnds_old: Vec<HWND> = self.cards.iter().map(|c| c.hwnd).collect();

        if self.visible && self.app_id == entry.id && hwnds_new == hwnds_old {
            // Update titles/foreground state only if anything changed, reset grace timer
            self.leave_started_ms = 0;
            let mut changed = false;
            for (c, w) in self.cards.iter_mut().zip(entry.windows[..max_cards].iter()) {
                if c.title != w.title || c.is_minimized != w.is_minimized || c.is_foreground != w.is_foreground {
                    c.title = w.title.clone();
                    c.is_minimized = w.is_minimized;
                    c.is_foreground = w.is_foreground;
                    changed = true;
                }
            }
            if changed {
                self.redraw(cfg);
            }
            return;
        }

        let was_visible = self.visible;
        self.unregister_all_thumbs();
        self.cards.clear();
        self.hovered = None;
        self.leave_started_ms = 0;
        self.cfg_cache = cfg.clone();
        self.mon_rect = mon_rect;
        self.anchor_x = anchor_x;
        self.dock_top_y = dock_top_y;
        self.scale = window_dpi_scale(self.surface_hwnd);
        self.app_id = entry.id.clone();
        self.app_name = entry.name.clone();
        self.app_icon = entry.icon.clone();

        for w in entry.windows.iter().take(max_cards) {
            let mut thumb = 0;
            let mut src_w = 16;
            let mut src_h = 10;
            let mut fallback = None;

            if let Some(th) = dwm_register_thumbnail(self.thumb_hwnd, w.hwnd) {
                if let Some(sz) = dwm_query_thumbnail_size(th) {
                    thumb = th;
                    src_w = sz.cx;
                    src_h = sz.cy;
                } else {
                    dwm_unregister_thumbnail(th);
                }
            }
            if thumb == 0 && !w.is_minimized {
                fallback = unsafe { capture_window_snapshot_bitmap(w.hwnd) };
                if let Some(ref b) = fallback {
                    src_w = b.width as i32;
                    src_h = b.height as i32;
                }
            }
            self.cards.push(PreviewCard {
                hwnd: w.hwnd,
                title: w.title.clone(),
                is_minimized: w.is_minimized,
                is_foreground: w.is_foreground,
                thumb,
                src_w,
                src_h,
                fallback_bmp: fallback,
                card_rect: RectF::default(),
                thumb_well_rect: RectF::default(),
                thumb_dst_rect: RECT::default(),
                close_rect: RectF::default(),
            });
        }

        self.layout_cards();
        self.sync_backdrop_region(cfg);
        self.visible = true;
        if !was_visible {
            self.open_anim = 0.0;
        } else {
            self.open_anim = 1.0;
        }
        self.redraw(cfg);
        self.present_all();
        self.start_track();
        if self.open_anim < 1.0 {
            self.start_anim();
        }
    }

    fn layout_cards(&mut self) {
        let s = self.scale;
        self.pad = (16.0 * s).round();
        let n = self.cards.len().max(1);
        let cols = if n <= 4 { n } else { 4 };
        let rows = (n + cols - 1) / cols;
        let mon_w = (self.mon_rect.right - self.mon_rect.left).max(640) as f32;
        let inner_pad = 12.0 * s;
        let gap = 10.0 * s;

        let max_pill_w = (mon_w - 32.0 * s).min(960.0 * s);
        let max_card_w = ((max_pill_w - inner_pad * 2.0 - (cols - 1) as f32 * gap) / cols as f32)
            .min(if n == 1 { 252.0 * s } else { 222.0 * s })
            .max(158.0 * s);
        let card_w = max_card_w;
        let card_h = if n == 1 { 174.0 * s } else { 158.0 * s };

        let pill_w = inner_pad * 2.0 + cols as f32 * card_w + (cols.saturating_sub(1)) as f32 * gap;
        let pill_h = inner_pad * 2.0 + rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap;

        self.win_w = (pill_w + self.pad * 2.0).round() as i32;
        self.win_h = (pill_h + self.pad * 2.0).round() as i32;
        self.win_x = (self.anchor_x - self.win_w / 2)
            .clamp(self.mon_rect.left + 8, self.mon_rect.right - self.win_w - 8);
        self.win_y = (self.dock_top_y - self.win_h + (self.pad * 0.45) as i32)
            .max(self.mon_rect.top + 8);

        for (i, card) in self.cards.iter_mut().enumerate() {
            let row = i / cols;
            let col = i % cols;
            let row_items = if row == rows - 1 && n % cols != 0 {
                n % cols
            } else {
                cols
            };
            let row_w =
                row_items as f32 * card_w + (row_items.saturating_sub(1)) as f32 * gap;
            let row_x0 = self.pad + (pill_w - row_w) * 0.5;
            let cx = row_x0 + col as f32 * (card_w + gap);
            let cy = self.pad + inner_pad + row as f32 * (card_h + gap);

            card.card_rect = RectF {
                X: cx,
                Y: cy,
                Width: card_w,
                Height: card_h,
            };
            card.close_rect = RectF {
                X: cx + card_w - 25.0 * s,
                Y: cy + 5.0 * s,
                Width: 20.0 * s,
                Height: 20.0 * s,
            };

            let well = RectF {
                X: cx + 7.0 * s,
                Y: cy + 29.0 * s,
                Width: card_w - 14.0 * s,
                Height: card_h - 36.0 * s,
            };
            card.thumb_well_rect = well;

            // Preserve source aspect ratio centered inside well
            let sw = card.src_w.max(1) as f32;
            let sh = card.src_h.max(1) as f32;
            let max_tw = (well.Width - 4.0 * s).max(20.0);
            let max_th = (well.Height - 4.0 * s).max(20.0);
            let scale_fit = (max_tw / sw).min(max_th / sh);
            let dw = (sw * scale_fit).round().max(16.0);
            let dh = (sh * scale_fit).round().max(16.0);
            let dx = (well.X + (well.Width - dw) * 0.5).round() as i32;
            let dy = (well.Y + (well.Height - dh) * 0.5).round() as i32;
            card.thumb_dst_rect = RECT {
                left: dx,
                top: dy,
                right: dx + dw as i32,
                bottom: dy + dh as i32,
            };
        }
    }

    fn sync_backdrop_region(&self, cfg: &AppConfig) {
        let pw = (self.win_w as f32 - self.pad * 2.0).round() as i32;
        let ph = (self.win_h as f32 - self.pad * 2.0).round() as i32;
        let bw = (pw - 8).max(10);
        let bh = (ph - 8).max(10);
        let r = (18.5 * self.scale).round().max(4.0) as i32;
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

    pub fn handle_anim_tick(&mut self, _cfg: &AppConfig) {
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
        self.present_all();
        if self.open_anim >= 1.0 {
            self.open_anim = 1.0;
            self.present_all();
            self.stop_anim();
        }
    }

    pub fn poll_hover_cursor(&mut self, dock_hover_app_id: Option<&str>) {
        if !self.visible {
            self.stop_track();
            return;
        }
        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt) };
        let inside_popup = pt.x >= self.win_x - 6
            && pt.x <= self.win_x + self.win_w + 6
            && pt.y >= self.win_y - 6
            && pt.y <= self.dock_top_y + 18;
        let still_on_dock = dock_hover_app_id == Some(self.app_id.as_str());
        if inside_popup || still_on_dock {
            self.leave_started_ms = 0;
        } else {
            let now = unsafe { GetTickCount64() };
            if self.leave_started_ms == 0 {
                self.leave_started_ms = now;
            } else if now.saturating_sub(self.leave_started_ms) >= 170 {
                self.hide();
            }
        }
    }

    fn present_all(&mut self) {
        if !self.visible {
            return;
        }
        let t = self.open_anim.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let dy = ((1.0 - ease) * 14.0 * self.scale).round() as i32;
        let alpha = (ease * 255.0).round().clamp(16.0, 255.0) as u8;

        let show_backdrop = t >= 0.999 && dy == 0;
        let pw = (self.win_w as f32 - self.pad * 2.0).round() as i32;
        let ph = (self.win_h as f32 - self.pad * 2.0).round() as i32;
        let bx = self.win_x + self.pad as i32 + 4;
        let by = self.win_y + dy + self.pad as i32 + 4;
        let bw = (pw - 8).max(10);
        let bh = (ph - 8).max(10);

        // 1. Update live DWM thumbnails + region on thumb_hwnd
        let mut has_any_thumb = false;
        unsafe {
            let mut combined: HRGN = std::ptr::null_mut();
            let rad_px = (12.0 * self.scale).round().max(4.0) as i32;
            for card in &self.cards {
                if card.thumb != 0 {
                    has_any_thumb = true;
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION
                            | DWM_TNP_OPACITY
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_SOURCECLIENTAREAONLY,
                        rcDestination: card.thumb_dst_rect,
                        rcSource: RECT::default(),
                        opacity: alpha,
                        fVisible: TRUE,
                        fSourceClientAreaOnly: FALSE,
                    };
                    let _ = dwm_update_thumbnail(card.thumb, &props);
                    let rgn = CreateRoundRectRgn(
                        card.thumb_dst_rect.left,
                        card.thumb_dst_rect.top,
                        card.thumb_dst_rect.right,
                        card.thumb_dst_rect.bottom,
                        rad_px,
                        rad_px,
                    );
                    if !rgn.is_null() {
                        if combined.is_null() {
                            combined = rgn;
                        } else {
                            CombineRgn(combined, combined, rgn, RGN_OR);
                            DeleteObject(rgn as HGDIOBJ);
                        }
                    }
                }
            }

            if has_any_thumb && !combined.is_null() && alpha > 24 {
                SetWindowRgn(self.thumb_hwnd, combined, TRUE);
                let tflags = SWP_NOACTIVATE
                    | if IsWindowVisible(self.thumb_hwnd) == 0 {
                        SWP_SHOWWINDOW
                    } else {
                        0
                    };
                SetWindowPos(
                    self.thumb_hwnd,
                    HWND_TOPMOST,
                    self.win_x,
                    self.win_y + dy,
                    self.win_w,
                    self.win_h,
                    tflags,
                );
            } else {
                if !combined.is_null() {
                    DeleteObject(combined as HGDIOBJ);
                }
                if IsWindowVisible(self.thumb_hwnd) != 0 {
                    ShowWindow(self.thumb_hwnd, SW_HIDE);
                }
            }
        }

        // 2. Present glass card surface directly beneath thumb_hwnd (or at TOPMOST if no DWM thumbs)
        self.surface.present_to_layered_window_alpha(
            self.surface_hwnd,
            self.win_x,
            self.win_y + dy,
            alpha,
        );
        unsafe {
            let insert_after = if has_any_thumb && alpha > 24 {
                self.thumb_hwnd
            } else {
                HWND_TOPMOST
            };
            let sflags = SWP_NOACTIVATE
                | SWP_NOMOVE
                | SWP_NOSIZE
                | if IsWindowVisible(self.surface_hwnd) == 0 {
                    SWP_SHOWWINDOW
                } else {
                    0
                };
            SetWindowPos(self.surface_hwnd, insert_after, 0, 0, 0, 0, sflags);
        }

        // 3. Place optional DWM acrylic backdrop strictly behind surface_hwnd
        place_glass_backdrop_behind(
            self.backdrop_hwnd,
            self.surface_hwnd,
            bx,
            by,
            bw,
            bh,
            show_backdrop,
        );
    }

    pub fn redraw(&mut self, cfg: &AppConfig) {
        if !self.visible {
            return;
        }
        self.cfg_cache = cfg.clone();
        let s = self.scale;
        let palette = cfg.material.glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
        let pill_w = self.win_w as f32 - self.pad * 2.0;
        let pill_h = self.win_h as f32 - self.pad * 2.0;
        let pill_rect = RectF {
            X: self.pad,
            Y: self.pad,
            Width: pill_w,
            Height: pill_h,
        };
        let radius = 22.0 * s;
        let hovered = self.hovered;
        let cards = &self.cards;
        let app_name = &self.app_name;
        let app_icon = self.app_icon.as_deref();
        let is_dark_mat = cfg.material == GlassMaterial::Obsidian;
        let mut zones: Vec<PZone> = Vec::new();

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
                let title_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    10.6 * s,
                    true,
                    STRING_ALIGNMENT_NEAR,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );
                let hint_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    9.4 * s,
                    false,
                    STRING_ALIGNMENT_CENTER,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );

                for (i, card) in cards.iter().enumerate() {
                    let cr = card.card_rect;
                    let card_zidx = zones.len();
                    zones.push(PZone {
                        rect: cr,
                        kind: ZoneKind::Card(i),
                    });
                    let close_zidx = zones.len();
                    zones.push(PZone {
                        rect: card.close_rect,
                        kind: ZoneKind::Close(i),
                    });

                    let is_card_hov = hovered == Some(card_zidx) || hovered == Some(close_zidx);
                    let is_close_hov = hovered == Some(close_zidx);

                    let fill_col = if is_card_hov {
                        if is_dark_mat {
                            argb(82, 255, 255, 255)
                        } else {
                            argb(66, 255, 255, 255)
                        }
                    } else if card.is_foreground {
                        argb(46, 255, 255, 255)
                    } else {
                        argb(28, 255, 255, 255)
                    };
                    fill_round_rect(gfx, cr.X, cr.Y, cr.Width, cr.Height, 15.0 * s, fill_col);

                    let border_col = if is_card_hov {
                        palette.accent
                    } else if card.is_foreground {
                        argb(150, 255, 255, 255)
                    } else {
                        argb(82, 255, 255, 255)
                    };
                    draw_round_rect(
                        gfx,
                        cr.X,
                        cr.Y,
                        cr.Width,
                        cr.Height,
                        15.0 * s,
                        border_col,
                        if is_card_hov { 1.45 * s } else { 1.0 * s },
                    );

                    // Header: small icon + title + Close button
                    draw_app_icon(
                        gfx,
                        app_icon,
                        app_name,
                        cr.X + 8.0 * s,
                        cr.Y + 6.5 * s,
                        16.0 * s,
                        None,
                    );
                    let display_title = if card.title.trim().is_empty() {
                        app_name.as_str()
                    } else {
                        card.title.as_str()
                    };
                    draw_text(
                        gfx,
                        display_title,
                        &title_font,
                        RectF {
                            X: cr.X + 28.0 * s,
                            Y: cr.Y + 4.0 * s,
                            Width: cr.Width - 56.0 * s,
                            Height: 21.0 * s,
                        },
                        palette.text_primary,
                    );

                    // Close X circle
                    let close_bg = if is_close_hov {
                        argb(230, 232, 76, 76)
                    } else if is_card_hov {
                        argb(46, 255, 255, 255)
                    } else {
                        argb(24, 255, 255, 255)
                    };
                    fill_round_rect(
                        gfx,
                        card.close_rect.X,
                        card.close_rect.Y,
                        card.close_rect.Width,
                        card.close_rect.Height,
                        card.close_rect.Width * 0.5,
                        close_bg,
                    );
                    draw_glyph_close_x(
                        gfx,
                        card.close_rect.X + card.close_rect.Width * 0.5,
                        card.close_rect.Y + card.close_rect.Height * 0.5,
                        s * 0.85,
                        argb(245, 255, 255, 255),
                    );

                    // Thumbnail Well
                    let wr = card.thumb_well_rect;
                    fill_round_rect(
                        gfx,
                        wr.X,
                        wr.Y,
                        wr.Width,
                        wr.Height,
                        11.0 * s,
                        argb(124, 14, 18, 30),
                    );
                    draw_round_rect(
                        gfx,
                        wr.X,
                        wr.Y,
                        wr.Width,
                        wr.Height,
                        11.0 * s,
                        argb(72, 255, 255, 255),
                        0.9 * s,
                    );

                    if card.thumb == 0 {
                        if let Some(ref fb) = card.fallback_bmp {
                            let dr = card.thumb_dst_rect;
                            let dw = (dr.right - dr.left) as f32;
                            let dh = (dr.bottom - dr.top) as f32;
                            if let Some(cp) = crate::glass::create_round_rect_path(
                                dr.left as f32,
                                dr.top as f32,
                                dw,
                                dh,
                                8.0 * s,
                            ) {
                                (gdip().set_clip_path)(gfx, cp.0, COMBINE_MODE_REPLACE);
                                (gdip().draw_image_rect)(
                                    gfx,
                                    fb.gp_bitmap as *mut GpImage,
                                    dr.left as f32,
                                    dr.top as f32,
                                    dw,
                                    dh,
                                );
                                (gdip().reset_clip)(gfx);
                            }
                        } else {
                            let ic_sz = 38.0 * s;
                            draw_app_icon(
                                gfx,
                                app_icon,
                                app_name,
                                wr.X + (wr.Width - ic_sz) * 0.5,
                                wr.Y + (wr.Height - ic_sz) * 0.5 - 8.0 * s,
                                ic_sz,
                                None,
                            );
                            let sub_lbl = if card.is_minimized {
                                "Minimized • Click to Maximize"
                            } else {
                                "Click to Maximize Window"
                            };
                            draw_text(
                                gfx,
                                sub_lbl,
                                &hint_font,
                                RectF {
                                    X: wr.X + 4.0 * s,
                                    Y: wr.Y + wr.Height - 24.0 * s,
                                    Width: wr.Width - 8.0 * s,
                                    Height: 18.0 * s,
                                },
                                palette.text_secondary,
                            );
                        }
                    }
                }
            },
        );

        self.zones = zones;
        self.present_all();
    }

    pub fn render_preview_bmp(&mut self, entry: &DockAppEntry, cfg: &AppConfig, path: &str) {
        self.cfg_cache = cfg.clone();
        self.scale = 1.25;
        self.app_id = entry.id.clone();
        self.app_name = entry.name.clone();
        self.app_icon = entry.icon.clone();
        self.cards.clear();

        let source_wins: Vec<LiveWindow> = if !entry.windows.is_empty() {
            entry.windows.clone()
        } else {
            vec![
                LiveWindow {
                    hwnd: std::ptr::null_mut(),
                    title: format!("{} — Documents", entry.name),
                    app_id: entry.id.clone(),
                    exe_path: entry.target.clone(),
                    aumid: None,
                    is_minimized: false,
                    is_foreground: true,
                },
                LiveWindow {
                    hwnd: std::ptr::null_mut(),
                    title: format!("{} — Downloads", entry.name),
                    app_id: entry.id.clone(),
                    exe_path: entry.target.clone(),
                    aumid: None,
                    is_minimized: false,
                    is_foreground: false,
                },
            ]
        };

        for w in source_wins.iter().take(4) {
            let fb = if !w.hwnd.is_null() {
                unsafe { capture_window_snapshot_bitmap(w.hwnd) }
            } else {
                None
            };
            self.cards.push(PreviewCard {
                hwnd: w.hwnd,
                title: w.title.clone(),
                is_minimized: w.is_minimized,
                is_foreground: w.is_foreground,
                thumb: 0,
                src_w: fb.as_ref().map(|b| b.width as i32).unwrap_or(16),
                src_h: fb.as_ref().map(|b| b.height as i32).unwrap_or(10),
                fallback_bmp: fb,
                card_rect: RectF::default(),
                thumb_well_rect: RectF::default(),
                thumb_dst_rect: RECT::default(),
                close_rect: RectF::default(),
            });
        }
        self.mon_rect = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        self.anchor_x = 960;
        self.dock_top_y = 980;
        self.layout_cards();
        self.hovered = Some(0);
        self.open_anim = 1.0;
        self.visible = true;
        self.redraw_offscreen_preview(cfg);
        self.visible = false;
        self.cards.clear();
        self.surface.save_preview_bmp(path);
    }

    fn redraw_offscreen_preview(&mut self, cfg: &AppConfig) {
        let prev_vis = self.visible;
        let _ = prev_vis;
        // Same glass render without touching live HWNDs
        let s = self.scale;
        let palette = cfg.material.glass_palette(cfg.glass_see_through, cfg.glass_rim_glow);
        let pill_w = self.win_w as f32 - self.pad * 2.0;
        let pill_h = self.win_h as f32 - self.pad * 2.0;
        let pill_rect = RectF {
            X: self.pad,
            Y: self.pad,
            Width: pill_w,
            Height: pill_h,
        };
        let cards = &self.cards;
        let app_name = &self.app_name;
        let app_icon = self.app_icon.as_deref();
        self.surface.render_with_glass(
            self.win_w,
            self.win_h,
            pill_rect,
            22.0 * s,
            GlassAppearance::from_cfg(cfg),
            cfg.style,
            s,
            None,
            |gfx| unsafe {
                let title_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    10.6 * s,
                    true,
                    STRING_ALIGNMENT_NEAR,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );
                let hint_font = GpFontGuard::new(
                    "Segoe UI Variable Text",
                    9.4 * s,
                    false,
                    STRING_ALIGNMENT_CENTER,
                    STRING_ALIGNMENT_CENTER,
                    true,
                );
                for (i, card) in cards.iter().enumerate() {
                    let cr = card.card_rect;
                    let hov = i == 0;
                    fill_round_rect(
                        gfx,
                        cr.X,
                        cr.Y,
                        cr.Width,
                        cr.Height,
                        15.0 * s,
                        if hov { argb(66, 255, 255, 255) } else { argb(30, 255, 255, 255) },
                    );
                    draw_round_rect(
                        gfx,
                        cr.X,
                        cr.Y,
                        cr.Width,
                        cr.Height,
                        15.0 * s,
                        if hov { palette.accent } else { argb(82, 255, 255, 255) },
                        if hov { 1.45 * s } else { 1.0 * s },
                    );
                    draw_app_icon(
                        gfx,
                        app_icon,
                        app_name,
                        cr.X + 8.0 * s,
                        cr.Y + 6.5 * s,
                        16.0 * s,
                        None,
                    );
                    draw_text(
                        gfx,
                        &card.title,
                        &title_font,
                        RectF {
                            X: cr.X + 28.0 * s,
                            Y: cr.Y + 4.0 * s,
                            Width: cr.Width - 56.0 * s,
                            Height: 21.0 * s,
                        },
                        palette.text_primary,
                    );
                    fill_round_rect(
                        gfx,
                        card.close_rect.X,
                        card.close_rect.Y,
                        card.close_rect.Width,
                        card.close_rect.Height,
                        card.close_rect.Width * 0.5,
                        argb(30, 255, 255, 255),
                    );
                    draw_glyph_close_x(
                        gfx,
                        card.close_rect.X + card.close_rect.Width * 0.5,
                        card.close_rect.Y + card.close_rect.Height * 0.5,
                        s * 0.85,
                        argb(245, 255, 255, 255),
                    );
                    let wr = card.thumb_well_rect;
                    fill_round_rect(gfx, wr.X, wr.Y, wr.Width, wr.Height, 11.0 * s, argb(124, 14, 18, 30));
                    draw_round_rect(gfx, wr.X, wr.Y, wr.Width, wr.Height, 11.0 * s, argb(72, 255, 255, 255), 0.9 * s);
                    if let Some(ref fb) = card.fallback_bmp {
                        let dr = card.thumb_dst_rect;
                        (gdip().draw_image_rect)(
                            gfx,
                            fb.gp_bitmap as *mut GpImage,
                            dr.left as f32,
                            dr.top as f32,
                            (dr.right - dr.left) as f32,
                            (dr.bottom - dr.top) as f32,
                        );
                    } else {
                        let ic_sz = 38.0 * s;
                        draw_app_icon(
                            gfx,
                            app_icon,
                            app_name,
                            wr.X + (wr.Width - ic_sz) * 0.5,
                            wr.Y + (wr.Height - ic_sz) * 0.5 - 8.0 * s,
                            ic_sz,
                            None,
                        );
                        draw_text(
                            gfx,
                            "Live Window • Click to Maximize",
                            &hint_font,
                            RectF {
                                X: wr.X + 4.0 * s,
                                Y: wr.Y + wr.Height - 24.0 * s,
                                Width: wr.Width - 8.0 * s,
                                Height: 18.0 * s,
                            },
                            palette.text_secondary,
                        );
                    }
                }
            },
        );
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
        self.leave_started_ms = 0;
        let hit = self.hit_test(px, py);
        if hit != self.hovered {
            self.hovered = hit;
            self.redraw(cfg);
        }
    }

    pub fn handle_click(&mut self, px: i32, py: i32) -> PreviewAction {
        let Some(idx) = self.hit_test(px, py) else {
            return PreviewAction::None;
        };
        match self.zones[idx].kind {
            ZoneKind::Close(ci) => self
                .cards
                .get(ci)
                .map(|c| PreviewAction::CloseWindow(c.hwnd))
                .unwrap_or(PreviewAction::None),
            ZoneKind::Card(ci) => self
                .cards
                .get(ci)
                .map(|c| PreviewAction::ActivateMaximize(c.hwnd))
                .unwrap_or(PreviewAction::None),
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

unsafe extern "system" fn thumb_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        BeginPaint(hwnd, &mut ps);
        EndPaint(hwnd, &ps);
        return 0;
    }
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowPreviewStrip;
    if !ptr.is_null() {
        let np = &*ptr;
        let notify = np.notify_hwnd;
        match msg {
            WM_MOUSEMOVE | WM_LBUTTONUP | WM_TIMER => {
                PostMessageW(notify, PREVIEW_FWD_BASE + (msg & 0x3FF), wparam, lparam);
                return 0;
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[allow(dead_code)]
fn _keep_style_used(_: TaskbarStyle) {}
