#![allow(non_snake_case, non_camel_case_types, dead_code)]

use crate::win32::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::sync::{Mutex, OnceLock};

pub const WM_APP_HW_REFRESH: u32 = WM_APP + 41;

// ---------------------------------------------------------------------------
// 1. Desktop Work Area Reservation & Open-Window Non-Collision
// ---------------------------------------------------------------------------

static SEEN_FITTED_HWNDS: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
static CURRENT_SAFE_BOTTOM: OnceLock<Mutex<Option<(RECT, RECT)>>> = OnceLock::new(); // (mon_rect, reserved_work)

fn seen_hw_map() -> &'static Mutex<HashSet<isize>> {
    SEEN_FITTED_HWNDS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn reserved_state() -> &'static Mutex<Option<(RECT, RECT)>> {
    CURRENT_SAFE_BOTTOM.get_or_init(|| Mutex::new(None))
}

pub fn reset_fitted_window_tracking() {
    if let Ok(mut set) = seen_hw_map().lock() {
        set.clear();
    }
}

pub fn reserve_work_area_and_fit_windows(
    mon_rect: RECT,
    fixed_safe_bottom: i32,
    force_fit_all: bool,
    own_hwnds: &[HWND],
) {
    let orig = get_original_work_area_rect().unwrap_or(mon_rect);
    // Only apply to the primary monitor containing orig
    if orig.right <= mon_rect.left || orig.left >= mon_rect.right {
        return;
    }

    let clamped_bottom = fixed_safe_bottom.clamp(orig.top + 260, orig.bottom);
    let target = RECT {
        left: orig.left,
        top: orig.top,
        right: orig.right,
        bottom: orig.bottom.min(clamped_bottom),
    };

    let prev = reserved_state().lock().ok().and_then(|g| *g);
    if !force_fit_all && prev == Some((mon_rect, target)) {
        return;
    }

    if let Ok(mut g) = reserved_state().lock() {
        *g = Some((mon_rect, target));
    }

    let cur = capture_work_area_rect().map(|[l, t, r, b]| RECT {
        left: l,
        top: t,
        right: r,
        bottom: b,
    });
    let wa_changed = cur != Some(target);
    if wa_changed {
        if set_system_work_area_fast(target) {
            mark_work_area_modified(true);
            notify_non_shell_windows_work_area();
        }
    }

    if wa_changed || force_fit_all || prev != Some((mon_rect, target)) {
        reset_fitted_window_tracking();
        fit_open_windows_above_workarea(mon_rect, target, own_hwnds);
    }
}

pub fn release_reserved_work_area() {
    let was_reserved = reserved_state()
        .lock()
        .ok()
        .and_then(|mut g| g.take())
        .is_some();
    if !was_reserved {
        return;
    }
    reset_fitted_window_tracking();
    restore_work_area_if_modified();
}

pub fn fit_newly_shown_window(hwnd: HWND, own_hwnds: &[HWND]) {
    if hwnd.is_null() || own_hwnds.contains(&hwnd) {
        return;
    }
    let state = reserved_state().lock().ok().and_then(|g| *g);
    let Some((mon_rect, target)) = state else {
        return;
    };
    let should_try = seen_hw_map()
        .lock()
        .map(|set| !set.contains(&(hwnd as isize)))
        .unwrap_or(false);
    if !should_try {
        return;
    }
    fit_single_window(hwnd, mon_rect, target, own_hwnds, true);
}

struct FitEnumCtx<'a> {
    mon_rect: RECT,
    target: RECT,
    own_hwnds: &'a [HWND],
    own_pid: u32,
}

unsafe extern "system" fn fit_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &*(lparam as *const FitEnumCtx<'_>);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 && pid == ctx.own_pid {
        return TRUE;
    }
    fit_single_window(hwnd, ctx.mon_rect, ctx.target, ctx.own_hwnds, true);
    TRUE
}

fn fit_open_windows_above_workarea(mon_rect: RECT, target: RECT, own_hwnds: &[HWND]) {
    let own_pid = unsafe { GetCurrentProcessId() };
    let ctx = FitEnumCtx {
        mon_rect,
        target,
        own_hwnds,
        own_pid,
    };
    unsafe {
        EnumWindows(fit_enum_proc, &ctx as *const FitEnumCtx<'_> as LPARAM);
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
}

fn fit_single_window(
    hwnd: HWND,
    mon_rect: RECT,
    target: RECT,
    own_hwnds: &[HWND],
    record_seen: bool,
) {
    unsafe {
        if IsWindow(hwnd) == 0
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || dwm_is_cloaked(hwnd)
            || own_hwnds.contains(&hwnd)
        {
            return;
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
            return;
        }
        if (ex_style & WS_EX_NOACTIVATE) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
            return;
        }
        let owner = GetWindow(hwnd, GW_OWNER);
        if !owner.is_null() && (ex_style & WS_EX_APPWINDOW) == 0 {
            return;
        }

        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let zoomed = IsZoomed(hwnd) != 0;
        if !zoomed && (style & WS_THICKFRAME) == 0 {
            return;
        }

        let mut cls_buf = [0u16; 96];
        let clen = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        let cls = from_wide_slice(&cls_buf[..clen.max(0) as usize]);
        if matches!(
            cls.as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Progman"
                | "WorkerW"
                | "Windows.UI.Core.CoreWindow"
                | "ForegroundStaging"
                | "ApplicationManager_DesktopShellWindow"
                | "EdgeUiInputTopWndClass"
                | "#32768"
                | "tooltips_class32"
        ) {
            return;
        }

        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr) == 0 || wr.right <= wr.left || wr.bottom <= wr.top {
            return;
        }
        let vis = dwm_extended_frame_bounds(hwnd).unwrap_or(wr);

        // Must live mostly on the target monitor
        let overlap_w = (vis.right.min(mon_rect.right) - vis.left.max(mon_rect.left)).max(0);
        if overlap_w < 80 {
            return;
        }

        // Never shrink fullscreen borderless video/game windows!
        if !zoomed
            && vis.left <= mon_rect.left
            && vis.top <= mon_rect.top
            && vis.right >= mon_rect.right
            && vis.bottom >= mon_rect.bottom
        {
            return;
        }

        if record_seen {
            if let Ok(mut set) = seen_hw_map().lock() {
                set.insert(hwnd as isize);
            }
        }

        // Leave generous 4px tolerance so DWM rounded-corner / border rounding never triggers
        // repetitive resizes.
        if vis.bottom <= target.bottom + 4 || vis.top >= target.bottom - 90 {
            return;
        }

        let pad_top = (vis.top - wr.top).max(0);
        let pad_bottom = (wr.bottom - vis.bottom).max(0);
        let avail_h = (target.bottom - target.top).max(240);

        if zoomed {
            // Maximized windows already obey SPI_SETWORKAREA natively once notified via WM_SETTINGCHANGE.
            // Never call SetWindowPos on a WS_MAXIMIZE window unless it is severely overhanging (>12px),
            // and never fight it repeatedly.
            if vis.bottom > target.bottom + 12 {
                PostMessageW(hwnd, WM_SETTINGCHANGE, SPI_SETWORKAREA as WPARAM, 0);
            }
            return;
        }

        let cur_vis_h = vis.bottom - vis.top;
        let overlap = vis.bottom - target.bottom;
        if vis.top > target.top + 48 && vis.top - overlap >= target.top && cur_vis_h <= avail_h {
            // Floating window positioned low: slide upward cleanly without shrinking
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                wr.left,
                wr.top - overlap,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        } else {
            let next_top = if vis.top < target.top {
                target.top - pad_top
            } else {
                wr.top
            };
            let next_vis_top = next_top + pad_top;
            let new_h = (target.bottom - next_vis_top + pad_bottom).clamp(220, avail_h + pad_top + pad_bottom);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                wr.left,
                next_top,
                wr.right - wr.left,
                new_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Display Brightness (Native WMI COM + DDC/CI dxva2.dll Fallback)
// ---------------------------------------------------------------------------

const CLSID_WBEM_LOCATOR: GUID = GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
const IID_IWBEM_LOCATOR: GUID = GUID::from_u128(0xdc12a687_737f_11cf_884d_00aa004b2e24);

const WBEM_FLAG_RETURN_IMMEDIATELY: i32 = 0x10;
const WBEM_FLAG_FORWARD_ONLY: i32 = 0x20;
const VT_I4: u16 = 3;
const VT_BSTR: u16 = 8;
const VT_BOOL: u16 = 11;
const VT_UI1: u16 = 17;
const VT_UI2: u16 = 18;
const VT_UI4: u16 = 19;
const VT_I2: u16 = 2;

struct ComPtr(*mut c_void);

impl Drop for ComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = *(self.0 as *const *const *const c_void);
                let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(*vtbl.add(2));
                release(self.0);
            }
        }
    }
}

