use crate::config::PinnedApp;
use crate::win32::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[allow(dead_code)]
pub struct IconBitmap {
    pub gp_bitmap: *mut GpBitmap,
    pub width: u32,
    pub height: u32,
}

unsafe impl Send for IconBitmap {}
unsafe impl Sync for IconBitmap {}

impl Drop for IconBitmap {
    fn drop(&mut self) {
        if !self.gp_bitmap.is_null() {
            unsafe {
                (gdip().dispose_image)(self.gp_bitmap);
            }
            self.gp_bitmap = std::ptr::null_mut();
        }
    }
}

impl IconBitmap {
    pub unsafe fn from_raw_pixels_32(
        w: i32,
        h: i32,
        pixels: &[u8],
        straight_argb: bool,
    ) -> Option<Self> {
        if w <= 0 || h <= 0 || pixels.len() < (w * h * 4) as usize {
            return None;
        }
        let format = if straight_argb {
            PIXEL_FORMAT_32BPP_ARGB
        } else {
            PIXEL_FORMAT_32BPP_PARGB
        };
        let mut bmp: *mut GpBitmap = std::ptr::null_mut();
        if (gdip().create_bitmap_scan0)(w, h, 0, PIXEL_FORMAT_32BPP_PARGB, std::ptr::null(), &mut bmp)
            != 0
            || bmp.is_null()
        {
            return None;
        }

        // Convert / copy pixels into PARGB bitmap via LockBits so GDI+ owns the memory
        let rect = RectI {
            X: 0,
            Y: 0,
            Width: w,
            Height: h,
        };
        let mut bd = BitmapData::default();
        if (gdip().bitmap_lock_bits)(
            bmp,
            &rect,
            2, // ImageLockModeWrite
            format,
            &mut bd,
        ) != 0
            || bd.Scan0.is_null()
        {
            (gdip().dispose_image)(bmp);
            return None;
        }

        let row_bytes = (w * 4) as usize;
        let rad = (w.min(h) as f32 * 0.16).max(2.0);
        let fw = w as f32;
        let fh = h as f32;
        for y in 0..h as usize {
            let src = &pixels[y * row_bytes..(y + 1) * row_bytes];
            let dst = std::slice::from_raw_parts_mut(
                (bd.Scan0 as *mut u8).add(y * bd.Stride.unsigned_abs() as usize),
                row_bytes,
            );
            dst.copy_from_slice(src);
            // Soften legacy opaque square icon corners once on load (zero per-frame clip overhead)
            let fy = y as f32 + 0.5;
            let dy_c = if fy < rad {
                rad - fy
            } else if fy > fh - rad {
                fy - (fh - rad)
            } else {
                0.0
            };
            if dy_c > 0.0 {
                for x in 0..w as usize {
                    let fx = x as f32 + 0.5;
                    let dx_c = if fx < rad {
                        rad - fx
                    } else if fx > fw - rad {
                        fx - (fw - rad)
                    } else {
                        0.0
                    };
                    if dx_c > 0.0 {
                        let dist = (dx_c * dx_c + dy_c * dy_c).sqrt() - rad;
                        if dist > -0.75 {
                            let cov = ((0.75 - dist) / 1.5).clamp(0.0, 1.0);
                            let idx = x * 4;
                            dst[idx] = ((dst[idx] as f32) * cov).round() as u8;
                            dst[idx + 1] = ((dst[idx + 1] as f32) * cov).round() as u8;
                            dst[idx + 2] = ((dst[idx + 2] as f32) * cov).round() as u8;
                            dst[idx + 3] = ((dst[idx + 3] as f32) * cov).round() as u8;
                        }
                    }
                }
            }
        }
        (gdip().bitmap_unlock_bits)(bmp, &mut bd);

        Some(Self {
            gp_bitmap: bmp,
            width: w as u32,
            height: h as u32,
        })
    }

