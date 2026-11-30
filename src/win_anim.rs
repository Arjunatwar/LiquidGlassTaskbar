use crate::apps::primary_monitor_rects;
use crate::config::WindowAnimStyle;
use crate::win32::*;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

pub const ANIM_FWD_BASE: u32 = WM_APP + 0x4000;
const TIMER_WIN_ANIM: usize = 4;

#[derive(Clone)]
struct WindowSnapshot {
    w: i32,
    h: i32,
    pixels: Vec<u32>, // 32bpp premultiplied ARGB (top-down)
    last_rect: RECT,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActiveAnimMode {
    MinimizeGenie,
    MinimizeScale,
    RestoreGenie,
    RestoreScale,
    ZoomMorph,
}

struct ActiveAnim {
    mode: ActiveAnimMode,
    hwnd: HWND,
    need_activate_at_end: bool,
    activated_yet: bool,
    dwm_suppressed: bool,
    src_rect: RECT,
    dst_rect: RECT,
    snap: Option<WindowSnapshot>,
    t: f32,
    last_tick_secs: f64,
    duration_ms: f32,
}

pub struct WindowAnimator {
    pub hwnd: HWND,
    notify_hwnd: HWND,
    mem_dc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    dib_w: i32,
    dib_h: i32,
    dib_ox: i32,
    dib_oy: i32,
    mon_rect: RECT,
    timer_running: bool,
    hi_res_held: bool,
    visible: bool,
    active: Option<ActiveAnim>,
    snapshots: HashMap<isize, WindowSnapshot>,
    tracked_states: HashMap<isize, (bool, RECT)>, // (is_zoomed, rect)
    suppressed_hwnds: HashSet<isize>,
}

impl Drop for WindowAnimator {
    fn drop(&mut self) {
        if let Some(ref a) = self.active {
            if a.dwm_suppressed && unsafe { IsWindow(a.hwnd) } != 0 {
                set_dwm_transitions_disabled(a.hwnd, false);
            }
        }
        self.stop_anim();
        self.release_dib();
        if !self.mem_dc.is_null() {
            unsafe { DeleteDC(self.mem_dc) };
            self.mem_dc = std::ptr::null_mut();
        }
        if !self.hwnd.is_null() {
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = std::ptr::null_mut();
        }
    }
}

impl WindowAnimator {
    pub fn new(hinstance: HINSTANCE, notify_hwnd: HWND) -> Box<Self> {
        let mem_dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        let (mon_rect, _) = primary_monitor_rects();
        let mut anim = Box::new(Self {
            hwnd: std::ptr::null_mut(),
            notify_hwnd,
            mem_dc,
            hbmp: std::ptr::null_mut(),
            old_obj: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            dib_w: 0,
            dib_h: 0,
            dib_ox: mon_rect.left,
            dib_oy: mon_rect.top,
            mon_rect,
            timer_running: false,
            hi_res_held: false,
            visible: false,
            active: None,
            snapshots: HashMap::new(),
            tracked_states: HashMap::new(),
            suppressed_hwnds: HashSet::new(),
        });

        unsafe {
            let cls = to_wide("LGWindowAnimator");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(anim_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: cls.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);

            let ptr = &mut *anim as *mut WindowAnimator as *mut c_void;
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                cls.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                mon_rect.left,
                mon_rect.top,
                16,
                16,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                ptr,
            );
            anim.hwnd = hwnd;
        }
        anim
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
            self.dib_w = 0;
            self.dib_h = 0;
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