struct Bstr(*mut u16);

impl Bstr {
    fn new(s: &str) -> Self {
        let w = to_wide(s);
        let p = unsafe { SysAllocString(w.as_ptr()) };
        Self(p)
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SysFreeString(self.0) };
        }
    }
}

struct VariantGuard(VARIANT_RAW);

impl VariantGuard {
    fn new() -> Self {
        let mut v = VARIANT_RAW::default();
        unsafe { VariantInit(&mut v) };
        Self(v)
    }
}

impl Drop for VariantGuard {
    fn drop(&mut self) {
        unsafe {
            VariantClear(&mut self.0);
        }
    }
}

struct WmiConn {
    services: *mut c_void,
    relpath: Option<String>,
}

impl Drop for WmiConn {
    fn drop(&mut self) {
        if !self.services.is_null() {
            unsafe {
                let vtbl = *(self.services as *const *const *const c_void);
                let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(*vtbl.add(2));
                release(self.services);
            }
            self.services = std::ptr::null_mut();
        }
    }
}

thread_local! {
    static WMI_BRIGHTNESS_CONN: RefCell<Option<WmiConn>> = const { RefCell::new(None) };
}

pub fn shutdown_hardware_com() {
    WMI_BRIGHTNESS_CONN.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

unsafe fn wmi_with_services<T>(f: impl FnOnce(&mut WmiConn) -> Option<T>) -> Option<T> {
    WMI_BRIGHTNESS_CONN.with(|cell| {
        if cell.borrow().is_none() {
            let mut loc_ptr: *mut c_void = std::ptr::null_mut();
            let hr = CoCreateInstance(
                &CLSID_WBEM_LOCATOR,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IWBEM_LOCATOR,
                &mut loc_ptr,
            );
            if hr != 0 || loc_ptr.is_null() {
                return None;
            }
            let loc = ComPtr(loc_ptr);
            let ns = Bstr::new("ROOT\\WMI");
            let vtbl = *(loc.0 as *const *const *const c_void);
            let connect: unsafe extern "system" fn(
                *mut c_void,
                *mut u16,
                *mut u16,
                *mut u16,
                *mut u16,
                i32,
                *mut u16,
                *mut c_void,
                *mut *mut c_void,
            ) -> HRESULT = std::mem::transmute(*vtbl.add(3));
            let mut svc_ptr: *mut c_void = std::ptr::null_mut();
            let hr = connect(
                loc.0,
                ns.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut svc_ptr,
            );
            if hr != 0 || svc_ptr.is_null() {
                return None;
            }
            // RPC_C_AUTHN_WINNT = 10, RPC_C_AUTHZ_NONE = 0, AUTH_LEVEL_CALL = 3, IMP_IMPERSONATE = 3
            let _ = CoSetProxyBlanket(
                svc_ptr,
                10,
                0,
                std::ptr::null(),
                3,
                3,
                std::ptr::null(),
                0,
            );
            *cell.borrow_mut() = Some(WmiConn {
                services: svc_ptr,
                relpath: None,
            });
        }
        let mut borrow = cell.borrow_mut();
        f(borrow.as_mut()?)
    })
}

unsafe fn wmi_exec_query(svc: *mut c_void, query: &str) -> Option<ComPtr> {
    let lang = Bstr::new("WQL");
    let q = Bstr::new(query);
    let vtbl = *(svc as *const *const *const c_void);
    let exec_query: unsafe extern "system" fn(
        *mut c_void,
        *mut u16,
        *mut u16,
        i32,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(20));
    let mut enum_ptr: *mut c_void = std::ptr::null_mut();
    let hr = exec_query(
        svc,
        lang.0,
        q.0,
        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
        std::ptr::null_mut(),
        &mut enum_ptr,
    );
    if hr == 0 && !enum_ptr.is_null() {
        Some(ComPtr(enum_ptr))
    } else {
        None
    }
}

unsafe fn wmi_enum_next(enm: *mut c_void) -> Option<ComPtr> {
    let vtbl = *(enm as *const *const *const c_void);
    let next: unsafe extern "system" fn(
        *mut c_void,
        i32,
        u32,
        *mut *mut c_void,
        *mut u32,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(4));
    let mut obj_ptr: *mut c_void = std::ptr::null_mut();
    let mut ret = 0u32;
    let hr = next(enm, 2000, 1, &mut obj_ptr, &mut ret);
    if hr == 0 && ret > 0 && !obj_ptr.is_null() {
        Some(ComPtr(obj_ptr))
    } else {
        None
    }
}

unsafe fn wmi_obj_get(obj: *mut c_void, prop: &str) -> Option<VariantGuard> {
    let name = to_wide(prop);
    let mut v = VariantGuard::new();
    let vtbl = *(obj as *const *const *const c_void);
    let get: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        i32,
        *mut VARIANT_RAW,
        *mut i32,
        *mut i32,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(4));
    let hr = get(
        obj,
        name.as_ptr(),
        0,
        &mut v.0,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if hr == 0 {
        Some(v)
    } else {
        None
    }
}

fn variant_to_u32(v: &VARIANT_RAW) -> Option<u32> {
    match v.vt {
        VT_UI1 => Some((v.data[0] & 0xFF) as u32),
        VT_I2 | VT_UI2 => Some((v.data[0] & 0xFFFF) as u32),
        VT_I4 | VT_UI4 => Some((v.data[0] & 0xFFFF_FFFF) as u32),
        _ => None,
    }
}

unsafe fn read_wmi_brightness() -> Option<u32> {
    wmi_with_services(|conn| {
        let enm = wmi_exec_query(
            conn.services,
            "SELECT CurrentBrightness, Active FROM WmiMonitorBrightness",
        )?;
        while let Some(obj) = wmi_enum_next(enm.0) {
            if let Some(act) = wmi_obj_get(obj.0, "Active") {
                if act.0.vt == VT_BOOL && (act.0.data[0] & 0xFFFF) == 0 {
                    continue;
                }
            }
            if let Some(val) = wmi_obj_get(obj.0, "CurrentBrightness") {
                if let Some(b) = variant_to_u32(&val.0) {
                    return Some(b.min(100));
                }
            }
        }
        None
    })
}

unsafe fn set_wmi_brightness(pct: u32) -> bool {
    let pct = pct.min(100) as u8;
    wmi_with_services(|conn| {
        if conn.relpath.is_none() {
            let enm = wmi_exec_query(
                conn.services,
                "SELECT __RELPATH, Active FROM WmiMonitorBrightnessMethods",
            )?;
            while let Some(obj) = wmi_enum_next(enm.0) {
                if let Some(act) = wmi_obj_get(obj.0, "Active") {
                    if act.0.vt == VT_BOOL && (act.0.data[0] & 0xFFFF) == 0 {
                        continue;
                    }
                }
                if let Some(rp) = wmi_obj_get(obj.0, "__RELPATH") {
                    if rp.0.vt == VT_BSTR && rp.0.data[0] != 0 {
                        let s = from_wide_ptr(rp.0.data[0] as *const u16);
                        if !s.is_empty() {
                            conn.relpath = Some(s);
                            break;
                        }
                    }
                }
            }
        }
        let relpath_str = conn.relpath.as_ref()?.clone();
        let svc_vtbl = *(conn.services as *const *const *const c_void);

        let get_object: unsafe extern "system" fn(
            *mut c_void,
            *mut u16,
            i32,
            *mut c_void,
            *mut *mut c_void,
            *mut *mut c_void,
        ) -> HRESULT = std::mem::transmute(*svc_vtbl.add(6));
        let cls_bstr = Bstr::new("WmiMonitorBrightnessMethods");
        let mut cls_ptr: *mut c_void = std::ptr::null_mut();
        if get_object(
            conn.services,
            cls_bstr.0,
            0,
            std::ptr::null_mut(),
            &mut cls_ptr,
            std::ptr::null_mut(),
        ) != 0
            || cls_ptr.is_null()
        {
            return Some(false);
        }
        let cls_obj = ComPtr(cls_ptr);
        let cls_vtbl = *(cls_obj.0 as *const *const *const c_void);

        let get_method: unsafe extern "system" fn(
            *mut c_void,
            *const u16,
            i32,
            *mut *mut c_void,
            *mut *mut c_void,
        ) -> HRESULT = std::mem::transmute(*cls_vtbl.add(19));
        let mname_w = to_wide("WmiSetBrightness");
        let mut in_sig_ptr: *mut c_void = std::ptr::null_mut();
        if get_method(
            cls_obj.0,
            mname_w.as_ptr(),
            0,
            &mut in_sig_ptr,
            std::ptr::null_mut(),
        ) != 0
            || in_sig_ptr.is_null()
        {
            return Some(false);
        }
        let in_sig = ComPtr(in_sig_ptr);
        let sig_vtbl = *(in_sig.0 as *const *const *const c_void);
        let spawn_inst: unsafe extern "system" fn(
            *mut c_void,
            i32,
            *mut *mut c_void,
        ) -> HRESULT = std::mem::transmute(*sig_vtbl.add(15));
        let mut in_inst_ptr: *mut c_void = std::ptr::null_mut();
        if spawn_inst(in_sig.0, 0, &mut in_inst_ptr) != 0 || in_inst_ptr.is_null() {
            return Some(false);
        }
        let in_inst = ComPtr(in_inst_ptr);
        let inst_vtbl = *(in_inst.0 as *const *const *const c_void);
        let put: unsafe extern "system" fn(
            *mut c_void,
            *const u16,
            i32,
            *const VARIANT_RAW,
            i32,
        ) -> HRESULT = std::mem::transmute(*inst_vtbl.add(5));

        let mut v_timeout = VARIANT_RAW::default();
        v_timeout.vt = VT_I4;
        v_timeout.data[0] = 0;
        let k_timeout = to_wide("Timeout");
        let _ = put(in_inst.0, k_timeout.as_ptr(), 0, &v_timeout, 0);

        let mut v_bri = VARIANT_RAW::default();
        v_bri.vt = VT_UI1;
        v_bri.data[0] = pct as usize;
        let k_bri = to_wide("Brightness");
        let _ = put(in_inst.0, k_bri.as_ptr(), 0, &v_bri, 0);

        let exec_method: unsafe extern "system" fn(
            *mut c_void,
            *mut u16,
            *mut u16,
            i32,
            *mut c_void,
            *mut c_void,
            *mut *mut c_void,
            *mut *mut c_void,
        ) -> HRESULT = std::mem::transmute(*svc_vtbl.add(24));
        let obj_path = Bstr::new(&relpath_str);
        let meth_bstr = Bstr::new("WmiSetBrightness");
        let hr = exec_method(
            conn.services,
            obj_path.0,
            meth_bstr.0,
            0,
            std::ptr::null_mut(),
            in_inst.0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        Some(hr == 0)
    })
    .unwrap_or(false)
}

#[repr(C, packed(1))]
#[derive(Clone, Copy)]
struct PHYSICAL_MONITOR {
    hPhysicalMonitor: HANDLE,
    szPhysicalMonitorDescription: [u16; 128],
}

struct Dxva2Api {
    get_count: Option<unsafe extern "system" fn(HMONITOR, *mut u32) -> BOOL>,
    get_monitors: Option<unsafe extern "system" fn(HMONITOR, u32, *mut PHYSICAL_MONITOR) -> BOOL>,
    get_brightness: Option<unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> BOOL>,
    set_brightness: Option<unsafe extern "system" fn(HANDLE, u32) -> BOOL>,
    destroy_monitors: Option<unsafe extern "system" fn(u32, *const PHYSICAL_MONITOR) -> BOOL>,
}

unsafe impl Send for Dxva2Api {}
unsafe impl Sync for Dxva2Api {}

static DXVA2_API: OnceLock<Dxva2Api> = OnceLock::new();

fn dxva2() -> &'static Dxva2Api {
    DXVA2_API.get_or_init(|| unsafe {
        Dxva2Api {
            get_count: load_proc("dxva2.dll", "GetNumberOfPhysicalMonitorsFromHMONITOR")
                .map(|p| std::mem::transmute(p)),
            get_monitors: load_proc("dxva2.dll", "GetPhysicalMonitorsFromHMONITOR")
                .map(|p| std::mem::transmute(p)),
            get_brightness: load_proc("dxva2.dll", "GetMonitorBrightness")
                .map(|p| std::mem::transmute(p)),
            set_brightness: load_proc("dxva2.dll", "SetMonitorBrightness")
                .map(|p| std::mem::transmute(p)),
            destroy_monitors: load_proc("dxva2.dll", "DestroyPhysicalMonitors")
                .map(|p| std::mem::transmute(p)),
        }
    })
}

unsafe fn with_primary_dxva2_monitor<T>(f: impl FnOnce(&Dxva2Api, HANDLE) -> Option<T>) -> Option<T> {
    let api = dxva2();
    let get_c = api.get_count?;
    let get_m = api.get_monitors?;
    let destroy_m = api.destroy_monitors?;
    let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
    if hmon.is_null() {
        return None;
    }
    let mut n = 0u32;
    if get_c(hmon, &mut n) == 0 || n == 0 {
        return None;
    }
    let mut list = vec![
        PHYSICAL_MONITOR {
            hPhysicalMonitor: std::ptr::null_mut(),
            szPhysicalMonitorDescription: [0u16; 128],
        };
        n as usize
    ];
    if get_m(hmon, n, list.as_mut_ptr()) == 0 {
        return None;
    }
    let res = f(api, list[0].hPhysicalMonitor);
    destroy_m(n, list.as_ptr());
    res
}

pub fn read_display_brightness() -> Option<u32> {
    unsafe {
        if let Some(b) = read_wmi_brightness() {
            return Some(b);
        }
        with_primary_dxva2_monitor(|api, hm| {
            let get_b = api.get_brightness?;
            let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 0u32);
            if get_b(hm, &mut min_b, &mut cur_b, &mut max_b) != 0 && max_b > min_b {
                let pct = ((cur_b.saturating_sub(min_b)) as f32 / (max_b - min_b) as f32
                    * 100.0)
                    .round() as u32;
                Some(pct.min(100))
            } else {
                None
            }
        })
    }
}