    pub unsafe fn from_hbitmap(hbmp: HBITMAP) -> Option<Self> {
        if hbmp.is_null() {
            return None;
        }
        let mut bm = BITMAP::default();
        if GetObjectW(
            hbmp,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut BITMAP as *mut c_void,
        ) == 0
            || bm.bmWidth <= 0
            || bm.bmHeight <= 0
        {
            return None;
        }

        let w = bm.bmWidth;
        let h = bm.bmHeight;
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;

        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let hdc = GetDC(std::ptr::null_mut());
        let ok = GetDIBits(
            hdc,
            hbmp,
            0,
            h as u32,
            pixels.as_mut_ptr() as *mut c_void,
            &mut bi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(std::ptr::null_mut(), hdc);

        if ok != 0 {
            let mut has_alpha = false;
            let mut straight = false;
            for px in pixels.chunks_exact(4) {
                let a = px[3];
                if a > 0 {
                    has_alpha = true;
                    if px[0] > a || px[1] > a || px[2] > a {
                        straight = true;
                        break;
                    }
                }
            }
            if has_alpha {
                if let Some(icon) = Self::from_raw_pixels_32(w, h, &pixels, straight) {
                    return Some(icon);
                }
            }
        }

        let mut gpbmp: *mut GpBitmap = std::ptr::null_mut();
        if (gdip().create_bitmap_hbitmap)(hbmp, std::ptr::null_mut(), &mut gpbmp) == 0
            && !gpbmp.is_null()
        {
            Some(Self {
                gp_bitmap: gpbmp,
                width: w as u32,
                height: h as u32,
            })
        } else {
            None
        }
    }

    pub unsafe fn from_hicon(hicon: HICON) -> Option<Self> {
        if hicon.is_null() {
            return None;
        }
        let mut ii = ICONINFO::default();
        if GetIconInfo(hicon, &mut ii) != 0 {
            let mut result = None;
            if !ii.hbmColor.is_null() {
                let mut bm = BITMAP::default();
                if GetObjectW(
                    ii.hbmColor,
                    std::mem::size_of::<BITMAP>() as i32,
                    &mut bm as *mut BITMAP as *mut c_void,
                ) != 0
                    && bm.bmWidth > 0
                    && bm.bmHeight > 0
                    && bm.bmBitsPixel == 32
                {
                    let w = bm.bmWidth;
                    let h = bm.bmHeight;
                    let mut bi = BITMAPINFO::default();
                    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                    bi.bmiHeader.biWidth = w;
                    bi.bmiHeader.biHeight = -h;
                    bi.bmiHeader.biPlanes = 1;
                    bi.bmiHeader.biBitCount = 32;
                    bi.bmiHeader.biCompression = BI_RGB;
                    let mut pixels = vec![0u8; (w * h * 4) as usize];
                    let hdc = GetDC(std::ptr::null_mut());
                    let ok = GetDIBits(
                        hdc,
                        ii.hbmColor,
                        0,
                        h as u32,
                        pixels.as_mut_ptr() as *mut c_void,
                        &mut bi,
                        DIB_RGB_COLORS,
                    );
                    ReleaseDC(std::ptr::null_mut(), hdc);
                    if ok != 0 {
                        let mut has_alpha = false;
                        let mut straight = false;
                        for px in pixels.chunks_exact(4) {
                            let a = px[3];
                            if a > 0 {
                                has_alpha = true;
                                if px[0] > a || px[1] > a || px[2] > a {
                                    straight = true;
                                    break;
                                }
                            }
                        }
                        if has_alpha {
                            result = Self::from_raw_pixels_32(w, h, &pixels, straight);
                        }
                    }
                }
            }
            if !ii.hbmColor.is_null() {
                DeleteObject(ii.hbmColor);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask);
            }
            if result.is_some() {
                return result;
            }
        }

        let mut gpbmp: *mut GpBitmap = std::ptr::null_mut();
        if (gdip().create_bitmap_hicon)(hicon, &mut gpbmp) == 0 && !gpbmp.is_null() {
            let mut w = 0u32;
            let mut h = 0u32;
            (gdip().get_image_width)(gpbmp, &mut w);
            (gdip().get_image_height)(gpbmp, &mut h);
            Some(Self {
                gp_bitmap: gpbmp,
                width: w,
                height: h,
            })
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub target: String,
    pub is_aumid: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct LiveWindow {
    pub hwnd: HWND,
    pub title: String,
    pub app_id: String,
    pub exe_path: String,
    pub aumid: Option<String>,
    pub is_minimized: bool,
    pub is_foreground: bool,
}

#[derive(Clone)]
pub struct DockAppEntry {
    pub id: String,
    pub name: String,
    pub target: String,
    pub is_aumid: bool,
    pub is_pinned: bool,
    pub windows: Vec<LiveWindow>,
    pub is_active: bool,
    pub icon: Option<Arc<IconBitmap>>,
}

#[derive(Clone)]
pub struct BackgroundTrayApp {
    #[allow(dead_code)]
    pub id: String,
    pub name: String,
    pub tooltip: String,
    pub exe_path: String,
    pub pids: Vec<u32>,
    pub has_visible_window: bool,
    pub icon: Option<Arc<IconBitmap>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemStatus {
    pub time_str: String,
    pub date_str: String,
    pub battery_pct: Option<u8>,
    pub battery_charging: bool,
    pub volume_pct: u32,
    pub muted: bool,
    pub online: bool,
    pub brightness_pct: Option<u32>,
    pub wifi_on: bool,
    pub wifi_ssid: String,
    pub wifi_signal: u32,
    pub bt_on: bool,
    pub bt_connected_name: String,
}

#[derive(Clone, Default)]
struct CachedHwSummary {
    initialized: bool,
    brightness_pct: Option<u32>,
    wifi_on: bool,
    wifi_ssid: String,
    wifi_signal: u32,
    bt_on: bool,
    bt_connected_name: String,
}

static HW_SUMMARY_CACHE: OnceLock<Mutex<CachedHwSummary>> = OnceLock::new();
static HW_REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

fn hw_summary_lock() -> &'static Mutex<CachedHwSummary> {
    HW_SUMMARY_CACHE.get_or_init(|| Mutex::new(CachedHwSummary::default()))
}

fn query_hw_summary_sync() -> CachedHwSummary {
    let brightness_pct = crate::system_hw::read_display_brightness();
    let winfo = crate::system_hw::query_wifi_details(false);
    let binfo = crate::system_hw::query_bluetooth_status();
    let bt_connected_name = binfo
        .devices
        .iter()
        .find(|d| d.connected)
        .map(|d| d.name.clone())
        .unwrap_or_default();
    let summary = CachedHwSummary {
        initialized: true,
        brightness_pct,
        wifi_on: winfo.radio_on,
        wifi_ssid: winfo.connected_ssid,
        wifi_signal: winfo.signal_pct,
        bt_on: binfo.present && binfo.radio_on,
        bt_connected_name,
    };
    if let Ok(mut g) = hw_summary_lock().lock() {
        *g = summary.clone();
    }
    summary
}

pub fn refresh_hw_summary_sync_public() {
    let _ = query_hw_summary_sync();
}

/// Refreshes slow WMI Brightness, WLAN, and Bluetooth status off the main UI thread
/// so dock and panel animations never hitch.
pub fn refresh_hw_summary_async(notify_hwnd: HWND) {
    if HW_REFRESH_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd_raw = notify_hwnd as usize;
    std::thread::spawn(move || {
        unsafe {
            CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED);
        }
        let _ = query_hw_summary_sync();
        crate::system_hw::shutdown_hardware_com();
        unsafe {
            CoUninitialize();
        }
        HW_REFRESH_IN_FLIGHT.store(false, Ordering::SeqCst);
        let hw = hwnd_raw as HWND;
        if !hw.is_null() {
            unsafe { PostMessageW(hw, crate::system_hw::WM_APP_HW_REFRESH, 0, 0) };
        }
    });
}

impl SystemStatus {
    /// Non-blocking status snapshot (<0.5ms) using background-cached hardware state.
    pub fn query_fast() -> Self {
        let cached = hw_summary_lock()
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        if cached.initialized {
            Self::build_with_hw(cached)
        } else {
            Self::query()
        }
    }

    pub fn query() -> Self {
        let hw = query_hw_summary_sync();
        Self::build_with_hw(hw)
    }

    fn build_with_hw(hw: CachedHwSummary) -> Self {
        unsafe {
            let mut st = SYSTEMTIME::default();
            GetLocalTime(&mut st);
            let hour12 = match st.wHour % 12 {
                0 => 12,
                h => h,
            };
            let ampm = if st.wHour < 12 { "AM" } else { "PM" };
            let time_str = format!("{}:{:02} {}", hour12, st.wMinute, ampm);
            let months = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            let m = months.get((st.wMonth as usize).saturating_sub(1)).copied().unwrap_or("");
            let date_str = format!("{} {}", m, st.wDay);

            let mut sps = SYSTEM_POWER_STATUS::default();
            let (battery_pct, battery_charging) = if GetSystemPowerStatus(&mut sps) != 0
                && sps.BatteryFlag != 128
                && sps.BatteryLifePercent <= 100
            {
                (Some(sps.BatteryLifePercent), sps.ACLineStatus == 1)
            } else {
                (None, false)
            };

            let (volume_pct, muted) = read_master_volume();
            let online = is_internet_connected();

            Self {
                time_str,
                date_str,
                battery_pct,
                battery_charging,
                volume_pct,
                muted,
                online,
                brightness_pct: hw.brightness_pct,
                wifi_on: hw.wifi_on,
                wifi_ssid: hw.wifi_ssid,
                wifi_signal: hw.wifi_signal,
                bt_on: hw.bt_on,
                bt_connected_name: hw.bt_connected_name,
            }
        }
    }
}

pub struct IconCache {
    map: HashMap<String, Option<Arc<IconBitmap>>>,
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn get_or_load(
        &mut self,
        key: &str,
        target: &str,
        is_aumid: bool,
        sample_hwnd: Option<HWND>,
    ) -> Option<Arc<IconBitmap>> {
        if let Some(cached) = self.map.get(key) {
            return cached.clone();
        }
        let loaded = load_icon_bitmap(target, is_aumid, sample_hwnd).map(Arc::new);
        self.map.insert(key.to_string(), loaded.clone());
        loaded
    }
}

fn is_generic_blank_icon_pixels(pixels: &[u8]) -> bool {
    let mut opaque = 0usize;
    let mut offwhite = 0usize;
    let mut colorful = 0usize;
    for px in pixels.chunks_exact(4) {
        let a = px[3];
        if a > 128 {
            opaque += 1;
            let b = px[0];
            let g = px[1];
            let r = px[2];
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            if r >= 232 && g >= 232 && b >= 232 && (mx - mn) <= 8 {
                offwhite += 1;
            }
            if (mx - mn) > 20 {
                colorful += 1;
            }
        }
    }
    opaque > 64 && offwhite * 100 / opaque > 68 && colorful * 100 / opaque < 3
}

pub fn resolve_known_folder_prefix(target: &str) -> String {
    let l = target.to_lowercase();
    let known_prefixes = [
        ("{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\\", "C:\\Windows\\System32\\"),
        ("{d65231b0-b2f1-4857-a4ce-a8e7c6ea7d27}\\", "C:\\Windows\\SysWOW64\\"),
        ("{f38bf404-1d43-42f2-9305-67de0b28fc23}\\", "C:\\Windows\\"),
        ("{6d809377-6af0-444b-8957-a3773f02200e}\\", "C:\\Program Files\\"),
        ("{7c5a40ef-a0fb-4bfc-874a-c0f2e0b9fa8e}\\", "C:\\Program Files (x86)\\"),
    ];
    for (guid_pfx, real_pfx) in known_prefixes {
        if l.starts_with(guid_pfx) {
            let rest = &target[guid_pfx.len()..];
            return format!("{}{}", real_pfx, rest);
        }
    }
    target.to_string()
}

fn fallback_system_exe_for_aumid(target: &str) -> Option<String> {
    let l = target.to_lowercase();
    let resolved = resolve_known_folder_prefix(target);
    if resolved != target {
        return Some(resolved);
    }
    if l == "microsoft.windows.explorer" {
        Some("C:\\Windows\\explorer.exe".to_string())
    } else if l.contains("windowsnotepad") {
        Some("C:\\Windows\\System32\\notepad.exe".to_string())
    } else if l.contains("windowscalculator") {
        Some("C:\\Windows\\System32\\calc.exe".to_string())
    } else if l.contains("windowsterminal") || l.contains("command prompt") {
        Some("C:\\Windows\\System32\\cmd.exe".to_string())
    } else if l.contains("immersivecontrolpanel") {
        Some("C:\\Windows\\System32\\control.exe".to_string())
    } else if l.contains("taskmgr") {
        Some("C:\\Windows\\System32\\Taskmgr.exe".to_string())
    } else {
        None
    }
}

fn load_icon_bitmap(
    target: &str,
    is_aumid: bool,
    sample_hwnd: Option<HWND>,
) -> Option<IconBitmap> {
    unsafe {
        if is_aumid && !target.is_empty() {
            let parsing = format!("shell:AppsFolder\\{}", target);
            if let Some((bmp, is_blank)) = shell_item_icon_checked(&parsing, 96, false) {
                if !is_blank {
                    return Some(bmp);
                }
            }
        }

        if let Some(hwnd) = sample_hwnd {
            if let Some(bmp) = window_hicon_bitmap(hwnd) {
                return Some(bmp);
            }
        }

        if !target.is_empty() && Path::new(target).exists() {
            if let Some((bmp, is_blank)) = shell_item_icon_checked(target, 96, true) {
                if !is_blank {
                    return Some(bmp);
                }
            }
        }

        if let Some(ref sys_exe) = fallback_system_exe_for_aumid(target) {
            if Path::new(sys_exe).exists() {
                if let Some((bmp, is_blank)) = shell_item_icon_checked(sys_exe, 96, true) {
                    if !is_blank {
                        return Some(bmp);
                    }
                }
            }
        }

        if !target.is_empty() && !is_aumid {
            let wtarget = to_wide(target);
            let mut large: HICON = std::ptr::null_mut();
            let count = ExtractIconExW(wtarget.as_ptr(), 0, &mut large, std::ptr::null_mut(), 1);
            if count > 0 && !large.is_null() {
                let bmp = IconBitmap::from_hicon(large);
                DestroyIcon(large);
                if bmp.is_some() {
                    return bmp;
                }
            }
            let mut sfi: SHFILEINFOW = std::mem::zeroed();
            if SHGetFileInfoW(
                wtarget.as_ptr(),
                0,
                &mut sfi,
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            ) != 0
                && !sfi.hIcon.is_null()
            {
                let bmp = IconBitmap::from_hicon(sfi.hIcon);
                DestroyIcon(sfi.hIcon);
                if bmp.is_some() {
                    return bmp;
                }
            }
        }
        None
    }
}

unsafe fn shell_item_icon_checked(
    parsing_name: &str,
    size: i32,
    icon_only: bool,
) -> Option<(IconBitmap, bool)> {
    let f = dyn_api().sh_create_item_name?;
    let wpath = to_wide(parsing_name);
    let mut item: *mut c_void = std::ptr::null_mut();
    if f(wpath.as_ptr(), std::ptr::null_mut(), &IID_IShellItem, &mut item) != 0 || item.is_null() {
        return None;
    }
    let factory = com_query_interface(item, &IID_IShellItemImageFactory);
    com_release(item);
    let factory = factory?;
    let flags = if icon_only {
        SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY
    } else {
        SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK
    };
    let hbmp = shell_item_image_factory_get_image(factory, size, flags)
        .or_else(|| shell_item_image_factory_get_image(factory, size, SIIGBF_RESIZETOFIT));
    com_release(factory);
    let hbmp = hbmp?;
    let is_blank = check_hbitmap_is_blank(hbmp);
    let result = IconBitmap::from_hbitmap(hbmp)?;
    DeleteObject(hbmp);
    Some((result, is_blank))
}

unsafe fn check_hbitmap_is_blank(hbmp: HBITMAP) -> bool {
    let mut bm = BITMAP::default();
    if GetObjectW(
        hbmp,
        std::mem::size_of::<BITMAP>() as i32,
        &mut bm as *mut BITMAP as *mut c_void,
    ) == 0
        || bm.bmWidth <= 0
        || bm.bmHeight <= 0
    {
        return false;
    }
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = bm.bmWidth;
    bi.bmiHeader.biHeight = -bm.bmHeight;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut pixels = vec![0u8; (bm.bmWidth * bm.bmHeight * 4) as usize];
    let hdc = GetDC(std::ptr::null_mut());
    let ok = GetDIBits(
        hdc,
        hbmp,
        0,
        bm.bmHeight as u32,
        pixels.as_mut_ptr() as *mut c_void,
        &mut bi,
        DIB_RGB_COLORS,
    );
    ReleaseDC(std::ptr::null_mut(), hdc);
    ok != 0 && is_generic_blank_icon_pixels(&pixels)
}

unsafe fn window_hicon_bitmap(hwnd: HWND) -> Option<IconBitmap> {
    let mut hicon: usize = 0;
    let ok = SendMessageTimeoutW(
        hwnd,
        WM_GETICON,
        ICON_BIG,
        0,
        SMTO_ABORTIFHUNG,
        50,
        &mut hicon,
    );
    if ok != 0 && hicon != 0 {
        if let Some(bmp) = IconBitmap::from_hicon(hicon as HICON) {
            return Some(bmp);
        }
    }
    let cls_big = GetClassLongPtrW(hwnd, GCLP_HICON);
    if cls_big != 0 {
        if let Some(bmp) = IconBitmap::from_hicon(cls_big as HICON) {
            return Some(bmp);
        }
    }
    let ok2 = SendMessageTimeoutW(
        hwnd,
        WM_GETICON,
        ICON_SMALL2,
        0,
        SMTO_ABORTIFHUNG,
        50,
        &mut hicon,
    );
    if ok2 != 0 && hicon != 0 {
        if let Some(bmp) = IconBitmap::from_hicon(hicon as HICON) {
            return Some(bmp);
        }
    }
    let cls_sm = GetClassLongPtrW(hwnd, GCLP_HICONSM);
    if cls_sm != 0 {
        if let Some(bmp) = IconBitmap::from_hicon(cls_sm as HICON) {
            return Some(bmp);
        }
    }
    None
}

pub fn discover_installed_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    unsafe {
        if let Some(sh_known) = dyn_api().sh_known_folder_item {
            let mut folder: *mut c_void = std::ptr::null_mut();
            if sh_known(
                &FOLDERID_AppsFolder,
                0,
                std::ptr::null_mut(),
                &IID_IShellItem,
                &mut folder,
            ) == 0
                && !folder.is_null()
            {
                if let Some(enumerator) =
                    shell_item_bind_to_handler(folder, &BHID_EnumItems, &IID_IEnumShellItems)
                {
                    while let Some(item) = enum_shell_items_next(enumerator) {
                        let name = shell_item_get_display_name(item, SIGDN_NORMALDISPLAY);
                        let parsing = shell_item_get_display_name(item, SIGDN_DESKTOPABSOLUTEPARSING);
                        com_release(item);
                        if let (Some(name), Some(target)) = (name, parsing) {
                            let lower = name.to_lowercase();
                            if !name.trim().is_empty()
                                && !target.trim().is_empty()
                                && !lower.contains("uninstall")
                            {
                                apps.push(InstalledApp {
                                    name,
                                    target,
                                    is_aumid: true,
                                });
                            }
                        }
                    }
                    com_release(enumerator);
                }
                com_release(folder);
            }
        }
    }

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps.dedup_by(|a, b| a.target.eq_ignore_ascii_case(&b.target));
    apps
}

pub fn default_pinned_apps(installed: &[InstalledApp]) -> Vec<PinnedApp> {
    let mut pinned = Vec::new();
    let wanted: &[(&str, &[&str])] = &[
        ("File Explorer", &["file explorer", "explorer"]),
        ("Browser", &["google chrome", "microsoft edge", "brave", "mozilla firefox"]),
        ("Terminal", &["windows terminal", "terminal", "windows powershell", "command prompt"]),
        ("Visual Studio Code", &["visual studio code"]),
        ("Settings", &["settings"]),
        ("Notepad", &["notepad"]),
        ("Calculator", &["calculator"]),
    ];

    for (fallback_name, patterns) in wanted {
        let found = patterns.iter().find_map(|pat| {
            installed
                .iter()
                .find(|app| app.name.to_lowercase().contains(pat))
        });
        if let Some(app) = found {
            if !pinned.iter().any(|p: &PinnedApp| p.target.eq_ignore_ascii_case(&app.target)) {
                pinned.push(PinnedApp {
                    id: normalize_app_id(&app.target, true),
                    name: app.name.clone(),
                    target: app.target.clone(),
                    is_aumid: true,
                });
            }
        } else if *fallback_name == "File Explorer" {
            pinned.push(PinnedApp {
                id: "explorer.exe".to_string(),
                name: "File Explorer".to_string(),
                target: "C:\\Windows\\explorer.exe".to_string(),
                is_aumid: false,
            });
        }
    }
    pinned
}

pub fn normalize_app_id(target: &str, is_aumid: bool) -> String {
    if is_aumid {
        let lower = target.to_lowercase();
        if let Some(stem) = Path::new(&lower).file_stem().and_then(|s| s.to_str()) {
            if lower.ends_with(".exe") {
                return stem.to_string();
            }
        }
        lower
    } else {
        Path::new(target)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(target)
            .to_lowercase()
    }
}

fn process_exe_path(pid: u32) -> String {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if h.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok != 0 && len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

struct ChildPidCtx {
    host_pid: u32,
    real_pid: Option<u32>,
}

unsafe extern "system" fn find_uwp_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut ChildPidCtx);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 && pid != ctx.host_pid {
        ctx.real_pid = Some(pid);
        return FALSE;
    }
    TRUE
}