    fn stop_anim(&mut self) {
        if let Some(a) = self.active.take() {
            if a.dwm_suppressed && unsafe { IsWindow(a.hwnd) } != 0 {
                set_dwm_transitions_disabled(a.hwnd, false);
            }
            self.suppressed_hwnds.remove(&(a.hwnd as isize));
        }
        if self.timer_running {
            unsafe { KillTimer(self.hwnd, TIMER_WIN_ANIM) };
            self.timer_running = false;
        }
        if self.hi_res_held {
            release_high_res_timer();
            self.hi_res_held = false;
        }
        if self.visible {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }

    pub fn update_tracked_windows(&mut self, live_hwnds: &[HWND]) {
        // Track window bounds cheaply (<0.1ms); avoid heavy synchronous PrintWindow stalls here.
        self.tracked_states.retain(|k, _| unsafe { IsWindow(*k as HWND) } != 0);
        for &hw in live_hwnds {
            if unsafe { IsIconic(hw) } != 0 || unsafe { IsWindowVisible(hw) } == 0 {
                continue;
            }
            if let Some(r) = dwm_extended_frame_bounds(hw) {
                let zoomed = unsafe { IsZoomed(hw) != 0 };
                self.tracked_states.insert(hw as isize, (zoomed, r));
            }
        }
        if self.snapshots.len() > 24 {
            self.snapshots.retain(|k, _| unsafe { IsWindow(*k as HWND) } != 0);
        }
    }

    pub fn refresh_foreground_snapshot(&mut self, hwnd: HWND) {
        if hwnd.is_null() || unsafe { IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 } {
            return;
        }
        if let Some(r) = dwm_extended_frame_bounds(hwnd) {
            let zoomed = unsafe { IsZoomed(hwnd) != 0 };
            self.tracked_states.insert(hwnd as isize, (zoomed, r));
        }
    }

    /// Mac-style animated minimize triggered directly from our Dock or menu.
    pub fn animate_minimize_hwnd(
        &mut self,
        hwnd: HWND,
        icon_rect: RECT,
        style: WindowAnimStyle,
    ) {
        if unsafe { IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 } {
            return;
        }
        if style == WindowAnimStyle::Off {
            unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            return;
        }

        let snap = capture_window_snapshot(hwnd);
        let src_rect = snap
            .as_ref()
            .map(|s| s.last_rect)
            .or_else(|| dwm_extended_frame_bounds(hwnd))
            .unwrap_or(icon_rect);
        if let Some(ref s) = snap {
            self.snapshots.insert(hwnd as isize, s.clone());
        }

        self.suppressed_hwnds.insert(hwnd as isize);
        set_dwm_transitions_disabled(hwnd, true);
        unsafe { ShowWindow(hwnd, SW_MINIMIZE) };

        let mode = match style {
            WindowAnimStyle::Genie => ActiveAnimMode::MinimizeGenie,
            _ => ActiveAnimMode::MinimizeScale,
        };
        self.begin_overlay_anim(ActiveAnim {
            mode,
            hwnd,
            need_activate_at_end: false,
            activated_yet: true,
            dwm_suppressed: true,
            src_rect,
            dst_rect: icon_rect,
            snap,
            t: 0.0,
            last_tick_secs: qpc_now_secs(),
            duration_ms: if mode == ActiveAnimMode::MinimizeGenie {
                260.0
            } else {
                205.0
            },
        });
    }

    /// Mac-style animated unminimize / restore rising out of the exact Dock icon.
    pub fn animate_restore_and_activate(
        &mut self,
        hwnd: HWND,
        icon_rect: RECT,
        style: WindowAnimStyle,
    ) {
        if unsafe { IsWindow(hwnd) == 0 } {
            return;
        }
        if style == WindowAnimStyle::Off || unsafe { IsIconic(hwnd) == 0 } {
            unsafe { crate::apps::activate_hwnd(hwnd) };
            return;
        }

        let snap = self.snapshots.get(&(hwnd as isize)).cloned();
        let dst_rect = snap
            .as_ref()
            .map(|s| s.last_rect)
            .or_else(|| self.tracked_states.get(&(hwnd as isize)).map(|v| v.1))
            .unwrap_or_else(|| {
                let (mon, work) = primary_monitor_rects();
                let w = ((work.right - work.left) as f32 * 0.65) as i32;
                let h = ((work.bottom - work.top) as f32 * 0.68) as i32;
                RECT {
                    left: mon.left + ((mon.right - mon.left) - w) / 2,
                    top: work.top + 36,
                    right: mon.left + ((mon.right - mon.left) + w) / 2,
                    bottom: work.top + 36 + h,
                }
            });

        self.suppressed_hwnds.insert(hwnd as isize);
        let mode = match style {
            WindowAnimStyle::Genie => ActiveAnimMode::RestoreGenie,
            _ => ActiveAnimMode::RestoreScale,
        };
        self.begin_overlay_anim(ActiveAnim {
            mode,
            hwnd,
            need_activate_at_end: true,
            activated_yet: false,
            dwm_suppressed: false,
            src_rect: icon_rect,
            dst_rect,
            snap,
            t: 0.0,
            last_tick_secs: qpc_now_secs(),
            duration_ms: if mode == ActiveAnimMode::RestoreGenie {
                250.0
            } else {
                200.0
            },
        });
    }

    /// Mac-style smooth Maximize / Restore transition (toggles IsZoomed seamlessly).
    pub fn animate_toggle_maximize(&mut self, hwnd: HWND, style: WindowAnimStyle) {
        if unsafe { IsWindow(hwnd) == 0 } {
            return;
        }
        let was_zoomed = unsafe { IsZoomed(hwnd) != 0 };
        let next_cmd = if was_zoomed {
            SW_RESTORE
        } else {
            SW_SHOWMAXIMIZED
        };

        if style == WindowAnimStyle::Off {
            unsafe {
                ShowWindow(hwnd, next_cmd);
                crate::apps::activate_hwnd(hwnd);
            }
            return;
        }

        let snap = capture_window_snapshot(hwnd);
        let from_rect = snap
            .as_ref()
            .map(|s| s.last_rect)
            .or_else(|| dwm_extended_frame_bounds(hwnd))
            .unwrap_or_default();

        self.suppressed_hwnds.insert(hwnd as isize);
        set_dwm_transitions_disabled(hwnd, true);
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            ShowWindow(hwnd, next_cmd);
            SetForegroundWindow(hwnd);
        }
        let to_rect = dwm_extended_frame_bounds(hwnd).unwrap_or(from_rect);
        self.tracked_states
            .insert(hwnd as isize, (!was_zoomed, to_rect));

        if from_rect.right > from_rect.left && to_rect.right > to_rect.left {
            self.begin_overlay_anim(ActiveAnim {
                mode: ActiveAnimMode::ZoomMorph,
                hwnd,
                need_activate_at_end: false,
                activated_yet: true,
                dwm_suppressed: true,
                src_rect: from_rect,
                dst_rect: to_rect,
                snap,
                t: 0.0,
                last_tick_secs: qpc_now_secs(),
                duration_ms: 195.0,
            });
        } else {
            set_dwm_transitions_disabled(hwnd, false);
            self.suppressed_hwnds.remove(&(hwnd as isize));
        }
    }