pub fn set_display_brightness(pct: u32) -> bool {
    let pct = pct.min(100);
    unsafe {
        if set_wmi_brightness(pct) {
            return true;
        }
        with_primary_dxva2_monitor(|api, hm| {
            let get_b = api.get_brightness?;
            let set_b = api.set_brightness?;
            let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 0u32);
            if get_b(hm, &mut min_b, &mut cur_b, &mut max_b) != 0 && max_b > min_b {
                let raw = min_b + (((max_b - min_b) as f32 * (pct as f32 / 100.0)).round() as u32);
                Some(set_b(hm, raw.clamp(min_b, max_b)) != 0)
            } else {
                Some(false)
            }
        })
        .unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------
// 3. Wi-Fi Native Controls (wlanapi.dll)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkInfo {
    pub ssid: String,
    pub profile_name: String,
    pub signal_pct: u32,
    pub secured: bool,
    pub connected: bool,
    pub saved: bool,
}

#[derive(Debug, Clone, Default)]
pub struct WifiStatusInfo {
    pub present: bool,
    pub radio_on: bool,
    pub interface_guid: Option<GUID>,
    pub interface_desc: String,
    pub connected_ssid: String,
    pub signal_pct: u32,
    pub rx_mbps: u32,
    pub phy_label: String,
    pub networks: Vec<WifiNetworkInfo>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DOT11_SSID {
    uSSIDLength: u32,
    ucSSID: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WLAN_INTERFACE_INFO {
    InterfaceGuid: GUID,
    strInterfaceDescription: [u16; 256],
    isState: i32,
}

#[repr(C)]
struct WLAN_INTERFACE_INFO_LIST {
    dwNumberOfItems: u32,
    dwIndex: u32,
    InterfaceInfo: [WLAN_INTERFACE_INFO; 1],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WLAN_PHY_RADIO_STATE {
    dwPhyIndex: u32,
    dot11SoftwareRadioState: i32, // 1=On, 2=Off
    dot11HardwareRadioState: i32,
}

#[repr(C)]
struct WLAN_RADIO_STATE {
    dwNumberOfPhys: u32,
    PhyRadioState: [WLAN_PHY_RADIO_STATE; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WLAN_ASSOCIATION_ATTRIBUTES {
    dot11Ssid: DOT11_SSID,
    dot11BssType: i32,
    dot11Bssid: [u8; 6],
    dot11PhyType: i32,
    uDot11PhyIndex: u32,
    wlanSignalQuality: u32,
    ulRxRate: u32,
    ulTxRate: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WLAN_SECURITY_ATTRIBUTES {
    bSecurityEnabled: BOOL,
    bOneXEnabled: BOOL,
    dot11AuthAlgorithm: i32,
    dot11CipherAlgorithm: i32,
}

#[repr(C)]
struct WLAN_CONNECTION_ATTRIBUTES {
    isState: i32,
    wlanConnectionMode: i32,
    strProfileName: [u16; 256],
    wlanAssociationAttributes: WLAN_ASSOCIATION_ATTRIBUTES,
    wlanSecurityAttributes: WLAN_SECURITY_ATTRIBUTES,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WLAN_AVAILABLE_NETWORK {
    strProfileName: [u16; 256],
    dot11Ssid: DOT11_SSID,
    dot11BssType: i32,
    uNumberOfBssids: u32,
    bNetworkConnectable: BOOL,
    wlanNotConnectableReason: u32,
    uNumberOfPhyTypes: u32,
    dot11PhyTypes: [i32; 8],
    bMorePhyTypes: BOOL,
    wlanSignalQuality: u32,
    bSecurityEnabled: BOOL,
    dot11DefaultAuthAlgorithm: i32,
    dot11DefaultCipherAlgorithm: i32,
    dwFlags: u32,
    dwReserved: u32,
}

#[repr(C)]
struct WLAN_AVAILABLE_NETWORK_LIST {
    dwNumberOfItems: u32,
    dwIndex: u32,
    Network: [WLAN_AVAILABLE_NETWORK; 1],
}

#[repr(C)]
struct WLAN_CONNECTION_PARAMETERS {
    wlanConnectionMode: i32,
    strProfile: *const u16,
    pDot11Ssid: *const DOT11_SSID,
    pDesiredBssidList: *const c_void,
    dot11BssType: i32,
    dwFlags: u32,
}

struct WlanApi {
    open_handle: Option<unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32>,
    close_handle: Option<unsafe extern "system" fn(HANDLE, *const c_void) -> u32>,
    enum_if: Option<
        unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32,
    >,
    query_if: Option<
        unsafe extern "system" fn(
            HANDLE,
            *const GUID,
            i32,
            *const c_void,
            *mut u32,
            *mut *mut c_void,
            *mut i32,
        ) -> u32,
    >,
    set_if: Option<
        unsafe extern "system" fn(HANDLE, *const GUID, i32, u32, *const c_void, *const c_void) -> u32,
    >,
    scan: Option<
        unsafe extern "system" fn(HANDLE, *const GUID, *const c_void, *const c_void, *const c_void) -> u32,
    >,
    get_nets: Option<
        unsafe extern "system" fn(
            HANDLE,
            *const GUID,
            u32,
            *const c_void,
            *mut *mut WLAN_AVAILABLE_NETWORK_LIST,
        ) -> u32,
    >,
    connect: Option<
        unsafe extern "system" fn(
            HANDLE,
            *const GUID,
            *const WLAN_CONNECTION_PARAMETERS,
            *const c_void,
        ) -> u32,
    >,
    disconnect: Option<unsafe extern "system" fn(HANDLE, *const GUID, *const c_void) -> u32>,
    free_mem: Option<unsafe extern "system" fn(*const c_void)>,
}

unsafe impl Send for WlanApi {}
unsafe impl Sync for WlanApi {}

static WLAN_API: OnceLock<WlanApi> = OnceLock::new();

fn wlan() -> &'static WlanApi {
    WLAN_API.get_or_init(|| unsafe {
        WlanApi {
            open_handle: load_proc("wlanapi.dll", "WlanOpenHandle").map(|p| std::mem::transmute(p)),
            close_handle: load_proc("wlanapi.dll", "WlanCloseHandle")
                .map(|p| std::mem::transmute(p)),
            enum_if: load_proc("wlanapi.dll", "WlanEnumInterfaces")
                .map(|p| std::mem::transmute(p)),
            query_if: load_proc("wlanapi.dll", "WlanQueryInterface")
                .map(|p| std::mem::transmute(p)),
            set_if: load_proc("wlanapi.dll", "WlanSetInterface").map(|p| std::mem::transmute(p)),
            scan: load_proc("wlanapi.dll", "WlanScan").map(|p| std::mem::transmute(p)),
            get_nets: load_proc("wlanapi.dll", "WlanGetAvailableNetworkList")
                .map(|p| std::mem::transmute(p)),
            connect: load_proc("wlanapi.dll", "WlanConnect").map(|p| std::mem::transmute(p)),
            disconnect: load_proc("wlanapi.dll", "WlanDisconnect").map(|p| std::mem::transmute(p)),
            free_mem: load_proc("wlanapi.dll", "WlanFreeMemory").map(|p| std::mem::transmute(p)),
        }
    })
}

fn ssid_to_string(s: &DOT11_SSID) -> String {
    let len = (s.uSSIDLength as usize).min(32);
    String::from_utf8_lossy(&s.ucSSID[..len]).to_string()
}

fn phy_name(phy: i32) -> &'static str {
    match phy {
        8 => "Wi-Fi 5 (802.11ac)",
        9 => "Wi-Fi 6 (802.11ax)",
        10 => "Wi-Fi 7 (802.11be)",
        7 => "Wi-Fi 4 (802.11n)",
        _ => "Wi-Fi",
    }
}

pub fn query_wifi_status() -> WifiStatusInfo {
    query_wifi_details(true)
}

pub fn query_wifi_details(include_networks: bool) -> WifiStatusInfo {
    let mut info = WifiStatusInfo::default();
    let api = wlan();
    let (Some(open_h), Some(close_h), Some(enum_if), Some(free_mem)) =
        (api.open_handle, api.close_handle, api.enum_if, api.free_mem)
    else {
        return info;
    };

    unsafe {
        let mut neg = 0u32;
        let mut client: HANDLE = std::ptr::null_mut();
        if open_h(2, std::ptr::null(), &mut neg, &mut client) != 0 || client.is_null() {
            return info;
        }
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if enum_if(client, std::ptr::null(), &mut list_ptr) == 0 && !list_ptr.is_null() {
            let count = (*list_ptr).dwNumberOfItems as usize;
            if count > 0 {
                // Pick best interface among all WLAN adapters (connected > radio on > real NIC > index 0)
                let base_ptr = (*list_ptr).InterfaceInfo.as_ptr();
                let mut best_score = -1i32;
                let mut best_info = WifiStatusInfo::default();
                let mut best_guid: Option<GUID> = None;

                for idx in 0..count {
                    let iface = &*base_ptr.add(idx);
                    let mut cand = WifiStatusInfo::default();
                    cand.present = true;
                    cand.interface_guid = Some(iface.InterfaceGuid);
                    cand.interface_desc = from_wide_slice(&iface.strInterfaceDescription);
                    cand.radio_on = iface.isState != 0;
                    let mut is_connected = false;

                    if let Some(qif) = api.query_if {
                        let mut sz = 0u32;
                        let mut pdata: *mut c_void = std::ptr::null_mut();
                        let mut vtype = 0i32;
                        if qif(
                            client,
                            &iface.InterfaceGuid,
                            4,
                            std::ptr::null(),
                            &mut sz,
                            &mut pdata,
                            &mut vtype,
                        ) == 0
                            && !pdata.is_null()
                        {
                            let rstate = &*(pdata as *const WLAN_RADIO_STATE);
                            let n = (rstate.dwNumberOfPhys as usize).min(64);
                            if n > 0 {
                                cand.radio_on = (0..n).any(|i| {
                                    let p = rstate.PhyRadioState[i];
                                    p.dot11SoftwareRadioState == 1
                                        && p.dot11HardwareRadioState != 2
                                });
                            }
                            free_mem(pdata);
                        }

                        let mut csz = 0u32;
                        let mut cpdata: *mut c_void = std::ptr::null_mut();
                        let mut cvtype = 0i32;
                        if qif(
                            client,
                            &iface.InterfaceGuid,
                            7,
                            std::ptr::null(),
                            &mut csz,
                            &mut cpdata,
                            &mut cvtype,
                        ) == 0
                            && !cpdata.is_null()
                        {
                            let conn = &*(cpdata as *const WLAN_CONNECTION_ATTRIBUTES);
                            if conn.isState == 1 {
                                is_connected = true;
                                cand.radio_on = true;
                                let profile = from_wide_slice(&conn.strProfileName);
                                let ssid =
                                    ssid_to_string(&conn.wlanAssociationAttributes.dot11Ssid);
                                cand.connected_ssid =
                                    if !ssid.is_empty() { ssid } else { profile };
                                cand.signal_pct =
                                    conn.wlanAssociationAttributes.wlanSignalQuality.min(100);
                                cand.rx_mbps = conn.wlanAssociationAttributes.ulRxRate / 1000;
                                cand.phy_label =
                                    phy_name(conn.wlanAssociationAttributes.dot11PhyType)
                                        .to_string();
                            }
                            free_mem(cpdata);
                        }
                    }

                    let desc_low = cand.interface_desc.to_lowercase();
                    let score = (if is_connected { 100 } else { 0 })
                        + (if cand.radio_on { 40 } else { 0 })
                        + (if desc_low.contains("virtual") { -20 } else { 10 });
                    if score > best_score {
                        best_score = score;
                        best_info = cand;
                        best_guid = Some(iface.InterfaceGuid);
                    }
                }

                info = best_info;

                // Visible / saved networks for chosen interface
                if include_networks && info.radio_on {
                    if let (Some(get_nets), Some(guid)) = (api.get_nets, best_guid) {
                        let mut nptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
                        if get_nets(client, &guid, 2, std::ptr::null(), &mut nptr) == 0
                            && !nptr.is_null()
                        {
                            let ncount = (*nptr).dwNumberOfItems as usize;
                            let base = (*nptr).Network.as_ptr();
                            for i in 0..ncount {
                                let net = &*base.add(i);
                                let ssid = ssid_to_string(&net.dot11Ssid);
                                if ssid.is_empty() {
                                    continue;
                                }
                                let prof = from_wide_slice(&net.strProfileName);
                                let connected =
                                    (net.dwFlags & 1) != 0 || ssid == info.connected_ssid;
                                let saved = !prof.is_empty() || (net.dwFlags & 2) != 0;
                                let sig = net.wlanSignalQuality.min(100);
                                let item = WifiNetworkInfo {
                                    ssid: ssid.clone(),
                                    profile_name: prof,
                                    signal_pct: sig,
                                    secured: net.bSecurityEnabled != 0,
                                    connected,
                                    saved,
                                };
                                if let Some(existing) =
                                    info.networks.iter_mut().find(|x| x.ssid == ssid)
                                {
                                    if item.connected
                                        || (!existing.connected && item.saved && !existing.saved)
                                        || (item.saved == existing.saved
                                            && item.signal_pct > existing.signal_pct)
                                    {
                                        *existing = item;
                                    }
                                } else {
                                    info.networks.push(item);
                                }
                            }
                            free_mem(nptr as *const c_void);
                        }
                    }
                }
            }
            free_mem(list_ptr as *const c_void);
        }
        close_h(client, std::ptr::null());
    }
    if !info.present
        && (hklm_key_exists("SYSTEM\\CurrentControlSet\\Services\\WlanSvc\\Parameters")
            || hklm_key_exists("SYSTEM\\CurrentControlSet\\Services\\NativeWifiP"))
    {
        info.present = true;
    }

    info.networks.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.saved.cmp(&a.saved))
            .then_with(|| b.signal_pct.cmp(&a.signal_pct))
    });
    info.networks.truncate(5);
    info
}

pub fn set_wifi_radio(enable: bool) -> bool {
    let api = wlan();
    let (Some(open_h), Some(close_h), Some(enum_if), Some(set_if), Some(free_mem)) = (
        api.open_handle,
        api.close_handle,
        api.enum_if,
        api.set_if,
        api.free_mem,
    ) else {
        return false;
    };
    unsafe {
        let mut neg = 0u32;
        let mut client: HANDLE = std::ptr::null_mut();
        if open_h(2, std::ptr::null(), &mut neg, &mut client) != 0 || client.is_null() {
            return false;
        }
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let mut ok = false;
        if enum_if(client, std::ptr::null(), &mut list_ptr) == 0 && !list_ptr.is_null() {
            let count = (*list_ptr).dwNumberOfItems as usize;
            for i in 0..count {
                let info = &*(*list_ptr).InterfaceInfo.as_ptr().add(i);
                let mut n_phys = 2u32;
                if let Some(qif) = api.query_if {
                    let mut sz = 0u32;
                    let mut pdata: *mut c_void = std::ptr::null_mut();
                    let mut vtype = 0i32;
                    if qif(
                        client,
                        &info.InterfaceGuid,
                        4,
                        std::ptr::null(),
                        &mut sz,
                        &mut pdata,
                        &mut vtype,
                    ) == 0
                        && !pdata.is_null()
                    {
                        let rstate = &*(pdata as *const WLAN_RADIO_STATE);
                        if rstate.dwNumberOfPhys > 0 {
                            n_phys = rstate.dwNumberOfPhys.min(8);
                        }
                        free_mem(pdata);
                    }
                }
                for phy_idx in 0..n_phys {
                    let rs = WLAN_PHY_RADIO_STATE {
                        dwPhyIndex: phy_idx,
                        dot11SoftwareRadioState: if enable { 1 } else { 2 },
                        dot11HardwareRadioState: 0,
                    };
                    if set_if(
                        client,
                        &info.InterfaceGuid,
                        4,
                        std::mem::size_of::<WLAN_PHY_RADIO_STATE>() as u32,
                        &rs as *const WLAN_PHY_RADIO_STATE as *const c_void,
                        std::ptr::null(),
                    ) == 0
                    {
                        ok = true;
                    }
                }
            }
            free_mem(list_ptr as *const c_void);
        }
        close_h(client, std::ptr::null());
        ok
    }
}

pub fn set_wifi_radio_async(turn_on: bool, notify_hwnd: HWND) {
    let hwnd_raw = notify_hwnd as isize;
    std::thread::spawn(move || {
        let fast_ok = set_wifi_radio(turn_on);
        let fast_matched = fast_ok && {
            std::thread::sleep(std::time::Duration::from_millis(90));
            query_wifi_details(false).radio_on == turn_on
        };
        if !fast_matched {
            run_winrt_radio_power("WiFi", turn_on);
            for _ in 0..5 {
                if query_wifi_details(false).radio_on == turn_on {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(160));
            }
        }
        crate::apps::refresh_hw_summary_sync_public();
        unsafe {
            let hwnd = hwnd_raw as HWND;
            if !hwnd.is_null() && IsWindow(hwnd) != 0 {
                PostMessageW(hwnd, WM_APP_HW_REFRESH, 0, 0);
            }
        }
    });
}

pub fn trigger_wifi_scan() -> bool {
    let api = wlan();
    let (Some(open_h), Some(close_h), Some(enum_if), Some(scan), Some(free_mem)) = (
        api.open_handle,
        api.close_handle,
        api.enum_if,
        api.scan,
        api.free_mem,
    ) else {
        return false;
    };
    unsafe {
        let mut neg = 0u32;
        let mut client: HANDLE = std::ptr::null_mut();
        if open_h(2, std::ptr::null(), &mut neg, &mut client) != 0 || client.is_null() {
            return false;
        }
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let mut ok = false;
        if enum_if(client, std::ptr::null(), &mut list_ptr) == 0 && !list_ptr.is_null() {
            if (*list_ptr).dwNumberOfItems > 0 {
                let first = &*(*list_ptr).InterfaceInfo.as_ptr();
                ok = scan(
                    client,
                    &first.InterfaceGuid,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                ) == 0;
            }
            free_mem(list_ptr as *const c_void);
        }
        close_h(client, std::ptr::null());
        ok
    }
}

pub fn connect_or_disconnect_wifi(profile_name: &str, disconnect: bool) -> bool {
    let api = wlan();
    let (Some(open_h), Some(close_h), Some(enum_if), Some(free_mem)) =
        (api.open_handle, api.close_handle, api.enum_if, api.free_mem)
    else {
        return false;
    };
    unsafe {
        let mut neg = 0u32;
        let mut client: HANDLE = std::ptr::null_mut();
        if open_h(2, std::ptr::null(), &mut neg, &mut client) != 0 || client.is_null() {
            return false;
        }
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let mut ok = false;
        if enum_if(client, std::ptr::null(), &mut list_ptr) == 0 && !list_ptr.is_null() {
            if (*list_ptr).dwNumberOfItems > 0 {
                let first = &*(*list_ptr).InterfaceInfo.as_ptr();
                if disconnect {
                    if let Some(disc) = api.disconnect {
                        ok = disc(client, &first.InterfaceGuid, std::ptr::null()) == 0;
                    }
                } else if !profile_name.is_empty() {
                    if let Some(conn) = api.connect {
                        let wprof = to_wide(profile_name);
                        let params = WLAN_CONNECTION_PARAMETERS {
                            wlanConnectionMode: 0, // wlan_connection_mode_profile
                            strProfile: wprof.as_ptr(),
                            pDot11Ssid: std::ptr::null(),
                            pDesiredBssidList: std::ptr::null(),
                            dot11BssType: 1, // infrastructure
                            dwFlags: 0,
                        };
                        ok = conn(client, &first.InterfaceGuid, &params, std::ptr::null()) == 0;
                    }
                }
            }
            free_mem(list_ptr as *const c_void);
        }
        close_h(client, std::ptr::null());
        ok
    }
}

// ---------------------------------------------------------------------------
// 4. Bluetooth Native Controls (bluetoothapis.dll + WinRT Radio Power Toggle)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDeviceInfo {
    pub name: String,
    pub address: u64,
    pub class_of_device: u32,
    pub connected: bool,
    pub remembered: bool,
}

impl BtDeviceInfo {
    pub fn category_label(&self) -> &'static str {
        let major = (self.class_of_device >> 8) & 0x1F;
        match major {
            4 => "Audio",
            2 => "Phone",
            5 => "Input",
            7 => "Wearable",
            1 => "Computer",
            _ => "Device",
        }
    }

