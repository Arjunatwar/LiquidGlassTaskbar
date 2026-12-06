use crate::apps::primary_monitor_rects;
use crate::config::{AppConfig, DockSize, GlassBlurMode, GlassMaterial, GlassQuality, TaskbarStyle};
use crate::glass::{
    argb, create_round_rect_path, draw_round_rect, draw_studio_gear_icon, draw_text,
    fill_round_rect, GpBrushGuard, GpFontGuard,
};
use crate::win32::*;
use std::ffi::c_void;

pub const WM_APP_TRAY: u32 = WM_APP + 30;
pub const WM_APP_STUDIO_CLICK: u32 = WM_APP + 31;
pub const WM_APP_SHOW_STUDIO_IPC: u32 = WM_APP + 32;

const TRAY_ICON_ID: u32 = 1;

#[derive(Clone, Copy, PartialEq)]
pub enum StudioAction {
    HideToTray,
    Minimize,
    QuitRestore,
    SetStyle(TaskbarStyle),
    SetMaterial(GlassMaterial),
    SetGlassQuality(GlassQuality),
    SetBlurMode(GlassBlurMode),
    SetSeeThroughPreset(f32),
    OpenGlassController,
    SetDockSize(DockSize),
    SetMagnification(u8), // 0=Off, 1=Subtle, 2=Mac Pro
    ToggleAvoidOverlap,
    ToggleAutoHideDock,
    ToggleFullscreenAutoHide,
    ToggleStatusPill,
    ToggleNativeCenter,
    ToggleAutostart,
    OpenDrawer,
    ResetPins,
    UndoChange,
    RollbackAll,
}

#[derive(Clone)]
struct HitZone {
    rect: RectF,
    action: StudioAction,
}

pub struct StudioWindow {
    pub hwnd: HWND,
    notify_hwnd: HWND,
    cfg_snapshot: AppConfig,
    undo_count: usize,
    status_banner: Option<(String, bool)>,
    scale: f32,
    width: i32,
    height: i32,
    zones: Vec<HitZone>,
    hovered: Option<usize>,
    tracking_mouse: bool,
    tray_icon: HICON,
    mem_dc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    dib_w: i32,
    dib_h: i32,
}

impl Drop for StudioWindow {
    fn drop(&mut self) {
        self.remove_tray_icon();
        self.release_dib();
        if !self.mem_dc.is_null() {
            unsafe { DeleteDC(self.mem_dc) };
        }
        if !self.tray_icon.is_null() {
            unsafe { DestroyIcon(self.tray_icon) };
        }
    }
}

impl StudioWindow {
    pub fn new(
        hinstance: HINSTANCE,
        notify_hwnd: HWND,
        initial_cfg: AppConfig,
        show_on_start: bool,
    ) -> Box<Self> {
        let tray_icon = unsafe { create_prism_hicon() };
        let mem_dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        let mut studio = Box::new(Self {
            hwnd: std::ptr::null_mut(),
            notify_hwnd,
            cfg_snapshot: initial_cfg,
            undo_count: 0,
            status_banner: None,
            scale: 1.0,
            width: 880,
            height: 600,
            zones: Vec::new(),
            hovered: None,
            tracking_mouse: false,
            tray_icon,
            mem_dc,
            hbmp: std::ptr::null_mut(),
            old_obj: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            dib_w: 0,
            dib_h: 0,
        });

        unsafe {
            let cls = to_wide("LGStudioWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(studio_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: tray_icon,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls.as_ptr(),
                hIconSm: tray_icon,
            };
            RegisterClassExW(&wc);

            let (mon, _) = primary_monitor_rects();
            let title = to_wide("Liquid Glass Taskbar Studio");
            let ptr = &mut *studio as *mut StudioWindow as *mut c_void;
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                cls.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
                mon.left + 120,
                mon.top + 80,
                880,
                600,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                ptr,
            );
            studio.hwnd = hwnd;
            studio.scale = window_dpi_scale(hwnd);
            let s = studio.scale;
            studio.width = (880.0 * s).round() as i32;
            studio.height = (654.0 * s).round() as i32;
            let x = mon.left + ((mon.right - mon.left) - studio.width) / 2;
            let y = mon.top + ((mon.bottom - mon.top) - studio.height) / 2 - (16.0 * s) as i32;
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y.max(mon.top + 12),
                studio.width,
                studio.height,
                SWP_NOZORDER,
            );

