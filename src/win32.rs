#![allow(non_snake_case, non_camel_case_types, non_upper_case_globals, dead_code)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

pub type HWND = *mut c_void;
pub type HDC = *mut c_void;
pub type HBITMAP = *mut c_void;
pub type HICON = *mut c_void;
pub type HRGN = *mut c_void;
pub type HMENU = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HMODULE = *mut c_void;
pub type HANDLE = *mut c_void;
pub type HGDIOBJ = *mut c_void;
pub type HPALETTE = *mut c_void;
pub type HMONITOR = *mut c_void;
pub type HWINEVENTHOOK = *mut c_void;
pub type LRESULT = isize;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type BOOL = i32;
pub type HRESULT = i32;
pub type ATOM = u16;
pub type COLORREF = u32;

pub const TRUE: BOOL = 1;
pub const FALSE: BOOL = 0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub wParam: WPARAM,
    pub lParam: LPARAM,
    pub time: u32,
    pub pt: POINT,
}

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cbSize: u32,
    pub style: u32,
    pub lpfnWndProc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: HCURSOR,
    pub hbrBackground: HBRUSH,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
    pub hIconSm: HICON,
}

#[repr(C)]
pub struct PAINTSTRUCT {
    pub hdc: HDC,
    pub fErase: BOOL,
    pub rcPaint: RECT,
    pub fRestore: BOOL,
    pub fIncUpdate: BOOL,
    pub rgbReserved: [u8; 32],
}