    pub fn is_audio(&self) -> bool {
        ((self.class_of_device >> 8) & 0x1F) == 4
    }
}

#[derive(Debug, Clone, Default)]
pub struct BluetoothStatusInfo {
    pub present: bool,
    pub radio_on: bool,
    pub discoverable: bool,
    pub radio_name: String,
    pub devices: Vec<BtDeviceInfo>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BLUETOOTH_FIND_RADIO_PARAMS {
    dwSize: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
union BLUETOOTH_ADDRESS {
    ullLong: u64,
    rgBytes: [u8; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BLUETOOTH_RADIO_INFO {
    dwSize: u32,
    address: BLUETOOTH_ADDRESS,
    szName: [u16; 248],
    ulClassofDevice: u32,
    lmpSubversion: u16,
    manufacturer: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BLUETOOTH_DEVICE_SEARCH_PARAMS {
    dwSize: u32,
    fReturnAuthenticated: BOOL,
    fReturnRemembered: BOOL,
    fReturnUnknown: BOOL,
    fReturnConnected: BOOL,
    fIssueInquiry: BOOL,
    cTimeoutMultiplier: u8,
    hRadio: HANDLE,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BLUETOOTH_DEVICE_INFO {
    dwSize: u32,
    Address: BLUETOOTH_ADDRESS,
    ulClassofDevice: u32,
    fConnected: BOOL,
    fRemembered: BOOL,
    fAuthenticated: BOOL,
    stLastSeen: SYSTEMTIME,
    stLastUsed: SYSTEMTIME,
    szName: [u16; 248],
}

const AUDIOSINK_SERVICE_UUID: GUID = GUID::from_u128(0x0000110b_0000_1000_8000_00805f9b34fb);
const HANDSFREE_SERVICE_UUID: GUID = GUID::from_u128(0x0000111e_0000_1000_8000_00805f9b34fb);

struct BtApi {
    find_first_radio:
        Option<unsafe extern "system" fn(*const BLUETOOTH_FIND_RADIO_PARAMS, *mut HANDLE) -> HANDLE>,
    find_radio_close: Option<unsafe extern "system" fn(HANDLE) -> BOOL>,
    get_radio_info: Option<unsafe extern "system" fn(HANDLE, *mut BLUETOOTH_RADIO_INFO) -> u32>,
    is_connectable: Option<unsafe extern "system" fn(HANDLE) -> BOOL>,
    is_discoverable: Option<unsafe extern "system" fn(HANDLE) -> BOOL>,
    enable_discovery: Option<unsafe extern "system" fn(HANDLE, BOOL) -> BOOL>,
    enable_incoming: Option<unsafe extern "system" fn(HANDLE, BOOL) -> BOOL>,
    find_first_dev: Option<
        unsafe extern "system" fn(*const BLUETOOTH_DEVICE_SEARCH_PARAMS, *mut BLUETOOTH_DEVICE_INFO) -> HANDLE,
    >,
    find_next_dev: Option<unsafe extern "system" fn(HANDLE, *mut BLUETOOTH_DEVICE_INFO) -> BOOL>,
    find_dev_close: Option<unsafe extern "system" fn(HANDLE) -> BOOL>,
    set_svc_state: Option<
        unsafe extern "system" fn(HANDLE, *const BLUETOOTH_DEVICE_INFO, *const GUID, u32) -> u32,
    >,
}

unsafe impl Send for BtApi {}
unsafe impl Sync for BtApi {}

static BT_API: OnceLock<BtApi> = OnceLock::new();

fn bt_api() -> &'static BtApi {
    BT_API.get_or_init(|| unsafe {
        BtApi {
            find_first_radio: load_proc("bluetoothapis.dll", "BluetoothFindFirstRadio")
                .map(|p| std::mem::transmute(p)),
            find_radio_close: load_proc("bluetoothapis.dll", "BluetoothFindRadioClose")
                .map(|p| std::mem::transmute(p)),
            get_radio_info: load_proc("bluetoothapis.dll", "BluetoothGetRadioInfo")
                .map(|p| std::mem::transmute(p)),
            is_connectable: load_proc("bluetoothapis.dll", "BluetoothIsConnectable")
                .map(|p| std::mem::transmute(p)),
            is_discoverable: load_proc("bluetoothapis.dll", "BluetoothIsDiscoverable")
                .map(|p| std::mem::transmute(p)),
            enable_discovery: load_proc("bluetoothapis.dll", "BluetoothEnableDiscovery")
                .map(|p| std::mem::transmute(p)),
            enable_incoming: load_proc("bluetoothapis.dll", "BluetoothEnableIncomingConnections")
                .map(|p| std::mem::transmute(p)),
            find_first_dev: load_proc("bluetoothapis.dll", "BluetoothFindFirstDevice")
                .map(|p| std::mem::transmute(p)),
            find_next_dev: load_proc("bluetoothapis.dll", "BluetoothFindNextDevice")
                .map(|p| std::mem::transmute(p)),
            find_dev_close: load_proc("bluetoothapis.dll", "BluetoothFindDeviceClose")
                .map(|p| std::mem::transmute(p)),
            set_svc_state: load_proc("bluetoothapis.dll", "BluetoothSetServiceState")
                .map(|p| std::mem::transmute(p)),
        }
    })
}

pub fn query_bluetooth_status() -> BluetoothStatusInfo {
    let mut out = BluetoothStatusInfo::default();
    if hklm_key_exists("SYSTEM\\CurrentControlSet\\Services\\BTHPORT\\Parameters\\Devices")
        || hklm_key_exists("SYSTEM\\CurrentControlSet\\Services\\BTHPORT\\Parameters")
    {
        out.present = true;
    }
    let api = bt_api();
    let (Some(first_radio), Some(close_radio)) = (api.find_first_radio, api.find_radio_close)
    else {
        return out;
    };

    unsafe {
        let params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
        };
        let mut hradio: HANDLE = std::ptr::null_mut();
        let hfind = first_radio(&params, &mut hradio);
        if !hfind.is_null() && hfind != (-1isize as HANDLE) {
            out.present = true;
            if !hradio.is_null() {
                if let Some(get_ri) = api.get_radio_info {
                    let mut ri: BLUETOOTH_RADIO_INFO = std::mem::zeroed();
                    ri.dwSize = std::mem::size_of::<BLUETOOTH_RADIO_INFO>() as u32;
                    if get_ri(hradio, &mut ri) == 0 {
                        out.radio_name = from_wide_slice(&ri.szName);
                    }
                }
                let conn = api.is_connectable.map(|f| f(hradio) != 0).unwrap_or(true);
                out.radio_on = conn;
                out.discoverable = api.is_discoverable.map(|f| f(hradio) != 0).unwrap_or(false);
            }
            close_radio(hfind);
        }

        // Enumerate remembered / connected paired devices cleanly without inquiry lag
        if let (Some(first_dev), Some(next_dev), Some(close_dev)) =
            (api.find_first_dev, api.find_next_dev, api.find_dev_close)
        {
            let sp = BLUETOOTH_DEVICE_SEARCH_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
                fReturnAuthenticated: TRUE,
                fReturnRemembered: TRUE,
                fReturnUnknown: FALSE,
                fReturnConnected: TRUE,
                fIssueInquiry: FALSE,
                cTimeoutMultiplier: 0,
                hRadio: if hradio.is_null() {
                    std::ptr::null_mut()
                } else {
                    hradio
                },
            };
            let mut di: BLUETOOTH_DEVICE_INFO = std::mem::zeroed();
            di.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
            let df = first_dev(&sp, &mut di);
            if !df.is_null() && df != (-1isize as HANDLE) {
                loop {
                    let name = from_wide_slice(&di.szName);
                    if !name.is_empty() {
                        out.present = true;
                        let addr = di.Address.ullLong;
                        if !out.devices.iter().any(|d| d.address == addr) {
                            out.devices.push(BtDeviceInfo {
                                name,
                                address: addr,
                                class_of_device: di.ulClassofDevice,
                                connected: di.fConnected != 0,
                                remembered: di.fRemembered != 0,
                            });
                        }
                    }
                    di = std::mem::zeroed();
                    di.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
                    if next_dev(df, &mut di) == 0 {
                        break;
                    }
                }
                close_dev(df);
            }
        }

        if !hradio.is_null() {
            CloseHandle(hradio);
        }
    }

    out.devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.is_audio().cmp(&a.is_audio()))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out.devices.truncate(5);
    out
}

pub fn set_bluetooth_discoverable(enable: bool) -> bool {
    let api = bt_api();
    let (Some(first_radio), Some(close_radio)) = (api.find_first_radio, api.find_radio_close)
    else {
        return false;
    };
    unsafe {
        let params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
        };
        let mut hradio: HANDLE = std::ptr::null_mut();
        let hfind = first_radio(&params, &mut hradio);
        if hfind.is_null() || hfind == (-1isize as HANDLE) {
            return false;
        }
        close_radio(hfind);
        if hradio.is_null() {
            return false;
        }
        let mut ok = false;
        if let Some(inc) = api.enable_incoming {
            if enable {
                let _ = inc(hradio, TRUE);
            }
        }
        if let Some(disc) = api.enable_discovery {
            ok = disc(hradio, if enable { TRUE } else { FALSE }) != 0;
        }
        CloseHandle(hradio);
        ok
    }
}

pub fn toggle_bt_device_audio(address: u64, connect: bool) -> bool {
    let api = bt_api();
    let (Some(first_radio), Some(close_radio), Some(set_svc)) =
        (api.find_first_radio, api.find_radio_close, api.set_svc_state)
    else {
        return false;
    };
    unsafe {
        let params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
        };
        let mut hradio: HANDLE = std::ptr::null_mut();
        let hfind = first_radio(&params, &mut hradio);
        if hfind.is_null() || hfind == (-1isize as HANDLE) {
            return false;
        }
        close_radio(hfind);
        if hradio.is_null() {
            return false;
        }
        let mut di: BLUETOOTH_DEVICE_INFO = std::mem::zeroed();
        di.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        di.Address.ullLong = address;
        let flag = if connect { 1u32 } else { 0u32 };
        let r1 = set_svc(hradio, &di, &AUDIOSINK_SERVICE_UUID, flag);
        let r2 = set_svc(hradio, &di, &HANDSFREE_SERVICE_UUID, flag);
        CloseHandle(hradio);
        r1 == 0 || r2 == 0
    }
}