            dwm_set_attr_u32(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
            dwm_set_attr_u32(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
            dwm_set_attr_u32(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW);
            dwm_extend_frame(
                hwnd,
                MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                },
            );

            // Always install tray icon even when launched silently at Windows startup
            studio.install_tray_icon();
            if show_on_start {
                ShowWindow(hwnd, SW_SHOWNORMAL);
                InvalidateRect(hwnd, std::ptr::null(), FALSE);
            }
        }
        studio
    }

    fn release_dib(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() && !self.old_obj.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
                self.old_obj = std::ptr::null_mut();
            }
            if !self.hbmp.is_null() {
                DeleteObject(self.hbmp);
                self.hbmp = std::ptr::null_mut();
            }
            self.bits = std::ptr::null_mut();
        }
    }

    fn ensure_dib(&mut self, w: i32, h: i32) -> bool {
        let w = w.max(1);
        let h = h.max(1);
        if self.dib_w == w && self.dib_h == h && !self.bits.is_null() {
            return true;
        }
        self.release_dib();
        unsafe {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(
                self.mem_dc,
                &bi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if hbmp.is_null() || bits.is_null() {
                return false;
            }
            self.old_obj = SelectObject(self.mem_dc, hbmp);
            self.hbmp = hbmp;
            self.bits = bits as *mut u8;
            self.dib_w = w;
            self.dib_h = h;
        }
        true
    }

    pub fn install_tray_icon(&self) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ICON_ID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_APP_TRAY;
            nid.hIcon = self.tray_icon;
            let tip = to_wide("Liquid Glass Taskbar Studio");
            let n = tip.len().min(nid.szTip.len());
            nid.szTip[..n].copy_from_slice(&tip[..n]);
            Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    pub fn remove_tray_icon(&self) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ICON_ID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    pub fn show_and_focus(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_RESTORE);
            SetForegroundWindow(self.hwnd);
            InvalidateRect(self.hwnd, std::ptr::null(), FALSE);
        }
    }

    pub fn hide_to_tray(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn sync_state_and_repaint(
        &mut self,
        cfg: &AppConfig,
        undo_count: usize,
        banner: Option<(String, bool)>,
    ) {
        self.cfg_snapshot = cfg.clone();
        self.undo_count = undo_count;
        if banner.is_some() {
            self.status_banner = banner;
        }
        unsafe {
            InvalidateRect(self.hwnd, std::ptr::null(), FALSE);
        }
    }

    pub fn request_repaint(&self) {
        unsafe {
            InvalidateRect(self.hwnd, std::ptr::null(), FALSE);
        }
    }

    pub fn paint_now(&mut self) {
        let cfg = self.cfg_snapshot.clone();
        self.paint(&cfg);
    }

    pub fn render_preview_bmp(&mut self, cfg: &AppConfig, path: &str) {
        self.scale = 1.25;
        let w = (880.0 * self.scale).round() as i32;
        let h = (654.0 * self.scale).round() as i32;
        unsafe {
            if self.ensure_dib(w, h) {
                std::ptr::write_bytes(self.bits, 0, (w * h * 4) as usize);
                self.zones.clear();
                let mut bmp: *mut GpBitmap = std::ptr::null_mut();
                if (gdip().create_bitmap_scan0)(
                    w,
                    h,
                    w * 4,
                    PIXEL_FORMAT_32BPP_PARGB,
                    self.bits,
                    &mut bmp,
                ) == 0
                    && !bmp.is_null()
                {
                    let mut gfx: *mut GpGraphics = std::ptr::null_mut();
                    if (gdip().get_image_graphics)(bmp, &mut gfx) == 0 && !gfx.is_null() {
                        (gdip().set_smoothing_mode)(gfx, SMOOTHING_MODE_HIGH_QUALITY);
                        (gdip().set_text_rendering_hint)(
                            gfx,
                            TEXT_RENDERING_HINT_ANTI_ALIAS_GRID_FIT,
                        );
                        self.draw_ui(gfx, w as f32, h as f32, cfg);
                        (gdip().delete_graphics)(gfx);
                    }
                    (gdip().dispose_image)(bmp);
                }
                GdiFlush();
                crate::glass::save_pargb_bmp_over_wallpaper(self.bits, w, h, path);
            }
        }
    }

    pub fn paint(&mut self, cfg: &AppConfig) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let mut cr = RECT::default();
            GetClientRect(self.hwnd, &mut cr);
            let w = (cr.right - cr.left).max(1);
            let h = (cr.bottom - cr.top).max(1);
            self.width = w;
            self.height = h;
            self.scale = window_dpi_scale(self.hwnd);

            if self.ensure_dib(w, h) {
                std::ptr::write_bytes(self.bits, 0, (w * h * 4) as usize);
                self.zones.clear();

                let mut bmp: *mut GpBitmap = std::ptr::null_mut();
                if (gdip().create_bitmap_scan0)(
                    w,
                    h,
                    w * 4,
                    PIXEL_FORMAT_32BPP_PARGB,
                    self.bits,
                    &mut bmp,
                ) == 0
                    && !bmp.is_null()
                {
                    let mut gfx: *mut GpGraphics = std::ptr::null_mut();
                    if (gdip().get_image_graphics)(bmp, &mut gfx) == 0 && !gfx.is_null() {
                        (gdip().set_smoothing_mode)(gfx, SMOOTHING_MODE_HIGH_QUALITY);
                        (gdip().set_text_rendering_hint)(
                            gfx,
                            TEXT_RENDERING_HINT_ANTI_ALIAS_GRID_FIT,
                        );
                        self.draw_ui(gfx, w as f32, h as f32, cfg);
                        (gdip().delete_graphics)(gfx);
                    }
                    (gdip().dispose_image)(bmp);
                }
                GdiFlush();
                BitBlt(hdc, 0, 0, w, h, self.mem_dc, 0, 0, SRCCOPY);
            }
            EndPaint(self.hwnd, &ps);
        }
    }

    unsafe fn draw_ui(&mut self, gfx: *mut GpGraphics, w: f32, h: f32, cfg: &AppConfig) {
        let s = self.scale;
        let hovered = self.hovered;

        // Translucent dark-frosted ambient veil over Windows 11 Acrylic backdrop
        let bg_rect = RectF {
            X: 0.0,
            Y: 0.0,
            Width: w,
            Height: h,
        };
        let mut bg_brush: *mut GpLineGradient = std::ptr::null_mut();
        if (gdip().create_line_brush_rect_angle)(
            &bg_rect,
            argb(148, 14, 18, 30),
            argb(182, 8, 11, 20),
            135.0,
            FALSE,
            WRAP_MODE_TILE_FLIP_XY,
            &mut bg_brush,
        ) == 0
            && !bg_brush.is_null()
        {
            let _b = GpBrushGuard(bg_brush);
            (gdip().fill_rect)(gfx, bg_brush, 0.0, 0.0, w, h);
        }

        // Subtle luminous top sheen
        fill_round_rect(gfx, 0.0, 0.0, w, 1.5 * s, 0.0, argb(95, 255, 255, 255));

        // Header Bar
        draw_studio_gear_icon(gfx, 22.0 * s, 14.0 * s, 28.0 * s);
        let title_font = GpFontGuard::new(
            "Segoe UI Variable Display",
            16.5 * s,
            true,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(
            gfx,
            "Liquid Glass Taskbar Studio",
            &title_font,
            RectF {
                X: 58.0 * s,
                Y: 13.0 * s,
                Width: 270.0 * s,
                Height: 30.0 * s,
            },
            argb(255, 255, 255, 255),
        );

        // Low-GPU Status Badge
        let badge_x = 315.0 * s;
        let badge_y = 17.0 * s;
        let badge_w = 158.0 * s;
        let badge_h = 22.0 * s;
        fill_round_rect(
            gfx,
            badge_x,
            badge_y,
            badge_w,
            badge_h,
            badge_h * 0.5,
            argb(40, 74, 222, 128),
        );
        draw_round_rect(
            gfx,
            badge_x,
            badge_y,
            badge_w,
            badge_h,
            badge_h * 0.5,
            argb(120, 74, 222, 128),
            1.0 * s,
        );
        fill_round_rect(
            gfx,
            badge_x + 9.0 * s,
            badge_y + 7.5 * s,
            7.0 * s,
            7.0 * s,
            3.5 * s,
            argb(255, 74, 222, 128),
        );
        let badge_font = GpFontGuard::new(
            "Segoe UI Variable Text",
            10.5 * s,
            true,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(
            gfx,
            "0 FPS IDLE • LOW GPU",
            &badge_font,
            RectF {
                X: badge_x + 21.0 * s,
                Y: badge_y,
                Width: badge_w - 24.0 * s,
                Height: badge_h,
            },
            argb(245, 167, 243, 208),
        );

        // Header Window Buttons (Hide to Tray, Minimize, Quit & Restore)
        let quit_r = RectF {
            X: w - 126.0 * s,
            Y: 14.0 * s,
            Width: 108.0 * s,
            Height: 28.0 * s,
        };
        let tray_r = RectF {
            X: w - 238.0 * s,
            Y: 14.0 * s,
            Width: 104.0 * s,
            Height: 28.0 * s,
        };
        let min_r = RectF {
            X: w - 274.0 * s,
            Y: 14.0 * s,
            Width: 28.0 * s,
            Height: 28.0 * s,
        };

        self.draw_pill_btn(gfx, min_r, "—", false, false, hovered, StudioAction::Minimize);
        self.draw_pill_btn(
            gfx,
            tray_r,
            "Hide to Tray",
            false,
            false,
            hovered,
            StudioAction::HideToTray,
        );
        self.draw_pill_btn(
            gfx,
            quit_r,
            "Quit & Restore",
            false,
            true,
            hovered,
            StudioAction::QuitRestore,
        );

        // Section 1: Taskbar Style Cards
        let sec_font = GpFontGuard::new(
            "Segoe UI Variable Text",
            12.0 * s,
            true,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(
            gfx,
            "TASKBAR STYLE — CLICK ANY STYLE TO APPLY INSTANTLY",
            &sec_font,
            RectF {
                X: 24.0 * s,
                Y: 56.0 * s,
                Width: w - 48.0 * s,
                Height: 20.0 * s,
            },
            argb(185, 200, 218, 248),
        );

        let styles = [
            (
                TaskbarStyle::Mac,
                "Mac Style",
                "Liquid Glass Dock",
                argb(255, 96, 185, 255),
            ),
            (
                TaskbarStyle::Android,
                "Android Style",
                "Tablet Glass Bar",
                argb(255, 74, 222, 128),
            ),
            (
                TaskbarStyle::WindowsGlass,
                "Windows Glass",
                "Floating Win11",
                argb(255, 129, 140, 248),
            ),
            (
                TaskbarStyle::NativeGlass,
                "Native Glass",
                "Restyle Stock Bar",
                argb(255, 56, 189, 248),
            ),
            (
                TaskbarStyle::Stock,
                "Stock Windows",
                "Restore Default",
                argb(255, 148, 163, 184),
            ),
        ];

        let cards_x = 24.0 * s;
        let cards_y = 82.0 * s;
        let gap = 12.0 * s;
        let card_w = (w - 48.0 * s - gap * 4.0) / 5.0;
        let card_h = 148.0 * s;

        for (i, (st, title, sub, accent)) in styles.iter().enumerate() {
            let cx = cards_x + i as f32 * (card_w + gap);
            let rect = RectF {
                X: cx,
                Y: cards_y,
                Width: card_w,
                Height: card_h,
            };
            let idx = self.zones.len();
            self.zones.push(HitZone {
                rect,
                action: StudioAction::SetStyle(*st),
            });
            let is_sel = cfg.style == *st;
            let is_hov = hovered == Some(idx);

            let bg_col = if is_sel {
                argb(64, 255, 255, 255)
            } else if is_hov {
                argb(42, 255, 255, 255)
            } else {
                argb(24, 255, 255, 255)
            };
            let border_col = if is_sel {
                *accent
            } else if is_hov {
                argb(145, 255, 255, 255)
            } else {
                argb(56, 255, 255, 255)
            };
            fill_round_rect(gfx, cx, cards_y, card_w, card_h, 16.0 * s, bg_col);
            draw_round_rect(
                gfx,
                cx,
                cards_y,
                card_w,
                card_h,
                16.0 * s,
                border_col,
                if is_sel { 2.0 * s } else { 1.0 * s },
            );

            // Mini desktop preview box inside card
            let px = cx + 10.0 * s;
            let py = cards_y + 10.0 * s;
            let pw = card_w - 20.0 * s;
            let ph = 78.0 * s;
            self.draw_style_preview(gfx, *st, px, py, pw, ph, *accent);

            // Title & subtitle
            let ctitle = GpFontGuard::new(
                "Segoe UI Variable Display",
                13.0 * s,
                true,
                STRING_ALIGNMENT_CENTER,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                title,
                &ctitle,
                RectF {
                    X: cx + 6.0 * s,
                    Y: cards_y + 96.0 * s,
                    Width: card_w - 12.0 * s,
                    Height: 20.0 * s,
                },
                argb(255, 255, 255, 255),
            );
            let csub = GpFontGuard::new(
                "Segoe UI Variable Text",
                10.8 * s,
                false,
                STRING_ALIGNMENT_CENTER,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                if is_sel { "Active" } else { sub },
                &csub,
                RectF {
                    X: cx + 6.0 * s,
                    Y: cards_y + 117.0 * s,
                    Width: card_w - 12.0 * s,
                    Height: 18.0 * s,
                },
                if is_sel {
                    *accent
                } else {
                    argb(180, 210, 224, 245)
                },
            );
        }

        // Section 2: Liquid Glass Material + GPU Composition + Optical Shader
        draw_text(
            gfx,
            "LIQUID GLASS",
            &sec_font,
            RectF {
                X: 24.0 * s,
                Y: 240.0 * s,
                Width: 130.0 * s,
                Height: 22.0 * s,
            },
            argb(185, 200, 218, 248),
        );
        self.draw_pill_btn(
            gfx,
            RectF {
                X: 152.0 * s,
                Y: 239.0 * s,
                Width: 126.0 * s,
                Height: 24.0 * s,
            },
            "Glass Controller...",
            false,
            false,
            hovered,
            StudioAction::OpenGlassController,
        );
        let q_lbl = GpFontGuard::new(
            "Segoe UI Variable Text",
            10.8 * s,
            false,
            STRING_ALIGNMENT_FAR,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(
            gfx,
            "GPU:",
            &q_lbl,
            RectF {
                X: 282.0 * s,
                Y: 239.0 * s,
                Width: 38.0 * s,
                Height: 24.0 * s,
            },
            argb(190, 200, 218, 248),
        );
        for (bi, (bm, blbl)) in [
            (GlassBlurMode::Acrylic, "Acrylic"),
            (GlassBlurMode::SoftBlur, "Light"),
            (GlassBlurMode::PureClear, "0% Clear"),
        ]
        .iter()
        .enumerate()
        {
            self.draw_pill_btn(
                gfx,
                RectF {
                    X: 326.0 * s + bi as f32 * 78.0 * s,
                    Y: 239.0 * s,
                    Width: 74.0 * s,
                    Height: 24.0 * s,
                },
                blbl,
                cfg.glass_blur_mode == *bm,
                false,
                hovered,
                StudioAction::SetBlurMode(*bm),
            );
        }
        draw_text(
            gfx,
            "Shader:",
            &q_lbl,
            RectF {
                X: w - 294.0 * s,
                Y: 240.0 * s,
                Width: 56.0 * s,
                Height: 24.0 * s,
            },
            argb(190, 200, 218, 248),
        );
        self.draw_pill_btn(
            gfx,
            RectF {
                X: w - 232.0 * s,
                Y: 239.0 * s,
                Width: 94.0 * s,
                Height: 24.0 * s,
            },
            "Standard",
            cfg.glass_quality == GlassQuality::Standard,
            false,
            hovered,
            StudioAction::SetGlassQuality(GlassQuality::Standard),
        );
        self.draw_pill_btn(
            gfx,
            RectF {
                X: w - 132.0 * s,
                Y: 239.0 * s,
                Width: 108.0 * s,
                Height: 24.0 * s,
            },
            "High Quality",
            cfg.glass_quality == GlassQuality::High,
            false,
            hovered,
            StudioAction::SetGlassQuality(GlassQuality::High),
        );

        let mats = [
            (
                GlassMaterial::Crystal,
                "Crystal Clear",
                argb(210, 170, 232, 255),
                argb(120, 255, 255, 255),
            ),
            (
                GlassMaterial::Frosted,
                "Frosted Liquid",
                argb(210, 225, 238, 255),
                argb(170, 210, 228, 255),
            ),
            (
                GlassMaterial::Obsidian,
                "Obsidian Glass",
                argb(230, 32, 38, 54),
                argb(190, 88, 110, 155),
            ),
            (
                GlassMaterial::Aurora,
                "Aurora Prism",
                argb(220, 150, 140, 255),
                argb(180, 96, 230, 255),
            ),
        ];
        let mat_w = (w - 48.0 * s - gap * 3.0) / 4.0;
        let mat_h = 52.0 * s;
        let mat_y = 268.0 * s;
        for (i, (mat, label, c1, c2)) in mats.iter().enumerate() {
            let mx = 24.0 * s + i as f32 * (mat_w + gap);
            let rect = RectF {
                X: mx,
                Y: mat_y,
                Width: mat_w,
                Height: mat_h,
            };
            let idx = self.zones.len();
            self.zones.push(HitZone {
                rect,
                action: StudioAction::SetMaterial(*mat),
            });
            let is_sel = cfg.material == *mat;
            let is_hov = hovered == Some(idx);

            fill_round_rect(
                gfx,
                mx,
                mat_y,
                mat_w,
                mat_h,
                13.0 * s,
                if is_sel {
                    argb(56, 255, 255, 255)
                } else if is_hov {
                    argb(38, 255, 255, 255)
                } else {
                    argb(22, 255, 255, 255)
                },
            );
            draw_round_rect(
                gfx,
                mx,
                mat_y,
                mat_w,
                mat_h,
                13.0 * s,
                if is_sel {
                    argb(240, 100, 210, 255)
                } else {
                    argb(56, 255, 255, 255)
                },
                if is_sel { 1.8 * s } else { 1.0 * s },
            );

            // Color orb swatch
            let orb_r = RectF {
                X: mx + 12.0 * s,
                Y: mat_y + 12.0 * s,
                Width: 28.0 * s,
                Height: 28.0 * s,
            };
            if let Some(p) = create_round_rect_path(orb_r.X, orb_r.Y, orb_r.Width, orb_r.Height, 14.0 * s) {
                let mut ob: *mut GpLineGradient = std::ptr::null_mut();
                if (gdip().create_line_brush_rect_angle)(
                    &orb_r,
                    *c1,
                    *c2,
                    135.0,
                    FALSE,
                    WRAP_MODE_TILE_FLIP_XY,
                    &mut ob,
                ) == 0
                    && !ob.is_null()
                {
                    let _g = GpBrushGuard(ob);
                    (gdip().fill_path)(gfx, ob, p.0);
                }
            }
            draw_round_rect(
                gfx,
                orb_r.X,
                orb_r.Y,
                orb_r.Width,
                orb_r.Height,
                14.0 * s,
                argb(190, 255, 255, 255),
                1.0 * s,
            );

            let mfont = GpFontGuard::new(
                "Segoe UI Variable Text",
                12.5 * s,
                is_sel,
                STRING_ALIGNMENT_NEAR,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                label,
                &mfont,
                RectF {
                    X: mx + 48.0 * s,
                    Y: mat_y,
                    Width: mat_w - 56.0 * s,
                    Height: mat_h,
                },
                argb(255, 255, 255, 255),
            );
        }

        // Section 3: Fine-Tune Controls Panel
        let panel_y = 334.0 * s;
        let panel_h = 274.0 * s;
        let col_w = (w - 48.0 * s - gap) * 0.5;
        for col_x in [24.0 * s, 24.0 * s + col_w + gap] {
            fill_round_rect(
                gfx,
                col_x,
                panel_y,
                col_w,
                panel_h,
                16.0 * s,
                argb(22, 255, 255, 255),
            );
            draw_round_rect(
                gfx,
                col_x,
                panel_y,
                col_w,
                panel_h,
                16.0 * s,
                argb(52, 255, 255, 255),
                1.0 * s,
            );
        }

        // Left Column: Dock Size + Hover Magnification + Mac Window Animations + Action Grid
        let lx = 40.0 * s;
        let lw = col_w - 32.0 * s;
        let lbl_font = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.8 * s,
            true,
            STRING_ALIGNMENT_NEAR,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        draw_text(
            gfx,
            "Dock Icon Size",
            &lbl_font,
            RectF {
                X: lx,
                Y: panel_y + 10.0 * s,
                Width: lw,
                Height: 18.0 * s,
            },
            argb(235, 238, 246, 255),
        );

        let seg_w = (lw - 12.0 * s) / 3.0;
        for (i, ds) in [DockSize::Compact, DockSize::Balanced, DockSize::Large]
            .iter()
            .enumerate()
        {
            let r = RectF {
                X: lx + i as f32 * (seg_w + 6.0 * s),
                Y: panel_y + 30.0 * s,
                Width: seg_w,
                Height: 27.0 * s,
            };
            self.draw_pill_btn(
                gfx,
                r,
                ds.label(),
                cfg.dock_size == *ds,
                false,
                hovered,
                StudioAction::SetDockSize(*ds),
            );
        }

        draw_text(
            gfx,
            "Mac Hover Magnification",
            &lbl_font,
            RectF {
                X: lx,
                Y: panel_y + 64.0 * s,
                Width: lw,
                Height: 18.0 * s,
            },
            argb(235, 238, 246, 255),
        );
        let mag_opts = [
            (0u8, "Off", cfg.magnification < 0.05),
            (
                1,
                "Subtle",
                cfg.magnification >= 0.05 && cfg.magnification < 0.30,
            ),
            (2, "Mac Pro", cfg.magnification >= 0.30),
        ];
        for (i, (val, label, active)) in mag_opts.iter().enumerate() {
            let r = RectF {
                X: lx + i as f32 * (seg_w + 6.0 * s),
                Y: panel_y + 84.0 * s,
                Width: seg_w,
                Height: 27.0 * s,
            };
            self.draw_pill_btn(
                gfx,
                r,
                label,
                *active,
                false,
                hovered,
                StudioAction::SetMagnification(*val),
            );
        }

        draw_text(
            gfx,
            "See-Through Liquid Glass",
            &lbl_font,
            RectF {
                X: lx,
                Y: panel_y + 118.0 * s,
                Width: lw,
                Height: 18.0 * s,
            },
            argb(235, 238, 246, 255),
        );
        let see_presets = [
            (0.55f32, "Tinted 55%", cfg.glass_see_through < 0.68),
            (
                0.80,
                "Crystal 80%",
                cfg.glass_see_through >= 0.68 && cfg.glass_see_through < 0.87,
            ),
            (0.92, "Ultra 92%", cfg.glass_see_through >= 0.87),
        ];
        for (i, (val, label, active)) in see_presets.iter().enumerate() {
            let r = RectF {
                X: lx + i as f32 * (seg_w + 6.0 * s),
                Y: panel_y + 138.0 * s,
                Width: seg_w,
                Height: 27.0 * s,
            };
            self.draw_pill_btn(
                gfx,
                r,
                label,
                *active,
                false,
                hovered,
                StudioAction::SetSeeThroughPreset(*val),
            );
        }

        let act_w = (lw - 8.0 * s) * 0.5;
        self.draw_pill_btn(
            gfx,
            RectF {
                X: lx,
                Y: panel_y + 180.0 * s,
                Width: act_w,
                Height: 33.0 * s,
            },
            "Open App Drawer",
            false,
            false,
            hovered,
            StudioAction::OpenDrawer,
        );
        self.draw_pill_btn(
            gfx,
            RectF {
                X: lx + act_w + 8.0 * s,
                Y: panel_y + 180.0 * s,
                Width: act_w,
                Height: 33.0 * s,
            },
            "Reset Pinned Apps",
            false,
            false,
            hovered,
            StudioAction::ResetPins,
        );

        let undo_lbl = if self.undo_count > 0 {
            format!("Undo Change ({})", self.undo_count)
        } else {
            "Undo Change".to_string()
        };
        self.draw_pill_btn(
            gfx,
            RectF {
                X: lx,
                Y: panel_y + 222.0 * s,
                Width: act_w,
                Height: 35.0 * s,
            },
            &undo_lbl,
            false,
            false,
            hovered,
            StudioAction::UndoChange,
        );
        self.draw_pill_btn(
            gfx,
            RectF {
                X: lx + act_w + 8.0 * s,
                Y: panel_y + 222.0 * s,
                Width: act_w,
                Height: 35.0 * s,
            },
            "Rollback to Stock",
            false,
            true,
            hovered,
            StudioAction::RollbackAll,
        );

        // Right Column: 6 Toggle Switches (evenly spaced within 274*s)
        let rx = 24.0 * s + col_w + gap + 16.0 * s;
        let rw = col_w - 32.0 * s;
        let toggles = [
            (
                "Reserve Screen Space (Fixed)",
                "Fixed dock zone stops maximized window resizes",
                cfg.avoid_window_overlap,
                StudioAction::ToggleAvoidOverlap,
            ),
            (
                "Smart Auto-Hide Dock",
                "Slides offscreen until cursor touches bottom",
                cfg.auto_hide_always,
                StudioAction::ToggleAutoHideDock,
            ),
            (
                "Auto-Hide on Fullscreen",
                "Hides dock for 0% GPU in games/video",
                cfg.auto_hide_fullscreen,
                StudioAction::ToggleFullscreenAutoHide,
            ),
            (
                "Live Status & Clock Pill",
                "Shows Wi-Fi, Volume, Battery & Time",
                cfg.show_status_pill,
                StudioAction::ToggleStatusPill,
            ),
            (
                "Center Native Taskbar",
                "Applies when using Native Glass mode",
                cfg.native_center_icons,
                StudioAction::ToggleNativeCenter,
            ),
            (
                "Launch at Windows Startup",
                "Starts taskbar silently in tray on sign-in",
                is_autostart_enabled(),
                StudioAction::ToggleAutostart,
            ),
        ];

        for (i, (title, sub, on, action)) in toggles.iter().enumerate() {
            let ty = panel_y + 10.0 * s + i as f32 * 42.5 * s;
            let row_rect = RectF {
                X: rx,
                Y: ty,
                Width: rw,
                Height: 38.0 * s,
            };
            let idx = self.zones.len();
            self.zones.push(HitZone {
                rect: row_rect,
                action: *action,
            });
            if hovered == Some(idx) {
                fill_round_rect(
                    gfx,
                    rx - 6.0 * s,
                    ty,
                    rw + 12.0 * s,
                    38.0 * s,
                    10.0 * s,
                    argb(28, 255, 255, 255),
                );
            }
            let tfont = GpFontGuard::new(
                "Segoe UI Variable Text",
                12.0 * s,
                true,
                STRING_ALIGNMENT_NEAR,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                title,
                &tfont,
                RectF {
                    X: rx,
                    Y: ty + 1.0 * s,
                    Width: rw - 54.0 * s,
                    Height: 19.0 * s,
                },
                argb(245, 255, 255, 255),
            );
            let sfont = GpFontGuard::new(
                "Segoe UI Variable Text",
                9.8 * s,
                false,
                STRING_ALIGNMENT_NEAR,
                STRING_ALIGNMENT_CENTER,
                false,
            );
            draw_text(
                gfx,
                sub,
                &sfont,
                RectF {
                    X: rx,
                    Y: ty + 19.0 * s,
                    Width: rw - 54.0 * s,
                    Height: 16.0 * s,
                },
                argb(168, 198, 214, 240),
            );

            // Switch pill
            let sw = 40.0 * s;
            let sh = 21.0 * s;
            let sx = rx + rw - sw;
            let sy = ty + 8.5 * s;
            fill_round_rect(
                gfx,
                sx,
                sy,
                sw,
                sh,
                sh * 0.5,
                if *on {
                    argb(235, 72, 187, 255)
                } else {
                    argb(56, 255, 255, 255)
                },
            );
            draw_round_rect(
                gfx,
                sx,
                sy,
                sw,
                sh,
                sh * 0.5,
                argb(120, 255, 255, 255),
                1.0 * s,
            );
            let knob_sz = 15.0 * s;
            let kx = if *on {
                sx + sw - knob_sz - 3.0 * s
            } else {
                sx + 3.0 * s
            };
            fill_round_rect(
                gfx,
                kx,
                sy + 3.0 * s,
                knob_sz,
                knob_sz,
                knob_sz * 0.5,
                argb(255, 255, 255, 255),
            );
        }

        // Footer Tip or Live Rollback Status Banner
        let ffont = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.0 * s,
            self.status_banner.is_some(),
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            false,
        );
        let (footer_txt, footer_col) = match &self.status_banner {
            Some((msg, is_ok)) => (
                msg.as_str(),
                if *is_ok {
                    argb(245, 134, 239, 172)
                } else {
                    argb(245, 253, 224, 71)
                },
            ),
            None => (
                "Tip: Right-click any dock icon to Pin/Unpin or Close • Use 'Rollback to Stock' anytime to revert Windows settings",
                argb(175, 200, 218, 245),
            ),
        };
        draw_text(
            gfx,
            footer_txt,
            &ffont,
            RectF {
                X: 20.0 * s,
                Y: h - 36.0 * s,
                Width: w - 40.0 * s,
                Height: 24.0 * s,
            },
            footer_col,
        );
    }

    unsafe fn draw_pill_btn(
        &mut self,
        gfx: *mut GpGraphics,
        rect: RectF,
        label: &str,
        active: bool,
        danger: bool,
        hovered: Option<usize>,
        action: StudioAction,
    ) {
        let s = self.scale;
        let idx = self.zones.len();
        self.zones.push(HitZone { rect, action });
        let is_hov = hovered == Some(idx);

        let bg = if active {
            argb(190, 68, 178, 255)
        } else if danger {
            if is_hov {
                argb(150, 239, 68, 68)
            } else {
                argb(65, 239, 68, 68)
            }
        } else if is_hov {
            argb(68, 255, 255, 255)
        } else {
            argb(34, 255, 255, 255)
        };
        let border = if active {
            argb(220, 150, 224, 255)
        } else if danger {
            argb(150, 252, 165, 165)
        } else {
            argb(85, 255, 255, 255)
        };
        let r = rect.Height * 0.48;
        fill_round_rect(gfx, rect.X, rect.Y, rect.Width, rect.Height, r, bg);
        draw_round_rect(gfx, rect.X, rect.Y, rect.Width, rect.Height, r, border, 1.0 * s);

        let font = GpFontGuard::new(
            "Segoe UI Variable Text",
            11.5 * s,
            active,
            STRING_ALIGNMENT_CENTER,
            STRING_ALIGNMENT_CENTER,
            true,
        );
        draw_text(
            gfx,
            label,
            &font,
            rect,
            if active {
                argb(255, 8, 14, 28)
            } else {
                argb(245, 255, 255, 255)
            },
        );
    }

    unsafe fn draw_style_preview(
        &self,
        gfx: *mut GpGraphics,
        st: TaskbarStyle,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        accent: u32,
    ) {
        let s = self.scale;
        // Mini wallpaper backdrop
        let r = RectF {
            X: x,
            Y: y,
            Width: w,
            Height: h,
        };
        if let Some(p) = create_round_rect_path(x, y, w, h, 10.0 * s) {
            let mut bg: *mut GpLineGradient = std::ptr::null_mut();
            if (gdip().create_line_brush_rect_angle)(
                &r,
                argb(220, 24, 48, 92),
                argb(220, 14, 22, 46),
                135.0,
                FALSE,
                WRAP_MODE_TILE_FLIP_XY,
                &mut bg,
            ) == 0
                && !bg.is_null()
            {
                let _g = GpBrushGuard(bg);
                (gdip().fill_path)(gfx, bg, p.0);
            }
        }
        // Subtle glow orb in wallpaper
        fill_round_rect(
            gfx,
            x + w * 0.25,
            y + 10.0 * s,
            w * 0.5,
            h * 0.45,
            h * 0.22,
            argb(55, (accent >> 16) as u8, (accent >> 8) as u8, accent as u8),
        );

        let dot_cols = [
            argb(255, 96, 185, 255),
            argb(255, 250, 130, 90),
            argb(255, 74, 222, 128),
            argb(255, 192, 132, 252),
        ];

        match st {
            TaskbarStyle::Mac => {
                let dw = w * 0.78;
                let dh = 18.0 * s;
                let dx = x + (w - dw) * 0.5;
                let dy = y + h - dh - 7.0 * s;
                fill_round_rect(gfx, dx, dy, dw, dh, dh * 0.5, argb(105, 255, 255, 255));
                draw_round_rect(gfx, dx, dy, dw, dh, dh * 0.5, argb(200, 255, 255, 255), 1.0 * s);
                for (k, col) in dot_cols.iter().enumerate() {
                    let isz = if k == 1 { 12.0 * s } else { 9.5 * s };
                    let ix = dx + 10.0 * s + k as f32 * 16.5 * s;
                    let iy = dy + (dh - isz) * 0.5 - if k == 1 { 3.5 * s } else { 0.0 };
                    fill_round_rect(gfx, ix, iy, isz, isz, 3.0 * s, *col);
                    if k < 2 {
                        fill_round_rect(
                            gfx,
                            ix + isz * 0.35,
                            dy + dh - 3.5 * s,
                            2.5 * s,
                            2.5 * s,
                            1.2 * s,
                            argb(255, 255, 255, 255),
                        );
                    }
                }
            }
            TaskbarStyle::Android => {
                let dw = w * 0.88;
                let dh = 19.0 * s;
                let dx = x + (w - dw) * 0.5;
                let dy = y + h - dh - 7.0 * s;
                fill_round_rect(gfx, dx, dy, dw, dh, dh * 0.5, argb(105, 255, 255, 255));
                draw_round_rect(gfx, dx, dy, dw, dh, dh * 0.5, argb(200, 255, 255, 255), 1.0 * s);
                // 9-dot circle
                fill_round_rect(
                    gfx,
                    dx + 6.0 * s,
                    dy + 4.5 * s,
                    10.0 * s,
                    10.0 * s,
                    5.0 * s,
                    argb(220, 255, 255, 255),
                );
                for (k, col) in dot_cols.iter().take(3).enumerate() {
                    let ix = dx + 24.0 * s + k as f32 * 15.0 * s;
                    fill_round_rect(gfx, ix, dy + 4.5 * s, 10.0 * s, 10.0 * s, 3.5 * s, *col);
                    if k == 0 {
                        fill_round_rect(
                            gfx,
                            ix + 1.5 * s,
                            dy + dh - 3.5 * s,
                            7.0 * s,
                            2.0 * s,
                            1.0 * s,
                            accent,
                        );
                    }
                }
                // Status pill
                fill_round_rect(
                    gfx,
                    dx + dw - 24.0 * s,
                    dy + 5.0 * s,
                    18.0 * s,
                    9.0 * s,
                    4.5 * s,
                    argb(120, 255, 255, 255),
                );
            }
            TaskbarStyle::WindowsGlass => {
                let dw = w - 8.0 * s;
                let dh = 17.0 * s;
                let dx = x + 4.0 * s;
                let dy = y + h - dh - 5.0 * s;
                fill_round_rect(gfx, dx, dy, dw, dh, 7.0 * s, argb(100, 255, 255, 255));
                draw_round_rect(gfx, dx, dy, dw, dh, 7.0 * s, argb(195, 255, 255, 255), 1.0 * s);
                for (k, col) in dot_cols.iter().enumerate() {
                    let ix = dx + dw * 0.25 + k as f32 * 13.0 * s;
                    fill_round_rect(gfx, ix, dy + 3.5 * s, 9.0 * s, 9.0 * s, 2.5 * s, *col);
                }
                fill_round_rect(
                    gfx,
                    dx + dw - 20.0 * s,
                    dy + 4.5 * s,
                    15.0 * s,
                    8.0 * s,
                    4.0 * s,
                    argb(110, 255, 255, 255),
                );
            }
            TaskbarStyle::NativeGlass => {
                let dh = 16.0 * s;
                let dy = y + h - dh;
                fill_round_rect(gfx, x, dy, w, dh, 0.0, argb(90, 255, 255, 255));
                fill_round_rect(gfx, x, dy, w, 1.0 * s, 0.0, argb(170, 255, 255, 255));
                for (k, col) in dot_cols.iter().enumerate() {
                    let ix = x + w * 0.28 + k as f32 * 12.0 * s;
                    fill_round_rect(gfx, ix, dy + 3.5 * s, 8.5 * s, 8.5 * s, 2.0 * s, *col);
                }
            }
            TaskbarStyle::Stock => {
                let dh = 16.0 * s;
                let dy = y + h - dh;
                fill_round_rect(gfx, x, dy, w, dh, 0.0, argb(235, 28, 32, 42));
                fill_round_rect(gfx, x, dy, w, 1.0 * s, 0.0, argb(100, 255, 255, 255));
                for (k, col) in dot_cols.iter().enumerate() {
                    let ix = x + w * 0.28 + k as f32 * 12.0 * s;
                    fill_round_rect(gfx, ix, dy + 3.5 * s, 8.5 * s, 8.5 * s, 2.0 * s, *col);
                }
            }
        }
    }

    fn hit_test_zone(&self, px: i32, py: i32) -> Option<usize> {
        let fx = px as f32;
        let fy = py as f32;
        for (i, z) in self.zones.iter().enumerate() {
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

    pub fn handle_mouse_move(&mut self, px: i32, py: i32) {
        let hit = self.hit_test_zone(px, py);
        if hit != self.hovered {
            self.hovered = hit;
            self.request_repaint();
        }
    }

    pub fn handle_click(&mut self, px: i32, py: i32) -> Option<StudioAction> {
        let idx = self.hit_test_zone(px, py)?;
        Some(self.zones[idx].action)
    }

    pub fn show_tray_menu(&self, cfg: &AppConfig) -> Option<u32> {
        unsafe {
            let hmenu = CreatePopupMenu();
            let open_lbl = to_wide("Open Liquid Glass Studio");
            let glass_lbl = to_wide("Liquid Glass Controller...");
            let notif_lbl = to_wide("Notification Center...");
            let tray_lbl = to_wide("Hidden Background Apps (^)");
            AppendMenuW(hmenu, MF_STRING, 1, open_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 2, glass_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 3, notif_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 4, tray_lbl.as_ptr());
            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

            let add_st = |id: usize, name: &str, active: bool| {
                let w = to_wide(name);
                AppendMenuW(
                    hmenu,
                    MF_STRING | if active { MF_CHECKED } else { 0 },
                    id,
                    w.as_ptr(),
                );
            };
            add_st(10, "Mac Style", cfg.style == TaskbarStyle::Mac);
            add_st(11, "Android Style", cfg.style == TaskbarStyle::Android);
            add_st(12, "Windows Glass", cfg.style == TaskbarStyle::WindowsGlass);
            add_st(13, "Native Glass", cfg.style == TaskbarStyle::NativeGlass);
            add_st(14, "Restore Stock Windows", cfg.style == TaskbarStyle::Stock);

            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
            let undo_lbl = to_wide("Undo Last Change");
            let rb_lbl = to_wide("Rollback to Original Windows");
            AppendMenuW(hmenu, MF_STRING, 15, undo_lbl.as_ptr());
            AppendMenuW(hmenu, MF_STRING, 16, rb_lbl.as_ptr());

            AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
            let ex_lbl = to_wide("Exit (Restore Stock Taskbar)");
            AppendMenuW(hmenu, MF_STRING, 99, ex_lbl.as_ptr());

            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            DestroyMenu(hmenu);
            if cmd > 0 {
                Some(cmd as u32)
            } else {
                None
            }
        }
    }
}

unsafe fn create_prism_hicon() -> HICON {
    let sz = 32i32;
    let mut bmp: *mut GpBitmap = std::ptr::null_mut();
    if (gdip().create_bitmap_scan0)(
        sz,
        sz,
        0,
        PIXEL_FORMAT_32BPP_PARGB,
        std::ptr::null(),
        &mut bmp,
    ) != 0
        || bmp.is_null()
    {
        return std::ptr::null_mut();
    }
    let mut gfx: *mut GpGraphics = std::ptr::null_mut();
    if (gdip().get_image_graphics)(bmp, &mut gfx) == 0 && !gfx.is_null() {
        (gdip().set_smoothing_mode)(gfx, SMOOTHING_MODE_HIGH_QUALITY);
        let r = RectF {
            X: 2.0,
            Y: 2.0,
            Width: 28.0,
            Height: 28.0,
        };
        if let Some(p) = create_round_rect_path(r.X, r.Y, r.Width, r.Height, 8.0) {
            let mut br: *mut GpLineGradient = std::ptr::null_mut();
            if (gdip().create_line_brush_rect_angle)(
                &r,
                argb(255, 72, 196, 255),
                argb(255, 139, 92, 246),
                135.0,
                FALSE,
                WRAP_MODE_TILE_FLIP_XY,
                &mut br,
            ) == 0
                && !br.is_null()
            {
                let _g = GpBrushGuard(br);
                (gdip().fill_path)(gfx, br, p.0);
            }
        }
        draw_round_rect(gfx, 2.0, 2.0, 28.0, 28.0, 8.0, argb(215, 255, 255, 255), 1.4);
        fill_round_rect(gfx, 7.0, 20.0, 18.0, 5.0, 2.5, argb(235, 255, 255, 255));
        (gdip().delete_graphics)(gfx);
    }
    let mut hicon: HICON = std::ptr::null_mut();
    (gdip().create_hicon_from_bitmap)(bmp, &mut hicon);
    (gdip().dispose_image)(bmp);
    hicon
}

unsafe extern "system" fn studio_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == 0x0081 {
        let cs = &*(lparam as *const crate::drawer::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return TRUE as LRESULT;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StudioWindow;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let studio = &mut *ptr;
    let notify = studio.notify_hwnd;

    match msg {
        WM_NCCALCSIZE if wparam != 0 => 0,
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lparam as i16) as i32,
                y: ((lparam >> 16) as i16) as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            let s = studio.scale;
            if pt.y >= 0 && pt.y <= (48.0 * s) as i32 && studio.hit_test_zone(pt.x, pt.y).is_none()
            {
                return HTCAPTION;
            }
            HTCLIENT
        }
        WM_PAINT => {
            studio.paint_now();
            0
        }
        WM_SETCURSOR => {
            let cur = if studio.hovered.is_some() {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(std::ptr::null_mut(), cur));
            TRUE as LRESULT
        }
        WM_MOUSEMOVE => {
            if !studio.tracking_mouse {
                studio.tracking_mouse = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            studio.handle_mouse_move(x, y);
            0
        }
        WM_MOUSELEAVE => {
            studio.tracking_mouse = false;
            if studio.hovered.is_some() {
                studio.hovered = None;
                studio.request_repaint();
            }
            0
        }
        WM_LBUTTONUP => {
            PostMessageW(notify, WM_APP_STUDIO_CLICK, 0, lparam);
            0
        }
        WM_CLOSE => {
            // Clicking Alt+F4 or taskbar close hides to tray cleanly; Quit & Restore exits app
            studio.hide_to_tray();
            0
        }
        WM_APP_TRAY => {
            PostMessageW(notify, WM_APP_TRAY, wparam, lparam);
            0
        }
        WM_APP_SHOW_STUDIO_IPC => {
            studio.show_and_focus();
            0
        }
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            restore_stock_taskbar();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