struct EnumWindowsCtx {
    own_pid: u32,
    fg_hwnd: HWND,
    out: Vec<LiveWindow>,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumWindowsCtx);
    if IsWindowVisible(hwnd) == 0 {
        return TRUE;
    }
    if dwm_is_cloaked(hwnd) {
        return TRUE;
    }

    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
        return TRUE;
    }
    if (ex_style & WS_EX_NOACTIVATE) != 0 && (ex_style & WS_EX_APPWINDOW) == 0 {
        return TRUE;
    }

    let owner = GetWindow(hwnd, GW_OWNER);
    if !owner.is_null() && (ex_style & WS_EX_APPWINDOW) == 0 {
        return TRUE;
    }

    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == ctx.own_pid {
        return TRUE;
    }

    let mut title_buf = [0u16; 256];
    let tlen = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
    if tlen <= 0 {
        return TRUE;
    }
    let title = from_wide_slice(&title_buf[..tlen as usize]);
    if title == "Program Manager"
        || title == "Windows Input Experience"
        || title == "MainWindow"
    {
        return TRUE;
    }

    let mut cls_buf = [0u16; 128];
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
    ) {
        return TRUE;
    }

    let mut real_pid = pid;
    if cls == "ApplicationFrameWindow" {
        let mut child_ctx = ChildPidCtx {
            host_pid: pid,
            real_pid: None,
        };
        EnumChildWindows(
            hwnd,
            find_uwp_child_proc,
            &mut child_ctx as *mut ChildPidCtx as LPARAM,
        );
        if let Some(rp) = child_ctx.real_pid {
            real_pid = rp;
        }
    }

    let exe_path = process_exe_path(real_pid);
    if exe_path.to_lowercase().ends_with("textinputhost.exe")
        || exe_path.to_lowercase().ends_with("searchhost.exe")
        || exe_path.to_lowercase().ends_with("startmenuexperiencehost.exe")
        || exe_path.to_lowercase().ends_with("shellexperiencehost.exe")
    {
        return TRUE;
    }

    let aumid = get_window_aumid(hwnd);
    let app_id = if let Some(ref a) = aumid {
        normalize_app_id(a, true)
    } else if !exe_path.is_empty() {
        normalize_app_id(&exe_path, false)
    } else {
        format!("hwnd_{}", hwnd as usize)
    };

    ctx.out.push(LiveWindow {
        hwnd,
        title,
        app_id,
        exe_path,
        aumid,
        is_minimized: IsIconic(hwnd) != 0,
        is_foreground: hwnd == ctx.fg_hwnd,
    });
    TRUE
}