fn run_winrt_radio_power(kind: &str, turn_on: bool) {
    let state_str = if turn_on { "On" } else { "Off" };
    // Properly request WinRT Radio access AND pass explicit WindowsRuntime ContentType on enums/types
    // so both Wi-Fi and Bluetooth enable/disable cleanly on Windows 11 without elevation.
    let script = format!(
        "Add-Type -AssemblyName System.Runtime.WindowsRuntime; \
         $radioCls = [Windows.Devices.Radios.Radio,Windows.System.Devices,ContentType=WindowsRuntime]; \
         $accType = [Windows.Devices.Radios.RadioAccessStatus,Windows.Devices.Radios,ContentType=WindowsRuntime]; \
         $stateType = [Windows.Devices.Radios.RadioState,Windows.Devices.Radios,ContentType=WindowsRuntime]; \
         $listType = [System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]; \
         $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }})[0]; \
         $accOp = $radioCls::RequestAccessAsync(); \
         $tAcc = $asTask.MakeGenericMethod($accType).Invoke($null, @($accOp)); $tAcc.Wait(); \
         $op = $radioCls::GetRadiosAsync(); \
         $t = $asTask.MakeGenericMethod($listType).Invoke($null, @($op)); $t.Wait(); \
         foreach ($r in $t.Result) {{ if ($r.Kind.ToString() -eq '{kind}') {{ $s = $r.SetStateAsync($stateType::{state_str}); $t2 = $asTask.MakeGenericMethod($accType).Invoke($null, @($s)); $t2.Wait() }} }}"
    );
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output();
}