    /// Handles external WinEvent minimize/maximize events triggered by native titlebar buttons.
    #[allow(dead_code)]
    pub fn on_external_win_event(
        &mut self,
        event: u32,
        hwnd: HWND,
        icon_rect: Option<RECT>,
        style: WindowAnimStyle,
    ) {
        if style == WindowAnimStyle::Off || hwnd.is_null() {
            return;
        }
        let key = hwnd as isize;
        if self.suppressed_hwnds.contains(&key) {
            return;
        }

        match event {
            EVENT_SYSTEM_MINIMIZESTART => {
                let target_icon = match icon_rect {
                    Some(r) => r,
                    None => return,
                };
                let snap = self.snapshots.get(&key).cloned().or_else(|| capture_window_snapshot(hwnd));
                let src_rect = snap
                    .as_ref()
                    .map(|s| s.last_rect)
                    .or_else(|| self.tracked_states.get(&key).map(|v| v.1))
                    .unwrap_or(target_icon);
                if src_rect.right - src_rect.left < 60 {
                    return;
                }
                let mode = match style {
                    WindowAnimStyle::Genie => ActiveAnimMode::MinimizeGenie,
                    _ => ActiveAnimMode::MinimizeScale,
                };
                self.begin_overlay_anim(ActiveAnim {
                    mode,
                    hwnd,
                    need_activate_at_end: false,
                    activated_yet: true,
                    dwm_suppressed: false,
                    src_rect,
                    dst_rect: target_icon,
                    snap,
                    t: 0.0,
                    last_tick_secs: qpc_now_secs(),
                    duration_ms: 230.0,
                });
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                if unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 } {
                    return;
                }
                let now_zoomed = unsafe { IsZoomed(hwnd) != 0 };
                let Some(now_rect) = dwm_extended_frame_bounds(hwnd) else {
                    return;
                };
                if let Some((prev_zoomed, prev_rect)) = self.tracked_states.insert(key, (now_zoomed, now_rect)) {
                    if prev_zoomed != now_zoomed
                        && (prev_rect.right - prev_rect.left) > 80
                        && (now_rect.right - now_rect.left) > 80
                        && self.active.is_none()
                    {
                        let snap = capture_window_snapshot(hwnd)
                            .or_else(|| self.snapshots.get(&key).cloned());
                        self.begin_overlay_anim(ActiveAnim {
                            mode: ActiveAnimMode::ZoomMorph,
                            hwnd,
                            need_activate_at_end: false,
                            activated_yet: true,
                            dwm_suppressed: false,
                            src_rect: prev_rect,
                            dst_rect: now_rect,
                            snap,
                            t: 0.0,
                            last_tick_secs: qpc_now_secs(),
                            duration_ms: 195.0,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn begin_overlay_anim(&mut self, anim: ActiveAnim) {
        self.stop_anim();
        let (mon, _) = primary_monitor_rects();
        self.mon_rect = mon;
        // Size the overlay & DIB tightly to the union of source & destination rects (+18px margin)
        // instead of clearing/uploading a full 1920x1080 surface every frame.
        let ux0 = (anim.src_rect.left.min(anim.dst_rect.left) - 18).max(mon.left);
        let uy0 = (anim.src_rect.top.min(anim.dst_rect.top) - 18).max(mon.top);
        let ux1 = (anim.src_rect.right.max(anim.dst_rect.right) + 18).min(mon.right);
        let uy1 = (anim.src_rect.bottom.max(anim.dst_rect.bottom) + 18).min(mon.bottom);
        let w = (ux1 - ux0).max(16);
        let h = (uy1 - uy0).max(16);
        self.dib_ox = ux0;
        self.dib_oy = uy0;
        if !self.ensure_dib(w, h) {
            if anim.dwm_suppressed && unsafe { IsWindow(anim.hwnd) } != 0 {
                set_dwm_transitions_disabled(anim.hwnd, false);
            }
            if anim.need_activate_at_end {
                unsafe { crate::apps::activate_hwnd(anim.hwnd) };
            }
            return;
        }
        self.active = Some(anim);
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                ux0,
                uy0,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.visible = true;
        self.render_frame();
        if !self.timer_running {
            self.timer_running = true;
            if !self.hi_res_held {
                acquire_high_res_timer();
                self.hi_res_held = true;
            }
            unsafe { SetTimer(self.hwnd, TIMER_WIN_ANIM, 8, std::ptr::null()) };
        }
    }

    pub fn handle_timer_tick(&mut self) {
        let Some(ref mut a) = self.active else {
            self.stop_anim();
            return;
        };
        let now_s = qpc_now_secs();
        let dt = ((now_s - a.last_tick_secs).clamp(0.002, 0.045) * 1000.0) as f32;
        a.last_tick_secs = now_s;
        a.t = (a.t + dt / a.duration_ms).min(1.0);

        if a.need_activate_at_end && !a.activated_yet && a.t >= 0.80 {
            a.activated_yet = true;
            a.dwm_suppressed = true;
            set_dwm_transitions_disabled(a.hwnd, true);
            unsafe { crate::apps::activate_hwnd(a.hwnd) };
        }

        if a.t >= 1.0 {
            self.stop_anim();
        } else {
            self.render_frame();
        }
    }

    fn render_frame(&mut self) {
        let Some(ref a) = self.active else {
            return;
        };
        let w = self.dib_w;
        let h = self.dib_h;
        if w <= 0 || h <= 0 || self.bits.is_null() {
            return;
        }

        let ox = self.dib_ox;
        let oy = self.dib_oy;
        let pixel_count = (w * h) as usize;
        let dst_buf = unsafe { std::slice::from_raw_parts_mut(self.bits as *mut u32, pixel_count) };
        dst_buf.fill(0);

        let p = ease_in_out_cubic(a.t);
        let fade_tail = if a.need_activate_at_end && a.t >= 0.80 {
            1.0 - ((a.t - 0.80) / 0.20).clamp(0.0, 1.0)
        } else if a.mode == ActiveAnimMode::ZoomMorph {
            1.0 - ((a.t - 0.72) / 0.28).clamp(0.0, 1.0) * 0.9
        } else if a.t > 0.86 {
            1.0 - ((a.t - 0.86) / 0.14).clamp(0.0, 1.0) * 0.75
        } else {
            1.0
        };

        match a.mode {
            ActiveAnimMode::MinimizeGenie => {
                draw_genie_frame(
                    dst_buf,
                    w,
                    h,
                    ox,
                    oy,
                    a.src_rect,
                    a.dst_rect,
                    a.snap.as_ref(),
                    p,
                    fade_tail,
                );
            }
            ActiveAnimMode::RestoreGenie => {
                draw_genie_frame(
                    dst_buf,
                    w,
                    h,
                    ox,
                    oy,
                    a.dst_rect,
                    a.src_rect,
                    a.snap.as_ref(),
                    1.0 - ease_out_cubic(a.t),
                    fade_tail,
                );
            }
            ActiveAnimMode::MinimizeScale | ActiveAnimMode::RestoreScale => {
                let prog = if a.mode == ActiveAnimMode::MinimizeScale {
                    p
                } else {
                    1.0 - ease_out_back_soft(a.t)
                };
                let cur = lerp_rect(a.src_rect, a.dst_rect, prog);
                draw_scaled_frame(
                    dst_buf,
                    w,
                    h,
                    ox,
                    oy,
                    cur,
                    a.snap.as_ref(),
                    fade_tail * (1.0 - prog * 0.25),
                    false,
                );
            }
            ActiveAnimMode::ZoomMorph => {
                let ease = ease_out_quint(a.t);
                let cur = lerp_rect(a.src_rect, a.dst_rect, ease);
                draw_scaled_frame(
                    dst_buf,
                    w,
                    h,
                    ox,
                    oy,
                    cur,
                    a.snap.as_ref(),
                    fade_tail * 0.82,
                    true,
                );
            }
        }

        unsafe {
            let pt_dst = POINT { x: ox, y: oy };
            let sz = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA,
            };
            UpdateLayeredWindow(
                self.hwnd,
                std::ptr::null_mut(),
                &pt_dst,
                &sz,
                self.mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
}

/// Fast Mac Genie Funnel mesh warp renderer (direct 32bpp PARGB scanline blitter).
fn draw_genie_frame(
    dst: &mut [u32],
    w: i32,
    h: i32,
    ox: i32,
    oy: i32,
    win_rect: RECT,
    icon_rect: RECT,
    snap: Option<&WindowSnapshot>,
    progress: f32, // 0.0 = full window, 1.0 = tucked into dock icon
    alpha_mul: f32,
) {
    let p = progress.clamp(0.0, 1.0);
    // Stage 1 (0..0.34): funnel bottom sides inward; Stage 2 (0.18..1.0): slide down into dock
    let slide = ((p - 0.16) / 0.84).clamp(0.0, 1.0);
    let slide_ease = slide * slide * (3.0 - 2.0 * slide);
    let squeeze = (p / 0.42).clamp(0.0, 1.0);

    let win_l = (win_rect.left - ox) as f32;
    let win_r = (win_rect.right - ox) as f32;
    let win_t = (win_rect.top - oy) as f32;
    let win_b = (win_rect.bottom - oy) as f32;

    let ico_l = (icon_rect.left - ox) as f32;
    let ico_r = (icon_rect.right - ox) as f32;
    let ico_t = (icon_rect.top - oy) as f32;
    let ico_b = (icon_rect.bottom - oy) as f32;

    let cur_t = lerp(win_t, ico_t, slide_ease);
    let cur_b = lerp(win_b, ico_b, (p * 1.45).clamp(0.0, 1.0)).min(ico_b);
    if cur_b - cur_t < 2.0 {
        return;
    }

    let funnel_l = lerp(win_l, ico_l, squeeze);
    let funnel_r = lerp(win_r, ico_r, squeeze);

    let y_start = (cur_t.floor() as i32).max(0);
    let y_end = (cur_b.ceil() as i32).min(h - 1);
    let span_h = (cur_b - cur_t).max(1.0);
    let alpha_u = (alpha_mul.clamp(0.0, 1.0) * 255.0).round() as u32;

    for y in y_start..=y_end {
        // normalized screen position between cur_t and cur_b
        let v_screen = ((y as f32 - cur_t) / span_h).clamp(0.0, 1.0);
        // Absolute progress toward dock edge drives horizontal Bezier S-curve
        let v_glob = ((y as f32 - win_t) / (ico_b - win_t).max(1.0)).clamp(0.0, 1.0);
        let s_curve = v_glob * v_glob * (3.0 - 2.0 * v_glob);

        let left_f = lerp(win_l, funnel_l, s_curve * squeeze + slide_ease * (1.0 - squeeze));
        let right_f = lerp(win_r, funnel_r, s_curve * squeeze + slide_ease * (1.0 - squeeze));
        let row_w = right_f - left_f;
        if row_w < 2.0 {
            continue;
        }

        let x_start = (left_f.floor() as i32).max(0);
        let x_end = (right_f.ceil() as i32).min(w - 1);
        let row_offset = (y * w) as usize;

        // Texture vertical sampling mapped cleanly from full height (compressed slightly toward top tail)
        let tex_v = v_screen.powf(1.0 + slide_ease * 0.25);

        if let Some(s) = snap {
            let sy = ((tex_v * (s.h - 1) as f32).round() as i32).clamp(0, s.h - 1);
            let srow = &s.pixels[(sy * s.w) as usize..((sy + 1) * s.w) as usize];
            let sw_f = (s.w - 1) as f32;
            let step_u = sw_f / row_w;
            let mut u = ((x_start as f32 - left_f) * step_u).max(0.0);

            for x in x_start..=x_end {
                let sx = (u as i32).clamp(0, s.w - 1);
                let mut px = srow[sx as usize];
                // Feather 1.5px along side edges for anti-aliased liquid curve
                let d_edge = ((x as f32 - left_f).min(right_f - x as f32)).clamp(0.0, 1.5);
                let a = ((d_edge / 1.5) * alpha_u as f32).round() as u32;
                // Subtle glass bevel glow on left/right funnel walls
                if x <= x_start + 1 || x >= x_end - 1 {
                    px = blend_white_tint(px, 60);
                }
                if a > 0 && a < 255 {
                    px = scale_pargb(px, a);
                } else if a == 0 {
                    px = 0;
                }
                dst[row_offset + x as usize] = px;
                u += step_u;
            }
        } else {
            // Clean frosted glass placeholder sheet when snapshot isn't cached
            let col = glass_fallback_pixel(v_screen, alpha_u);
            for x in x_start..=x_end {
                let edge = x == x_start || x == x_end || y == y_start || y == y_end;
                dst[row_offset + x as usize] = if edge {
                    glass_rim_pixel(alpha_u)
                } else {
                    col
                };
            }
        }
    }
}

fn draw_scaled_frame(
    dst: &mut [u32],
    w: i32,
    h: i32,
    ox: i32,
    oy: i32,
    rect: RECT,
    snap: Option<&WindowSnapshot>,
    alpha_mul: f32,
    is_zoom: bool,
) {
    let l = rect.left - ox;
    let t = rect.top - oy;
    let rw = (rect.right - rect.left).max(2);
    let rh = (rect.bottom - rect.top).max(2);

    let x0 = l.max(0);
    let y0 = t.max(0);
    let x1 = (l + rw - 1).min(w - 1);
    let y1 = (t + rh - 1).min(h - 1);
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let alpha_u = (alpha_mul.clamp(0.0, 1.0) * 255.0).round() as u32;
    let rad = 10.0f32.min(rw as f32 * 0.25).min(rh as f32 * 0.25);

    for y in y0..=y1 {
        let fy = (y - t) as f32 + 0.5;
        let v = fy / rh as f32;
        let dy_corner = if fy < rad {
            rad - fy
        } else if fy > rh as f32 - rad {
            fy - (rh as f32 - rad)
        } else {
            0.0
        };
        let row_offset = (y * w) as usize;

        if let Some(s) = snap {
            let sy = ((v * (s.h - 1) as f32).round() as i32).clamp(0, s.h - 1);
            let srow = &s.pixels[(sy * s.w) as usize..((sy + 1) * s.w) as usize];
            for x in x0..=x1 {
                let fx = (x - l) as f32 + 0.5;
                if dy_corner > 0.0 {
                    let dx_corner = if fx < rad {
                        rad - fx
                    } else if fx > rw as f32 - rad {
                        fx - (rw as f32 - rad)
                    } else {
                        0.0
                    };
                    if dx_corner > 0.0 && (dx_corner * dx_corner + dy_corner * dy_corner) > rad * rad {
                        continue;
                    }
                }
                let sx = (((fx / rw as f32) * (s.w - 1) as f32).round() as i32).clamp(0, s.w - 1);
                let mut px = srow[sx as usize];
                if is_zoom && (y - t < 2 || y - t >= rh - 2 || x - l < 2 || x - l >= rw - 2) {
                    px = blend_white_tint(px, 110);
                }
                if alpha_u < 255 {
                    px = scale_pargb(px, alpha_u);
                }
                dst[row_offset + x as usize] = px;
            }
        } else {
            let col = glass_fallback_pixel(v, alpha_u);
            let rim = glass_rim_pixel(alpha_u);
            for x in x0..=x1 {
                let fx = (x - l) as f32 + 0.5;
                if dy_corner > 0.0 {
                    let dx_corner = if fx < rad {
                        rad - fx
                    } else if fx > rw as f32 - rad {
                        fx - (rw as f32 - rad)
                    } else {
                        0.0
                    };
                    if dx_corner > 0.0 && (dx_corner * dx_corner + dy_corner * dy_corner) > rad * rad {
                        continue;
                    }
                }
                let is_rim = x - l < 2 || x - l >= rw - 2 || y - t < 2 || y - t >= rh - 2;
                dst[row_offset + x as usize] = if is_rim { rim } else { col };
            }
        }
    }
}

#[inline]
fn scale_pargb(px: u32, alpha: u32) -> u32 {
    let a = ((px >> 24) * alpha) / 255;
    let r = (((px >> 16) & 0xFF) * alpha) / 255;
    let g = (((px >> 8) & 0xFF) * alpha) / 255;
    let b = ((px & 0xFF) * alpha) / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
fn blend_white_tint(px: u32, amt: u32) -> u32 {
    let a = (px >> 24).max(amt);
    let r = (((px >> 16) & 0xFF) + amt).min(255);
    let g = (((px >> 8) & 0xFF) + amt).min(255);
    let b = ((px & 0xFF) + amt).min(255);
    (a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
fn glass_fallback_pixel(v: f32, alpha_u: u32) -> u32 {
    let base_a = ((145.0 - v * 35.0) * (alpha_u as f32 / 255.0)).round() as u32;
    let r = ((180.0 * base_a as f32) / 255.0).round() as u32;
    let g = ((215.0 * base_a as f32) / 255.0).round() as u32;
    let b = ((245.0 * base_a as f32) / 255.0).round() as u32;
    (base_a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
fn glass_rim_pixel(alpha_u: u32) -> u32 {
    let a = (210 * alpha_u / 255).min(255);
    (a << 24) | (a << 16) | (a << 8) | a
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp_rect(a: RECT, b: RECT, t: f32) -> RECT {
    RECT {
        left: lerp(a.left as f32, b.left as f32, t).round() as i32,
        top: lerp(a.top as f32, b.top as f32, t).round() as i32,
        right: lerp(a.right as f32, b.right as f32, t).round() as i32,
        bottom: lerp(a.bottom as f32, b.bottom as f32, t).round() as i32,
    }
}

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[inline]
fn ease_out_quint(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(5)
}

#[inline]
fn ease_out_back_soft(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 0.65;
    let c3 = c1 + 1.0;
    (1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)).clamp(0.0, 1.04)
}

fn capture_window_snapshot(hwnd: HWND) -> Option<WindowSnapshot> {
    unsafe {
        if IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr) == 0 || wr.right <= wr.left || wr.bottom <= wr.top {
            return None;
        }
        let vis = dwm_extended_frame_bounds(hwnd).unwrap_or(wr);
        let fw = (wr.right - wr.left).clamp(16, 3840);
        let fh = (wr.bottom - wr.top).clamp(16, 2160);

        let screen_dc = GetDC(std::ptr::null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = fw;
        bi.bmiHeader.biHeight = -fh;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(mem_dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            if !hbmp.is_null() {
                DeleteObject(hbmp);
            }
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            return None;
        }
        let old = SelectObject(mem_dc, hbmp);
        std::ptr::write_bytes(bits, 0, (fw * fh * 4) as usize);

        // Fast path (~1.5ms): if the window is currently foreground, capture directly from the screen DC
        // via BitBlt rather than stalling another app's compositor with synchronous PrintWindow (40-120ms).
        let is_fg = GetForegroundWindow() == hwnd;
        let mut captured = false;
        let src_u32 = std::slice::from_raw_parts(bits as *const u32, (fw * fh) as usize);
        if is_fg {
            let ox = (vis.left - wr.left).max(0);
            let oy = (vis.top - wr.top).max(0);
            let cw = (vis.right - vis.left).min(fw - ox).max(1);
            let ch = (vis.bottom - vis.top).min(fh - oy).max(1);
            if BitBlt(mem_dc, ox, oy, cw, ch, screen_dc, vis.left, vis.top, SRCCOPY) != 0 {
                captured = src_u32
                    .iter()
                    .step_by(((fw * fh) as usize / 64).max(1))
                    .any(|&p| (p & 0x00FF_FFFF) != 0);
            }
        }
        if !captured {
            captured = PrintWindow(hwnd, mem_dc, PW_RENDERFULLCONTENT) != 0;
            if captured {
                let sample = src_u32
                    .iter()
                    .step_by(((fw * fh) as usize / 64).max(1))
                    .any(|&p| (p & 0x00FF_FFFF) != 0);
                if !sample {
                    captured = false;
                }
            }
        }
        if !captured {
            // Fallback to screen DC BitBlt of the extended frame area
            let ox = (vis.left - wr.left).max(0);
            let oy = (vis.top - wr.top).max(0);
            let cw = (vis.right - vis.left).min(fw - ox).max(1);
            let ch = (vis.bottom - vis.top).min(fh - oy).max(1);
            BitBlt(mem_dc, ox, oy, cw, ch, screen_dc, vis.left, vis.top, SRCCOPY);
        }
        GdiFlush();

        // Crop invisible border to extended frame bounds & downsample to <= 460px for rapid Genie warp
        let cx0 = (vis.left - wr.left).clamp(0, fw - 1);
        let cy0 = (vis.top - wr.top).clamp(0, fh - 1);
        let cw = (vis.right - vis.left).clamp(1, fw - cx0);
        let ch = (vis.bottom - vis.top).clamp(1, fh - cy0);

        let scale_down = (460.0 / cw.max(ch) as f32).min(1.0);
        let tw = ((cw as f32 * scale_down).round() as i32).max(24);
        let th = ((ch as f32 * scale_down).round() as i32).max(24);
        let mut pixels = vec![0u32; (tw * th) as usize];

        for ty in 0..th {
            let sy = cy0 + ((ty as f32 + 0.5) / th as f32 * ch as f32) as i32;
            let sy = sy.clamp(0, fh - 1);
            for tx in 0..tw {
                let sx = cx0 + ((tx as f32 + 0.5) / tw as f32 * cw as f32) as i32;
                let sx = sx.clamp(0, fw - 1);
                let raw = src_u32[(sy * fw + sx) as usize];
                pixels[(ty * tw + tx) as usize] = 0xFF00_0000 | (raw & 0x00FF_FFFF);
            }
        }

        SelectObject(mem_dc, old);
        DeleteObject(hbmp);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);

        Some(WindowSnapshot {
            w: tw,
            h: th,
            pixels,
            last_rect: vis,
        })
    }
}

unsafe extern "system" fn anim_wnd_proc(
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowAnimator;
    if !ptr.is_null() {
        let notify = (*ptr).notify_hwnd;
        if msg == WM_TIMER && wparam == TIMER_WIN_ANIM {
            PostMessageW(notify, ANIM_FWD_BASE + TIMER_WIN_ANIM as u32, 0, 0);
            return 0;
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