pub fn enumerate_live_windows() -> Vec<LiveWindow> {
    unsafe {
        let own_pid = std::process::id();
        let fg = GetForegroundWindow();
        let fg_root = if !fg.is_null() {
            GetAncestor(fg, GA_ROOTOWNER)
        } else {
            std::ptr::null_mut()
        };
        let mut ctx = EnumWindowsCtx {
            own_pid,
            fg_hwnd: if !fg_root.is_null() { fg_root } else { fg },
            out: Vec::new(),
        };
        EnumWindows(enum_windows_proc, &mut ctx as *mut EnumWindowsCtx as LPARAM);
        ctx.out
    }
}

pub fn build_dock_entries(
    pinned: &[PinnedApp],
    live: &[LiveWindow],
    icons: &mut IconCache,
) -> Vec<DockAppEntry> {
    let mut entries: Vec<DockAppEntry> = Vec::new();
    let mut used_window = vec![false; live.len()];

    for p in pinned {
        let pid_norm = normalize_app_id(&p.target, p.is_aumid);
        let p_name_norm = p.name.to_lowercase();
        let mut matched = Vec::new();
        for (idx, w) in live.iter().enumerate() {
            if used_window[idx] {
                continue;
            }
            let same_id = w.app_id == p.id || w.app_id == pid_norm;
            let same_aumid = w
                .aumid
                .as_ref()
                .map(|a| a.eq_ignore_ascii_case(&p.target))
                .unwrap_or(false);
            let same_exe = !w.exe_path.is_empty()
                && (w.exe_path.eq_ignore_ascii_case(&p.target)
                    || (p.target.eq_ignore_ascii_case("Microsoft.Windows.Explorer")
                        && w.exe_path.to_lowercase().ends_with("explorer.exe"))
                    || (p_name_norm.contains("terminal")
                        && w.exe_path.to_lowercase().ends_with("windowsterminal.exe"))
                    || (p_name_norm.contains("settings")
                        && w.exe_path.to_lowercase().ends_with("systemsettings.exe")));
            if same_id || same_aumid || same_exe {
                used_window[idx] = true;
                matched.push(w.clone());
            }
        }
        let is_active = matched.iter().any(|w| w.is_foreground);
        let sample_hwnd = matched.first().map(|w| w.hwnd);
        let icon = icons.get_or_load(&p.id, &p.target, p.is_aumid, sample_hwnd);
        entries.push(DockAppEntry {
            id: p.id.clone(),
            name: p.name.clone(),
            target: p.target.clone(),
            is_aumid: p.is_aumid,
            is_pinned: true,
            windows: matched,
            is_active,
            icon,
        });
    }

    // Group remaining unpinned running windows by app_id
    let mut extra_order: Vec<String> = Vec::new();
    let mut extra_map: HashMap<String, Vec<LiveWindow>> = HashMap::new();
    for (idx, w) in live.iter().enumerate() {
        if used_window[idx] {
            continue;
        }
        if !extra_map.contains_key(&w.app_id) {
            extra_order.push(w.app_id.clone());
        }
        extra_map.entry(w.app_id.clone()).or_default().push(w.clone());
    }

    for app_id in extra_order {
        if let Some(wins) = extra_map.remove(&app_id) {
            let first = &wins[0];
            let is_active = wins.iter().any(|w| w.is_foreground);
            let (target, is_aumid) = if let Some(ref a) = first.aumid {
                (a.clone(), true)
            } else {
                (first.exe_path.clone(), false)
            };
            let display_name = if !first.exe_path.is_empty() {
                Path::new(&first.exe_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(prettify_exe_name)
                    .unwrap_or_else(|| first.title.clone())
            } else {
                first.title.clone()
            };
            let icon = icons.get_or_load(&app_id, &target, is_aumid, Some(first.hwnd));
            entries.push(DockAppEntry {
                id: app_id,
                name: display_name,
                target,
                is_aumid,
                is_pinned: false,
                windows: wins,
                is_active,
                icon,
            });
        }
    }

    entries
}

fn prettify_exe_name(stem: &str) -> String {
    match stem.to_lowercase().as_str() {
        "chrome" => "Google Chrome".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "explorer" => "File Explorer".to_string(),
        "code" => "VS Code".to_string(),
        "windowsterminal" => "Terminal".to_string(),
        "systemsettings" => "Settings".to_string(),
        "notepad" => "Notepad".to_string(),
        "cmd" => "Command Prompt".to_string(),
        "powershell" | "pwsh" => "PowerShell".to_string(),
        "taskmgr" => "Task Manager".to_string(),
        "applicationframehost" => "App".to_string(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                None => stem.to_string(),
            }
        }
    }
}