pub fn set_bt_radio_power_async(turn_on: bool, notify_hwnd: HWND) {
    let hwnd_raw = notify_hwnd as isize;
    std::thread::spawn(move || {
        run_winrt_radio_power("Bluetooth", turn_on);
        for _ in 0..6 {
            if query_bluetooth_status().radio_on == turn_on {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(160));
        }
        crate::apps::refresh_hw_summary_sync_public();
        unsafe {
            let hwnd = hwnd_raw as HWND;
            if !hwnd.is_null() && IsWindow(hwnd) != 0 {
                PostMessageW(hwnd, WM_APP_HW_REFRESH, 0, 0);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// 5. Windows Action Center Toast Listener (WinRT UserNotificationListener)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WinToastRecord {
    pub win_id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
}

pub fn query_windows_toasts_sync() -> Vec<WinToastRecord> {
    let script = "\
        Add-Type -AssemblyName System.Runtime.WindowsRuntime; \
        $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]; \
        $unl = [Windows.UI.Notifications.Management.UserNotificationListener,Windows.UI,ContentType=WindowsRuntime]::Current; \
        $accT = [Windows.UI.Notifications.Management.UserNotificationListenerAccessStatus,Windows.UI.Notifications.Management,ContentType=WindowsRuntime]; \
        $listT = [System.Collections.Generic.IReadOnlyList[Windows.UI.Notifications.UserNotification]]; \
        $t0 = $asTask.MakeGenericMethod($accT).Invoke($null, @($unl.RequestAccessAsync())); $t0.Wait(); \
        if ($t0.Result -eq 'Allowed') { \
            $t1 = $asTask.MakeGenericMethod($listT).Invoke($null, @($unl.GetNotificationsAsync([Windows.UI.Notifications.NotificationKinds]::Toast))); $t1.Wait(); \
            foreach ($n in ($t1.Result | Select-Object -First 12)) { \
                $app = ($n.AppInfo.DisplayInfo.DisplayName -replace '[\\t\\r\\n]+', ' '); \
                $lines = @($n.Notification.Visual.Bindings | Select-Object -First 1 | ForEach-Object { $_.GetTextElements() | ForEach-Object { ($_.Text -replace '[\\t\\r\\n]+', ' ') } }); \
                $title = if ($lines.Count -gt 0) { $lines[0] } else { 'Notification' }; \
                $body = if ($lines.Count -gt 1) { ($lines[1..($lines.Count-1)] -join ' • ') } else { '' }; \
                Write-Output (\"$($n.Id)`t$app`t$title`t$body\") \
            } \
        }";
    let Ok(out) = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(0x0800_0000)
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut res = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 3 {
            if let Ok(win_id) = parts[0].trim().parse::<u32>() {
                res.push(WinToastRecord {
                    win_id,
                    app: parts[1].trim().to_string(),
                    title: parts[2].trim().to_string(),
                    body: parts.get(3).map(|s| s.trim()).unwrap_or("").to_string(),
                });
            }
        }
    }
    res
}

pub fn dismiss_windows_toast_async(win_id: Option<u32>) {
    std::thread::spawn(move || {
        let action = match win_id {
            Some(id) => format!("$unl.RemoveNotification({})", id),
            None => "$unl.ClearNotifications()".to_string(),
        };
        let script = format!(
            "Add-Type -AssemblyName System.Runtime.WindowsRuntime; \
             $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }})[0]; \
             $unl = [Windows.UI.Notifications.Management.UserNotificationListener,Windows.UI,ContentType=WindowsRuntime]::Current; \
             $accT = [Windows.UI.Notifications.Management.UserNotificationListenerAccessStatus,Windows.UI.Notifications.Management,ContentType=WindowsRuntime]; \
             $t0 = $asTask.MakeGenericMethod($accT).Invoke($null, @($unl.RequestAccessAsync())); $t0.Wait(); \
             if ($t0.Result -eq 'Allowed') {{ {action} }}"
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .creation_flags(0x0800_0000)
            .output();
    });
}