#[repr(C)]
pub struct TRACKMOUSEEVENT {
    pub cbSize: u32,
    pub dwFlags: u32,
    pub hwndTrack: HWND,
    pub dwHoverTime: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BLENDFUNCTION {
    pub BlendOp: u8,
    pub BlendFlags: u8,
    pub SourceConstantAlpha: u8,
    pub AlphaFormat: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFOHEADER {
    pub biSize: u32,
    pub biWidth: i32,
    pub biHeight: i32,
    pub biPlanes: u16,
    pub biBitCount: u16,
    pub biCompression: u32,
    pub biSizeImage: u32,
    pub biXPelsPerMeter: i32,
    pub biYPelsPerMeter: i32,
    pub biClrUsed: u32,
    pub biClrImportant: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RGBQUAD {
    pub rgbBlue: u8,
    pub rgbGreen: u8,
    pub rgbRed: u8,
    pub rgbReserved: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFO {
    pub bmiHeader: BITMAPINFOHEADER,
    pub bmiColors: [RGBQUAD; 1],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAP {
    pub bmType: i32,
    pub bmWidth: i32,
    pub bmHeight: i32,
    pub bmWidthBytes: i32,
    pub bmPlanes: u16,
    pub bmBitsPixel: u16,
    pub bmBits: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ICONINFO {
    pub fIcon: BOOL,
    pub xHotspot: u32,
    pub yHotspot: u32,
    pub hbmMask: HBITMAP,
    pub hbmColor: HBITMAP,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MONITORINFO {
    pub cbSize: u32,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SYSTEM_POWER_STATUS {
    pub ACLineStatus: u8,
    pub BatteryFlag: u8,
    pub BatteryLifePercent: u8,
    pub SystemStatusFlag: u8,
    pub BatteryLifeTime: u32,
    pub BatteryFullLifeTime: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SYSTEMTIME {
    pub wYear: u16,
    pub wMonth: u16,
    pub wDayOfWeek: u16,
    pub wDay: u16,
    pub wHour: u16,
    pub wMinute: u16,
    pub wSecond: u16,
    pub wMilliseconds: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NOTIFYICONDATAW {
    pub cbSize: u32,
    pub hWnd: HWND,
    pub uID: u32,
    pub uFlags: u32,
    pub uCallbackMessage: u32,
    pub hIcon: HICON,
    pub szTip: [u16; 128],
    pub dwState: u32,
    pub dwStateMask: u32,
    pub szInfo: [u16; 256],
    pub uTimeoutOrVersion: u32,
    pub szInfoTitle: [u16; 64],
    pub dwInfoFlags: u32,
    pub guidItem: GUID,
    pub hBalloonIcon: HICON,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct APPBARDATA {
    pub cbSize: u32,
    pub hWnd: HWND,
    pub uCallbackMessage: u32,
    pub uEdge: u32,
    pub rc: RECT,
    pub lParam: LPARAM,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SHFILEINFOW {
    pub hIcon: HICON,
    pub iIcon: i32,
    pub dwAttributes: u32,
    pub szDisplayName: [u16; 260],
    pub szTypeName: [u16; 80],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KEYBDINPUT {
    pub wVk: u16,
    pub wScan: u16,
    pub dwFlags: u32,
    pub time: u32,
    pub dwExtraInfo: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union INPUT_UNION {
    pub ki: KEYBDINPUT,
    pub padding: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct INPUT {
    pub r#type: u32,
    pub u: INPUT_UNION,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl GUID {
    pub const fn from_u128(uuid: u128) -> Self {
        Self {
            data1: (uuid >> 96) as u32,
            data2: ((uuid >> 80) & 0xffff) as u16,
            data3: ((uuid >> 64) & 0xffff) as u16,
            data4: (uuid as u64).to_be_bytes(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PROPERTYKEY {
    pub fmtid: GUID,
    pub pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PROPVARIANT {
    pub vt: u16,
    pub wReserved1: u16,
    pub wReserved2: u16,
    pub wReserved3: u16,
    pub data: [usize; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct WINDOWPOS {
    pub hwnd: HWND,
    pub hwndInsertAfter: HWND,
    pub x: i32,
    pub y: i32,
    pub cx: i32,
    pub cy: i32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MARGINS {
    pub cxLeftWidth: i32,
    pub cxRightWidth: i32,
    pub cyTopHeight: i32,
    pub cyBottomHeight: i32,
}

#[repr(C)]
pub struct ACCENT_POLICY {
    pub AccentState: u32,
    pub AccentFlags: u32,
    pub GradientColor: u32,
    pub AnimationId: u32,
}

#[repr(C)]
pub struct WINDOWCOMPOSITIONATTRIBDATA {
    pub Attrib: u32,
    pub pvData: *mut c_void,
    pub cbData: usize,
}

// Win32 Constants
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;

pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub const WS_EX_LAYERED: u32 = 0x0008_0000;
pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

pub const CS_HREDRAW: u32 = 0x0002;
pub const CS_VREDRAW: u32 = 0x0001;
pub const CS_DBLCLKS: u32 = 0x0008;

pub const WM_DESTROY: u32 = 0x0002;
pub const WM_MOVE: u32 = 0x0003;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_QUERYENDSESSION: u32 = 0x0011;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_ENDSESSION: u32 = 0x0016;
pub const WM_SHOWWINDOW: u32 = 0x0018;
pub const WM_ACTIVATEAPP: u32 = 0x001C;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_MOUSEACTIVATE: u32 = 0x0021;
pub const WM_WINDOWPOSCHANGED: u32 = 0x0047;
pub const WM_NCCALCSIZE: u32 = 0x0083;
pub const WM_NCHITTEST: u32 = 0x0084;
pub const WM_NCLBUTTONDOWN: u32 = 0x00A1;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_CAPTURECHANGED: u32 = 0x0215;
pub const WM_DROPFILES: u32 = 0x0233;
pub const WM_DPICHANGED: u32 = 0x02E0;
pub const WM_APP: u32 = 0x8000;
pub const WM_USER: u32 = 0x0400;

pub const CF_HDROP: u16 = 15;
pub const DVASPECT_CONTENT: u32 = 1;
pub const TYMED_HGLOBAL: u32 = 1;
pub const DROPEFFECT_NONE: u32 = 0;
pub const DROPEFFECT_COPY: u32 = 1;
pub const DROPEFFECT_LINK: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct POINTL {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FORMATETC {
    pub cfFormat: u16,
    pub ptd: *mut c_void,
    pub dwAspect: u32,
    pub lindex: i32,
    pub tymed: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct STGMEDIUM {
    pub tymed: u32,
    pub hGlobal: HANDLE,
    pub pUnkForRelease: *mut c_void,
}

pub const MA_NOACTIVATE: LRESULT = 3;
pub const HTCLIENT: LRESULT = 1;
pub const HTCAPTION: LRESULT = 2;

pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNORMAL: i32 = 1;
pub const SW_SHOWMINIMIZED: i32 = 2;
pub const SW_SHOWMAXIMIZED: i32 = 3;
pub const SW_SHOWNOACTIVATE: i32 = 4;
pub const SW_SHOW: i32 = 5;
pub const SW_MINIMIZE: i32 = 6;
pub const SW_SHOWNA: i32 = 8;
pub const SW_RESTORE: i32 = 9;

pub const HWND_TOPMOST: HWND = -1isize as HWND;
pub const HWND_NOTOPMOST: HWND = -2isize as HWND;
pub const HWND_TOP: HWND = 0isize as HWND;

pub const SWP_NOSIZE: u32 = 0x0001;
pub const SWP_NOMOVE: u32 = 0x0002;
pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOACTIVATE: u32 = 0x0010;
pub const SWP_FRAMECHANGED: u32 = 0x0020;
pub const SWP_SHOWWINDOW: u32 = 0x0040;
pub const SWP_HIDEWINDOW: u32 = 0x0080;

pub const GWL_EXSTYLE: i32 = -20;
pub const GWL_STYLE: i32 = -16;
pub const GWLP_USERDATA: i32 = -21;
pub const GCLP_HICON: i32 = -14;
pub const GCLP_HICONSM: i32 = -34;

pub const GA_ROOTOWNER: u32 = 3;
pub const GW_OWNER: u32 = 4;

pub const ULW_ALPHA: u32 = 0x0000_0002;
pub const AC_SRC_OVER: u8 = 0x00;
pub const AC_SRC_ALPHA: u8 = 0x01;

pub const BI_RGB: u32 = 0;
pub const DIB_RGB_COLORS: u32 = 0;

pub const TME_LEAVE: u32 = 0x0000_0002;
pub const IDC_ARROW: *const u16 = 32512 as *const u16;
pub const IDC_HAND: *const u16 = 32649 as *const u16;
pub const IDC_IBEAM: *const u16 = 32513 as *const u16;

pub const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
pub const MONITOR_DEFAULTTONEAREST: u32 = 2;

pub const SM_CXSCREEN: i32 = 0;
pub const SM_CYSCREEN: i32 = 1;

pub const NIF_MESSAGE: u32 = 0x0001;
pub const NIF_ICON: u32 = 0x0002;
pub const NIF_TIP: u32 = 0x0004;
pub const NIM_ADD: u32 = 0x0000;
pub const NIM_MODIFY: u32 = 0x0001;
pub const NIM_DELETE: u32 = 0x0002;

pub const MF_STRING: u32 = 0x0000;
pub const MF_SEPARATOR: u32 = 0x0800;
pub const MF_CHECKED: u32 = 0x0008;
pub const MF_GRAYED: u32 = 0x0001;
pub const TPM_RIGHTALIGN: u32 = 0x0008;
pub const TPM_BOTTOMALIGN: u32 = 0x0020;
pub const TPM_RETURNCMD: u32 = 0x0100;
pub const TPM_NONOTIFY: u32 = 0x0080;

pub const INPUT_KEYBOARD: u32 = 1;
pub const KEYEVENTF_KEYUP: u32 = 0x0002;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_TAB: u16 = 0x09;
pub const VK_MENU: u16 = 0x12; // Alt
pub const VK_LEFT: u16 = 0x25;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_UP: u16 = 0x26;
pub const VK_DOWN: u16 = 0x28;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_BACK: u16 = 0x08;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_A: u16 = 0x41;
pub const VK_B: u16 = 0x42;
pub const VK_D: u16 = 0x44;
pub const VK_N: u16 = 0x4E;
pub const VK_S: u16 = 0x53;
pub const VK_MEDIA_NEXT_TRACK: u16 = 0xB0;
pub const VK_MEDIA_PREV_TRACK: u16 = 0xB1;
pub const VK_MEDIA_PLAY_PAUSE: u16 = 0xB3;

pub const DWMWA_NCRENDERING_POLICY: u32 = 2;
pub const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;
pub const DWMWA_CLOAKED: u32 = 14;
pub const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub const DWMWA_BORDER_COLOR: u32 = 34;
pub const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
pub const PW_RENDERFULLCONTENT: u32 = 2;

pub const DWMNCRP_DISABLED: u32 = 1;
pub const DWMWCP_DONOTROUND: u32 = 1;
pub const DWMWCP_ROUND: u32 = 2;
pub const DWMWA_COLOR_NONE: u32 = 0xFFFFFFFE;
pub const DWMSBT_NONE: u32 = 1;
pub const DWMSBT_MAINWINDOW: u32 = 2;
pub const DWMSBT_TRANSIENTWINDOW: u32 = 3;
pub const DWMSBT_TABBEDWINDOW: u32 = 4;

pub const ACCENT_DISABLED: u32 = 0;
pub const ACCENT_ENABLE_TRANSPARENTGRADIENT: u32 = 2;
pub const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
pub const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

pub type HTHUMBNAIL = isize;
pub const RGN_OR: i32 = 2;
pub const DWM_TNP_RECTDESTINATION: u32 = 0x0000_0001;
pub const DWM_TNP_RECTSOURCE: u32 = 0x0000_0002;
pub const DWM_TNP_OPACITY: u32 = 0x0000_0004;
pub const DWM_TNP_VISIBLE: u32 = 0x0000_0008;
pub const DWM_TNP_SOURCECLIENTAREAONLY: u32 = 0x0000_0010;

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct DWM_THUMBNAIL_PROPERTIES {
    pub dwFlags: u32,
    pub rcDestination: RECT,
    pub rcSource: RECT,
    pub opacity: u8,
    pub fVisible: BOOL,
    pub fSourceClientAreaOnly: BOOL,
}

pub const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
pub const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
pub const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
pub const EVENT_OBJECT_SHOW: u32 = 0x8002;
pub const EVENT_OBJECT_HIDE: u32 = 0x8003;
pub const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
pub const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
pub const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
pub const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
pub const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PROCESSENTRY32W {
    pub dwSize: u32,
    pub cntUsage: u32,
    pub th32ProcessID: u32,
    pub th32DefaultHeapID: usize,
    pub th32ModuleID: u32,
    pub cntThreads: u32,
    pub th32ParentProcessID: u32,
    pub pcPriClassBase: i32,
    pub dwFlags: u32,
    pub szExeFile: [u16; 260],
}
pub const SHGFI_ICON: u32 = 0x0000_0100;
pub const SHGFI_LARGEICON: u32 = 0x0000_0000;

pub const ABM_GETSTATE: u32 = 0x0000_0004;
pub const ABM_SETSTATE: u32 = 0x0000_000A;
pub const ABS_AUTOHIDE: isize = 0x0000_0001;

pub const HKEY_CURRENT_USER: usize = 0x8000_0001;
pub const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;
pub const KEY_READ: u32 = 0x20019;
pub const KEY_WRITE: u32 = 0x20006;
pub const REG_DWORD: u32 = 4;
pub const REG_SZ: u32 = 1;

pub const COINIT_MULTITHREADED: u32 = 0x0;
pub const COINIT_APARTMENTTHREADED: u32 = 0x2;
pub const CLSCTX_INPROC_SERVER: u32 = 0x1;
pub const CLSCTX_ALL: u32 = 23;
pub const STGM_READ: u32 = 0;

pub const SPI_SETWORKAREA: u32 = 47;
pub const SPI_GETWORKAREA: u32 = 48;
pub const SPIF_SENDCHANGE: u32 = 2;
pub const WM_SETTINGCHANGE: u32 = 0x001A;
pub const HWND_BROADCAST: HWND = 0xFFFFusize as HWND;
pub const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;

pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

pub const ICON_SMALL: usize = 0;
pub const ICON_BIG: usize = 1;
pub const ICON_SMALL2: usize = 2;
pub const WM_GETICON: u32 = 0x007F;
pub const SMTO_ABORTIFHUNG: u32 = 0x0002;

pub const FOLDERID_AppsFolder: GUID = GUID::from_u128(0x1e87508d_89c2_42f0_8a7e_645a0f50ca58);
pub const BHID_EnumItems: GUID = GUID::from_u128(0x94f60519_2850_4924_aa5a_d15e84868039);
pub const IID_IShellItem: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
pub const IID_IEnumShellItems: GUID = GUID::from_u128(0x70629033_e363_4a28_a567_0db78006e6d7);
pub const IID_IShellItemImageFactory: GUID =
    GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
pub const IID_IPropertyStore: GUID = GUID::from_u128(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);
pub const IID_IUnknown: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
pub const IID_IDropTarget: GUID = GUID::from_u128(0x00000122_0000_0000_c000_000000000046);
pub const CLSID_ShellLink: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
pub const IID_IShellLinkW: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
pub const IID_IPersistFile: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
pub const CLSID_MMDeviceEnumerator: GUID =
    GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
pub const IID_IMMDeviceEnumerator: GUID =
    GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
pub const IID_IAudioEndpointVolume: GUID =
    GUID::from_u128(0x5cdf2c82_841e_4546_9722_0cf74078229a);
pub const PKEY_AppUserModel_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

pub const SIGDN_NORMALDISPLAY: i32 = 0;
pub const SIGDN_DESKTOPABSOLUTEPARSING: i32 = -2147319808i32; // 0x80028000
pub const SIIGBF_RESIZETOFIT: u32 = 0x00;
pub const SIIGBF_BIGGERSIZEOK: u32 = 0x01;
pub const SIIGBF_ICONONLY: u32 = 0x04;

// GDI+ types and constants
pub type GpStatus = i32;
pub type GpGraphics = c_void;
pub type GpBrush = c_void;
pub type GpSolidFill = c_void;
pub type GpLineGradient = c_void;
pub type GpPathGradient = c_void;
pub type GpPen = c_void;
pub type GpPath = c_void;
pub type GpImage = c_void;
pub type GpBitmap = c_void;
pub type GpFontFamily = c_void;
pub type GpFont = c_void;
pub type GpStringFormat = c_void;

pub const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E200B;
pub const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026200A;
pub const SMOOTHING_MODE_HIGH_QUALITY: i32 = 2;
pub const INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC: i32 = 7;
pub const COMPOSITING_QUALITY_HIGH_QUALITY: i32 = 2;
pub const PIXEL_OFFSET_MODE_HIGH_QUALITY: i32 = 2;
pub const TEXT_RENDERING_HINT_ANTI_ALIAS_GRID_FIT: i32 = 3;
pub const TEXT_RENDERING_HINT_CLEAR_TYPE_GRID_FIT: i32 = 5;
pub const UNIT_PIXEL: i32 = 2;
pub const WRAP_MODE_TILE_FLIP_XY: i32 = 3;
pub const WRAP_MODE_CLAMP: i32 = 4;
pub const LINEAR_GRADIENT_VERTICAL: i32 = 1;
pub const LINEAR_GRADIENT_HORIZONTAL: i32 = 0;
pub const FILL_MODE_WINDING: i32 = 1;
pub const COMBINE_MODE_REPLACE: i32 = 0;
pub const STRING_ALIGNMENT_NEAR: i32 = 0;
pub const STRING_ALIGNMENT_CENTER: i32 = 1;
pub const STRING_ALIGNMENT_FAR: i32 = 2;
pub const STRING_TRIMMING_ELLIPSIS_CHARACTER: i32 = 3;
pub const STRING_FORMAT_FLAGS_NO_WRAP: i32 = 0x00001000;
pub const FONT_STYLE_REGULAR: i32 = 0;
pub const FONT_STYLE_BOLD: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RectF {
    pub X: f32,
    pub Y: f32,
    pub Width: f32,
    pub Height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RectI {
    pub X: i32,
    pub Y: i32,
    pub Width: i32,
    pub Height: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PointF {
    pub X: f32,
    pub Y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BitmapData {
    pub Width: u32,
    pub Height: u32,
    pub Stride: i32,
    pub PixelFormat: i32,
    pub Scan0: *mut c_void,
    pub Reserved: usize,
}

#[repr(C)]
pub struct GdiplusStartupInput {
    pub GdiplusVersion: u32,
    pub DebugEventCallback: isize,
    pub SuppressBackgroundThread: BOOL,
    pub SuppressExternalCodecs: BOOL,
}

#[repr(C)]
pub struct GdiplusStartupOutput {
    pub NotificationHook: isize,
    pub NotificationUnhook: isize,
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(lpModuleName: *const u16) -> HMODULE;
    pub fn LoadLibraryW(lpLibFileName: *const u16) -> HMODULE;
    pub fn GetProcAddress(hModule: HMODULE, lpProcName: *const u8) -> *mut c_void;
    pub fn CreateMutexW(
        lpMutexAttributes: *mut c_void,
        bInitialOwner: BOOL,
        lpName: *const u16,
    ) -> HANDLE;
    pub fn GetLastError() -> u32;
    pub fn CloseHandle(hObject: HANDLE) -> BOOL;
    pub fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: BOOL, dwProcessId: u32) -> HANDLE;
    pub fn QueryFullProcessImageNameW(
        hProcess: HANDLE,
        dwFlags: u32,
        lpExeName: *mut u16,
        lpdwSize: *mut u32,
    ) -> BOOL;
    pub fn GetCurrentThreadId() -> u32;
    pub fn GetLocalTime(lpSystemTime: *mut SYSTEMTIME);
    pub fn GetSystemPowerStatus(lpSystemPowerStatus: *mut SYSTEM_POWER_STATUS) -> BOOL;
    pub fn SetConsoleCtrlHandler(
        HandlerRoutine: Option<unsafe extern "system" fn(u32) -> BOOL>,
        Add: BOOL,
    ) -> BOOL;
    pub fn GetTickCount64() -> u64;
    pub fn QueryPerformanceCounter(lpPerformanceCount: *mut i64) -> BOOL;
    pub fn QueryPerformanceFrequency(lpFrequency: *mut i64) -> BOOL;
    pub fn CreateToolhelp32Snapshot(dwFlags: u32, th32ProcessID: u32) -> HANDLE;
    pub fn Process32FirstW(hSnapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
    pub fn Process32NextW(hSnapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassExW(lpWndClass: *const WNDCLASSEXW) -> ATOM;
    pub fn CreateWindowExW(
        dwExStyle: u32,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: u32,
        X: i32,
        Y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: HMENU,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    pub fn DestroyWindow(hWnd: HWND) -> BOOL;
    pub fn DefWindowProcW(hWnd: HWND, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    pub fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: u32, wMsgFilterMax: u32) -> BOOL;
    pub fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    pub fn PostQuitMessage(nExitCode: i32);
    pub fn PostMessageW(hWnd: HWND, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    pub fn SendMessageW(hWnd: HWND, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    pub fn SendNotifyMessageW(hWnd: HWND, Msg: u32, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    pub fn SendMessageTimeoutW(
        hWnd: HWND,
        Msg: u32,
        wParam: WPARAM,
        lParam: LPARAM,
        fuFlags: u32,
        uTimeout: u32,
        lpdwResult: *mut usize,
    ) -> LRESULT;
    pub fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    pub fn IsWindowVisible(hWnd: HWND) -> BOOL;
    pub fn IsWindow(hWnd: HWND) -> BOOL;
    pub fn IsIconic(hWnd: HWND) -> BOOL;
    pub fn IsZoomed(hWnd: HWND) -> BOOL;
    pub fn InvalidateRect(hWnd: HWND, lpRect: *const RECT, bErase: BOOL) -> BOOL;
    pub fn BeginPaint(hWnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(hWnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    pub fn GetDC(hWnd: HWND) -> HDC;
    pub fn ReleaseDC(hWnd: HWND, hDC: HDC) -> i32;
    pub fn SetWindowPos(
        hWnd: HWND,
        hWndInsertAfter: HWND,
        X: i32,
        Y: i32,
        cx: i32,
        cy: i32,
        uFlags: u32,
    ) -> BOOL;
    pub fn GetWindowRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    pub fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    pub fn SetWindowRgn(hWnd: HWND, hRgn: HRGN, bRedraw: BOOL) -> i32;
    pub fn UpdateLayeredWindow(
        hWnd: HWND,
        hdcDst: HDC,
        pptDst: *const POINT,
        psize: *const SIZE,
        hdcSrc: HDC,
        pptSrc: *const POINT,
        crKey: COLORREF,
        pblend: *const BLENDFUNCTION,
        dwFlags: u32,
    ) -> BOOL;
    pub fn SetTimer(
        hWnd: HWND,
        nIDEvent: usize,
        uElapse: u32,
        lpTimerFunc: *const c_void,
    ) -> usize;
    pub fn KillTimer(hWnd: HWND, uIDEvent: usize) -> BOOL;
    pub fn TrackMouseEvent(lpEventTrack: *mut TRACKMOUSEEVENT) -> BOOL;
    pub fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    pub fn SetCursor(hCursor: HCURSOR) -> HCURSOR;
    pub fn SetCapture(hWnd: HWND) -> HWND;
    pub fn ReleaseCapture() -> BOOL;
    pub fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> isize;
    pub fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: isize) -> isize;
    pub fn GetClassLongPtrW(hWnd: HWND, nIndex: i32) -> usize;
    pub fn GetWindowTextW(hWnd: HWND, lpString: *mut u16, nMaxCount: i32) -> i32;
    pub fn GetClassNameW(hWnd: HWND, lpClassName: *mut u16, nMaxCount: i32) -> i32;
    pub fn EnumWindows(
        lpEnumFunc: unsafe extern "system" fn(HWND, LPARAM) -> BOOL,
        lParam: LPARAM,
    ) -> BOOL;
    pub fn EnumChildWindows(
        hWndParent: HWND,
        lpEnumFunc: unsafe extern "system" fn(HWND, LPARAM) -> BOOL,
        lParam: LPARAM,
    ) -> BOOL;
    pub fn FindWindowW(lpClassName: *const u16, lpWindowName: *const u16) -> HWND;
    pub fn GetWindow(hWnd: HWND, uCmd: u32) -> HWND;
    pub fn GetAncestor(hWnd: HWND, gaFlags: u32) -> HWND;
    pub fn GetForegroundWindow() -> HWND;
    pub fn SetForegroundWindow(hWnd: HWND) -> BOOL;
    pub fn AllowSetForegroundWindow(dwProcessId: u32) -> BOOL;
    pub fn AttachThreadInput(idAttach: u32, idAttachTo: u32, fAttach: BOOL) -> BOOL;
    pub fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut u32) -> u32;
    pub fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
    pub fn ScreenToClient(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    pub fn ClientToScreen(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    pub fn MonitorFromWindow(hwnd: HWND, dwFlags: u32) -> HMONITOR;
    pub fn MonitorFromPoint(pt: POINT, dwFlags: u32) -> HMONITOR;
    pub fn GetMonitorInfoW(hMonitor: HMONITOR, lpmi: *mut MONITORINFO) -> BOOL;
    pub fn GetSystemMetrics(nIndex: i32) -> i32;
    pub fn SetWinEventHook(
        eventMin: u32,
        eventMax: u32,
        hmodWinEventProc: HMODULE,
        pfnWinEventProc: unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32),
        idProcess: u32,
        idThread: u32,
        dwFlags: u32,
    ) -> HWINEVENTHOOK;
    pub fn UnhookWinEvent(hWinEventHook: HWINEVENTHOOK) -> BOOL;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn DestroyMenu(hMenu: HMENU) -> BOOL;
    pub fn AppendMenuW(hMenu: HMENU, uFlags: u32, uIDNewItem: usize, lpNewItem: *const u16)
        -> BOOL;
    pub fn TrackPopupMenu(
        hMenu: HMENU,
        uFlags: u32,
        x: i32,
        y: i32,
        nReserved: i32,
        hWnd: HWND,
        prcRect: *const RECT,
    ) -> BOOL;
    pub fn SendInput(cInputs: u32, pInputs: *const INPUT, cbSize: i32) -> u32;
    pub fn DestroyIcon(hIcon: HICON) -> BOOL;
    pub fn GetIconInfo(hIcon: HICON, piconinfo: *mut ICONINFO) -> BOOL;
    pub fn CopyIcon(hIcon: HICON) -> HICON;
    pub fn MessageBeep(uType: u32) -> BOOL;
    pub fn GetAsyncKeyState(vKey: i32) -> i16;
    pub fn LockWorkStation() -> BOOL;
    pub fn PrintWindow(hWnd: HWND, hdcBlt: HDC, nFlags: u32) -> BOOL;
    pub fn SystemParametersInfoW(
        uiAction: u32,
        uiParam: u32,
        pvParam: *mut c_void,
        fWinIni: u32,
    ) -> BOOL;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(hdc: HDC) -> HDC;
    pub fn DeleteDC(hdc: HDC) -> BOOL;
    pub fn CreateDIBSection(
        hdc: HDC,
        pbmi: *const BITMAPINFO,
        usage: u32,
        ppvBits: *mut *mut c_void,
        hSection: HANDLE,
        offset: u32,
    ) -> HBITMAP;
    pub fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    pub fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    pub fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> HRGN;
    pub fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> HRGN;
    pub fn CombineRgn(hrgnDst: HRGN, hrgnSrc1: HRGN, hrgnSrc2: HRGN, iMode: i32) -> i32;
    pub fn GetObjectW(h: HGDIOBJ, c: i32, pv: *mut c_void) -> i32;
    pub fn GetDIBits(
        hdc: HDC,
        hbm: HBITMAP,
        start: u32,
        cLines: u32,
        lpvBits: *mut c_void,
        lpbmi: *mut BITMAPINFO,
        usage: u32,
    ) -> i32;
    pub fn GdiFlush() -> BOOL;
    pub fn BitBlt(
        hdc: HDC,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdcSrc: HDC,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> BOOL;
}

pub const SRCCOPY: u32 = 0x00CC_0020;

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(dwMessage: u32, lpData: *const NOTIFYICONDATAW) -> BOOL;
    pub fn ShellExecuteW(
        hwnd: HWND,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> HINSTANCE;
    pub fn SHGetFileInfoW(
        pszPath: *const u16,
        dwFileAttributes: u32,
        psfi: *mut SHFILEINFOW,
        cbFileInfo: u32,
        uFlags: u32,
    ) -> usize;
    pub fn ExtractIconExW(
        lpszFile: *const u16,
        nIconIndex: i32,
        phiconLarge: *mut HICON,
        phiconSmall: *mut HICON,
        nIcons: u32,
    ) -> u32;
    pub fn SHAppBarMessage(dwMessage: u32, pData: *mut APPBARDATA) -> usize;
    pub fn DragAcceptFiles(hWnd: HWND, fAccept: BOOL);
    pub fn DragQueryFileW(hDrop: HANDLE, iFile: u32, lpszFile: *mut u16, cch: u32) -> u32;
    pub fn DragQueryPoint(hDrop: HANDLE, ppt: *mut POINT) -> BOOL;
    pub fn DragFinish(hDrop: HANDLE);
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VARIANT_RAW {
    pub vt: u16,
    pub wReserved1: u16,
    pub wReserved2: u16,
    pub wReserved3: u16,
    pub data: [usize; 2],
}

impl Default for VARIANT_RAW {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(pvReserved: *mut c_void, dwCoInit: u32) -> HRESULT;
    pub fn CoUninitialize();
    pub fn OleInitialize(pvReserved: *mut c_void) -> HRESULT;
    pub fn OleUninitialize();
    pub fn RegisterDragDrop(hwnd: HWND, pDropTarget: *mut c_void) -> HRESULT;
    pub fn RevokeDragDrop(hwnd: HWND) -> HRESULT;
    pub fn ReleaseStgMedium(pmedium: *mut STGMEDIUM);
    pub fn CoCreateInstance(
        rclsid: *const GUID,
        pUnkOuter: *mut c_void,
        dwClsContext: u32,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT;
    pub fn CoSetProxyBlanket(
        pProxy: *mut c_void,
        dwAuthnSvc: u32,
        dwAuthzSvc: u32,
        pServerPrincName: *const u16,
        dwAuthnLevel: u32,
        dwImpLevel: u32,
        pAuthInfo: *const c_void,
        dwCapabilities: u32,
    ) -> HRESULT;
    pub fn CoTaskMemFree(pv: *mut c_void);
    pub fn PropVariantClear(pvar: *mut PROPVARIANT) -> HRESULT;
}

#[link(name = "oleaut32")]
extern "system" {
    pub fn SysAllocString(psz: *const u16) -> *mut u16;
    pub fn SysFreeString(bstrString: *mut u16);
    pub fn VariantInit(pvarg: *mut VARIANT_RAW);
    pub fn VariantClear(pvarg: *mut VARIANT_RAW) -> HRESULT;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(
        hKey: usize,
        lpSubKey: *const u16,
        ulOptions: u32,
        samDesired: u32,
        phkResult: *mut usize,
    ) -> i32;
    pub fn RegQueryValueExW(
        hKey: usize,
        lpValueName: *const u16,
        lpReserved: *mut u32,
        lpType: *mut u32,
        lpData: *mut u8,
        lpcbData: *mut u32,
    ) -> i32;
    pub fn RegSetValueExW(
        hKey: usize,
        lpValueName: *const u16,
        Reserved: u32,
        dwType: u32,
        lpData: *const u8,
        cbData: u32,
    ) -> i32;
    pub fn RegDeleteValueW(hKey: usize, lpValueName: *const u16) -> i32;
    pub fn RegEnumKeyExW(
        hKey: usize,
        dwIndex: u32,
        lpName: *mut u16,
        lpcchName: *mut u32,
        lpReserved: *mut u32,
        lpClass: *mut u16,
        lpcchClass: *mut u32,
        lpftLastWriteTime: *mut c_void,
    ) -> i32;
    pub fn RegCloseKey(hKey: usize) -> i32;
}

// Dynamic loaders
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub unsafe fn from_wide_slice(slice: &[u16]) -> String {
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
}

pub unsafe fn from_wide_ptr(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
        if len > 4096 {
            break;
        }
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

pub(crate) unsafe fn load_proc(dll: &str, func: &str) -> Option<*mut c_void> {
    let wdll = to_wide(dll);
    let hmod = LoadLibraryW(wdll.as_ptr());
    if hmod.is_null() {
        return None;
    }
    let mut cname = Vec::with_capacity(func.len() + 1);
    cname.extend_from_slice(func.as_bytes());
    cname.push(0);
    let proc = GetProcAddress(hmod, cname.as_ptr());
    if proc.is_null() {
        None
    } else {
        Some(proc)
    }
}

// DWM + User32 Dynamic APIs
pub struct DwmApi {
    set_window_attr: Option<unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> HRESULT>,
    get_window_attr: Option<unsafe extern "system" fn(HWND, u32, *mut c_void, u32) -> HRESULT>,
    extend_frame: Option<unsafe extern "system" fn(HWND, *const MARGINS) -> HRESULT>,
    dwm_reg_thumb: Option<unsafe extern "system" fn(HWND, HWND, *mut HTHUMBNAIL) -> HRESULT>,
    dwm_unreg_thumb: Option<unsafe extern "system" fn(HTHUMBNAIL) -> HRESULT>,
    dwm_query_thumb_size: Option<unsafe extern "system" fn(HTHUMBNAIL, *mut SIZE) -> HRESULT>,
    dwm_update_thumb:
        Option<unsafe extern "system" fn(HTHUMBNAIL, *const DWM_THUMBNAIL_PROPERTIES) -> HRESULT>,
    set_wca: Option<unsafe extern "system" fn(HWND, *mut WINDOWCOMPOSITIONATTRIBDATA) -> BOOL>,
    set_dpi_ctx: Option<unsafe extern "system" fn(isize) -> isize>,
    get_dpi_win: Option<unsafe extern "system" fn(HWND) -> u32>,
    pub sh_known_folder_item:
        Option<unsafe extern "system" fn(*const GUID, u32, HANDLE, *const GUID, *mut *mut c_void) -> HRESULT>,
    pub sh_create_item_name:
        Option<unsafe extern "system" fn(*const u16, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT>,
    pub sh_prop_store_win:
        Option<unsafe extern "system" fn(HWND, *const GUID, *mut *mut c_void) -> HRESULT>,
    inet_connected: Option<unsafe extern "system" fn(*mut u32, u32) -> BOOL>,
    time_begin_period: Option<unsafe extern "system" fn(u32) -> u32>,
    time_end_period: Option<unsafe extern "system" fn(u32) -> u32>,
    change_msg_filter: Option<unsafe extern "system" fn(HWND, u32, u32, *mut c_void) -> BOOL>,
}

unsafe impl Send for DwmApi {}
unsafe impl Sync for DwmApi {}

static DWM_API: OnceLock<DwmApi> = OnceLock::new();

pub fn dyn_api() -> &'static DwmApi {
    DWM_API.get_or_init(|| unsafe {
        DwmApi {
            set_window_attr: load_proc("dwmapi.dll", "DwmSetWindowAttribute")
                .map(|p| std::mem::transmute(p)),
            get_window_attr: load_proc("dwmapi.dll", "DwmGetWindowAttribute")
                .map(|p| std::mem::transmute(p)),
            extend_frame: load_proc("dwmapi.dll", "DwmExtendFrameIntoClientArea")
                .map(|p| std::mem::transmute(p)),
            dwm_reg_thumb: load_proc("dwmapi.dll", "DwmRegisterThumbnail")
                .map(|p| std::mem::transmute(p)),
            dwm_unreg_thumb: load_proc("dwmapi.dll", "DwmUnregisterThumbnail")
                .map(|p| std::mem::transmute(p)),
            dwm_query_thumb_size: load_proc("dwmapi.dll", "DwmQueryThumbnailSourceSize")
                .map(|p| std::mem::transmute(p)),
            dwm_update_thumb: load_proc("dwmapi.dll", "DwmUpdateThumbnailProperties")
                .map(|p| std::mem::transmute(p)),
            set_wca: load_proc("user32.dll", "SetWindowCompositionAttribute")
                .map(|p| std::mem::transmute(p)),
            set_dpi_ctx: load_proc("user32.dll", "SetProcessDpiAwarenessContext")
                .map(|p| std::mem::transmute(p)),
            get_dpi_win: load_proc("user32.dll", "GetDpiForWindow")
                .map(|p| std::mem::transmute(p)),
            sh_known_folder_item: load_proc("shell32.dll", "SHGetKnownFolderItem")
                .map(|p| std::mem::transmute(p)),
            sh_create_item_name: load_proc("shell32.dll", "SHCreateItemFromParsingName")
                .map(|p| std::mem::transmute(p)),
            sh_prop_store_win: load_proc("shell32.dll", "SHGetPropertyStoreForWindow")
                .map(|p| std::mem::transmute(p)),
            inet_connected: load_proc("wininet.dll", "InternetGetConnectedState")
                .map(|p| std::mem::transmute(p)),
            time_begin_period: load_proc("winmm.dll", "timeBeginPeriod")
                .map(|p| std::mem::transmute(p)),
            time_end_period: load_proc("winmm.dll", "timeEndPeriod")
                .map(|p| std::mem::transmute(p)),
            change_msg_filter: load_proc("user32.dll", "ChangeWindowMessageFilterEx")
                .map(|p| std::mem::transmute(p)),
        }
    })
}

static HIGH_RES_ANIM_REFS: AtomicU32 = AtomicU32::new(0);

/// Acquires 1ms OS timer precision while any UI/window animation is running (0% impact when idle).
pub fn acquire_high_res_timer() {
    if HIGH_RES_ANIM_REFS.fetch_add(1, Ordering::SeqCst) == 0 {
        unsafe {
            if let Some(f) = dyn_api().time_begin_period {
                f(1);
            }
        }
    }
}

pub fn release_high_res_timer() {
    let prev = HIGH_RES_ANIM_REFS.load(Ordering::SeqCst);
    if prev == 0 {
        return;
    }
    if HIGH_RES_ANIM_REFS.fetch_sub(1, Ordering::SeqCst) == 1 {
        unsafe {
            if let Some(f) = dyn_api().time_end_period {
                f(1);
            }
        }
    }
}

/// High-resolution monotonic timestamp in seconds using QueryPerformanceCounter.
pub fn qpc_now_secs() -> f64 {
    static QPC_FREQ: OnceLock<f64> = OnceLock::new();
    let freq = *QPC_FREQ.get_or_init(|| unsafe {
        let mut f = 0i64;
        if QueryPerformanceFrequency(&mut f) != 0 && f > 0 {
            f as f64
        } else {
            1000.0
        }
    });
    unsafe {
        let mut c = 0i64;
        if QueryPerformanceCounter(&mut c) != 0 {
            c as f64 / freq
        } else {
            GetTickCount64() as f64 * 0.001
        }
    }
}

pub fn enable_dpi_awareness() {
    unsafe {
        if let Some(f) = dyn_api().set_dpi_ctx {
            f(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }
}

pub fn window_dpi_scale(hwnd: HWND) -> f32 {
    unsafe {
        if let Some(f) = dyn_api().get_dpi_win {
            let dpi = f(hwnd);
            if dpi >= 96 {
                return dpi as f32 / 96.0;
            }
        }
        1.0
    }
}

pub fn dwm_set_attr_u32(hwnd: HWND, attr: u32, val: u32) {
    unsafe {
        if let Some(f) = dyn_api().set_window_attr {
            f(hwnd, attr, &val as *const u32 as *const c_void, 4);
        }
    }
}

pub fn dwm_extend_frame(hwnd: HWND, margins: MARGINS) {
    unsafe {
        if let Some(f) = dyn_api().extend_frame {
            f(hwnd, &margins);
        }
    }
}

pub fn dwm_register_thumbnail(dst: HWND, src: HWND) -> Option<HTHUMBNAIL> {
    unsafe {
        let f = dyn_api().dwm_reg_thumb?;
        let mut th: HTHUMBNAIL = 0;
        if f(dst, src, &mut th) == 0 && th != 0 {
            Some(th)
        } else {
            None
        }
    }
}

pub fn dwm_unregister_thumbnail(th: HTHUMBNAIL) {
    if th == 0 {
        return;
    }
    unsafe {
        if let Some(f) = dyn_api().dwm_unreg_thumb {
            let _ = f(th);
        }
    }
}

pub fn dwm_query_thumbnail_size(th: HTHUMBNAIL) -> Option<SIZE> {
    if th == 0 {
        return None;
    }
    unsafe {
        let f = dyn_api().dwm_query_thumb_size?;
        let mut sz = SIZE::default();
        if f(th, &mut sz) == 0 && sz.cx > 0 && sz.cy > 0 {
            Some(sz)
        } else {
            None
        }
    }
}

pub fn dwm_update_thumbnail(th: HTHUMBNAIL, props: &DWM_THUMBNAIL_PROPERTIES) -> bool {
    if th == 0 {
        return false;
    }
    unsafe {
        if let Some(f) = dyn_api().dwm_update_thumb {
            f(th, props) == 0
        } else {
            false
        }
    }
}

pub fn dwm_is_cloaked(hwnd: HWND) -> bool {
    unsafe {
        if let Some(f) = dyn_api().get_window_attr {
            let mut cloaked: u32 = 0;
            let hr = f(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut c_void,
                4,
            );
            return hr == 0 && cloaked != 0;
        }
        false
    }
}

pub fn dwm_extended_frame_bounds(hwnd: HWND) -> Option<RECT> {
    unsafe {
        if let Some(f) = dyn_api().get_window_attr {
            let mut r = RECT::default();
            let hr = f(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut r as *mut RECT as *mut c_void,
                std::mem::size_of::<RECT>() as u32,
            );
            if hr == 0 && r.right > r.left && r.bottom > r.top {
                return Some(r);
            }
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) != 0 && r.right > r.left && r.bottom > r.top {
            Some(r)
        } else {
            None
        }
    }
}

pub fn set_window_composition_accent(hwnd: HWND, state: u32, flags: u32, abgr_color: u32) {
    unsafe {
        if let Some(f) = dyn_api().set_wca {
            let mut policy = ACCENT_POLICY {
                AccentState: state,
                AccentFlags: flags,
                GradientColor: abgr_color,
                AnimationId: 0,
            };
            let mut data = WINDOWCOMPOSITIONATTRIBDATA {
                Attrib: 19, // WCA_ACCENT_POLICY
                pvData: &mut policy as *mut ACCENT_POLICY as *mut c_void,
                cbData: std::mem::size_of::<ACCENT_POLICY>(),
            };
            f(hwnd, &mut data);
        }
    }
}

/// Configures the low-GPU hardware DWM composition backdrop (or disables it for 0% GPU Pure Clear)
/// and clears/updates the rounded backdrop region safely so unblurred popups never paint artifacts.
pub fn sync_rounded_glass_backdrop(
    backdrop_hwnd: HWND,
    bw: i32,
    bh: i32,
    radius: i32,
    blur_mode: crate::config::GlassBlurMode,
    dwm_abgr: u32,
) {
    unsafe {
        match blur_mode {
            crate::config::GlassBlurMode::PureClear => {
                set_window_composition_accent(backdrop_hwnd, ACCENT_DISABLED, 0, 0);
                // Empty region occupies 0x0 pixels so 0% DWM GPU blur work is performed
                let rgn = CreateRectRgn(0, 0, 0, 0);
                SetWindowRgn(backdrop_hwnd, rgn, TRUE);
            }
            crate::config::GlassBlurMode::SoftBlur => {
                let rgn = CreateRoundRectRgn(0, 0, bw.max(1), bh.max(1), radius * 2, radius * 2);
                SetWindowRgn(backdrop_hwnd, rgn, TRUE);
                set_window_composition_accent(backdrop_hwnd, ACCENT_ENABLE_BLURBEHIND, 0, 0);
            }
            crate::config::GlassBlurMode::Acrylic => {
                let rgn = CreateRoundRectRgn(0, 0, bw.max(1), bh.max(1), radius * 2, radius * 2);
                SetWindowRgn(backdrop_hwnd, rgn, TRUE);
                set_window_composition_accent(
                    backdrop_hwnd,
                    ACCENT_ENABLE_ACRYLICBLURBEHIND,
                    0,
                    dwm_abgr,
                );
            }
        }
    }
}

/// Ensures `backdrop_hwnd` stays strictly BEHIND `surface_hwnd` and hides it during fades/resizes
/// so opaque DWM Acrylic slabs never flash above foreground glass or leave corner smear artifacts.
pub fn place_glass_backdrop_behind(
    backdrop_hwnd: HWND,
    surface_hwnd: HWND,
    bx: i32,
    by: i32,
    bw: i32,
    bh: i32,
    show: bool,
) {
    unsafe {
        if backdrop_hwnd.is_null() || surface_hwnd.is_null() {
            return;
        }
        if !show || bw <= 2 || bh <= 2 {
            if IsWindowVisible(backdrop_hwnd) != 0 {
                ShowWindow(backdrop_hwnd, SW_HIDE);
            }
            return;
        }
        SetWindowPos(
            surface_hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        let flags = SWP_NOACTIVATE
            | if IsWindowVisible(backdrop_hwnd) == 0 {
                SWP_SHOWWINDOW
            } else {
                0
            };
        SetWindowPos(backdrop_hwnd, surface_hwnd, bx, by, bw, bh, flags);
    }
}

pub fn is_internet_connected() -> bool {
    unsafe {
        if let Some(f) = dyn_api().inet_connected {
            let mut flags = 0u32;
            return f(&mut flags, 0) != 0;
        }
        true
    }
}

// GDI+ Flat API Table
pub struct GdipApi {
    pub startup: unsafe extern "system" fn(
        *mut usize,
        *const GdiplusStartupInput,
        *mut GdiplusStartupOutput,
    ) -> GpStatus,
    pub shutdown: unsafe extern "system" fn(usize),
    pub create_bitmap_scan0:
        unsafe extern "system" fn(i32, i32, i32, i32, *const u8, *mut *mut GpBitmap) -> GpStatus,
    pub create_bitmap_hicon:
        unsafe extern "system" fn(HICON, *mut *mut GpBitmap) -> GpStatus,
    pub create_bitmap_hbitmap:
        unsafe extern "system" fn(HBITMAP, HPALETTE, *mut *mut GpBitmap) -> GpStatus,
    pub bitmap_lock_bits:
        unsafe extern "system" fn(*mut GpBitmap, *const RectI, u32, i32, *mut BitmapData) -> GpStatus,
    pub bitmap_unlock_bits:
        unsafe extern "system" fn(*mut GpBitmap, *mut BitmapData) -> GpStatus,
    pub get_image_graphics:
        unsafe extern "system" fn(*mut GpImage, *mut *mut GpGraphics) -> GpStatus,
    pub create_from_hdc:
        unsafe extern "system" fn(HDC, *mut *mut GpGraphics) -> GpStatus,
    pub delete_graphics: unsafe extern "system" fn(*mut GpGraphics) -> GpStatus,
    pub graphics_clear: unsafe extern "system" fn(*mut GpGraphics, u32) -> GpStatus,
    pub set_smoothing_mode: unsafe extern "system" fn(*mut GpGraphics, i32) -> GpStatus,
    pub set_interpolation_mode: unsafe extern "system" fn(*mut GpGraphics, i32) -> GpStatus,
    pub set_compositing_quality: unsafe extern "system" fn(*mut GpGraphics, i32) -> GpStatus,
    pub set_pixel_offset_mode: unsafe extern "system" fn(*mut GpGraphics, i32) -> GpStatus,
    pub set_text_rendering_hint: unsafe extern "system" fn(*mut GpGraphics, i32) -> GpStatus,
    pub set_clip_path: unsafe extern "system" fn(*mut GpGraphics, *mut GpPath, i32) -> GpStatus,
    pub reset_clip: unsafe extern "system" fn(*mut GpGraphics) -> GpStatus,
    pub create_path: unsafe extern "system" fn(i32, *mut *mut GpPath) -> GpStatus,
    pub delete_path: unsafe extern "system" fn(*mut GpPath) -> GpStatus,
    pub add_path_arc:
        unsafe extern "system" fn(*mut GpPath, f32, f32, f32, f32, f32, f32) -> GpStatus,
    pub add_path_line:
        unsafe extern "system" fn(*mut GpPath, f32, f32, f32, f32) -> GpStatus,
    pub close_path_figure: unsafe extern "system" fn(*mut GpPath) -> GpStatus,
    pub create_solid_fill: unsafe extern "system" fn(u32, *mut *mut GpSolidFill) -> GpStatus,
    pub create_line_brush_rect: unsafe extern "system" fn(
        *const RectF,
        u32,
        u32,
        i32,
        i32,
        *mut *mut GpLineGradient,
    ) -> GpStatus,
    pub create_line_brush_rect_angle: unsafe extern "system" fn(
        *const RectF,
        u32,
        u32,
        f32,
        BOOL,
        i32,
        *mut *mut GpLineGradient,
    ) -> GpStatus,
    pub set_line_preset_blend:
        unsafe extern "system" fn(*mut GpLineGradient, *const u32, *const f32, i32) -> GpStatus,
    pub delete_brush: unsafe extern "system" fn(*mut GpBrush) -> GpStatus,
    pub create_pen1: unsafe extern "system" fn(u32, f32, i32, *mut *mut GpPen) -> GpStatus,
    pub create_pen2: unsafe extern "system" fn(*mut GpBrush, f32, i32, *mut *mut GpPen) -> GpStatus,
    pub delete_pen: unsafe extern "system" fn(*mut GpPen) -> GpStatus,
    pub fill_path: unsafe extern "system" fn(*mut GpGraphics, *mut GpBrush, *mut GpPath) -> GpStatus,
    pub fill_polygon: unsafe extern "system" fn(
        *mut GpGraphics,
        *mut GpBrush,
        *const PointF,
        i32,
        i32,
    ) -> GpStatus,
    pub draw_path: unsafe extern "system" fn(*mut GpGraphics, *mut GpPen, *mut GpPath) -> GpStatus,
    pub fill_rect:
        unsafe extern "system" fn(*mut GpGraphics, *mut GpBrush, f32, f32, f32, f32) -> GpStatus,
    pub draw_line:
        unsafe extern "system" fn(*mut GpGraphics, *mut GpPen, f32, f32, f32, f32) -> GpStatus,
    pub fill_ellipse:
        unsafe extern "system" fn(*mut GpGraphics, *mut GpBrush, f32, f32, f32, f32) -> GpStatus,
    pub draw_ellipse:
        unsafe extern "system" fn(*mut GpGraphics, *mut GpPen, f32, f32, f32, f32) -> GpStatus,
    pub draw_image_rect:
        unsafe extern "system" fn(*mut GpGraphics, *mut GpImage, f32, f32, f32, f32) -> GpStatus,
    pub dispose_image: unsafe extern "system" fn(*mut GpImage) -> GpStatus,
    pub get_image_width: unsafe extern "system" fn(*mut GpImage, *mut u32) -> GpStatus,
    pub get_image_height: unsafe extern "system" fn(*mut GpImage, *mut u32) -> GpStatus,
    pub create_hicon_from_bitmap:
        unsafe extern "system" fn(*mut GpBitmap, *mut HICON) -> GpStatus,
    pub create_font_family:
        unsafe extern "system" fn(*const u16, *mut c_void, *mut *mut GpFontFamily) -> GpStatus,
    pub delete_font_family: unsafe extern "system" fn(*mut GpFontFamily) -> GpStatus,
    pub create_font: unsafe extern "system" fn(
        *const GpFontFamily,
        f32,
        i32,
        i32,
        *mut *mut GpFont,
    ) -> GpStatus,
    pub delete_font: unsafe extern "system" fn(*mut GpFont) -> GpStatus,
    pub create_string_format:
        unsafe extern "system" fn(i32, u16, *mut *mut GpStringFormat) -> GpStatus,
    pub delete_string_format: unsafe extern "system" fn(*mut GpStringFormat) -> GpStatus,
    pub set_string_format_align: unsafe extern "system" fn(*mut GpStringFormat, i32) -> GpStatus,
    pub set_string_format_line_align:
        unsafe extern "system" fn(*mut GpStringFormat, i32) -> GpStatus,
    pub set_string_format_trimming:
        unsafe extern "system" fn(*mut GpStringFormat, i32) -> GpStatus,
    pub set_string_format_flags: unsafe extern "system" fn(*mut GpStringFormat, i32) -> GpStatus,
    pub draw_string: unsafe extern "system" fn(
        *mut GpGraphics,
        *const u16,
        i32,
        *const GpFont,
        *const RectF,
        *const GpStringFormat,
        *const GpBrush,
    ) -> GpStatus,
    pub measure_string: unsafe extern "system" fn(
        *mut GpGraphics,
        *const u16,
        i32,
        *const GpFont,
        *const RectF,
        *const GpStringFormat,
        *mut RectF,
        *mut i32,
        *mut i32,
    ) -> GpStatus,
}

unsafe impl Send for GdipApi {}
unsafe impl Sync for GdipApi {}

static GDIP_API: OnceLock<GdipApi> = OnceLock::new();

pub fn gdip() -> &'static GdipApi {
    GDIP_API.get_or_init(|| unsafe {
        macro_rules! gp {
            ($name:literal) => {
                std::mem::transmute(
                    load_proc("gdiplus.dll", $name)
                        .expect(concat!("Failed to load GDI+ symbol: ", $name)),
                )
            };
        }
        GdipApi {
            startup: gp!("GdiplusStartup"),
            shutdown: gp!("GdiplusShutdown"),
            create_bitmap_scan0: gp!("GdipCreateBitmapFromScan0"),
            create_bitmap_hicon: gp!("GdipCreateBitmapFromHICON"),
            create_bitmap_hbitmap: gp!("GdipCreateBitmapFromHBITMAP"),
            bitmap_lock_bits: gp!("GdipBitmapLockBits"),
            bitmap_unlock_bits: gp!("GdipBitmapUnlockBits"),
            get_image_graphics: gp!("GdipGetImageGraphicsContext"),
            create_from_hdc: gp!("GdipCreateFromHDC"),
            delete_graphics: gp!("GdipDeleteGraphics"),
            graphics_clear: gp!("GdipGraphicsClear"),
            set_smoothing_mode: gp!("GdipSetSmoothingMode"),
            set_interpolation_mode: gp!("GdipSetInterpolationMode"),
            set_compositing_quality: gp!("GdipSetCompositingQuality"),
            set_pixel_offset_mode: gp!("GdipSetPixelOffsetMode"),
            set_text_rendering_hint: gp!("GdipSetTextRenderingHint"),
            set_clip_path: gp!("GdipSetClipPath"),
            reset_clip: gp!("GdipResetClip"),
            create_path: gp!("GdipCreatePath"),
            delete_path: gp!("GdipDeletePath"),
            add_path_arc: gp!("GdipAddPathArc"),
            add_path_line: gp!("GdipAddPathLine"),
            close_path_figure: gp!("GdipClosePathFigure"),
            create_solid_fill: gp!("GdipCreateSolidFill"),
            create_line_brush_rect: gp!("GdipCreateLineBrushFromRect"),
            create_line_brush_rect_angle: gp!("GdipCreateLineBrushFromRectWithAngle"),
            set_line_preset_blend: gp!("GdipSetLinePresetBlend"),
            delete_brush: gp!("GdipDeleteBrush"),
            create_pen1: gp!("GdipCreatePen1"),
            create_pen2: gp!("GdipCreatePen2"),
            delete_pen: gp!("GdipDeletePen"),
            fill_path: gp!("GdipFillPath"),
            fill_polygon: gp!("GdipFillPolygon"),
            draw_path: gp!("GdipDrawPath"),
            fill_rect: gp!("GdipFillRectangle"),
            draw_line: gp!("GdipDrawLine"),
            fill_ellipse: gp!("GdipFillEllipse"),
            draw_ellipse: gp!("GdipDrawEllipse"),
            draw_image_rect: gp!("GdipDrawImageRect"),
            dispose_image: gp!("GdipDisposeImage"),
            get_image_width: gp!("GdipGetImageWidth"),
            get_image_height: gp!("GdipGetImageHeight"),
            create_hicon_from_bitmap: gp!("GdipCreateHICONFromBitmap"),
            create_font_family: gp!("GdipCreateFontFamilyFromName"),
            delete_font_family: gp!("GdipDeleteFontFamily"),
            create_font: gp!("GdipCreateFont"),
            delete_font: gp!("GdipDeleteFont"),
            create_string_format: gp!("GdipCreateStringFormat"),
            delete_string_format: gp!("GdipDeleteStringFormat"),
            set_string_format_align: gp!("GdipSetStringFormatAlign"),
            set_string_format_line_align: gp!("GdipSetStringFormatLineAlign"),
            set_string_format_trimming: gp!("GdipSetStringFormatTrimming"),
            set_string_format_flags: gp!("GdipSetStringFormatFlags"),
            draw_string: gp!("GdipDrawString"),
            measure_string: gp!("GdipMeasureString"),
        }
    })
}

pub struct GdiPlusGuard {
    token: usize,
}

impl GdiPlusGuard {
    pub fn init() -> Self {
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: FALSE,
            SuppressExternalCodecs: FALSE,
        };
        let mut output = GdiplusStartupOutput {
            NotificationHook: 0,
            NotificationUnhook: 0,
        };
        unsafe {
            (gdip().startup)(&mut token, &input, &mut output);
        }
        Self { token }
    }
}

impl Drop for GdiPlusGuard {
    fn drop(&mut self) {
        if self.token != 0 {
            unsafe {
                (gdip().shutdown)(self.token);
            }
        }
    }
}

// COM Helper Calls
pub unsafe fn com_release(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = *(ptr as *const *const *const c_void);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtbl.add(2));
        release(ptr);
    }
}

pub unsafe fn com_query_interface(
    ptr: *mut c_void,
    iid: &GUID,
) -> Option<*mut c_void> {
    if ptr.is_null() {
        return None;
    }
    let vtbl = *(ptr as *const *const *const c_void);
    let qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT =
        std::mem::transmute(*vtbl.add(0));
    let mut out: *mut c_void = std::ptr::null_mut();
    if qi(ptr, iid, &mut out) == 0 && !out.is_null() {
        Some(out)
    } else {
        None
    }
}

pub unsafe fn shell_item_bind_to_handler(
    item: *mut c_void,
    bhid: &GUID,
    riid: &GUID,
) -> Option<*mut c_void> {
    let vtbl = *(item as *const *const *const c_void);
    // IShellItem::BindToHandler is slot 3
    let bind: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const GUID,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(3));
    let mut out: *mut c_void = std::ptr::null_mut();
    if bind(item, std::ptr::null_mut(), bhid, riid, &mut out) == 0 && !out.is_null() {
        Some(out)
    } else {
        None
    }
}

pub unsafe fn shell_item_get_display_name(item: *mut c_void, sigdn: i32) -> Option<String> {
    let vtbl = *(item as *const *const *const c_void);
    // IShellItem::GetDisplayName is slot 5
    let get_name: unsafe extern "system" fn(*mut c_void, i32, *mut *mut u16) -> HRESULT =
        std::mem::transmute(*vtbl.add(5));
    let mut pwsz: *mut u16 = std::ptr::null_mut();
    if get_name(item, sigdn, &mut pwsz) == 0 && !pwsz.is_null() {
        let s = from_wide_ptr(pwsz);
        CoTaskMemFree(pwsz as *mut c_void);
        Some(s)
    } else {
        None
    }
}

pub unsafe fn enum_shell_items_next(enumerator: *mut c_void) -> Option<*mut c_void> {
    let vtbl = *(enumerator as *const *const *const c_void);
    // IEnumShellItems::Next is slot 3
    let next: unsafe extern "system" fn(
        *mut c_void,
        u32,
        *mut *mut c_void,
        *mut u32,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(3));
    let mut item: *mut c_void = std::ptr::null_mut();
    let mut fetched = 0u32;
    if next(enumerator, 1, &mut item, &mut fetched) == 0 && fetched == 1 && !item.is_null() {
        Some(item)
    } else {
        None
    }
}

pub unsafe fn shell_item_image_factory_get_image(
    factory: *mut c_void,
    size: i32,
    flags: u32,
) -> Option<HBITMAP> {
    let vtbl = *(factory as *const *const *const c_void);
    // IShellItemImageFactory::GetImage is slot 3
    let get_image: unsafe extern "system" fn(*mut c_void, SIZE, u32, *mut HBITMAP) -> HRESULT =
        std::mem::transmute(*vtbl.add(3));
    let mut hbmp: HBITMAP = std::ptr::null_mut();
    if get_image(
        factory,
        SIZE {
            cx: size,
            cy: size,
        },
        flags,
        &mut hbmp,
    ) == 0
        && !hbmp.is_null()
    {
        Some(hbmp)
    } else {
        None
    }
}

pub unsafe fn get_window_aumid(hwnd: HWND) -> Option<String> {
    let f = dyn_api().sh_prop_store_win?;
    let mut store: *mut c_void = std::ptr::null_mut();
    if f(hwnd, &IID_IPropertyStore, &mut store) != 0 || store.is_null() {
        return None;
    }
    let vtbl = *(store as *const *const *const c_void);
    // IPropertyStore::GetValue is slot 5
    let get_val: unsafe extern "system" fn(
        *mut c_void,
        *const PROPERTYKEY,
        *mut PROPVARIANT,
    ) -> HRESULT = std::mem::transmute(*vtbl.add(5));
    let mut pv = PROPVARIANT {
        vt: 0,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        data: [0, 0],
    };
    let mut result = None;
    if get_val(store, &PKEY_AppUserModel_ID, &mut pv) == 0 && pv.vt == 31 && pv.data[0] != 0 {
        let s = from_wide_ptr(pv.data[0] as *const u16);
        if !s.is_empty() {
            result = Some(s);
        }
    }
    PropVariantClear(&mut pv);
    com_release(store);
    result
}

unsafe fn with_audio_endpoint<T, F: FnOnce(*mut c_void) -> T>(f: F) -> Option<T> {
    let mut enumerator: *mut c_void = std::ptr::null_mut();
    if CoCreateInstance(
        &CLSID_MMDeviceEnumerator,
        std::ptr::null_mut(),
        CLSCTX_ALL,
        &IID_IMMDeviceEnumerator,
        &mut enumerator,
    ) != 0
        || enumerator.is_null()
    {
        return None;
    }

    let vtbl_enum = *(enumerator as *const *const *const c_void);
    let get_default: unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> HRESULT =
        std::mem::transmute(*vtbl_enum.add(4));
    let mut device: *mut c_void = std::ptr::null_mut();
    let hr = get_default(enumerator, 0, 1, &mut device);
    com_release(enumerator);
    if hr != 0 || device.is_null() {
        return None;
    }

    let vtbl_dev = *(device as *const *const *const c_void);
    let activate: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT = std::mem::transmute(*vtbl_dev.add(3));
    let mut ep_vol: *mut c_void = std::ptr::null_mut();
    let hr2 = activate(
        device,
        &IID_IAudioEndpointVolume,
        CLSCTX_ALL,
        std::ptr::null_mut(),
        &mut ep_vol,
    );
    com_release(device);
    if hr2 != 0 || ep_vol.is_null() {
        return None;
    }

    let res = f(ep_vol);
    com_release(ep_vol);
    Some(res)
}

pub fn read_master_volume() -> (u32, bool) {
    unsafe {
        with_audio_endpoint(|ep_vol| {
            let vtbl_vol = *(ep_vol as *const *const *const c_void);
            let get_scalar: unsafe extern "system" fn(*mut c_void, *mut f32) -> HRESULT =
                std::mem::transmute(*vtbl_vol.add(9));
            let get_mute: unsafe extern "system" fn(*mut c_void, *mut BOOL) -> HRESULT =
                std::mem::transmute(*vtbl_vol.add(15));
            let mut level = 1.0f32;
            let mut muted = FALSE;
            let _ = get_scalar(ep_vol, &mut level);
            let _ = get_mute(ep_vol, &mut muted);
            let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u32;
            (pct, muted != 0)
        })
        .unwrap_or((100, false))
    }
}

pub fn set_master_volume(scalar: f32) {
    unsafe {
        let _ = with_audio_endpoint(|ep_vol| {
            let vtbl_vol = *(ep_vol as *const *const *const c_void);
            // SetMasterVolumeLevelScalar is slot 7, SetMute is slot 14
            let set_scalar: unsafe extern "system" fn(
                *mut c_void,
                f32,
                *const GUID,
            ) -> HRESULT = std::mem::transmute(*vtbl_vol.add(7));
            let set_mute: unsafe extern "system" fn(
                *mut c_void,
                BOOL,
                *const GUID,
            ) -> HRESULT = std::mem::transmute(*vtbl_vol.add(14));
            let v = scalar.clamp(0.0, 1.0);
            if v > 0.005 {
                let _ = set_mute(ep_vol, FALSE, std::ptr::null());
            }
            let _ = set_scalar(ep_vol, v, std::ptr::null());
        });
    }
}

pub fn toggle_master_mute() -> bool {
    unsafe {
        with_audio_endpoint(|ep_vol| {
            let vtbl_vol = *(ep_vol as *const *const *const c_void);
            let set_mute: unsafe extern "system" fn(
                *mut c_void,
                BOOL,
                *const GUID,
            ) -> HRESULT = std::mem::transmute(*vtbl_vol.add(14));
            let get_mute: unsafe extern "system" fn(*mut c_void, *mut BOOL) -> HRESULT =
                std::mem::transmute(*vtbl_vol.add(15));
            let mut muted = FALSE;
            let _ = get_mute(ep_vol, &mut muted);
            let next = if muted == 0 { TRUE } else { FALSE };
            let _ = set_mute(ep_vol, next, std::ptr::null());
            next != 0
        })
        .unwrap_or(false)
    }
}

pub fn open_uri(uri: &str) {
    unsafe {
        let w = to_wide(uri);
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn send_win_shift_s() {
    unsafe {
        let key = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            u: INPUT_UNION {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            key(VK_LWIN, false),
            key(VK_SHIFT, false),
            key(VK_S, false),
            key(VK_S, true),
            key(VK_SHIFT, true),
            key(VK_LWIN, true),
        ];
        SendInput(6, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

// Keyboard simulation helpers (Start, Quick Settings, Task View, Desktop, Notification Center)
pub fn send_win_combo(vk: u16) {
    send_two_keys(VK_LWIN, vk);
}

pub fn send_single_key(vk: u16) {
    unsafe {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                u: INPUT_UNION {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: 0,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                u: INPUT_UNION {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn send_two_keys(mod_vk: u16, key_vk: u16) {
    unsafe {
        let key_dn = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            u: INPUT_UNION {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            key_dn(mod_vk, false),
            key_dn(key_vk, false),
            key_dn(key_vk, true),
            key_dn(mod_vk, true),
        ];
        SendInput(4, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

// Native Windows Taskbar Control & Safety Restoration
static TASKBAR_HIDDEN_BY_US: AtomicBool = AtomicBool::new(false);
static TASKBAR_RESTYLED_BY_US: AtomicBool = AtomicBool::new(false);
static WORK_AREA_MODIFIED_BY_US: AtomicBool = AtomicBool::new(false);
static ORIGINAL_WORK_AREA: OnceLock<Mutex<Option<RECT>>> = OnceLock::new();

fn orig_work_lock() -> &'static Mutex<Option<RECT>> {
    ORIGINAL_WORK_AREA.get_or_init(|| Mutex::new(None))
}

pub fn capture_work_area_rect() -> Option<[i32; 4]> {
    unsafe {
        let mut r = RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut c_void, 0) != 0
            && r.right > r.left
            && r.bottom > r.top
        {
            Some([r.left, r.top, r.right, r.bottom])
        } else {
            None
        }
    }
}

pub fn seed_original_work_area(wa: [i32; 4]) {
    if wa[2] > wa[0] && wa[3] > wa[1] {
        if let Ok(mut g) = orig_work_lock().lock() {
            if g.is_none() {
                *g = Some(RECT {
                    left: wa[0],
                    top: wa[1],
                    right: wa[2],
                    bottom: wa[3],
                });
            }
        }
    }
}

pub fn get_original_work_area_rect() -> Option<RECT> {
    if let Ok(mut g) = orig_work_lock().lock() {
        if g.is_none() {
            if let Some(wa) = capture_work_area_rect() {
                *g = Some(RECT {
                    left: wa[0],
                    top: wa[1],
                    right: wa[2],
                    bottom: wa[3],
                });
            }
        }
        return *g;
    }
    None
}

pub fn mark_work_area_modified(modified: bool) {
    WORK_AREA_MODIFIED_BY_US.store(modified, Ordering::SeqCst);
}

pub fn set_system_work_area_fast(mut r: RECT) -> bool {
    unsafe {
        // NOTE: Intentionally pass fWinIni=0 (NO SPIF_SENDCHANGE / HWND_BROADCAST) because
        // broadcasting WM_SETTINGCHANGE wakes Windows 11 Shell_TrayWnd which immediately
        // reclaims [0,0,W,H-60] ~100ms later, causing maximized windows to ping-pong sizes.
        SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            &mut r as *mut RECT as *mut c_void,
            0,
        ) != 0
    }
}

unsafe extern "system" fn notify_app_win_proc(hwnd: HWND, own_pid: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 || dwm_is_cloaked(hwnd) {
        return TRUE;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != 0 && pid == own_pid as u32 {
        return TRUE;
    }
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
    let name = from_wide_slice(&cls[..len.max(0) as usize]);
    if matches!(
        name.as_str(),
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
        return TRUE;
    }
    PostMessageW(hwnd, WM_SETTINGCHANGE, SPI_SETWORKAREA as WPARAM, 0);
    TRUE
}

pub fn notify_non_shell_windows_work_area() {
    unsafe {
        let own_pid = std::process::id() as LPARAM;
        EnumWindows(notify_app_win_proc, own_pid);
    }
}

pub fn restore_work_area_if_modified() {
    if !WORK_AREA_MODIFIED_BY_US.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Some(orig) = get_original_work_area_rect() {
        if set_system_work_area_fast(orig) {
            notify_non_shell_windows_work_area();
        }
    }
}

#[allow(dead_code)]
pub fn set_dwm_transitions_disabled(hwnd: HWND, disabled: bool) {
    if !hwnd.is_null() {
        dwm_set_attr_u32(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            if disabled { 1 } else { 0 },
        );
    }
}

unsafe extern "system" fn collect_secondary_taskbars(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
    if len > 0 {
        let name = from_wide_slice(&cls[..len as usize]);
        if name == "Shell_SecondaryTrayWnd" {
            let list = &mut *(lparam as *mut Vec<HWND>);
            list.push(hwnd);
        }
    }
    TRUE
}

pub fn find_all_native_taskbars() -> Vec<HWND> {
    let mut list = Vec::new();
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let primary = FindWindowW(cls.as_ptr(), std::ptr::null());
        if !primary.is_null() {
            list.push(primary);
        }
        EnumWindows(
            collect_secondary_taskbars,
            &mut list as *mut Vec<HWND> as LPARAM,
        );
    }
    list
}

pub fn set_native_taskbar_hidden(hide: bool) {
    if hide {
        let _ = get_original_work_area_rect();
    }
    let bars = find_all_native_taskbars();
    unsafe {
        if hide {
            TASKBAR_HIDDEN_BY_US.store(true, Ordering::SeqCst);
            for hwnd in bars {
                if IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
        } else {
            for hwnd in bars {
                if IsWindow(hwnd) != 0 {
                    ShowWindow(hwnd, SW_SHOW);
                }
            }
            TASKBAR_HIDDEN_BY_US.store(false, Ordering::SeqCst);
        }
    }
}

pub fn enforce_native_taskbar_hidden_if_needed() {
    if !TASKBAR_HIDDEN_BY_US.load(Ordering::Relaxed) {
        return;
    }
    let bars = find_all_native_taskbars();
    unsafe {
        for hwnd in bars {
            if IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

pub fn apply_native_taskbar_glass(abgr_color: u32, acrylic: bool, center_icons: bool) {
    TASKBAR_RESTYLED_BY_US.store(true, Ordering::SeqCst);
    set_native_taskbar_hidden(false);
    restore_work_area_if_modified();
    let bars = find_all_native_taskbars();
    let state = if acrylic {
        ACCENT_ENABLE_ACRYLICBLURBEHIND
    } else {
        ACCENT_ENABLE_BLURBEHIND
    };
    for hwnd in bars {
        set_window_composition_accent(hwnd, state, 2, abgr_color);
    }
    // Set TaskbarAl in HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced
    set_registry_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
        "TaskbarAl",
        if center_icons { 1 } else { 0 },
    );
}

pub fn restore_stock_taskbar() {
    set_native_taskbar_hidden(false);
    restore_work_area_if_modified();
    if TASKBAR_RESTYLED_BY_US.swap(false, Ordering::SeqCst) {
        for hwnd in find_all_native_taskbars() {
            set_window_composition_accent(hwnd, ACCENT_DISABLED, 0, 0);
        }
    }
}

pub fn rollback_windows_settings(
    original_taskbar_al: Option<u32>,
    restore_autostart: bool,
    original_work_area: Option<[i32; 4]>,
) {
    set_native_taskbar_hidden(false);
    if let Some(wa) = original_work_area {
        if wa[2] > wa[0] && wa[3] > wa[1] {
            WORK_AREA_MODIFIED_BY_US.store(false, Ordering::SeqCst);
            if set_system_work_area_fast(RECT {
                left: wa[0],
                top: wa[1],
                right: wa[2],
                bottom: wa[3],
            }) {
                notify_non_shell_windows_work_area();
            }
        }
    } else {
        restore_work_area_if_modified();
    }
    TASKBAR_RESTYLED_BY_US.store(false, Ordering::SeqCst);
    for hwnd in find_all_native_taskbars() {
        set_window_composition_accent(hwnd, ACCENT_DISABLED, 0, 0);
    }
    if let Some(val) = original_taskbar_al {
        set_registry_dword(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
            "TaskbarAl",
            val,
        );
    } else {
        delete_registry_value(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
            "TaskbarAl",
        );
    }
    if !restore_autostart {
        set_autostart(false);
    }
}

pub fn allow_drag_drop_messages(hwnd: HWND) {
    unsafe {
        if let Some(f) = dyn_api().change_msg_filter {
            // MSGFLT_ALLOW = 1; WM_COPYGLOBALDATA = 0x0049, WM_DROPFILES = 0x0233
            let _ = f(hwnd, WM_DROPFILES, 1, std::ptr::null_mut());
            let _ = f(hwnd, 0x0049, 1, std::ptr::null_mut());
        }
    }
}

pub fn hklm_key_exists(subkey: &str) -> bool {
    unsafe {
        let wkey = to_wide(subkey);
        let mut hkey: usize = 0;
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wkey.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
            RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

pub fn get_registry_dword(subkey: &str, name: &str) -> Option<u32> {
    unsafe {
        let wkey = to_wide(subkey);
        let wname = to_wide(name);
        let mut hkey: usize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut buf = [0u8; 4];
        let mut cb = 4u32;
        let mut rtype = 0u32;
        let ok = RegQueryValueExW(
            hkey,
            wname.as_ptr(),
            std::ptr::null_mut(),
            &mut rtype,
            buf.as_mut_ptr(),
            &mut cb,
        );
        RegCloseKey(hkey);
        if ok == 0 && rtype == REG_DWORD && cb == 4 {
            Some(u32::from_le_bytes(buf))
        } else {
            None
        }
    }
}

pub fn delete_registry_value(subkey: &str, name: &str) {
    unsafe {
        let wkey = to_wide(subkey);
        let wname = to_wide(name);
        let mut hkey: usize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wkey.as_ptr(), 0, KEY_WRITE, &mut hkey) == 0 {
            RegDeleteValueW(hkey, wname.as_ptr());
            RegCloseKey(hkey);
        }
    }
}

pub struct TaskbarSafetyGuard;

impl Drop for TaskbarSafetyGuard {
    fn drop(&mut self) {
        restore_stock_taskbar();
    }
}

pub fn set_registry_dword(subkey: &str, name: &str, value: u32) {
    unsafe {
        let wkey = to_wide(subkey);
        let wname = to_wide(name);
        let mut hkey: usize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wkey.as_ptr(), 0, KEY_WRITE, &mut hkey) == 0 {
            let bytes = value.to_le_bytes();
            RegSetValueExW(hkey, wname.as_ptr(), 0, REG_DWORD, bytes.as_ptr(), 4);
            RegCloseKey(hkey);
        }
    }
}

pub fn get_registry_string(subkey: &str, name: &str) -> Option<String> {
    unsafe {
        let wkey = to_wide(subkey);
        let wname = to_wide(name);
        let mut hkey: usize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut buf = [0u16; 512];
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
        RegCloseKey(hkey);
        if ok == 0 && rtype == REG_SZ {
            Some(from_wide_slice(&buf))
        } else {
            None
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    get_registry_string(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "LiquidGlassTaskbar",
    )
    .is_some()
}

pub fn set_autostart(enable: bool) {
    unsafe {
        let wkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let wname = to_wide("LiquidGlassTaskbar");
        let mut hkey: usize = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wkey.as_ptr(), 0, KEY_WRITE, &mut hkey) == 0 {
            if enable {
                if let Ok(exe) = std::env::current_exe() {
                    let cmd = format!("\"{}\" --autostart", exe.display());
                    let wcmd = to_wide(&cmd);
                    RegSetValueExW(
                        hkey,
                        wname.as_ptr(),
                        0,
                        REG_SZ,
                        wcmd.as_ptr() as *const u8,
                        (wcmd.len() * 2) as u32,
                    );
                }
            } else {
                RegDeleteValueW(hkey, wname.as_ptr());
            }
            RegCloseKey(hkey);
        }
    }
}

/// Automatically migrates legacy Run entries lacking `--autostart` so Studio never
/// pops open unexpectedly on Windows sign-in for existing users.
pub fn ensure_autostart_flag_migrated() {
    if let Some(existing) = get_registry_string(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "LiquidGlassTaskbar",
    ) {
        if !existing.contains("--autostart") {
            set_autostart(true);
        }
    }
}