pub fn launch_app(target: &str, is_aumid: bool) {
    unsafe {
        if is_aumid {
            let explorer = to_wide("explorer.exe");
            let arg = to_wide(&format!("shell:AppsFolder\\{}", target));
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                explorer.as_ptr(),
                arg.as_ptr(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        } else {
            let file = to_wide(target);
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

#[allow(dead_code)]
pub fn focus_or_toggle_window(entry: &DockAppEntry) {
    if entry.windows.is_empty() {
        launch_app(&entry.target, entry.is_aumid);
        return;
    }

    unsafe {
        if entry.windows.len() == 1 {
            let w = &entry.windows[0];
            if w.is_foreground && IsIconic(w.hwnd) == 0 {
                ShowWindow(w.hwnd, SW_MINIMIZE);
                return;
            }
            activate_hwnd(w.hwnd);
        } else {
            // Cycle to next window if currently foreground, else activate first non-minimized or first
            if let Some(pos) = entry.windows.iter().position(|w| w.is_foreground) {
                let next = &entry.windows[(pos + 1) % entry.windows.len()];
                activate_hwnd(next.hwnd);
            } else {
                activate_hwnd(entry.windows[0].hwnd);
            }
        }
    }
}

pub unsafe fn activate_hwnd(hwnd: HWND) {
    if IsWindow(hwnd) == 0 {
        return;
    }
    if IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
    } else {
        ShowWindow(hwnd, SW_SHOW);
    }
    let fg = GetForegroundWindow();
    let fg_tid = if !fg.is_null() {
        GetWindowThreadProcessId(fg, std::ptr::null_mut())
    } else {
        0
    };
    let cur_tid = GetCurrentThreadId();
    let mut attached = false;
    if fg_tid != 0 && fg_tid != cur_tid {
        attached = AttachThreadInput(cur_tid, fg_tid, TRUE) != 0;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 {
        AllowSetForegroundWindow(pid);
    }
    SetForegroundWindow(hwnd);
    if attached {
        AttachThreadInput(cur_tid, fg_tid, FALSE);
    }
}

pub unsafe fn maximize_and_activate_hwnd(hwnd: HWND) {
    if IsWindow(hwnd) == 0 {
        return;
    }
    ShowWindow(hwnd, SW_SHOWMAXIMIZED);
    activate_hwnd(hwnd);
}

pub unsafe fn capture_window_snapshot_bitmap(hwnd: HWND) -> Option<IconBitmap> {
    if IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return None;
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc) == 0 {
        return None;
    }
    let w = (rc.right - rc.left).clamp(16, 2400);
    let h = (rc.bottom - rc.top).clamp(16, 1600);
    if w <= 24 || h <= 24 {
        return None;
    }

    let screen_dc = GetDC(std::ptr::null_mut());
    if screen_dc.is_null() {
        return None;
    }
    let mem_dc = CreateCompatibleDC(screen_dc);
    let mut bi = BITMAPINFO::default();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let hbmp = CreateDIBSection(mem_dc, &bi, DIB_RGB_COLORS, &mut bits_ptr, std::ptr::null_mut(), 0);
    if hbmp.is_null() || bits_ptr.is_null() {
        if !hbmp.is_null() {
            DeleteObject(hbmp);
        }
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        return None;
    }
    let old = SelectObject(mem_dc, hbmp);
    let ok = PrintWindow(hwnd, mem_dc, PW_RENDERFULLCONTENT) != 0
        || PrintWindow(hwnd, mem_dc, 0) != 0;
    GdiFlush();

    let mut out_bmp: Option<IconBitmap> = None;
    if ok {
        let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (w * h * 4) as usize);
        let mut non_zero = false;
        for chunk in pixels.chunks_exact_mut(4) {
            if chunk[0] != 0 || chunk[1] != 0 || chunk[2] != 0 {
                non_zero = true;
            }
            if chunk[3] == 0 {
                chunk[3] = 255;
            }
        }
        if non_zero {
            let mut gp: *mut GpBitmap = std::ptr::null_mut();
            if (gdip().create_bitmap_scan0)(
                w,
                h,
                w * 4,
                PIXEL_FORMAT_32BPP_ARGB,
                bits_ptr as *const u8,
                &mut gp,
            ) == 0
                && !gp.is_null()
            {
                let mut copied: *mut GpBitmap = std::ptr::null_mut();
                if (gdip().create_bitmap_scan0)(w, h, 0, PIXEL_FORMAT_32BPP_PARGB, std::ptr::null(), &mut copied)
                    == 0
                    && !copied.is_null()
                {
                    let mut gfx: *mut GpGraphics = std::ptr::null_mut();
                    if (gdip().get_image_graphics)(copied, &mut gfx) == 0 && !gfx.is_null() {
                        (gdip().set_interpolation_mode)(gfx, INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC);
                        (gdip().draw_image_rect)(gfx, gp, 0.0, 0.0, w as f32, h as f32);
                        (gdip().delete_graphics)(gfx);
                        out_bmp = Some(IconBitmap {
                            gp_bitmap: copied,
                            width: w as u32,
                            height: h as u32,
                        });
                    } else {
                        (gdip().dispose_image)(copied);
                    }
                }
                (gdip().dispose_image)(gp);
            }
        }
    }

    SelectObject(mem_dc, old);
    DeleteObject(hbmp);
    DeleteDC(mem_dc);
    ReleaseDC(std::ptr::null_mut(), screen_dc);
    out_bmp
}

pub fn close_window(hwnd: HWND) {
    unsafe {
        if IsWindow(hwnd) != 0 {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

pub fn is_fullscreen_active_on_monitor(mon_rect: RECT, own_hwnds: &[HWND]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() || IsWindowVisible(fg) == 0 || own_hwnds.contains(&fg) {
            return false;
        }
        let mut cls = [0u16; 64];
        let clen = GetClassNameW(fg, cls.as_mut_ptr(), cls.len() as i32);
        let cname = from_wide_slice(&cls[..clen.max(0) as usize]);
        if matches!(
            cname.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg) != 0 && (style & WS_CAPTION) == WS_CAPTION {
            return false;
        }
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr) == 0 {
            return false;
        }
        let vis = dwm_extended_frame_bounds(fg).unwrap_or(wr);
        vis.left <= mon_rect.left
            && vis.top <= mon_rect.top
            && vis.right >= mon_rect.right
            && vis.bottom >= mon_rect.bottom
    }
}

pub fn resolve_dropped_path(raw_path: &str) -> Option<PinnedApp> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if !p.exists() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    let mut target = trimmed.to_string();
    let mut display_name = p
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trimmed.to_string());

    if lower.ends_with(".lnk") {
        if let Some(resolved) = resolve_shortcut_target(trimmed) {
            if !resolved.is_empty() && Path::new(&resolved).exists() {
                target = resolved;
            }
        }
    } else if p.is_file() && lower.ends_with(".exe") {
        display_name = prettify_exe_name(&display_name);
    }

    let id = normalize_app_id(&target, false);
    Some(PinnedApp {
        id,
        name: display_name,
        target,
        is_aumid: false,
    })
}

fn resolve_shortcut_target(lnk_path: &str) -> Option<String> {
    unsafe {
        let mut sl_ptr: *mut c_void = std::ptr::null_mut();
        if CoCreateInstance(
            &CLSID_ShellLink,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IShellLinkW,
            &mut sl_ptr,
        ) != 0
            || sl_ptr.is_null()
        {
            return None;
        }
        let pf = com_query_interface(sl_ptr, &IID_IPersistFile);
        if let Some(pf_ptr) = pf {
            let pf_vtbl = *(pf_ptr as *const *const *const c_void);
            // IPersistFile::Load is slot 5 (IUnknown 0..2, IPersist::GetClassID 3, IsDirty 4, Load 5)
            let load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT =
                std::mem::transmute(*pf_vtbl.add(5));
            let wlnk = to_wide(lnk_path);
            let hr = load(pf_ptr, wlnk.as_ptr(), STGM_READ);
            com_release(pf_ptr);
            if hr == 0 {
                let mut buf = [0u16; 1024];
                let sl_vtbl = *(sl_ptr as *const *const *const c_void);
                // IShellLinkW::GetPath is slot 3
                let get_path: unsafe extern "system" fn(
                    *mut c_void,
                    *mut u16,
                    i32,
                    *mut c_void,
                    u32,
                ) -> HRESULT = std::mem::transmute(*sl_vtbl.add(3));
                if get_path(
                    sl_ptr,
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    std::ptr::null_mut(),
                    0,
                ) == 0
                {
                    let out = from_wide_slice(&buf);
                    com_release(sl_ptr);
                    if !out.trim().is_empty() {
                        return Some(out);
                    }
                    return None;
                }
            }
        }
        com_release(sl_ptr);
        None
    }
}

pub fn primary_monitor_rects() -> (RECT, RECT) {
    unsafe {
        let pt = POINT { x: 0, y: 0 };
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            return (mi.rcMonitor, mi.rcWork);
        }
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        let r = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        (r, r)
    }
}

fn reg_read_subkey_string(hkey: usize, val_name: &str) -> Option<String> {
    unsafe {
        let wname = to_wide(val_name);
        let mut buf = [0u16; 1024];
        let mut cb = (buf.len() * 2) as u32;
        let mut rtype = 0u32;
        let ok = RegQueryValueExW(
            hkey,
            wname.as_ptr(),
            std::ptr::null_mut(),
            &mut rtype,
            buf.as_mut_ptr() as *mut u8,
            &mut cb,
        );
        if ok == 0 && (rtype == REG_SZ || rtype == 2) {
            let s = from_wide_slice(&buf);
            if !s.trim().is_empty() {
                return Some(s);
            }
        }
        None
    }
}

fn enumerate_running_exe_pids() -> HashMap<String, Vec<u32>> {
    let mut map: HashMap<String, Vec<u32>> = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return map;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                if pe.th32ProcessID != 0 {
                    let exe = process_exe_path(pe.th32ProcessID);
                    if !exe.is_empty() {
                        map.entry(exe.to_lowercase())
                            .or_default()
                            .push(pe.th32ProcessID);
                    }
                }
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    map
}

pub fn discover_background_tray_apps(
    icons: &mut IconCache,
    live_windows: &[LiveWindow],
) -> Vec<BackgroundTrayApp> {
    let running_map = enumerate_running_exe_pids();
    let visible_exes: std::collections::HashSet<String> = live_windows
        .iter()
        .filter(|w| !w.exe_path.is_empty())
        .map(|w| w.exe_path.to_lowercase())
        .collect();

    let mut found: HashMap<String, (String, String, Vec<u32>)> = HashMap::new();
    unsafe {
        let root_key = to_wide("Control Panel\\NotifyIconSettings");
        let mut hroot: usize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, root_key.as_ptr(), 0, KEY_READ, &mut hroot) == 0 {
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 256];
                let mut name_len = name_buf.len() as u32;
                let res = RegEnumKeyExW(
                    hroot,
                    idx,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                if res != 0 {
                    break;
                }
                idx += 1;

                let mut hsub: usize = 0;
                if RegOpenKeyExW(hroot, name_buf.as_ptr(), 0, KEY_READ, &mut hsub) == 0 {
                    if let Some(raw_exe) = reg_read_subkey_string(hsub, "ExecutablePath") {
                        let resolved = resolve_known_folder_prefix(&raw_exe);
                        let lower = resolved.to_lowercase();
                        let skip = lower.ends_with("explorer.exe")
                            || lower.ends_with("monotificationux.exe")
                            || lower.ends_with("startmenuexperiencehost.exe")
                            || lower.ends_with("shellexperiencehost.exe")
                            || lower.ends_with("searchhost.exe")
                            || lower.ends_with("textinputhost.exe");
                        if !skip {
                            if let Some(pids) = running_map.get(&lower) {
                                let tip = reg_read_subkey_string(hsub, "InitialTooltip")
                                    .unwrap_or_default();
                                let entry = found.entry(lower.clone()).or_insert_with(|| {
                                    (resolved.clone(), tip.clone(), pids.clone())
                                });
                                if entry.1.is_empty() && !tip.is_empty() {
                                    entry.1 = tip;
                                }
                            }
                        }
                    }
                    RegCloseKey(hsub);
                }
            }
            RegCloseKey(hroot);
        }
    }

    // Ensure self (Liquid Glass Taskbar Studio) is always accessible cleanly in background tray
    if let Ok(self_exe) = std::env::current_exe() {
        let s_str = self_exe.to_string_lossy().to_string();
        let lower = s_str.to_lowercase();
        found.entry(lower).or_insert_with(|| {
            (
                s_str,
                "Liquid Glass Taskbar Studio".to_string(),
                vec![std::process::id()],
            )
        });
    }

    let mut out: Vec<BackgroundTrayApp> = Vec::with_capacity(found.len());
    for (lower, (exe_path, tooltip, pids)) in found {
        let stem = Path::new(&exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App");
        let name = if tooltip.trim().is_empty() {
            tray_pretty_name(stem)
        } else {
            let short = tooltip.split('\n').next().unwrap_or(&tooltip).trim();
            if short.len() > 32 {
                tray_pretty_name(stem)
            } else {
                short.to_string()
            }
        };
        let tip_display = if tooltip.trim().is_empty() {
            name.clone()
        } else {
            tooltip.replace('\r', " ").replace('\n', " • ")
        };
        let has_vis = visible_exes.contains(&lower);
        let id = format!("tray_{}", lower);
        let icon = icons.get_or_load(&id, &exe_path, false, None);
        out.push(BackgroundTrayApp {
            id,
            name,
            tooltip: tip_display,
            exe_path,
            pids,
            has_visible_window: has_vis,
            icon,
        });
    }

    // Background-only apps first, then apps also open on taskbar, sorted alphabetically
    out.sort_by(|a, b| {
        a.has_visible_window
            .cmp(&b.has_visible_window)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn tray_pretty_name(stem: &str) -> String {
    match stem.to_lowercase().as_str() {
        "securityhealthsystray" => "Windows Security".to_string(),
        "nvcontainer" => "NVIDIA Settings".to_string(),
        "vgtray" => "Riot Vanguard".to_string(),
        "liquid-glass-taskbar" => "Liquid Glass Studio".to_string(),
        "phoneexperiencehost" => "Phone Link".to_string(),
        "whatsapp.root" => "WhatsApp".to_string(),
        "riotclientservices" => "Riot Client".to_string(),
        "rvrvpngui" => "Radmin VPN".to_string(),
        _ => prettify_exe_name(stem),
    }
}

struct PidWindowScan {
    pids: Vec<u32>,
    own_pid: u32,
    best_hwnd: HWND,
    all_titled: Vec<HWND>,
}

unsafe extern "system" fn find_tray_pid_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut PidWindowScan);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == ctx.own_pid || !ctx.pids.contains(&pid) {
        return TRUE;
    }
    let mut tbuf = [0u16; 128];
    let tlen = GetWindowTextW(hwnd, tbuf.as_mut_ptr(), tbuf.len() as i32);
    if tlen <= 0 {
        return TRUE;
    }
    let title = from_wide_slice(&tbuf[..tlen as usize]);
    if title.is_empty() || title == "Default IME" || title == "MSCTFIME UI" {
        return TRUE;
    }
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let vis = IsWindowVisible(hwnd) != 0;
    let has_caption = (style & WS_CAPTION) == WS_CAPTION && (ex_style & WS_EX_TOOLWINDOW) == 0;
    if vis || IsIconic(hwnd) != 0 || has_caption {
        ctx.all_titled.push(hwnd);
        if ctx.best_hwnd.is_null() && vis {
            ctx.best_hwnd = hwnd;
        }
    }
    TRUE
}

pub fn activate_background_tray_app(app: &BackgroundTrayApp) -> bool {
    let own_pid = std::process::id();
    if app.pids.contains(&own_pid) {
        return false; // Caller opens Studio cleanly
    }

    let lower = app.exe_path.to_lowercase();
    if lower.ends_with("securityhealthsystray.exe") {
        launch_app("windowsdefender:", false);
        return true;
    }

    let mut scan = PidWindowScan {
        pids: app.pids.clone(),
        own_pid,
        best_hwnd: std::ptr::null_mut(),
        all_titled: Vec::new(),
    };
    unsafe {
        EnumWindows(find_tray_pid_window, &mut scan as *mut PidWindowScan as LPARAM);
        let target_hwnd = if !scan.best_hwnd.is_null() {
            scan.best_hwnd
        } else if let Some(&h) = scan.all_titled.first() {
            h
        } else {
            std::ptr::null_mut()
        };
        if !target_hwnd.is_null() {
            activate_hwnd(target_hwnd);
            return true;
        }
    }

    if lower.ends_with("nvcontainer.exe") {
        let nvcpl = "C:\\Windows\\System32\\nvcplui.exe";
        if Path::new(nvcpl).exists() {
            launch_app(nvcpl, false);
        } else {
            launch_app("shell:AppsFolder\\NVIDIACorp.NVIDIAControlPanel_56jybvy8sckqj!NVIDIACorp.NVIDIAControlPanel", true);
        }
        return true;
    }

    if !app.exe_path.is_empty() && Path::new(&app.exe_path).exists() {
        launch_app(&app.exe_path, false);
    }
    true
}

pub fn close_background_tray_app(app: &BackgroundTrayApp) {
    let own_pid = std::process::id();
    if app.pids.contains(&own_pid) {
        return;
    }
    let mut scan = PidWindowScan {
        pids: app.pids.clone(),
        own_pid,
        best_hwnd: std::ptr::null_mut(),
        all_titled: Vec::new(),
    };
    unsafe {
        EnumWindows(find_tray_pid_window, &mut scan as *mut PidWindowScan as LPARAM);
        for h in scan.all_titled {
            close_window(h);
        }
    }
}

pub fn open_native_windows_tray_overflow() {
    unsafe {
        let tray = FindWindowW(to_wide("Shell_TrayWnd").as_ptr(), std::ptr::null());
        if !tray.is_null() && IsWindowVisible(tray) == 0 {
            ShowWindow(tray, SW_SHOWNA);
        }
        let ov = FindWindowW(
            to_wide("TopLevelWindowForOverflowXamlIsland").as_ptr(),
            std::ptr::null(),
        );
        if !ov.is_null() {
            ShowWindow(ov, SW_SHOW);
            SetForegroundWindow(ov);
        } else {
            let legacy = FindWindowW(
                to_wide("NotifyIconOverflowWindow").as_ptr(),
                std::ptr::null(),
            );
            if !legacy.is_null() {
                ShowWindow(legacy, SW_SHOW);
                SetForegroundWindow(legacy);
            } else {
                send_win_combo(VK_B);
            }
        }
    }
}
