#![allow(non_snake_case, non_camel_case_types, dead_code, clippy::upper_case_acronyms)]

use core::ffi::c_void;
use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;

static WIN_API_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub type HWND = isize;
pub type HDC = isize;
pub type HGDIOBJ = isize;
pub type HBITMAP = isize;
pub type HICON = isize;
pub type HBRUSH = isize;
pub type HFONT = isize;
pub type HMENU = isize;
pub type HCURSOR = isize;
pub type HINSTANCE = isize;
pub type HMONITOR = isize;
pub type HANDLE = isize;
pub type HKEY = isize;
pub type HDROP = isize;
pub type BOOL = i32;
pub type HRESULT = i32;
pub type LSTATUS = i32;
pub type ATOM = u16;
pub type WNDPROC = unsafe extern "system" fn(HWND, u32, usize, isize) -> isize;

// ======================= Win32 常用常量 =======================

pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_OVERLAPPED: u32 = 0x0000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_OVERLAPPEDWINDOW: u32 =
    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | 0x0001_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const ES_AUTOHSCROLL: u32 = 0x0080;

pub const WS_EX_LAYERED: u32 = 0x0008_0000;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
pub const WS_EX_ACCEPTFILES: u32 = 0x0000_0010;
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;

pub const CS_HREDRAW: u32 = 0x0002;
pub const CS_VREDRAW: u32 = 0x0001;
pub const CS_DBLCLKS: u32 = 0x0008;

pub const HWND_TOP: HWND = 0;
pub const HWND_BOTTOM: HWND = 1;
pub const HWND_TOPMOST: HWND = -1;
pub const HWND_NOTOPMOST: HWND = -2;

pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNORMAL: i32 = 1;
pub const SW_SHOWNOACTIVATE: i32 = 4;
pub const SW_SHOW: i32 = 5;
pub const SW_RESTORE: i32 = 9;

pub const SWP_NOSIZE: u32 = 0x0001;
pub const SWP_NOMOVE: u32 = 0x0002;
pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOACTIVATE: u32 = 0x0010;
pub const SWP_FRAMECHANGED: u32 = 0x0020;
pub const SWP_SHOWWINDOW: u32 = 0x0040;
pub const SWP_HIDEWINDOW: u32 = 0x0080;
pub const SWP_NOOWNERZORDER: u32 = 0x0200;
pub const SWP_NOSENDCHANGING: u32 = 0x0400;

pub const GWL_STYLE: i32 = -16;
pub const GWLP_USERDATA: i32 = -21;
pub const GWLP_WNDPROC: i32 = -4;
pub const GW_HWNDNEXT: u32 = 2;
pub const GW_HWNDPREV: u32 = 3;
pub const PM_REMOVE: u32 = 0x0001;
pub const QS_ALLINPUT: u32 = 0x04FF;
pub const MONITOR_DEFAULTTONEAREST: u32 = 2;

pub const MB_OK: u32 = 0x0000_0000;
pub const MB_ICONWARNING: u32 = 0x0000_0030;

pub const WM_NULL: u32 = 0x0000;
pub const WM_CREATE: u32 = 0x0001;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_MOVE: u32 = 0x0003;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_SETFOCUS: u32 = 0x0007;
pub const WM_KILLFOCUS: u32 = 0x0008;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_QUERYENDSESSION: u32 = 0x0011;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_ENDSESSION: u32 = 0x0016;
pub const WM_SHOWWINDOW: u32 = 0x0018;
pub const WM_SETTINGCHANGE: u32 = 0x001A;
pub const WM_ACTIVATEAPP: u32 = 0x001C;
pub const SPI_SETWORKAREA: usize = 0x002F;
pub const SM_XVIRTUALSCREEN: i32 = 76;
pub const SM_YVIRTUALSCREEN: i32 = 77;
pub const SM_CXVIRTUALSCREEN: i32 = 78;
pub const SM_CYVIRTUALSCREEN: i32 = 79;
pub const SM_CMONITORS: i32 = 80;
pub const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x00000001;
pub const DISPLAY_DEVICE_ACTIVE: u32 = 0x00000001;
pub const WM_CANCELMODE: u32 = 0x001F;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const WM_MOUSEACTIVATE: u32 = 0x0021;
pub const WM_GETMINMAXINFO: u32 = 0x0024;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_WINDOWPOSCHANGING: u32 = 0x0046;
pub const WM_WINDOWPOSCHANGED: u32 = 0x0047;
pub const WM_DISPLAYCHANGE: u32 = 0x007E;
pub const WM_NCDESTROY: u32 = 0x0082;
pub const WM_NCCALCSIZE: u32 = 0x0083;
pub const WM_NCHITTEST: u32 = 0x0084;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_SYSCOMMAND: u32 = 0x0112;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_CTLCOLOREDIT: u32 = 0x0133;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_CAPTURECHANGED: u32 = 0x0215;
pub const WM_DROPFILES: u32 = 0x0233;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_DPICHANGED: u32 = 0x02E0;
pub const WM_HOTKEY: u32 = 0x0312;
pub const WM_APP: u32 = 0x8000;

pub const WM_APP_TRAY: u32 = WM_APP + 1;
pub const WM_APP_FS_CHANGED: u32 = WM_APP + 2;
pub const WM_APP_SHOW_CONTROL: u32 = WM_APP + 3;
pub const WM_APP_SHOW_SPOTLIGHT: u32 = WM_APP + 4;
pub const WM_APP_GRACEFUL_QUIT: u32 = WM_APP + 5;
pub const WM_APP_SPOTLIGHT_NAV: u32 = WM_APP + 6;
pub const WM_APP_DEFERRED_DPI: u32 = WM_APP + 7;
pub type HWINEVENTHOOK = isize;
pub type WinEventProc = unsafe extern "system" fn(
    hWinEventHook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    idObject: i32,
    idChild: i32,
    idEventThread: u32,
    dwmsEventTime: u32,
);

pub const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
pub const EVENT_SYSTEM_SWITCHEND: u32 = 0x0015;
pub const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
pub const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
pub const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
pub const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

pub const WM_APP_CAPTURE_UI: u32 = WM_APP + 8;
pub const WM_APP_QUIT_KEEP_CONTAINERS: u32 = WM_APP + 9;
pub const WM_APP_EXTERNAL_OLE_DROP: u32 = WM_APP + 11;
pub const WM_APP_SYNC_DESKTOP_Z: u32 = WM_APP + 12;
pub const SC_MINIMIZE: usize = 0xF020;

pub const DROPEFFECT_NONE: u32 = 0;
pub const DROPEFFECT_COPY: u32 = 1;
pub const DROPEFFECT_MOVE: u32 = 2;
pub const DROPEFFECT_LINK: u32 = 4;

pub const WA_INACTIVE: usize = 0;
pub const MA_NOACTIVATE: isize = 3;
pub const MA_NOACTIVATEANDEAT: isize = 4;

pub const EN_CHANGE: u16 = 0x0300;
pub const EM_SETSEL: u32 = 0x00B1;
pub const EM_SETCUEBANNER: u32 = 0x1501;

pub const VK_RETURN: usize = 0x0D;
pub const VK_ESCAPE: usize = 0x1B;
pub const VK_UP: usize = 0x26;
pub const VK_DOWN: usize = 0x28;
pub const VK_DELETE: usize = 0x2E;
pub const VK_F2: usize = 0x71;
pub const VK_SHIFT: i32 = 0x10;
pub const VK_CONTROL: i32 = 0x11;

pub const CF_HDROP: u32 = 15;
pub const GMEM_MOVEABLE: u32 = 0x0002;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_NOREPEAT: u32 = 0x4000;

pub const HTCLIENT: isize = 1;
pub const HTTRANSPARENT: isize = -1;

pub const IDC_ARROW: usize = 32512;
pub const IDC_HAND: usize = 32649;
pub const IDC_SIZENWSE: usize = 32642;
pub const IDC_SIZENESW: usize = 32643;
pub const IDC_SIZEWE: usize = 32644;
pub const IDC_SIZENS: usize = 32645;

pub const TME_LEAVE: u32 = 0x0000_0002;
pub const ULW_ALPHA: u32 = 0x0000_0002;
pub const AC_SRC_OVER: u8 = 0x00;
pub const AC_SRC_ALPHA: u8 = 0x01;
pub const SRCCOPY: u32 = 0x00CC_0020;

pub const MF_STRING: u32 = 0x0000_0000;
pub const MF_POPUP: u32 = 0x0000_0010;
pub const MF_SEPARATOR: u32 = 0x0000_0800;
pub const MF_CHECKED: u32 = 0x0000_0008;
pub const MF_GRAYED: u32 = 0x0000_0001;
pub const TPM_RIGHTBUTTON: u32 = 0x0002;
pub const TPM_RETURNCMD: u32 = 0x0100;
pub const TPM_NONOTIFY: u32 = 0x0080;

pub const NIF_MESSAGE: u32 = 0x0000_0001;
pub const NIF_ICON: u32 = 0x0000_0002;
pub const NIF_TIP: u32 = 0x0000_0004;
pub const NIM_ADD: u32 = 0x0000_0000;
pub const NIM_DELETE: u32 = 0x0000_0002;

pub const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
pub const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub const DWMWA_BORDER_COLOR: u32 = 34;
pub const DWMWA_CAPTION_COLOR: u32 = 35;
pub const DWMWCP_ROUND: u32 = 2;
pub const DWMWCP_ROUNDSMALL: u32 = 3;

pub const HKEY_CURRENT_USER: HKEY = -2147483647i32 as isize;
pub const KEY_READ: u32 = 0x20019;
pub const KEY_WRITE: u32 = 0x20006;
pub const REG_SZ: u32 = 1;
pub const REG_DWORD: u32 = 4;

pub const SMTO_ABORTIFHUNG: u32 = 0x0002;

// ======================= Win64 ABI 结构体定义与编译期校验 =======================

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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RECT {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BLENDFUNCTION {
    pub BlendOp: u8,
    pub BlendFlags: u8,
    pub SourceConstantAlpha: u8,
    pub AlphaFormat: u8,
}

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cbSize: u32,
    pub style: u32,
    pub lpfnWndProc: Option<WNDPROC>,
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
#[derive(Clone, Copy, Default)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub wParam: usize,
    pub lParam: isize,
    pub time: u32,
    pub pt: POINT,
    pub lPrivate: u32,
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
#[derive(Clone, Copy, Debug)]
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
#[derive(Clone, Copy, Default)]
pub struct MINMAXINFO {
    pub ptReserved: POINT,
    pub ptMaxSize: POINT,
    pub ptMaxPosition: POINT,
    pub ptMinTrackSize: POINT,
    pub ptMaxTrackSize: POINT,
}

#[repr(C)]
pub struct TRACKMOUSEEVENT {
    pub cbSize: u32,
    pub dwFlags: u32,
    pub hwndTrack: HWND,
    pub dwHoverTime: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GUID {
    pub Data1: u32,
    pub Data2: u16,
    pub Data3: u16,
    pub Data4: [u8; 8],
}

#[repr(C)]
pub struct MONITORINFOEXW {
    pub cbSize: u32,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: u32,
    pub szDevice: [u16; 32],
}

#[repr(C)]
pub struct DISPLAY_DEVICEW {
    pub cb: u32,
    pub DeviceName: [u16; 32],
    pub DeviceString: [u16; 128],
    pub StateFlags: u32,
    pub DeviceID: [u16; 128],
    pub DeviceKey: [u16; 128],
}

#[repr(C)]
pub struct STARTUPINFOW {
    pub cb: u32,
    pub lpReserved: *mut u16,
    pub lpDesktop: *mut u16,
    pub lpTitle: *mut u16,
    pub dwX: u32,
    pub dwY: u32,
    pub dwXSize: u32,
    pub dwYSize: u32,
    pub dwXCountChars: u32,
    pub dwYCountChars: u32,
    pub dwFillAttribute: u32,
    pub dwFlags: u32,
    pub wShowWindow: u16,
    pub cbReserved2: u16,
    pub lpReserved2: *mut u8,
    pub hStdInput: HANDLE,
    pub hStdOutput: HANDLE,
    pub hStdError: HANDLE,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PROCESS_INFORMATION {
    pub hProcess: HANDLE,
    pub hThread: HANDLE,
    pub dwProcessId: u32,
    pub dwThreadId: u32,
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
pub struct BITMAPINFO {
    pub bmiHeader: BITMAPINFOHEADER,
    pub bmiColors: [u32; 1],
}

#[repr(C)]
pub struct ICONINFO {
    pub fIcon: BOOL,
    pub xHotspot: u32,
    pub yHotspot: u32,
    pub hbmMask: HBITMAP,
    pub hbmColor: HBITMAP,
}

#[repr(C)]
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
pub struct SHFILEINFOW {
    pub hIcon: HICON,
    pub iIcon: i32,
    pub dwAttributes: u32,
    pub szDisplayName: [u16; 260],
    pub szTypeName: [u16; 80],
}

#[repr(C)]
pub struct SHELLEXECUTEINFOW {
    pub cbSize: u32,
    pub fMask: u32,
    pub hwnd: HWND,
    pub lpVerb: *const u16,
    pub lpFile: *const u16,
    pub lpParameters: *const u16,
    pub lpDirectory: *const u16,
    pub nShow: i32,
    pub hInstApp: HINSTANCE,
    pub lpIDList: *mut c_void,
    pub lpClass: *const u16,
    pub hkeyClass: HKEY,
    pub dwHotKey: u32,
    pub hIconOrMonitor: HANDLE,
    pub hProcess: HANDLE,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PROCESS_MEMORY_COUNTERS {
    pub cb: u32,
    pub PageFaultCount: u32,
    pub PeakWorkingSetSize: usize,
    pub WorkingSetSize: usize,
    pub QuotaPeakPagedPoolUsage: usize,
    pub QuotaPagedPoolUsage: usize,
    pub QuotaPeakNonPagedPoolUsage: usize,
    pub QuotaNonPagedPoolUsage: usize,
    pub PagefileUsage: usize,
    pub PeakPagefileUsage: usize,
}

#[repr(C)]
pub struct GdiplusStartupInput {
    pub GdiplusVersion: u32,
    pub DebugEventCallback: usize,
    pub SuppressBackgroundThread: BOOL,
    pub SuppressExternalCodecs: BOOL,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RectF {
    pub X: f32,
    pub Y: f32,
    pub Width: f32,
    pub Height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PointF {
    pub X: f32,
    pub Y: f32,
}

#[repr(C)]
pub struct OVERLAPPED {
    pub Internal: usize,
    pub InternalHigh: usize,
    pub Offset: u32,
    pub OffsetHigh: u32,
    pub hEvent: HANDLE,
}

#[repr(C)]
pub struct DROPFILES {
    pub pFiles: u32,
    pub pt: POINT,
    pub fNC: BOOL,
    pub fWide: BOOL,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FILETIME {
    pub dwLowDateTime: u32,
    pub dwHighDateTime: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BY_HANDLE_FILE_INFORMATION {
    pub dwFileAttributes: u32,
    pub ftCreationTime: FILETIME,
    pub ftLastAccessTime: FILETIME,
    pub ftLastWriteTime: FILETIME,
    pub dwVolumeSerialNumber: u32,
    pub nFileSizeHigh: u32,
    pub nFileSizeLow: u32,
    pub nNumberOfLinks: u32,
    pub nFileIndexHigh: u32,
    pub nFileIndexLow: u32,
}

const _: () = assert!(std::mem::size_of::<BY_HANDLE_FILE_INFORMATION>() == 52);
const _: () = assert!(std::mem::size_of::<DROPFILES>() == 20);
const _: () = assert!(std::mem::size_of::<OVERLAPPED>() == 32);
const _: () = assert!(std::mem::size_of::<WNDCLASSEXW>() == 80);
const _: () = assert!(std::mem::size_of::<MSG>() == 48);
const _: () = assert!(std::mem::offset_of!(MSG, lPrivate) == 44);
const _: () = assert!(std::mem::size_of::<PAINTSTRUCT>() == 72);
const _: () = assert!(std::mem::size_of::<WINDOWPOS>() == 40);
const _: () = assert!(std::mem::size_of::<TRACKMOUSEEVENT>() == 24);
const _: () = assert!(std::mem::size_of::<MONITORINFOEXW>() == 104);
const _: () = assert!(std::mem::size_of::<DISPLAY_DEVICEW>() == 840);
const _: () = assert!(std::mem::size_of::<NOTIFYICONDATAW>() == 976);
const _: () = assert!(std::mem::size_of::<SHFILEINFOW>() == 696);
const _: () = assert!(std::mem::size_of::<SHELLEXECUTEINFOW>() == 112);
const _: () = assert!(std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() == 72);
const _: () = assert!(std::mem::size_of::<GdiplusStartupInput>() == 24);

// ======================= 系统 DLL 链接声明 =======================

pub type MonitorEnumProc = unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, isize) -> BOOL;
pub type WndEnumProc = unsafe extern "system" fn(HWND, isize) -> BOOL;

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(lpModuleName: *const u16) -> HINSTANCE;
    pub fn GetLastError() -> u32;
    pub fn GetCurrentThreadId() -> u32;
    pub fn CreateMutexW(
        lpMutexAttributes: *const c_void,
        bInitialOwner: BOOL,
        lpName: *const u16,
    ) -> HANDLE;
    pub fn ReleaseMutex(hMutex: HANDLE) -> BOOL;
    pub fn DuplicateHandle(
        hSourceProcessHandle: HANDLE,
        hSourceHandle: HANDLE,
        hTargetProcessHandle: HANDLE,
        lpTargetHandle: *mut HANDLE,
        dwDesiredAccess: u32,
        bInheritHandle: BOOL,
        dwOptions: u32,
    ) -> BOOL;
    pub fn RegisterApplicationRestart(pwzCommandline: *const u16, dwFlags: u32) -> HRESULT;
    pub fn UnregisterApplicationRestart() -> HRESULT;
    pub fn CreateEventW(
        lpEventAttributes: *const c_void,
        bManualReset: BOOL,
        bInitialState: BOOL,
        lpName: *const u16,
    ) -> HANDLE;
    pub fn OpenEventW(dwDesiredAccess: u32, bInheritHandle: BOOL, lpName: *const u16) -> HANDLE;
    pub fn SetEvent(hEvent: HANDLE) -> BOOL;
    pub fn ResetEvent(hEvent: HANDLE) -> BOOL;
    pub fn WaitForSingleObject(hHandle: HANDLE, dwMilliseconds: u32) -> u32;
    pub fn WaitForMultipleObjects(
        nCount: u32,
        lpHandles: *const HANDLE,
        bWaitAll: BOOL,
        dwMilliseconds: u32,
    ) -> u32;
    pub fn CreateProcessW(
        lpApplicationName: *const u16,
        lpCommandLine: *mut u16,
        lpProcessAttributes: *const c_void,
        lpThreadAttributes: *const c_void,
        bInheritHandles: BOOL,
        dwCreationFlags: u32,
        lpEnvironment: *const c_void,
        lpCurrentDirectory: *const u16,
        lpStartupInfo: *const STARTUPINFOW,
        lpProcessInformation: *mut PROCESS_INFORMATION,
    ) -> BOOL;
    pub fn GetOverlappedResult(
        hFile: HANDLE,
        lpOverlapped: *mut OVERLAPPED,
        lpNumberOfBytesTransferred: *mut u32,
        bWait: BOOL,
    ) -> BOOL;
    pub fn GlobalAlloc(uFlags: u32, dwBytes: usize) -> HANDLE;
    pub fn GlobalSize(hMem: HANDLE) -> usize;
    pub fn GlobalLock(hMem: HANDLE) -> *mut c_void;
    pub fn GlobalUnlock(hMem: HANDLE) -> BOOL;
    pub fn GlobalFree(hMem: HANDLE) -> HANDLE;
    pub fn CloseHandle(hObject: HANDLE) -> BOOL;
    pub fn MoveFileExW(
        lpExistingFileName: *const u16,
        lpNewFileName: *const u16,
        dwFlags: u32,
    ) -> BOOL;
    pub fn GetFileInformationByHandle(
        hFile: HANDLE,
        lpFileInformation: *mut BY_HANDLE_FILE_INFORMATION,
    ) -> BOOL;
    pub fn SetFileInformationByHandle(
        hFile: HANDLE,
        FileInformationClass: i32,
        lpFileInformation: *const c_void,
        dwBufferSize: u32,
    ) -> BOOL;
    pub fn GetFinalPathNameByHandleW(
        hFile: HANDLE,
        lpszFilePath: *mut u16,
        cchFilePath: u32,
        dwFlags: u32,
    ) -> u32;
    pub fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: BOOL, dwProcessId: u32) -> HANDLE;
    pub fn QueryFullProcessImageNameW(
        hProcess: HANDLE,
        dwFlags: u32,
        lpExeName: *mut u16,
        lpdwSize: *mut u32,
    ) -> BOOL;
    pub fn CancelIoEx(hFile: HANDLE, lpOverlapped: *const c_void) -> BOOL;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn K32GetProcessMemoryInfo(
        process: HANDLE,
        ppsmemCounters: *mut PROCESS_MEMORY_COUNTERS,
        cb: u32,
    ) -> BOOL;
    pub fn CreateFileW(
        lpFileName: *const u16,
        dwDesiredAccess: u32,
        dwShareMode: u32,
        lpSecurityAttributes: *const c_void,
        dwCreationDisposition: u32,
        dwFlagsAndAttributes: u32,
        hTemplateFile: HANDLE,
    ) -> HANDLE;
    pub fn ReadDirectoryChangesW(
        hDirectory: HANDLE,
        lpBuffer: *mut c_void,
        nBufferLength: u32,
        bWatchSubtree: BOOL,
        dwNotifyFilter: u32,
        lpBytesReturned: *mut u32,
        lpOverlapped: *mut c_void,
        lpCompletionRoutine: *const c_void,
    ) -> BOOL;
}

#[link(name = "user32")]
extern "system" {
    pub fn SetProcessDpiAwarenessContext(value: isize) -> BOOL;
    pub fn GetDpiForWindow(hwnd: HWND) -> u32;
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
    pub fn IsWindow(hWnd: HWND) -> BOOL;
    pub fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    pub fn ShowWindowAsync(hWnd: HWND, nCmdShow: i32) -> BOOL;
    pub fn GetKeyState(nVirtKey: i32) -> i16;
    pub fn OpenClipboard(hWndNewOwner: HWND) -> BOOL;
    pub fn CloseClipboard() -> BOOL;
    pub fn EmptyClipboard() -> BOOL;
    pub fn SetClipboardData(uFormat: u32, hMem: HANDLE) -> HANDLE;
    pub fn GetClipboardData(uFormat: u32) -> HANDLE;
    pub fn IsClipboardFormatAvailable(format: u32) -> BOOL;
    pub fn EnableWindow(hWnd: HWND, bEnable: BOOL) -> BOOL;
    pub fn IsWindowEnabled(hWnd: HWND) -> BOOL;
    pub fn IsWindowVisible(hWnd: HWND) -> BOOL;
    pub fn IsIconic(hWnd: HWND) -> BOOL;
    pub fn GetForegroundWindow() -> HWND;
    pub fn SetForegroundWindow(hWnd: HWND) -> BOOL;
    pub fn GetSystemMetrics(nIndex: i32) -> i32;
    pub fn SetFocus(hWnd: HWND) -> HWND;
    pub fn DefWindowProcW(hWnd: HWND, Msg: u32, wParam: usize, lParam: isize) -> isize;
    pub fn CallWindowProcW(
        lpPrevWndFunc: WNDPROC,
        hWnd: HWND,
        Msg: u32,
        wParam: usize,
        lParam: isize,
    ) -> isize;
    pub fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: u32, wMsgFilterMax: u32)
        -> BOOL;
    pub fn PeekMessageW(
        lpMsg: *mut MSG,
        hWnd: HWND,
        wMsgFilterMin: u32,
        wMsgFilterMax: u32,
        wRemoveMsg: u32,
    ) -> BOOL;
    pub fn MsgWaitForMultipleObjects(
        nCount: u32,
        pHandles: *const HANDLE,
        fWaitAll: BOOL,
        dwMilliseconds: u32,
        dwWakeMask: u32,
    ) -> u32;
    pub fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(lpMsg: *const MSG) -> isize;
    pub fn PostQuitMessage(nExitCode: i32);
    pub fn PostMessageW(hWnd: HWND, Msg: u32, wParam: usize, lParam: isize) -> BOOL;
    pub fn PostThreadMessageW(idThread: u32, Msg: u32, wParam: usize, lParam: isize) -> BOOL;
    pub fn SendMessageW(hWnd: HWND, Msg: u32, wParam: usize, lParam: isize) -> isize;
    pub fn SendMessageTimeoutW(
        hWnd: HWND,
        Msg: u32,
        wParam: usize,
        lParam: isize,
        fuFlags: u32,
        uTimeout: u32,
        lpdwResult: *mut usize,
    ) -> isize;
    pub fn RegisterWindowMessageW(lpString: *const u16) -> u32;
    pub fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: isize) -> isize;
    pub fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> isize;
    pub fn SetPropW(hWnd: HWND, lpString: *const u16, hData: isize) -> BOOL;
    pub fn GetPropW(hWnd: HWND, lpString: *const u16) -> isize;
    pub fn RemovePropW(hWnd: HWND, lpString: *const u16) -> isize;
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
    pub fn ScreenToClient(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    pub fn ClientToScreen(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    pub fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
    pub fn SetCapture(hWnd: HWND) -> HWND;
    pub fn GetCapture() -> HWND;
    pub fn ReleaseCapture() -> BOOL;
    pub fn TrackMouseEvent(lpEventTrack: *mut TRACKMOUSEEVENT) -> BOOL;
    pub fn SetTimer(hWnd: HWND, nIDEvent: usize, uElapse: u32, lpTimerFunc: usize) -> usize;
    pub fn KillTimer(hWnd: HWND, uIDEvent: usize) -> BOOL;
    pub fn InvalidateRect(hWnd: HWND, lpRect: *const RECT, bErase: BOOL) -> BOOL;
    pub fn BeginPaint(hWnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(hWnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    pub fn PrintWindow(hwnd: HWND, hdcBlt: HDC, nFlags: u32) -> BOOL;
    pub fn UpdateWindow(hWnd: HWND) -> BOOL;
    pub fn GetDC(hWnd: HWND) -> HDC;
    pub fn ReleaseDC(hWnd: HWND, hDC: HDC) -> i32;
    pub fn UpdateLayeredWindow(
        hWnd: HWND,
        hdcDst: HDC,
        pptDst: *const POINT,
        psize: *const SIZE,
        hdcSrc: HDC,
        pptSrc: *const POINT,
        crKey: u32,
        pblend: *const BLENDFUNCTION,
        dwFlags: u32,
    ) -> BOOL;
    pub fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    pub fn SetCursor(hCursor: HCURSOR) -> HCURSOR;
    pub fn LoadIconW(hInstance: HINSTANCE, lpIconName: *const u16) -> HICON;
    pub fn DestroyIcon(hIcon: HICON) -> BOOL;
    pub fn GetIconInfo(hIcon: HICON, piconinfo: *mut ICONINFO) -> BOOL;
    pub fn DrawIconEx(
        hdc: HDC,
        xLeft: i32,
        yTop: i32,
        hIcon: HICON,
        cxWidth: i32,
        cyWidth: i32,
        istepIfAniCur: u32,
        hbrFlickerFreeDraw: HBRUSH,
        diFlags: u32,
    ) -> BOOL;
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
    pub fn RegisterHotKey(hWnd: HWND, id: i32, fsModifiers: u32, vk: u32) -> BOOL;
    pub fn UnregisterHotKey(hWnd: HWND, id: i32) -> BOOL;
    pub fn EnumDisplayMonitors(
        hdc: HDC,
        lprcClip: *const RECT,
        lpfnEnum: MonitorEnumProc,
        dwData: isize,
    ) -> BOOL;
    pub fn MonitorFromWindow(hwnd: HWND, dwFlags: u32) -> HMONITOR;
    pub fn GetMonitorInfoW(hMonitor: HMONITOR, lpmi: *mut MONITORINFOEXW) -> BOOL;
    pub fn EnumDisplayDevicesW(
        lpDevice: *const u16,
        iDevNum: u32,
        lpDisplayDevice: *mut DISPLAY_DEVICEW,
        dwFlags: u32,
    ) -> BOOL;
    pub fn FindWindowW(lpClassName: *const u16, lpWindowName: *const u16) -> HWND;
    pub fn FindWindowExW(
        hWndParent: HWND,
        hWndChildAfter: HWND,
        lpszClass: *const u16,
        lpszWindow: *const u16,
    ) -> HWND;
    pub fn EnumWindows(lpEnumFunc: WndEnumProc, lParam: isize) -> BOOL;
    pub fn EnumChildWindows(hWndParent: HWND, lpEnumFunc: WndEnumProc, lParam: isize) -> BOOL;
    pub fn GetShellWindow() -> HWND;
    pub fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut u32) -> u32;
    pub fn GetClassNameW(hWnd: HWND, lpClassName: *mut u16, nMaxCount: i32) -> i32;
    pub fn GetTopWindow(hWnd: HWND) -> HWND;
    pub fn GetWindow(hWnd: HWND, uCmd: u32) -> HWND;
    pub fn MessageBoxW(
        hWnd: HWND,
        lpText: *const u16,
        lpCaption: *const u16,
        uType: u32,
    ) -> i32;
    pub fn GetWindowTextW(hWnd: HWND, lpString: *mut u16, nMaxCount: i32) -> i32;
    pub fn GetWindowTextLengthW(hWnd: HWND) -> i32;
    pub fn SetWindowTextW(hWnd: HWND, lpString: *const u16) -> BOOL;
    pub fn RegisterClipboardFormatW(lpszFormat: *const u16) -> u32;
    pub fn ChangeWindowMessageFilterEx(
        hwnd: HWND,
        message: u32,
        action: u32,
        pChangeFilterStruct: *mut c_void,
    ) -> BOOL;
    pub fn SetWinEventHook(
        eventMin: u32,
        eventMax: u32,
        hmodWinEventProc: HINSTANCE,
        pfnWinEventProc: WinEventProc,
        idProcess: u32,
        idThread: u32,
        dwFlags: u32,
    ) -> HWINEVENTHOOK;
    pub fn UnhookWinEvent(hWinEventHook: HWINEVENTHOOK) -> BOOL;
}

#[link(name = "shcore")]
extern "system" {
    pub fn GetDpiForMonitor(
        hmonitor: HMONITOR,
        dpiType: i32,
        dpiX: *mut u32,
        dpiY: *mut u32,
    ) -> HRESULT;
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
    pub fn CreateCompatibleBitmap(hdc: HDC, cx: i32, cy: i32) -> HBITMAP;
    pub fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    pub fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    pub fn GetObjectW(h: HGDIOBJ, c: i32, pv: *mut c_void) -> i32;
    pub fn GetDIBits(
        hdc: HDC,
        hbm: HBITMAP,
        start: u32,
        cLines: u32,
        lpvBits: *mut u8,
        lpbmi: *mut BITMAPINFO,
        usage: u32,
    ) -> i32;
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
    pub fn GdiFlush() -> BOOL;
    pub fn CreateSolidBrush(color: u32) -> HBRUSH;
    pub fn SetTextColor(hdc: HDC, color: u32) -> u32;
    pub fn SetBkColor(hdc: HDC, color: u32) -> u32;
    pub fn CreateFontW(
        cHeight: i32,
        cWidth: i32,
        cEscapement: i32,
        cOrientation: i32,
        cWeight: i32,
        bItalic: u32,
        bUnderline: u32,
        bStrikeOut: u32,
        iCharSet: u32,
        iOutPrecision: u32,
        iClipPrecision: u32,
        iQuality: u32,
        iPitchAndFamily: u32,
        pszFaceName: *const u16,
    ) -> HFONT;
}

#[link(name = "gdiplus")]
extern "system" {
    pub fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: *mut c_void,
    ) -> i32;
    pub fn GdiplusShutdown(token: usize);
    pub fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *const u8,
        bitmap: *mut *mut c_void,
    ) -> i32;
    pub fn GdipDisposeImage(image: *mut c_void) -> i32;
    pub fn GdipGetImageGraphicsContext(image: *mut c_void, graphics: *mut *mut c_void) -> i32;
    pub fn GdipCreateFromHDC(hdc: HDC, graphics: *mut *mut c_void) -> i32;
    pub fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
    pub fn GdipSetSmoothingMode(graphics: *mut c_void, smoothingMode: i32) -> i32;
    pub fn GdipSetPixelOffsetMode(graphics: *mut c_void, pixelOffsetMode: i32) -> i32;
    pub fn GdipSetInterpolationMode(graphics: *mut c_void, interpolationMode: i32) -> i32;
    pub fn GdipSetTextRenderingHint(graphics: *mut c_void, mode: i32) -> i32;
    pub fn GdipGraphicsClear(graphics: *mut c_void, color: u32) -> i32;
    pub fn GdipSetClipRect(
        graphics: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        combineMode: i32,
    ) -> i32;
    pub fn GdipResetClip(graphics: *mut c_void) -> i32;
    pub fn GdipCreatePath(brushMode: i32, path: *mut *mut c_void) -> i32;
    pub fn GdipDeletePath(path: *mut c_void) -> i32;
    pub fn GdipStartPathFigure(path: *mut c_void) -> i32;
    pub fn GdipClosePathFigure(path: *mut c_void) -> i32;
    pub fn GdipAddPathArc(
        path: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        startAngle: f32,
        sweepAngle: f32,
    ) -> i32;
    pub fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    pub fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    pub fn GdipCreateLineBrush(
        point1: *const PointF,
        point2: *const PointF,
        color1: u32,
        color2: u32,
        wrapMode: i32,
        lineGradient: *mut *mut c_void,
    ) -> i32;
    pub fn GdipDeleteBrush(brush: *mut c_void) -> i32;
    pub fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    pub fn GdipDeletePen(pen: *mut c_void) -> i32;
    pub fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    pub fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;
    pub fn GdipFillEllipse(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    pub fn GdipDrawEllipse(
        graphics: *mut c_void,
        pen: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    pub fn GdipDrawLine(
        graphics: *mut c_void,
        pen: *mut c_void,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> i32;
    pub fn GdipCreateFontFamilyFromName(
        name: *const u16,
        fontCollection: *mut c_void,
        fontFamily: *mut *mut c_void,
    ) -> i32;
    pub fn GdipDeleteFontFamily(fontFamily: *mut c_void) -> i32;
    pub fn GdipCreateFont(
        fontFamily: *const c_void,
        emSize: f32,
        style: i32,
        unit: i32,
        font: *mut *mut c_void,
    ) -> i32;
    pub fn GdipDeleteFont(font: *mut c_void) -> i32;
    pub fn GdipCreateStringFormat(formatAttributes: i32, language: u16, format: *mut *mut c_void)
        -> i32;
    pub fn GdipDeleteStringFormat(format: *mut c_void) -> i32;
    pub fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> i32;
    pub fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> i32;
    pub fn GdipSetStringFormatTrimming(format: *mut c_void, trimming: i32) -> i32;
    pub fn GdipSetStringFormatFlags(format: *mut c_void, flags: i32) -> i32;
    pub fn GdipDrawString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *const c_void,
        layoutRect: *const RectF,
        stringFormat: *const c_void,
        brush: *const c_void,
    ) -> i32;
    pub fn GdipDrawImageRectI(
        graphics: *mut c_void,
        image: *mut c_void,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> i32;
    pub fn GdipSaveImageToFile(
        image: *mut c_void,
        filename: *const u16,
        clsidEncoder: *const GUID,
        encoderParams: *const c_void,
    ) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn SHGetKnownFolderPath(
        rfid: *const GUID,
        dwFlags: u32,
        hToken: HANDLE,
        ppszPath: *mut *mut u16,
    ) -> HRESULT;
    pub fn SHCreateItemFromParsingName(
        pszPath: *const u16,
        pbc: *mut c_void,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT;
    pub fn SHGetFileInfoW(
        pszPath: *const u16,
        dwFileAttributes: u32,
        psfi: *mut SHFILEINFOW,
        cbFileInfo: u32,
        uFlags: u32,
    ) -> usize;
    pub fn Shell_NotifyIconW(dwMessage: u32, lpData: *const NOTIFYICONDATAW) -> BOOL;
    pub fn ShellExecuteW(
        hwnd: HWND,
        lpOperation: *const u16,
        lpFile: *const u16,
        lpParameters: *const u16,
        lpDirectory: *const u16,
        nShowCmd: i32,
    ) -> HINSTANCE;
    pub fn ShellExecuteExW(pExecInfo: *mut SHELLEXECUTEINFOW) -> BOOL;
    pub fn DragAcceptFiles(hWnd: HWND, fAccept: BOOL);
    pub fn DragQueryFileW(hDrop: HDROP, iFile: u32, lpszFile: *mut u16, cch: u32) -> u32;
    pub fn DragQueryPoint(hDrop: HDROP, lppt: *mut POINT) -> BOOL;
    pub fn DragFinish(hDrop: HDROP);
    pub fn SHChangeNotify(
        wEventId: i32,
        uFlags: u32,
        dwItem1: *const c_void,
        dwItem2: *const c_void,
    );
    pub fn SHParseDisplayName(
        pszName: *const u16,
        pbc: *mut c_void,
        ppidl: *mut *mut c_void,
        sfgaoIn: u32,
        psfgaoOut: *mut u32,
    ) -> HRESULT;
    pub fn ILFindLastID(pidl: *const c_void) -> *const c_void;
    pub fn ILCombine(pidl1: *const c_void, pidl2: *const c_void) -> *mut c_void;
    pub fn ILFree(pidl: *mut c_void);
    pub fn SHGetNameFromIDList(
        pidl: *const c_void,
        sigdnName: u32,
        ppszName: *mut *mut u16,
    ) -> HRESULT;
}

#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(pvReserved: *const c_void, dwCoInit: u32) -> HRESULT;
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
    pub fn CreateStreamOnHGlobal(
        hGlobal: HANDLE,
        fDeleteOnRelease: BOOL,
        ppstm: *mut *mut c_void,
    ) -> HRESULT;
    pub fn GetHGlobalFromStream(pstm: *mut c_void, phglobal: *mut HANDLE) -> HRESULT;
    pub fn CoTaskMemFree(pv: *mut c_void);
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(
        hwnd: HWND,
        dwAttribute: u32,
        pvAttribute: *const c_void,
        cbAttribute: u32,
    ) -> HRESULT;
    pub fn DwmGetWindowAttribute(
        hwnd: HWND,
        dwAttribute: u32,
        pvAttribute: *mut c_void,
        cbAttribute: u32,
    ) -> HRESULT;
}

/// 判断窗口是否被 Windows DWM 隐匿（例如处于其他虚拟桌面或休眠态的 UWP 幽灵窗口）
pub fn is_window_dwm_cloaked(hwnd: HWND) -> bool {
    const DWMWA_CLOAKED: u32 = 14;
    if hwnd == 0 {
        return false;
    }
    let mut cloaked: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            4,
        ) == 0
            && cloaked != 0
    }
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(
        hKey: HKEY,
        lpSubKey: *const u16,
        ulOptions: u32,
        samDesired: u32,
        phkResult: *mut HKEY,
    ) -> LSTATUS;
    pub fn RegCreateKeyExW(
        hKey: HKEY,
        lpSubKey: *const u16,
        Reserved: u32,
        lpClass: *mut u16,
        dwOptions: u32,
        samDesired: u32,
        lpSecurityAttributes: *const c_void,
        phkResult: *mut HKEY,
        lpdwDisposition: *mut u32,
    ) -> LSTATUS;
    pub fn RegQueryValueExW(
        hKey: HKEY,
        lpValueName: *const u16,
        lpReserved: *mut u32,
        lpType: *mut u32,
        lpData: *mut u8,
        lpcbData: *mut u32,
    ) -> LSTATUS;
    pub fn RegSetValueExW(
        hKey: HKEY,
        lpValueName: *const u16,
        Reserved: u32,
        dwType: u32,
        lpData: *const u8,
        cbData: u32,
    ) -> LSTATUS;
    pub fn RegDeleteValueW(hKey: HKEY, lpValueName: *const u16) -> LSTATUS;
    pub fn RegCloseKey(hKey: HKEY) -> LSTATUS;
}

// ======================= COM RAII 守卫与辅助工具 =======================

pub struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    pub fn init_sta() -> Result<Self, String> {
        const RPC_E_CHANGED_MODE: HRESULT = -2147417850i32; // 0x80010106
        unsafe {
            let hr = CoInitializeEx(null(), 2); // COINIT_APARTMENTTHREADED
            if hr == 0 || hr == 1 {
                Ok(Self {
                    should_uninit: true,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                })
            } else {
                Err(format!("CoInitializeEx 失败: 0x{:08X}", hr as u32))
            }
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// 主 GUI 线程 OLE STA 守卫（同时完成 COM STA 与 OLE 拖放子系统初始化，使 `RegisterDragDrop` 生效）
pub struct OleApartmentGuard {
    should_uninit: bool,
}

impl OleApartmentGuard {
    pub fn init() -> Result<Self, String> {
        unsafe {
            let hr = OleInitialize(null_mut());
            if hr == 0 || hr == 1 {
                Ok(Self {
                    should_uninit: true,
                })
            } else {
                Err(format!("OleInitialize 失败（需独立 STA 线程）: 0x{:08X}", hr as u32))
            }
        }
    }
}

impl Drop for OleApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                OleUninitialize();
            }
        }
    }
}

/// 仅在降级使用传统 WM_DROPFILES 时放行拖放消息，避免扩大未使用的跨完整性消息面
pub fn allow_window_drop_messages(hwnd: HWND) {
    const MSGFLT_ALLOW: u32 = 1;
    unsafe {
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_DROPFILES, MSGFLT_ALLOW, null_mut());
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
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

const _: () = assert!(std::mem::size_of::<POINTL>() == 8);
const _: () = assert!(std::mem::size_of::<FORMATETC>() == 32);
const _: () = assert!(std::mem::size_of::<STGMEDIUM>() == 24);

/// 经过 OLE `IDropTarget` 提取并归一化后的外部拖入条目（同时涵盖桌面五大系统虚拟图标与任意真实路径）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalDropItem {
    SystemIcon(crate::model::SystemIconKind),
    FilePath(PathBuf),
}

/// 异步投递给栅栏窗口主线程处理的 OLE 拖放完整载荷
pub struct ExternalDropPayload {
    pub items: Vec<ExternalDropItem>,
    pub client_pt: POINT,
    pub screen_pt: POINT,
    pub truncated: bool,
    pub force_copy: bool,
}

#[derive(Clone, Copy)]
pub struct FenceOleDropCallbacks {
    pub on_drag_over:
        fn(hwnd: HWND, scr_pt: POINT, key_state: u32, allowed: u32, has_files: bool, has_sys_icons: bool) -> u32,
    pub on_drag_leave: fn(hwnd: HWND),
    pub on_drop: fn(hwnd: HWND, payload: ExternalDropPayload) -> bool,
}

#[repr(C)]
struct IDataObjectVtbl {
    QueryInterface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
    Release: unsafe extern "system" fn(*mut c_void) -> u32,
    GetData:
        unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
    GetDataHere:
        unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
    QueryGetData: unsafe extern "system" fn(*mut c_void, *const FORMATETC) -> HRESULT,
}

#[repr(C)]
struct IDataObjectObj {
    lpVtbl: *const IDataObjectVtbl,
}

#[repr(C)]
struct IDropTargetVtbl {
    QueryInterface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
    Release: unsafe extern "system" fn(*mut c_void) -> u32,
    DragEnter:
        unsafe extern "system" fn(*mut c_void, *mut c_void, u32, POINTL, *mut u32) -> HRESULT,
    DragOver: unsafe extern "system" fn(*mut c_void, u32, POINTL, *mut u32) -> HRESULT,
    DragLeave: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    Drop: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, POINTL, *mut u32) -> HRESULT,
}

#[repr(C)]
struct FenceDropTarget {
    lp_vtbl: *const IDropTargetVtbl,
    ref_count: std::sync::atomic::AtomicU32,
    hwnd: HWND,
    callbacks: FenceOleDropCallbacks,
    cached_has_files: std::cell::Cell<bool>,
    cached_has_sys: std::cell::Cell<bool>,
}

const IID_IUNKNOWN_GUID: GUID = GUID {
    Data1: 0x0000_0000,
    Data2: 0x0000,
    Data3: 0x0000,
    Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

const IID_IDROPTARGET_GUID: GUID = GUID {
    Data1: 0x0000_0122,
    Data2: 0x0000,
    Data3: 0x0000,
    Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.Data1 == b.Data1 && a.Data2 == b.Data2 && a.Data3 == b.Data3 && a.Data4 == b.Data4
}

fn cf_shell_idlist() -> u16 {
    static CF: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *CF.get_or_init(|| unsafe {
        let w = to_wide("Shell IDList Array");
        RegisterClipboardFormatW(w.as_ptr()) as u16
    })
}

/// 纯函数有界校验 `CIDA`（`CFSTR_SHELLIDLIST`）字节块，返回合法 `(parent_off, child_offsets, truncated)`
pub fn validate_cida_pidl_offsets(buf: &[u8]) -> Option<(usize, Vec<usize>, bool)> {
    if buf.len() < 8 {
        return None;
    }
    let raw_cnt = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if raw_cnt == 0 {
        return None;
    }
    let truncated = raw_cnt > MAX_HDROP_FILES;
    let cnt = raw_cnt.min(MAX_HDROP_FILES);
    // 校验完整 offset 表（含超出截断前的原始长度）不越界
    let table_entries = raw_cnt.checked_add(1)?;
    let table_bytes = table_entries.checked_mul(4)?.checked_add(4)?;
    if table_bytes > buf.len() {
        return None;
    }

    let is_valid_pidl = |start: usize| -> bool {
        if start < table_bytes || start + 2 > buf.len() {
            return false;
        }
        let mut pos = start;
        let mut hops = 0usize;
        while hops < 512 {
            if pos + 2 > buf.len() {
                return false;
            }
            let cb = u16::from_le_bytes([buf[pos], buf[pos + 1]]) as usize;
            if cb == 0 {
                return true;
            }
            if cb < 2 || pos + cb > buf.len() {
                return false;
            }
            pos += cb;
            hops += 1;
        }
        false
    };

    let parent_off = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
    if !is_valid_pidl(parent_off) {
        return None;
    }

    let mut children = Vec::with_capacity(cnt);
    let mut skipped_invalid = false;
    for i in 0..cnt {
        let base = 4 + (i + 1) * 4;
        let off = u32::from_le_bytes([buf[base], buf[base + 1], buf[base + 2], buf[base + 3]])
            as usize;
        if is_valid_pidl(off) {
            children.push(off);
        } else {
            skipped_invalid = true;
        }
    }
    if children.is_empty() {
        None
    } else {
        Some((parent_off, children, truncated || skipped_invalid))
    }
}

/// 在 `DragEnter` 阶段执行零磁盘元数据阻塞的轻量能力探测（优先 `QueryGetData`，避免网络盘/延迟渲染卡死 UI）
unsafe fn probe_ole_data_capabilities(data_obj: *mut c_void) -> (bool, bool) {
    const DVASPECT_CONTENT: u32 = 1;
    const TYMED_HGLOBAL: u32 = 1;
    const SIGDN_DESKTOPABSOLUTEPARSING: u32 = 0x8002_8000;
    const MAX_CIDA_BYTES: usize = 2 * 1024 * 1024;
    const PROBE_SAMPLE_LIMIT: usize = 8;

    if data_obj.is_null() {
        return (false, false);
    }
    let dobj = data_obj as *mut IDataObjectObj;

    let fmt_hdrop = FORMATETC {
        cfFormat: CF_HDROP as u16,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL,
    };
    let has_hdrop = ((*(*dobj).lpVtbl).QueryGetData)(data_obj, &fmt_hdrop) == 0;

    let cf_ida = cf_shell_idlist();
    let has_ida = if cf_ida != 0 {
        let fmt_ida = FORMATETC {
            cfFormat: cf_ida,
            ptd: null_mut(),
            dwAspect: DVASPECT_CONTENT,
            lindex: -1,
            tymed: TYMED_HGLOBAL,
        };
        ((*(*dobj).lpVtbl).QueryGetData)(data_obj, &fmt_ida) == 0
    } else {
        false
    };

    if has_hdrop {
        // 已具备 CF_HDROP：无需在 DragEnter 全量读取磁盘元数据（%USERPROFILE% 系统图标在 Drop 阶段精确归类）
        return (true, has_ida);
    }
    if !has_ida {
        return (false, false);
    }

    // 仅存在 Shell IDList Array（典型场景：桌面拖动「此电脑/回收站/控制面板/网络」）：仅做前 8 项轻量名称分类
    let fmt_ida = FORMATETC {
        cfFormat: cf_ida,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL,
    };
    let mut med = STGMEDIUM {
        tymed: 0,
        hGlobal: 0,
        pUnkForRelease: null_mut(),
    };
    let mut found_files = false;
    let mut found_sys = false;
    if ((*(*dobj).lpVtbl).GetData)(data_obj, &fmt_ida, &mut med) >= 0 {
        if med.tymed == TYMED_HGLOBAL && med.hGlobal != 0 {
            let sz = GlobalSize(med.hGlobal);
            if (8..=MAX_CIDA_BYTES).contains(&sz) {
                let ptr = GlobalLock(med.hGlobal) as *const u8;
                if !ptr.is_null() {
                    let slice = std::slice::from_raw_parts(ptr, sz);
                    if let Some((parent_off, child_offs, _)) = validate_cida_pidl_offsets(slice) {
                        let parent_pidl = ptr.add(parent_off) as *const c_void;
                        for coff in child_offs.into_iter().take(PROBE_SAMPLE_LIMIT) {
                            let child_pidl = ptr.add(coff) as *const c_void;
                            let abs_pidl = ILCombine(parent_pidl, child_pidl);
                            if abs_pidl.is_null() {
                                continue;
                            }
                            let mut psz: *mut u16 = null_mut();
                            let hr = SHGetNameFromIDList(
                                abs_pidl,
                                SIGDN_DESKTOPABSOLUTEPARSING,
                                &mut psz,
                            );
                            ILFree(abs_pidl);
                            if hr >= 0 && !psz.is_null() {
                                let mut len = 0usize;
                                while len < MAX_SINGLE_PATH_WCHARS && *psz.add(len) != 0 {
                                    len += 1;
                                }
                                let complete = *psz.add(len) == 0;
                                if complete {
                                    let os = OsString::from_wide(std::slice::from_raw_parts(
                                        psz, len,
                                    ));
                                    let s = os.to_string_lossy();
                                    if crate::model::SystemIconKind::from_clsid_or_key(&s).is_some()
                                        || crate::model::SystemIconKind::from_fs_path(Path::new(
                                            &os,
                                        ))
                                        .is_some()
                                    {
                                        found_sys = true;
                                    } else if Path::new(&os).is_absolute() {
                                        found_files = true;
                                    }
                                }
                                CoTaskMemFree(psz as *mut c_void);
                            }
                            if found_files && found_sys {
                                break;
                            }
                        }
                    }
                    let _ = GlobalUnlock(med.hGlobal);
                }
            }
        }
        ReleaseStgMedium(&mut med);
    }
    (found_files, found_sys)
}

/// 从 OLE `IDataObject` 中安全提取所有拖入项（同时支持 `Shell IDList Array` 五大桌面系统虚拟图标与 `CF_HDROP` 文件列表）
unsafe fn extract_ole_drop_items(data_obj: *mut c_void) -> (Vec<ExternalDropItem>, bool) {
    const DVASPECT_CONTENT: u32 = 1;
    const TYMED_HGLOBAL: u32 = 1;
    const SIGDN_DESKTOPABSOLUTEPARSING: u32 = 0x8002_8000;
    const MAX_CIDA_BYTES: usize = 2 * 1024 * 1024;

    if data_obj.is_null() {
        return (Vec::new(), false);
    }
    let dobj = data_obj as *mut IDataObjectObj;
    let mut items: Vec<ExternalDropItem> = Vec::new();
    let mut seen_sys = std::collections::HashSet::new();
    let mut seen_paths = std::collections::HashSet::new();
    let mut truncated = false;

    // 1. 优先解析 `Shell IDList Array`（Windows 桌面系统图标如「此电脑/用户文件/回收站/控制面板/网络」及所有桌面快捷方式均具备此格式）
    let cf_ida = cf_shell_idlist();
    if cf_ida != 0 {
        let fmt = FORMATETC {
            cfFormat: cf_ida,
            ptd: null_mut(),
            dwAspect: DVASPECT_CONTENT,
            lindex: -1,
            tymed: TYMED_HGLOBAL,
        };
        let mut med = STGMEDIUM {
            tymed: 0,
            hGlobal: 0,
            pUnkForRelease: null_mut(),
        };
        if ((*(*dobj).lpVtbl).GetData)(data_obj, &fmt, &mut med) >= 0 {
            if med.tymed == TYMED_HGLOBAL && med.hGlobal != 0 {
                let sz = GlobalSize(med.hGlobal);
                if (8..=MAX_CIDA_BYTES).contains(&sz) {
                    let ptr = GlobalLock(med.hGlobal) as *const u8;
                    if !ptr.is_null() {
                        let slice = std::slice::from_raw_parts(ptr, sz);
                        if let Some((parent_off, child_offs, cida_trunc)) =
                            validate_cida_pidl_offsets(slice)
                        {
                            truncated |= cida_trunc;
                            let parent_pidl = ptr.add(parent_off) as *const c_void;
                            for coff in child_offs {
                                let child_pidl = ptr.add(coff) as *const c_void;
                                let abs_pidl = ILCombine(parent_pidl, child_pidl);
                                if abs_pidl.is_null() {
                                    continue;
                                }
                                let mut psz: *mut u16 = null_mut();
                                let hr = SHGetNameFromIDList(
                                    abs_pidl,
                                    SIGDN_DESKTOPABSOLUTEPARSING,
                                    &mut psz,
                                );
                                ILFree(abs_pidl);
                                if hr >= 0 && !psz.is_null() {
                                    let mut len = 0usize;
                                    while len < MAX_SINGLE_PATH_WCHARS && *psz.add(len) != 0 {
                                        len += 1;
                                    }
                                    // 严格校验遇到 NUL 终止符：超长路径整项拒绝并标记 truncated，绝不截断伪造前缀路径
                                    if *psz.add(len) != 0 {
                                        CoTaskMemFree(psz as *mut c_void);
                                        truncated = true;
                                        continue;
                                    }
                                    let os = OsString::from_wide(std::slice::from_raw_parts(
                                        psz, len,
                                    ));
                                    CoTaskMemFree(psz as *mut c_void);
                                    if items.len() >= MAX_HDROP_FILES {
                                        truncated = true;
                                        break;
                                    }
                                    let s = os.to_string_lossy();
                                    if let Some(sys_kind) =
                                        crate::model::SystemIconKind::from_clsid_or_key(&s)
                                    {
                                        if seen_sys.insert(sys_kind) {
                                            items.push(ExternalDropItem::SystemIcon(sys_kind));
                                        }
                                    } else {
                                        let p = PathBuf::from(&os);
                                        if let Some(sys_kind) =
                                            crate::model::SystemIconKind::from_fs_path(&p)
                                        {
                                            if seen_sys.insert(sys_kind) {
                                                items.push(ExternalDropItem::SystemIcon(sys_kind));
                                            }
                                        } else if p.is_absolute()
                                            && std::fs::symlink_metadata(&p).is_ok()
                                        {
                                            let key = crate::classifier::make_stable_key_id(
                                                p.as_os_str(),
                                            );
                                            if seen_paths.insert(key) {
                                                items.push(ExternalDropItem::FilePath(p));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let _ = GlobalUnlock(med.hGlobal);
                    }
                } else if sz > MAX_CIDA_BYTES {
                    truncated = true;
                }
            }
            ReleaseStgMedium(&mut med);
        }
    }

    // 2. 补充解析 `CF_HDROP`（兼容仅提供 CF_HDROP 的第三方文件管理器或工具，按规范化键去重）
    let fmt_hdrop = FORMATETC {
        cfFormat: CF_HDROP as u16,
        ptd: null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL,
    };
    let mut med_hdrop = STGMEDIUM {
        tymed: 0,
        hGlobal: 0,
        pUnkForRelease: null_mut(),
    };
    if ((*(*dobj).lpVtbl).GetData)(data_obj, &fmt_hdrop, &mut med_hdrop) >= 0 {
        if med_hdrop.tymed == TYMED_HGLOBAL && med_hdrop.hGlobal != 0 {
            let (paths, hdrop_trunc) = extract_bounded_hdrop_paths_checked(med_hdrop.hGlobal);
            truncated |= hdrop_trunc;
            for p in paths {
                if items.len() >= MAX_HDROP_FILES {
                    truncated = true;
                    break;
                }
                if let Some(sys_kind) = crate::model::SystemIconKind::from_fs_path(&p) {
                    if seen_sys.insert(sys_kind) {
                        items.push(ExternalDropItem::SystemIcon(sys_kind));
                    }
                } else if p.is_absolute() && std::fs::symlink_metadata(&p).is_ok() {
                    let key = crate::classifier::make_stable_key_id(p.as_os_str());
                    if seen_paths.insert(key) {
                        items.push(ExternalDropItem::FilePath(p));
                    }
                }
            }
        }
        ReleaseStgMedium(&mut med_hdrop);
    }

    (items, truncated)
}

unsafe extern "system" fn fence_dt_query_interface(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    const E_NOINTERFACE: HRESULT = -2147467262i32; // 0x80004002
    const E_POINTER: HRESULT = -2147467261i32; // 0x80004003
    if ppv.is_null() {
        return E_POINTER;
    }
    *ppv = null_mut();
    if riid.is_null() {
        return E_NOINTERFACE;
    }
    let id = &*riid;
    if guid_eq(id, &IID_IUNKNOWN_GUID) || guid_eq(id, &IID_IDROPTARGET_GUID) {
        fence_dt_add_ref(this);
        *ppv = this;
        0
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "system" fn fence_dt_add_ref(this: *mut c_void) -> u32 {
    let obj = &*(this as *const FenceDropTarget);
    obj.ref_count
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn fence_dt_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const FenceDropTarget);
    let prev = obj
        .ref_count
        .fetch_sub(1, std::sync::atomic::Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        drop(Box::from_raw(this as *mut FenceDropTarget));
        0
    } else {
        prev.saturating_sub(1)
    }
}

unsafe extern "system" fn fence_dt_drag_enter(
    this: *mut c_void,
    data_obj: *mut c_void,
    key_state: u32,
    pt: POINTL,
    pdw_effect: *mut u32,
) -> HRESULT {
    let obj = &*(this as *const FenceDropTarget);
    let (has_files, has_sys) = probe_ole_data_capabilities(data_obj);
    obj.cached_has_files.set(has_files);
    obj.cached_has_sys.set(has_sys);
    if !pdw_effect.is_null() {
        let allowed = *pdw_effect;
        let eff = if has_files || has_sys {
            (obj.callbacks.on_drag_over)(
                obj.hwnd,
                POINT { x: pt.x, y: pt.y },
                key_state,
                allowed,
                has_files,
                has_sys,
            )
        } else {
            DROPEFFECT_NONE
        };
        *pdw_effect = eff;
    }
    0
}

unsafe extern "system" fn fence_dt_drag_over(
    this: *mut c_void,
    key_state: u32,
    pt: POINTL,
    pdw_effect: *mut u32,
) -> HRESULT {
    let obj = &*(this as *const FenceDropTarget);
    if !pdw_effect.is_null() {
        let allowed = *pdw_effect;
        let has_files = obj.cached_has_files.get();
        let has_sys = obj.cached_has_sys.get();
        let eff = if has_files || has_sys {
            (obj.callbacks.on_drag_over)(
                obj.hwnd,
                POINT { x: pt.x, y: pt.y },
                key_state,
                allowed,
                has_files,
                has_sys,
            )
        } else {
            DROPEFFECT_NONE
        };
        *pdw_effect = eff;
    }
    0
}

unsafe extern "system" fn fence_dt_drag_leave(this: *mut c_void) -> HRESULT {
    let obj = &*(this as *const FenceDropTarget);
    obj.cached_has_files.set(false);
    obj.cached_has_sys.set(false);
    (obj.callbacks.on_drag_leave)(obj.hwnd);
    0
}

unsafe extern "system" fn fence_dt_drop(
    this: *mut c_void,
    data_obj: *mut c_void,
    key_state: u32,
    pt: POINTL,
    pdw_effect: *mut u32,
) -> HRESULT {
    const MK_CONTROL: u32 = 0x0008;
    let obj = &*(this as *const FenceDropTarget);
    obj.cached_has_files.set(false);
    obj.cached_has_sys.set(false);
    (obj.callbacks.on_drag_leave)(obj.hwnd);

    let (items, truncated) = extract_ole_drop_items(data_obj);
    let has_files = items
        .iter()
        .any(|it| matches!(it, ExternalDropItem::FilePath(_)));
    let has_sys = items
        .iter()
        .any(|it| matches!(it, ExternalDropItem::SystemIcon(_)));

    let allowed = if pdw_effect.is_null() {
        DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK
    } else {
        *pdw_effect
    };

    if items.is_empty() && !truncated {
        if !pdw_effect.is_null() {
            *pdw_effect = DROPEFFECT_NONE;
        }
        return 0;
    }

    let accepted_eff = (obj.callbacks.on_drag_over)(
        obj.hwnd,
        POINT { x: pt.x, y: pt.y },
        key_state,
        allowed,
        has_files,
        has_sys,
    );
    (obj.callbacks.on_drag_leave)(obj.hwnd);
    if accepted_eff == DROPEFFECT_NONE && !truncated {
        if !pdw_effect.is_null() {
            *pdw_effect = DROPEFFECT_NONE;
        }
        return 0;
    }

    let mut client_pt = POINT { x: pt.x, y: pt.y };
    let _ = ScreenToClient(obj.hwnd, &mut client_pt);

    let payload = ExternalDropPayload {
        items,
        client_pt,
        screen_pt: POINT { x: pt.x, y: pt.y },
        truncated,
        force_copy: (key_state & MK_CONTROL) != 0,
    };
    let queued_ok = (obj.callbacks.on_drop)(obj.hwnd, payload);

    if !pdw_effect.is_null() {
        // 若入队/投递失败直接返回 DROPEFFECT_NONE；成功时仅返回 COPY/LINK 绝不返回 MOVE 防止源端误删原件
        let safe_report = if !queued_ok {
            DROPEFFECT_NONE
        } else if (allowed & DROPEFFECT_COPY) != 0 {
            DROPEFFECT_COPY
        } else if (allowed & DROPEFFECT_LINK) != 0 {
            DROPEFFECT_LINK
        } else {
            DROPEFFECT_NONE
        };
        *pdw_effect = safe_report;
    }
    0
}

static FENCE_DROP_TARGET_VTBL: IDropTargetVtbl = IDropTargetVtbl {
    QueryInterface: fence_dt_query_interface,
    AddRef: fence_dt_add_ref,
    Release: fence_dt_release,
    DragEnter: fence_dt_drag_enter,
    DragOver: fence_dt_drag_over,
    DragLeave: fence_dt_drag_leave,
    Drop: fence_dt_drop,
};

/// 为栅栏窗口注册原生 OLE `IDropTarget`（支持从桌面/资源管理器拖入普通文件及五大系统虚拟图标，并提供实时插槽高亮）
pub fn register_fence_ole_drop_target(hwnd: HWND, callbacks: FenceOleDropCallbacks) -> bool {
    if hwnd == 0 {
        return false;
    }
    unsafe {
        // 避免与旧版 WM_DROPFILES 双重接管冲突
        DragAcceptFiles(hwnd, 0);
        let target = Box::new(FenceDropTarget {
            lp_vtbl: &FENCE_DROP_TARGET_VTBL,
            ref_count: std::sync::atomic::AtomicU32::new(1),
            hwnd,
            callbacks,
            cached_has_files: std::cell::Cell::new(false),
            cached_has_sys: std::cell::Cell::new(false),
        });
        let raw = Box::into_raw(target) as *mut c_void;
        let hr = RegisterDragDrop(hwnd, raw);
        // 无论成功或失败均释放我方初始引用（成功时 OLE 窗口属性已持有 +1 引用，销毁时由 RevokeDragDrop 释放）
        fence_dt_release(raw);
        hr >= 0
    }
}

pub fn revoke_fence_ole_drop_target(hwnd: HWND) {
    if hwnd != 0 {
        unsafe {
            let _ = RevokeDragDrop(hwnd);
        }
    }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn os_to_wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub fn from_wide_nul(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..end]).to_string_lossy().into_owned()
}

pub fn get_x_lparam(lp: isize) -> i32 {
    (lp as i16) as i32
}

pub fn get_y_lparam(lp: isize) -> i32 {
    ((lp >> 16) as i16) as i32
}

pub fn get_wheel_delta(wp: usize) -> i16 {
    ((wp >> 16) & 0xFFFF) as i16
}

pub fn current_working_set_mb() -> f64 {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
            (pmc.WorkingSetSize as f64) / (1024.0 * 1024.0)
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub device: String,
    /// 稳定物理显示器硬件标识（免疫 Windows 热插拔后 `\\.\DISPLAY<N>` 重新编号漂移）
    pub stable_id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_w: i32,
    pub work_h: i32,
    pub dpi: u32,
    pub is_primary: bool,
}

impl MonitorInfo {
    pub fn scale(&self) -> f32 {
        (self.dpi.max(96) as f32) / 96.0
    }

    pub fn stable_key(&self) -> &str {
        if !self.stable_id.is_empty() {
            &self.stable_id
        } else {
            &self.device
        }
    }

    pub fn contains_point(&self, px: i32, py: i32) -> bool {
        let px = px as i64;
        let py = py as i64;
        let x0 = self.x as i64;
        let y0 = self.y as i64;
        px >= x0 && px < x0 + (self.w as i64) && py >= y0 && py < y0 + (self.h as i64)
    }

    pub fn work_contains_point(&self, px: i32, py: i32) -> bool {
        let px = px as i64;
        let py = py as i64;
        let x0 = self.work_x as i64;
        let y0 = self.work_y as i64;
        px >= x0
            && px < x0 + (self.work_w as i64)
            && py >= y0
            && py < y0 + (self.work_h as i64)
    }
}

pub fn sanitize_monitor_stable_id(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("\\\\?\\display#") {
        s = rest.to_string();
    }
    if let Some(idx) = s.find("#{") {
        s.truncate(idx);
    }
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c == '|' || c == ';' || c.is_whitespace() || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    cleaned.trim_matches('_').to_string()
}

unsafe fn query_monitor_stable_id(gdi_device: &str) -> String {
    let wdev = to_wide(gdi_device);
    let mut fallback = String::new();
    // 优先遍历两轮中的 DISPLAY_DEVICE_ACTIVE 活跃监视器，避免首轮命中历史非活动设备就提前返回
    for &flags in &[EDD_GET_DEVICE_INTERFACE_NAME, 0u32] {
        for idx in 0..16u32 {
            let mut dd: DISPLAY_DEVICEW = std::mem::zeroed();
            dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(wdev.as_ptr(), idx, &mut dd, flags) == 0 {
                break;
            }
            let raw_id = from_wide_nul(&dd.DeviceID);
            let norm = sanitize_monitor_stable_id(&raw_id);
            if norm.is_empty() {
                continue;
            }
            if (dd.StateFlags & DISPLAY_DEVICE_ACTIVE) != 0 {
                return norm;
            }
            if fallback.is_empty() {
                fallback = norm;
            }
        }
    }
    if !fallback.is_empty() {
        return fallback;
    }
    sanitize_monitor_stable_id(gdi_device)
}

/// 生成当前显示器集合的两级拓扑指纹及人类可读标签：
/// - `exact_key`：含主副屏角色、稳定物理硬件 ID、坐标原点、物理分辨率、DPI（接回副屏与切换主屏 100% 精准识别）
/// - `geometry_key`：不含硬件接口路径的几何指纹（换显卡接口重插同套屏幕时自动兜底命中恢复）
/// - `label`：简明可读描述，如 `"3屏 (3840x2160 + 3840x2160 + 3840x2160)"`
pub fn compute_display_topology_keys(monitors: &[MonitorInfo]) -> (String, String, String) {
    let mut sorted: Vec<&MonitorInfo> = monitors.iter().collect();
    sorted.sort_by(|a, b| {
        (!a.is_primary)
            .cmp(&(!b.is_primary))
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.w.cmp(&b.w))
            .then_with(|| a.h.cmp(&b.h))
            .then_with(|| a.stable_key().cmp(b.stable_key()))
    });

    let mut exact_parts = Vec::with_capacity(sorted.len() + 1);
    let mut geom_parts = Vec::with_capacity(sorted.len() + 1);
    let mut label_parts = Vec::with_capacity(sorted.len());
    exact_parts.push(sorted.len().to_string());
    geom_parts.push(sorted.len().to_string());

    for m in &sorted {
        let role = if m.is_primary { "P" } else { "S" };
        let sid = sanitize_monitor_stable_id(m.stable_key());
        exact_parts.push(format!(
            "{}:{}@{},{}:{}x{}@{}",
            role,
            sid,
            m.x,
            m.y,
            m.w,
            m.h,
            m.dpi.max(96)
        ));
        geom_parts.push(format!(
            "{}@{},{}:{}x{}@{}",
            role,
            m.x,
            m.y,
            m.w,
            m.h,
            m.dpi.max(96)
        ));
        label_parts.push(format!("{}x{}", m.w, m.h));
    }

    let exact_key = exact_parts.join("|");
    let geom_key = geom_parts.join("|");
    let label = format!("{}屏 ({})", sorted.len(), label_parts.join(" + "));
    (exact_key, geom_key, label)
}

/// 零开销读取虚拟桌面度量签名 `(屏数, 虚拟原点X, 虚拟原点Y, 虚拟总宽, 虚拟总高)`，用于兜底捕获偶发漏发的显示拓扑变更
pub fn current_virtual_desktop_metrics_sig() -> (i32, i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_CMONITORS),
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

unsafe extern "system" fn enum_monitors_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    data: isize,
) -> BOOL {
    let list = &mut *(data as *mut Vec<MonitorInfo>);
    let mut mi: MONITORINFOEXW = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let _ = GetDpiForMonitor(hmon, 0, &mut dpi_x, &mut dpi_y);
        let device = from_wide_nul(&mi.szDevice);
        let stable_id = query_monitor_stable_id(&device);
        list.push(MonitorInfo {
            device,
            stable_id,
            x: mi.rcMonitor.left,
            y: mi.rcMonitor.top,
            w: mi.rcMonitor.width(),
            h: mi.rcMonitor.height(),
            work_x: mi.rcWork.left,
            work_y: mi.rcWork.top,
            work_w: mi.rcWork.width(),
            work_h: mi.rcWork.height(),
            dpi: dpi_x.max(96),
            is_primary: (mi.dwFlags & 1) != 0,
        });
    }
    1
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(0, null(), enum_monitors_proc, (&mut list as *mut _) as isize);
    }
    list.sort_by_key(|m: &MonitorInfo| (!m.is_primary, m.x, m.y));
    if list.is_empty() {
        list.push(MonitorInfo {
            device: "\\\\.\\DISPLAY1".to_string(),
            stable_id: "display1".to_string(),
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
            work_x: 0,
            work_y: 0,
            work_w: 1920,
            work_h: 1032,
            dpi: 96,
            is_primary: true,
        });
    }
    list
}

pub fn get_known_desktop_dirs() -> (PathBuf, Option<PathBuf>) {
    const FOLDERID_DESKTOP: GUID = GUID {
        Data1: 0xB4BFCC3A,
        Data2: 0xDB2C,
        Data3: 0x424C,
        Data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
    };
    const FOLDERID_PUBLIC_DESKTOP: GUID = GUID {
        Data1: 0xC4AA340D,
        Data2: 0xF20F,
        Data3: 0x4863,
        Data4: [0xAF, 0xEF, 0xF8, 0x7E, 0xF2, 0xE6, 0xBA, 0x25],
    };

    let query = |guid: &GUID| -> Option<PathBuf> {
        unsafe {
            let mut raw: *mut u16 = null_mut();
            if SHGetKnownFolderPath(guid, 0, 0, &mut raw) >= 0 && !raw.is_null() {
                let mut len = 0usize;
                while *raw.add(len) != 0 {
                    len += 1;
                }
                let s = OsString::from_wide(std::slice::from_raw_parts(raw, len));
                CoTaskMemFree(raw as *mut c_void);
                let p = PathBuf::from(s);
                if p.is_dir() {
                    return Some(p);
                }
            }
            None
        }
    };

    let user_desk = query(&FOLDERID_DESKTOP).unwrap_or_else(|| {
        std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Desktop"))
            .unwrap_or_else(|| PathBuf::from("."))
    });
    let pub_desk = query(&FOLDERID_PUBLIC_DESKTOP);
    (user_desk, pub_desk)
}

/// 严格校验并返回真实可写的系统用户桌面目录（拒绝任何相对路径或不存在目录回退，防止写操作污染当前工作目录）
pub fn get_verified_user_desktop_dir() -> Result<PathBuf, String> {
    const FOLDERID_DESKTOP: GUID = GUID {
        Data1: 0xB4BFCC3A,
        Data2: 0xDB2C,
        Data3: 0x424C,
        Data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
    };
    unsafe {
        let mut raw: *mut u16 = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_DESKTOP, 0, 0, &mut raw) >= 0 && !raw.is_null() {
            let mut len = 0usize;
            while *raw.add(len) != 0 {
                len += 1;
            }
            let s = OsString::from_wide(std::slice::from_raw_parts(raw, len));
            CoTaskMemFree(raw as *mut c_void);
            let p = PathBuf::from(s);
            if p.is_absolute() && p.is_dir() {
                return Ok(p);
            }
        }
    }
    if let Some(up) = std::env::var_os("USERPROFILE") {
        let p = PathBuf::from(up).join("Desktop");
        if p.is_absolute() && p.is_dir() {
            return Ok(p);
        }
    }
    Err("无法定位有效的系统用户桌面目录，已终止文件写入保护原件".to_string())
}

pub fn show_warning_box(owner: HWND, title: &str, msg: &str) {
    unsafe {
        let wt = to_wide(title);
        let wm = to_wide(msg);
        let _ = MessageBoxW(owner, wm.as_ptr(), wt.as_ptr(), MB_OK | MB_ICONWARNING);
    }
}

/// 读取文件或目录的底层唯一身份标识 `(dwVolumeSerialNumber, file_index_64)`；`follow_reparse = false` 时直接定位重解析点自身
pub fn get_file_identity(path: &Path, follow_reparse: bool) -> Option<(u32, u64)> {
    const FILE_SHARE_ALL: u32 = 0x0001 | 0x0002 | 0x0004;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const INVALID_HANDLE_VALUE: HANDLE = -1;

    let flags = if follow_reparse {
        FILE_FLAG_BACKUP_SEMANTICS
    } else {
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT
    };
    unsafe {
        let w = os_to_wide(path.as_os_str());
        let h = CreateFileW(w.as_ptr(), 0, FILE_SHARE_ALL, null(), OPEN_EXISTING, flags, 0);
        if h == 0 || h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let ok = GetFileInformationByHandle(h, &mut info) != 0;
        let _ = CloseHandle(h);
        if ok {
            let idx = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
            Some((info.dwVolumeSerialNumber, idx))
        } else {
            None
        }
    }
}

/// 检测目标路径本身是否为符号链接或目录联接（重解析点），不跟随目标
pub fn is_reparse_point(path: &Path) -> Result<bool, String> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| format!("无法读取目标元数据 ({}): {}", path.display(), e))?;
    Ok((meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || meta.file_type().is_symlink())
}

/// 拥有所有权的 Win32 内核对象句柄 RAII 守卫（自动 `CloseHandle`，显式 `into_raw` 才转移所有权）
pub struct OwnedHandle(HANDLE);

impl OwnedHandle {
    pub fn new(h: HANDLE) -> Option<Self> {
        if h == 0 || h == -1 {
            None
        } else {
            Some(Self(h))
        }
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }

    pub fn into_raw(mut self) -> HANDLE {
        let h = self.0;
        self.0 = 0;
        h
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.0 != 0 && self.0 != -1 {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub const CONTAINER_OPS_MUTEX_NAME: &str = "Local\\AntigravityPrismFenceContainerOpsMutex";

/// 跨进程容器仓与配置写锁：串行化主实例与崩溃恢复守卫对物理容器、桌面图标显隐和 `config.json` 的枚举与迁移
pub struct ContainerOpsLockGuard(HANDLE);

impl ContainerOpsLockGuard {
    pub fn acquire(timeout_ms: u32) -> Result<Self, String> {
        const WAIT_OBJECT_0: u32 = 0;
        const WAIT_ABANDONED: u32 = 0x0000_0080;
        unsafe {
            let wname = to_wide(CONTAINER_OPS_MUTEX_NAME);
            let hm = CreateMutexW(null(), 0, wname.as_ptr());
            if hm == 0 {
                return Err(format!("创建容器仓跨进程互斥锁失败 (err={})", GetLastError()));
            }
            let rc = WaitForSingleObject(hm, timeout_ms);
            if rc == WAIT_OBJECT_0 || rc == WAIT_ABANDONED {
                Ok(Self(hm))
            } else {
                let _ = CloseHandle(hm);
                Err("等待容器仓跨进程操作锁超时".to_string())
            }
        }
    }
}

impl Drop for ContainerOpsLockGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = ReleaseMutex(self.0);
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// 在 UTF-16 码元切片层无损剥离 `GetFinalPathNameByHandleW` 返回的 `\\?\UNC\` 或 `\\?\` 前缀
fn strip_extended_prefix_lossless(slice: &[u16]) -> OsString {
    const BS: u16 = b'\\' as u16;
    const QM: u16 = b'?' as u16;
    if slice.len() >= 8
        && slice[0] == BS
        && slice[1] == BS
        && slice[2] == QM
        && slice[3] == BS
        && (slice[4] == b'U' as u16 || slice[4] == b'u' as u16)
        && (slice[5] == b'N' as u16 || slice[5] == b'n' as u16)
        && (slice[6] == b'C' as u16 || slice[6] == b'c' as u16)
        && slice[7] == BS
    {
        let mut unc = Vec::with_capacity(2 + (slice.len() - 8));
        unc.push(BS);
        unc.push(BS);
        unc.extend_from_slice(&slice[8..]);
        OsString::from_wide(&unc)
    } else if slice.len() >= 4
        && slice[0] == BS
        && slice[1] == BS
        && slice[2] == QM
        && slice[3] == BS
    {
        OsString::from_wide(&slice[4..])
    } else {
        OsString::from_wide(slice)
    }
}

/// 持有不带 `FILE_SHARE_DELETE` 的可信目录及其祖先链句柄守卫：
/// 存活期间内核级禁止目标目录与已锁定祖先目录被重命名、删除或替换为目录联接 (Junction)，同时允许内部子项正常增删改
pub struct PinnedDirGuard {
    handles: Vec<HANDLE>,
    dir_id: (u32, u64),
    final_path: PathBuf,
}

impl PinnedDirGuard {
    pub fn open_no_reparse(dir: &Path) -> Result<Self, String> {
        Self::open_internal(dir, true)
    }

    /// 严格模式打开：目标叶子目录本身严禁在 `ERROR_SHARING_VIOLATION` 时降级开放 `FILE_SHARE_DELETE`
    pub fn open_strict_no_reparse(dir: &Path) -> Result<Self, String> {
        Self::open_internal(dir, false)
    }

    fn open_internal(dir: &Path, allow_leaf_share_fallback: bool) -> Result<Self, String> {
        const FILE_SHARE_READ_WRITE: u32 = 0x0001 | 0x0002; // 故意省略 FILE_SHARE_DELETE (0x0004)
        const OPEN_EXISTING: u32 = 3;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        const INVALID_HANDLE_VALUE: HANDLE = -1;

        let close_all = |list: &mut Vec<HANDLE>| unsafe {
            for h in list.drain(..).rev() {
                if h != 0 && h != INVALID_HANDLE_VALUE {
                    let _ = CloseHandle(h);
                }
            }
        };

        // 收集从盘符根之后的第一级目录直到目标目录本身的全部祖先路径（自顶向下逐级锁定）
        let mut chain_paths: Vec<PathBuf> = dir
            .ancestors()
            .filter(|p| p.parent().is_some())
            .map(|p| p.to_path_buf())
            .collect();
        chain_paths.reverse();
        if chain_paths.is_empty() {
            chain_paths.push(dir.to_path_buf());
        }

        let mut handles: Vec<HANDLE> = Vec::with_capacity(chain_paths.len());
        let mut leaf_id = (0u32, 0u64);
        let mut leaf_final = PathBuf::new();

        unsafe {
            let last_idx = chain_paths.len() - 1;
            for (idx, cur_p) in chain_paths.iter().enumerate() {
                const FILE_LIST_DIRECTORY: u32 = 0x0001;
                const FILE_TRAVERSE: u32 = 0x0020;
                const FILE_SHARE_ALL: u32 = 0x0001 | 0x0002 | 0x0004;
                const ERROR_SHARING_VIOLATION: u32 = 32;
                let is_leaf = idx == last_idx;
                let w = os_to_wide(cur_p.as_os_str());
                let mut h = CreateFileW(
                    w.as_ptr(),
                    FILE_LIST_DIRECTORY,
                    FILE_SHARE_READ_WRITE,
                    null(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                    0,
                );
                if (h == 0 || h == INVALID_HANDLE_VALUE)
                    && GetLastError() == ERROR_SHARING_VIOLATION
                    && (!is_leaf || allow_leaf_share_fallback)
                {
                    h = CreateFileW(
                        w.as_ptr(),
                        FILE_LIST_DIRECTORY,
                        FILE_SHARE_ALL,
                        null(),
                        OPEN_EXISTING,
                        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                        0,
                    );
                }
                if (h == 0 || h == INVALID_HANDLE_VALUE) && !is_leaf {
                    h = CreateFileW(
                        w.as_ptr(),
                        FILE_TRAVERSE,
                        FILE_SHARE_READ_WRITE,
                        null(),
                        OPEN_EXISTING,
                        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                        0,
                    );
                    if (h == 0 || h == INVALID_HANDLE_VALUE)
                        && GetLastError() == ERROR_SHARING_VIOLATION
                    {
                        h = CreateFileW(
                            w.as_ptr(),
                            FILE_TRAVERSE,
                            FILE_SHARE_ALL,
                            null(),
                            OPEN_EXISTING,
                            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                            0,
                        );
                    }
                }
                if h == 0 || h == INVALID_HANDLE_VALUE {
                    close_all(&mut handles);
                    return Err(format!(
                        "无法安全锁定目录或祖先路径句柄（可能正被删除/占用或无权限）: {}",
                        cur_p.display()
                    ));
                }
                let mut info = BY_HANDLE_FILE_INFORMATION::default();
                if GetFileInformationByHandle(h, &mut info) == 0 {
                    let _ = CloseHandle(h);
                    close_all(&mut handles);
                    return Err(format!(
                        "无法读取目录或祖先句柄元数据: {}",
                        cur_p.display()
                    ));
                }
                if (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0
                    || (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0
                {
                    let _ = CloseHandle(h);
                    close_all(&mut handles);
                    return Err(format!(
                        "安全拦截：路径链中包含符号链接/目录联接或非目录对象: {}",
                        cur_p.display()
                    ));
                }
                handles.push(h);

                if is_leaf {
                    let mut buf = vec![0u16; 4096];
                    let len =
                        GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, 0) as usize;
                    if len == 0 || len >= buf.len() {
                        close_all(&mut handles);
                        return Err("无法解析目录句柄的内核最终路径".to_string());
                    }
                    leaf_final = PathBuf::from(strip_extended_prefix_lossless(&buf[..len]));
                    let fidx = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
                    leaf_id = (info.dwVolumeSerialNumber, fidx);
                }
            }
        }

        Ok(Self {
            handles,
            dir_id: leaf_id,
            final_path: leaf_final,
        })
    }

    pub fn dir_id(&self) -> (u32, u64) {
        self.dir_id
    }

    pub fn final_path(&self) -> &Path {
        &self.final_path
    }
}

impl Drop for PinnedDirGuard {
    fn drop(&mut self) {
        unsafe {
            for h in self.handles.drain(..).rev() {
                if h != 0 {
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

/// 严格校验 Windows 单叶文件名（同时约束 Unicode 标量与 UTF-16 码元 `<=240`，禁止空名、`.`/`..`、尾空格/尾点、控制字符、非法分隔符及 DOS 保留设备名）
pub fn validate_windows_leaf_name(name: &str) -> Result<(), String> {
    let char_cnt = name.chars().count();
    let utf16_cnt = name.encode_utf16().count();
    if char_cnt == 0 || char_cnt > 240 || utf16_cnt > 240 {
        return Err("文件或文件夹名称不能为空且 UTF-16 长度不能超过 240".to_string());
    }
    if name == "." || name == ".." {
        return Err("不能使用 '.' 或 '..' 作为名称".to_string());
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err("Windows 文件名不能以空格或句点结尾".to_string());
    }
    if name.chars().any(|c| {
        (c as u32) < 0x20 || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err("名称包含 Windows 非法字符或控制字符".to_string());
    }
    let stem = name.split('.').next().unwrap_or(name).trim();
    let folded_upper: String = stem
        .chars()
        .map(|c| match c {
            '\u{00B9}' => '1',
            '\u{00B2}' => '2',
            '\u{00B3}' => '3',
            _ => c.to_ascii_uppercase(),
        })
        .collect();
    let is_dos_reserved = matches!(folded_upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((folded_upper.starts_with("COM") || folded_upper.starts_with("LPT"))
            && folded_upper.len() == 4
            && matches!(folded_upper.as_bytes()[3], b'1'..=b'9'));
    if is_dos_reserved {
        return Err(format!("'{}' 是 Windows 系统保留设备名称，请更换名称", name));
    }
    Ok(())
}

pub fn get_app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("PrismFence");
    let _ = std::fs::create_dir_all(dir.join("snapshots"));
    dir
}

/// 所有普通分类栅栏的真实物理容器根目录：`%APPDATA%\PrismFence\Containers`
pub fn get_containers_root_dir() -> PathBuf {
    let dir = get_app_data_dir().join("Containers");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 纯计算指定普通栅栏容器目录路径（不自动创建目录，用于只读检查或清理校验）
pub fn container_dir_path_raw(fence_id: u32) -> PathBuf {
    get_app_data_dir()
        .join("Containers")
        .join(format!("fence_{}", fence_id))
}

/// 指定普通栅栏 ID 对应的独立物理容器目录：`%APPDATA%\PrismFence\Containers\fence_<id>`（不存在时自动创建）
pub fn get_fence_container_dir(fence_id: u32) -> PathBuf {
    let dir = get_containers_root_dir().join(format!("fence_{}", fence_id));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 枚举当前磁盘上已存在的全部栅栏容器候选 ID `(fence_id, raw_dir_path)`（包含异常状态以便完整库存枚举显式拦截报错）
pub fn list_existing_container_dirs() -> Vec<(u32, PathBuf)> {
    let root = get_containers_root_dir();
    let Ok(rd) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().into_owned();
        if let Some(num_str) = name.strip_prefix("fence_") {
            if let Ok(fid) = num_str.parse::<u32>() {
                out.push((fid, p));
            }
        }
    }
    out.sort_by_key(|x| x.0);
    out
}

/// 严格枚举指定容器目录的**完整物理库存**（包含隐藏文件、系统属性文件及任何同名 `desktop.ini`）：
/// - 若容器目录不存在，返回 `Ok(None)`；
/// - 若路径链含重解析点、拒绝访问或遍历任一条目报错，直接返回 `Err` 阻止盲目删目录或吞文件！
pub fn enumerate_existing_container_inventory(
    fence_id: u32,
) -> Result<Option<(PinnedDirGuard, Vec<PathBuf>)>, String> {
    let raw_dir = container_dir_path_raw(fence_id);
    match std::fs::symlink_metadata(&raw_dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "无法读取容器目录元数据 ({}): {}",
                raw_dir.display(),
                e
            ))
        }
        Ok(_) => {}
    }
    let pin = PinnedDirGuard::open_strict_no_reparse(&raw_dir)?;
    let rd = std::fs::read_dir(pin.final_path()).map_err(|e| {
        format!(
            "无法枚举栅栏容器库存 ({}): {}",
            pin.final_path().display(),
            e
        )
    })?;
    let mut items = Vec::new();
    for ent_res in rd {
        let ent = ent_res.map_err(|e| format!("读取容器目录项失败: {}", e))?;
        items.push(pin.final_path().join(ent.file_name()));
    }
    Ok(Some((pin, items)))
}

/// 仅当严格验证整条容器路径非重解析点且物理库存 100% 为空时，移除空容器目录（绝不盲删任何 `desktop.ini`）
pub fn remove_verified_empty_container_dir(fence_id: u32) -> Result<(), String> {
    let Some((pin, items)) = enumerate_existing_container_inventory(fence_id)? else {
        return Ok(());
    };
    if !items.is_empty() {
        return Err(format!(
            "容器 fence_{} 内仍有 {} 个未迁移条目（可能含隐藏文件或正被占用），已拒绝移除",
            fence_id,
            items.len()
        ));
    }
    let verified_path = pin.final_path().to_path_buf();
    drop(pin);
    if is_reparse_point(&verified_path)? {
        return Err("安全拦截：容器目录状态异常（重解析点），已中止删除".to_string());
    }
    std::fs::remove_dir(&verified_path)
        .map_err(|e| format!("移除空容器目录失败 ({}): {}", verified_path.display(), e))
}

/// 向 Windows Explorer Shell 发送非阻塞文件系统变更通知，使原生桌面瞬间刷新增删图标
pub fn notify_shell_fs_change(removed_path: Option<&Path>, created_path: Option<&Path>) {
    const SHCNE_CREATE: i32 = 0x0000_0002;
    const SHCNE_DELETE: i32 = 0x0000_0004;
    const SHCNE_MKDIR: i32 = 0x0000_0008;
    const SHCNE_RMDIR: i32 = 0x0000_0010;
    const SHCNE_UPDATEDIR: i32 = 0x0000_1000;
    const SHCNF_PATHW: u32 = 0x0005;
    const SHCNF_FLUSHNOWAIT: u32 = 0x2000;

    unsafe {
        if let Some(rem) = removed_path {
            let wrem = os_to_wide(rem.as_os_str());
            SHChangeNotify(
                SHCNE_DELETE,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                wrem.as_ptr() as *const c_void,
                null(),
            );
            SHChangeNotify(
                SHCNE_RMDIR,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                wrem.as_ptr() as *const c_void,
                null(),
            );
            if let Some(par) = rem.parent() {
                let wpar = os_to_wide(par.as_os_str());
                SHChangeNotify(
                    SHCNE_UPDATEDIR,
                    SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                    wpar.as_ptr() as *const c_void,
                    null(),
                );
            }
        }
        if let Some(cre) = created_path {
            let is_dir = std::fs::symlink_metadata(cre)
                .map(|m| m.is_dir())
                .unwrap_or(false);
            let wcre = os_to_wide(cre.as_os_str());
            SHChangeNotify(
                if is_dir { SHCNE_MKDIR } else { SHCNE_CREATE },
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                wcre.as_ptr() as *const c_void,
                null(),
            );
            if let Some(par) = cre.parent() {
                let wpar = os_to_wide(par.as_os_str());
                SHChangeNotify(
                    SHCNE_UPDATEDIR,
                    SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                    wpar.as_ptr() as *const c_void,
                    null(),
                );
            }
        }
    }
}

/// 同步刷新 Explorer 原生桌面目录（用于退出归还全部图标后确保进程结束前 Shell 100% 收到并立即呈现图标）
pub fn flush_shell_desktop_updated(desk_dir: &Path) {
    const SHCNE_UPDATEDIR: i32 = 0x0000_1000;
    const SHCNF_PATHW: u32 = 0x0005;
    const SHCNF_FLUSH: u32 = 0x1000;
    let wdesk = os_to_wide(desk_dir.as_os_str());
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEDIR,
            SHCNF_PATHW | SHCNF_FLUSH,
            wdesk.as_ptr() as *const c_void,
            null(),
        );
    }
}

/// 启动零 CPU 阻塞的独立强杀恢复守卫进程（显式绑定当前已验证主映像 `lpApplicationName` + 受限继承句柄 + 就绪握手）：
/// - 绝不从 `%APPDATA%` 等用户可写缓存目录加载未经验证的副本映像；
/// - 通过 `DuplicateHandle` 直接继承最小权限 `SYNCHRONIZE` 父进程句柄、保留事件句柄与就绪握手事件句柄，彻底根除 PID 复用与事件打开竞态！
pub fn spawn_crash_restore_guard() -> Result<OwnedHandle, String> {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const WAIT_OBJECT_0: u32 = 0;

    // 顺手清理旧版遗留的可写目录副本文件（若存在且非重解析点）
    let legacy_guard = get_app_data_dir().join("PrismFenceGuard.exe");
    if legacy_guard.exists() && !is_reparse_point(&legacy_guard).unwrap_or(true) {
        let _ = std::fs::remove_file(&legacy_guard);
    }

    let cur_exe = std::env::current_exe()
        .map_err(|e| format!("无法获取当前经过验证的主程序路径: {}", e))?;
    if !cur_exe.is_absolute() || is_reparse_point(&cur_exe).unwrap_or(true) {
        return Err("当前主程序映像路径状态异常，拒绝派生恢复守卫".to_string());
    }

    unsafe {
        let keep_ev = OwnedHandle::new(CreateEventW(null(), 1, 0, null()))
            .ok_or_else(|| "创建容器保留通知事件失败".to_string())?;
        let ready_ev = OwnedHandle::new(CreateEventW(null(), 1, 0, null()))
            .ok_or_else(|| "创建守卫就绪握手事件失败".to_string())?;

        let cur_proc = GetCurrentProcess();
        let mut raw_parent_inh: HANDLE = 0;
        let mut raw_keep_inh: HANDLE = 0;
        let mut raw_ready_inh: HANDLE = 0;

        if DuplicateHandle(
            cur_proc,
            cur_proc,
            cur_proc,
            &mut raw_parent_inh,
            SYNCHRONIZE,
            1,
            0,
        ) == 0
        {
            return Err("复制受限父进程同步句柄失败".to_string());
        }
        let parent_inh = OwnedHandle::new(raw_parent_inh)
            .ok_or_else(|| "受限父进程句柄无效".to_string())?;

        if DuplicateHandle(
            cur_proc,
            keep_ev.raw(),
            cur_proc,
            &mut raw_keep_inh,
            SYNCHRONIZE,
            1,
            0,
        ) == 0
        {
            return Err("复制容器保留事件可继承句柄失败".to_string());
        }
        let keep_inh =
            OwnedHandle::new(raw_keep_inh).ok_or_else(|| "可继承保留事件句柄无效".to_string())?;

        if DuplicateHandle(
            cur_proc,
            ready_ev.raw(),
            cur_proc,
            &mut raw_ready_inh,
            EVENT_MODIFY_STATE,
            1,
            0,
        ) == 0
        {
            return Err("复制守卫就绪事件可继承句柄失败".to_string());
        }
        let ready_inh =
            OwnedHandle::new(raw_ready_inh).ok_or_else(|| "可继承就绪事件句柄无效".to_string())?;

        let wapp = os_to_wide(cur_exe.as_os_str());
        let cmd_str = format!(
            "\"{}\" --crash-guard {} {} {}",
            cur_exe.display(),
            parent_inh.raw() as usize,
            keep_inh.raw() as usize,
            ready_inh.raw() as usize
        );
        let mut wcmd = to_wide(&cmd_str);

        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi = PROCESS_INFORMATION::default();

        let mut spawned = CreateProcessW(
            wapp.as_ptr(),
            wcmd.as_mut_ptr(),
            null(),
            null(),
            1,
            CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB,
            null(),
            null(),
            &si,
            &mut pi,
        );
        if spawned == 0 {
            let mut wcmd_retry = to_wide(&cmd_str);
            spawned = CreateProcessW(
                wapp.as_ptr(),
                wcmd_retry.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_NO_WINDOW,
                null(),
                null(),
                &si,
                &mut pi,
            );
        }

        // 父进程立即关闭本地持有的可继承副本，仅保留子进程侧继承的句柄
        drop(parent_inh);
        drop(keep_inh);
        drop(ready_inh);

        if spawned == 0 {
            return Err(format!("启动强杀恢复守卫进程失败 (err={})", GetLastError()));
        }

        let child_proc = OwnedHandle::new(pi.hProcess);
        let _child_thread = OwnedHandle::new(pi.hThread);

        // 等待子守卫完成句柄接管并发出就绪握手信号（最多 3 秒）
        if let Some(ref cp) = child_proc {
            let wait_pair = [ready_ev.raw(), cp.raw()];
            let rc = WaitForMultipleObjects(2, wait_pair.as_ptr(), 0, 3000);
            if rc != WAIT_OBJECT_0 {
                return Err("强杀恢复守卫未完成就绪握手".to_string());
            }
        }

        Ok(keep_ev)
    }
}

/// 强杀恢复守卫工作函数：直接监听继承的真实父进程内核对象句柄（0% CPU，零 PID 复用窗口），
/// 唤醒后先获取跨进程容器仓互斥锁 `ContainerOpsLockGuard`，按完整物理库存将图标 100% 迁回原生桌面并记录精确还原映射。
pub fn run_crash_guard_worker(parent_h_val: usize, keep_h_val: usize, ready_h_val: usize) {
    const INFINITE: u32 = 0xFFFF_FFFF;
    const WAIT_OBJECT_0: u32 = 0;
    const SM_SHUTTINGDOWN: i32 = 0x2000;

    let Some(h_parent) = OwnedHandle::new(parent_h_val as HANDLE) else {
        return;
    };
    let Some(h_keep) = OwnedHandle::new(keep_h_val as HANDLE) else {
        return;
    };
    let Some(h_ready) = OwnedHandle::new(ready_h_val as HANDLE) else {
        return;
    };

    unsafe {
        // 通知父进程守卫已成功接管全部继承句柄并进入就绪监控态
        if SetEvent(h_ready.raw()) == 0 {
            return;
        }
        drop(h_ready);

        // 严格确认父进程对象真实终止（若句柄无效返回 WAIT_FAILED 则立即安全退出，绝不误搬文件）
        let wait_rc = WaitForSingleObject(h_parent.raw(), INFINITE);
        drop(h_parent);
        if wait_rc != WAIT_OBJECT_0 {
            return;
        }

        let keep_signaled = WaitForSingleObject(h_keep.raw(), 0) == WAIT_OBJECT_0;
        drop(h_keep);
        if keep_signaled || GetSystemMetrics(SM_SHUTTINGDOWN) != 0 {
            return;
        }
    }

    // 获取全系统用户容器仓写锁：与可能刚刚启动的新主实例严格串行化，杜绝并发互抢与配置覆盖
    let Ok(_ops_lock) = ContainerOpsLockGuard::acquire(15_000) else {
        return;
    };

    let _com = ComApartmentGuard::init_sta();
    let mut restored_pairs: Vec<(String, String)> = Vec::new();

    if let Ok(user_desk) = get_verified_user_desktop_dir() {
        if let Ok(desk_pin) = PinnedDirGuard::open_no_reparse(&user_desk) {
            for (cid, _) in list_existing_container_dirs() {
                if let Ok(Some((_cpin, items))) = enumerate_existing_container_inventory(cid) {
                    for src_path in items {
                        let orig_key = crate::classifier::make_stable_key_id(src_path.as_os_str());
                        if let Ok(restored_path) =
                            transfer_file_into_container_dir(&src_path, desk_pin.final_path(), true)
                        {
                            let desk_key =
                                crate::classifier::make_stable_key_id(restored_path.as_os_str());
                            restored_pairs.push((desk_key, orig_key));
                        }
                    }
                }
            }
            let final_desk = desk_pin.final_path().to_path_buf();
            drop(desk_pin);
            if !restored_pairs.is_empty() {
                flush_shell_desktop_updated(&final_desk);
            }
        }
    }

    if let Some(chain) = find_verified_desktop_chain() {
        let _ = set_verified_listview_visible(chain, true);
    }
    let _ = save_takeover_state_file(None);

    let (mut cfg, warn) = crate::model::AppConfig::load_safe();
    let mut restored_any_sys = false;
    let mut remaining_hidden_sys: Vec<String> = Vec::new();
    if warn.is_none() {
        // 严格只撤销确实由本程序写入隐藏的系统图标（保留恢复失败的记录以便下次重试，绝不改动用户原生隐藏设置）
        for s in &cfg.hidden_system_icons_by_us {
            if let Some(k) = crate::model::SystemIconKind::from_clsid_or_key(s) {
                if set_system_icon_hidden_in_reg(k.clsid_braced_upper(), false) {
                    restored_any_sys = true;
                } else {
                    remaining_hidden_sys.push(k.clsid_braced_lower().to_string());
                }
            }
        }
        if restored_any_sys {
            refresh_native_desktop_view();
        }
    }

    if (!restored_pairs.is_empty() || restored_any_sys) && warn.is_none() && !cfg.save_blocked {
        for (dk, ck) in restored_pairs {
            cfg.evacuated_restore_map.insert(dk, ck);
        }
        if !cfg.evacuated_restore_map.is_empty() || restored_any_sys {
            cfg.evacuated_on_exit = true;
        }
        cfg.hidden_system_icons_by_us = remaining_hidden_sys;
        cfg.hide_native_icons = false;
        let _ = cfg.save_atomic();
    }
}

/// 异步通知 Explorer 桌面刷新并通过官方 COM `IShellWindows -> IFolderView::SelectAndPositionItems`
/// 将单个或批量拖回原生桌面的文件精准定位到鼠标释放处（保留原始屏幕点，每次重试动态转换至当前桌面视图并按目标屏工作区换行）
pub fn spawn_position_desktop_items_at_screen_pt(desk_files: Vec<PathBuf>, scr_pt: POINT) {
    if desk_files.is_empty() {
        return;
    }
    if find_verified_desktop_chain().is_none() {
        for f in &desk_files {
            notify_shell_fs_change(None, Some(f));
        }
        return;
    }

    let _ = std::thread::spawn(move || {
        const SHCNE_CREATE: i32 = 0x0000_0002;
        const SHCNE_MKDIR: i32 = 0x0000_0008;
        const SHCNE_UPDATEDIR: i32 = 0x0000_1000;
        const SHCNF_PATHW: u32 = 0x0005;
        const SHCNF_FLUSH: u32 = 0x1000;

        let Ok(_com) = ComApartmentGuard::init_sta() else {
            return;
        };
        let mut notified_parent = false;
        for f in &desk_files {
            let is_dir = std::fs::symlink_metadata(f)
                .map(|m| m.is_dir())
                .unwrap_or(false);
            let wcre = os_to_wide(f.as_os_str());
            unsafe {
                SHChangeNotify(
                    if is_dir { SHCNE_MKDIR } else { SHCNE_CREATE },
                    SHCNF_PATHW | SHCNF_FLUSH,
                    wcre.as_ptr() as *const c_void,
                    null(),
                );
                if !notified_parent {
                    if let Some(par) = f.parent() {
                        let wpar = os_to_wide(par.as_os_str());
                        SHChangeNotify(
                            SHCNE_UPDATEDIR,
                            SHCNF_PATHW | SHCNF_FLUSH,
                            wpar.as_ptr() as *const c_void,
                            null(),
                        );
                        notified_parent = true;
                    }
                }
            }
        }

        for attempt in 0..6 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(45));
            }
            if unsafe { try_position_desktop_items_once(&desk_files, scr_pt) } {
                break;
            }
        }
    });
}

pub fn spawn_position_desktop_item_at_screen_pt(desk_file_path: PathBuf, scr_pt: POINT) {
    spawn_position_desktop_items_at_screen_pt(vec![desk_file_path], scr_pt);
}

unsafe fn try_position_desktop_items_once(desk_files: &[PathBuf], scr_pt: POINT) -> bool {
    const CLSCTX_LOCAL_AND_INPROC: u32 = 0x1 | 0x4;
    const SWC_DESKTOP: i32 = 8;
    const SWFO_NEEDDISPATCH: i32 = 1;
    const SVSI_SELECT: u32 = 0x0000_0001;
    const SVSI_DESELECTOTHERS: u32 = 0x0000_0004;
    const SVSI_POSITIONITEM: u32 = 0x0000_0080;

    const CLSID_SHELL_WINDOWS: GUID = GUID {
        Data1: 0x9BA05972,
        Data2: 0xF6A8,
        Data3: 0x11CF,
        Data4: [0xA4, 0x42, 0x00, 0xA0, 0xC9, 0x0A, 0x8F, 0x39],
    };
    const IID_ISHELL_WINDOWS: GUID = GUID {
        Data1: 0x85CB6900,
        Data2: 0x4D95,
        Data3: 0x11CF,
        Data4: [0x96, 0x0C, 0x00, 0x80, 0xC7, 0xF4, 0xEE, 0x85],
    };
    const IID_ISERVICE_PROVIDER: GUID = GUID {
        Data1: 0x6D5140C1,
        Data2: 0x7436,
        Data3: 0x11CE,
        Data4: [0x80, 0x34, 0x00, 0xAA, 0x00, 0x60, 0x09, 0xFA],
    };
    const SID_STOP_LEVEL_BROWSER: GUID = GUID {
        Data1: 0x4C96BE40,
        Data2: 0x915C,
        Data3: 0x11CF,
        Data4: [0x99, 0xD3, 0x00, 0xAA, 0x00, 0x4A, 0xE8, 0x37],
    };
    const IID_ISHELL_BROWSER: GUID = GUID {
        Data1: 0x000214E2,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IFOLDER_VIEW: GUID = GUID {
        Data1: 0xCDE725B0,
        Data2: 0xCCC9,
        Data3: 0x4519,
        Data4: [0x91, 0x7E, 0x32, 0x5D, 0x72, 0xFA, 0xB4, 0xCE],
    };

    #[repr(C)]
    struct RawVariant {
        vt: u16,
        w_reserved1: u16,
        w_reserved2: u16,
        w_reserved3: u16,
        data: [u64; 2],
    }

    #[repr(C)]
    struct IUnknownOnlyVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
    }
    #[repr(C)]
    struct IUnknownOnlyObj {
        lpVtbl: *const IUnknownOnlyVtbl,
    }

    #[repr(C)]
    struct IShellWindowsVtbl {
        QueryInterface: usize,
        AddRef: usize,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        GetTypeInfoCount: usize,
        GetTypeInfo: usize,
        GetIDsOfNames: usize,
        Invoke: usize,
        get_Count: usize,
        Item: usize,
        _NewEnum: usize,
        Register: usize,
        RegisterPending: usize,
        Revoke: usize,
        OnNavigate: usize,
        OnActivated: usize,
        FindWindowSW: unsafe extern "system" fn(
            *mut c_void,
            *const RawVariant,
            *const RawVariant,
            i32,
            *mut i32,
            i32,
            *mut *mut c_void,
        ) -> HRESULT,
    }
    #[repr(C)]
    struct IShellWindowsObj {
        lpVtbl: *const IShellWindowsVtbl,
    }

    #[repr(C)]
    struct IServiceProviderVtbl {
        QueryInterface: usize,
        AddRef: usize,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        QueryService: unsafe extern "system" fn(
            *mut c_void,
            *const GUID,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
    }
    #[repr(C)]
    struct IServiceProviderObj {
        lpVtbl: *const IServiceProviderVtbl,
    }

    #[repr(C)]
    struct IShellBrowserVtbl {
        QueryInterface: usize,
        AddRef: usize,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        GetWindow: usize,
        ContextSensitiveHelp: usize,
        InsertMenusSB: usize,
        SetMenuSB: usize,
        RemoveMenusSB: usize,
        SetStatusTextSB: usize,
        EnableModelessSB: usize,
        TranslateAcceleratorSB: usize,
        BrowseObject: usize,
        GetViewStateStream: usize,
        GetControlWindow: usize,
        SendControlMsg: usize,
        QueryActiveShellView: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    }
    #[repr(C)]
    struct IShellBrowserObj {
        lpVtbl: *const IShellBrowserVtbl,
    }

    #[repr(C)]
    struct IFolderViewVtbl {
        QueryInterface: usize,
        AddRef: usize,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        GetCurrentViewMode: usize,
        SetCurrentViewMode: usize,
        GetFolder: usize,
        Item: usize,
        ItemCount: usize,
        Items: usize,
        GetSelectionMarkedItem: usize,
        GetFocusedItem: usize,
        GetItemPosition: usize,
        Spacing: usize,
        GetDefaultSpacing: unsafe extern "system" fn(*mut c_void, *mut POINT) -> HRESULT,
        GetAutoArrange: usize,
        SelectItem: usize,
        SelectAndPositionItems: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut *const c_void,
            *mut POINT,
            u32,
        ) -> HRESULT,
    }
    #[repr(C)]
    struct IFolderViewObj {
        lpVtbl: *const IFolderViewVtbl,
    }

    let Some(chain) = find_verified_desktop_chain() else {
        return false;
    };
    let mut base_client_pt = scr_pt;
    if ScreenToClient(chain.listview_hwnd, &mut base_client_pt) == 0 {
        return false;
    }

    let mons = enumerate_monitors();
    let target_mon = mons
        .iter()
        .find(|m| {
            scr_pt.x >= m.x && scr_pt.x < m.x + m.w && scr_pt.y >= m.y && scr_pt.y < m.y + m.h
        })
        .unwrap_or(&mons[0]);
    let mut work_tl = POINT {
        x: target_mon.work_x + 8,
        y: target_mon.work_y + 8,
    };
    let mut work_br = POINT {
        x: (target_mon.work_x + target_mon.work_w - 72).max(work_tl.x + 96),
        y: (target_mon.work_y + target_mon.work_h - 84).max(work_tl.y + 104),
    };
    let _ = ScreenToClient(chain.listview_hwnd, &mut work_tl);
    let _ = ScreenToClient(chain.listview_hwnd, &mut work_br);
    let min_cx = work_tl.x.min(work_br.x);
    let max_cx = work_tl.x.max(work_br.x);
    let min_cy = work_tl.y.min(work_br.y);
    let max_cy = work_tl.y.max(work_br.y);

    base_client_pt.x = (base_client_pt.x - 28).clamp(min_cx, max_cx);
    base_client_pt.y = (base_client_pt.y - 28).clamp(min_cy, max_cy);

    let mut full_pidls: Vec<*mut c_void> = Vec::with_capacity(desk_files.len());
    let mut child_pidls: Vec<*const c_void> = Vec::with_capacity(desk_files.len());

    for fp in desk_files {
        let wpath = os_to_wide(fp.as_os_str());
        let mut full_pidl: *mut c_void = null_mut();
        if SHParseDisplayName(wpath.as_ptr(), null_mut(), &mut full_pidl, 0, null_mut()) < 0
            || full_pidl.is_null()
        {
            for p in full_pidls {
                CoTaskMemFree(p);
            }
            return false;
        }
        let child_pidl = ILFindLastID(full_pidl);
        if child_pidl.is_null() {
            CoTaskMemFree(full_pidl);
            for p in full_pidls {
                CoTaskMemFree(p);
            }
            return false;
        }
        full_pidls.push(full_pidl);
        child_pidls.push(child_pidl);
    }

    let mut ok = false;
    let mut psw: *mut c_void = null_mut();
    if CoCreateInstance(
        &CLSID_SHELL_WINDOWS,
        null_mut(),
        CLSCTX_LOCAL_AND_INPROC,
        &IID_ISHELL_WINDOWS,
        &mut psw,
    ) >= 0
        && !psw.is_null()
    {
        let empty_var = RawVariant {
            vt: 0,
            w_reserved1: 0,
            w_reserved2: 0,
            w_reserved3: 0,
            data: [0; 2],
        };
        let mut desk_hwnd: i32 = 0;
        let mut pdisp: *mut c_void = null_mut();
        let sw_obj = psw as *mut IShellWindowsObj;
        if ((*(*sw_obj).lpVtbl).FindWindowSW)(
            psw,
            &empty_var,
            &empty_var,
            SWC_DESKTOP,
            &mut desk_hwnd,
            SWFO_NEEDDISPATCH,
            &mut pdisp,
        ) >= 0
            && !pdisp.is_null()
        {
            let mut psp: *mut c_void = null_mut();
            let disp_unk = pdisp as *mut IUnknownOnlyObj;
            if ((*(*disp_unk).lpVtbl).QueryInterface)(pdisp, &IID_ISERVICE_PROVIDER, &mut psp) >= 0
                && !psp.is_null()
            {
                let mut psb: *mut c_void = null_mut();
                let sp_obj = psp as *mut IServiceProviderObj;
                if ((*(*sp_obj).lpVtbl).QueryService)(
                    psp,
                    &SID_STOP_LEVEL_BROWSER,
                    &IID_ISHELL_BROWSER,
                    &mut psb,
                ) >= 0
                    && !psb.is_null()
                {
                    let mut psv: *mut c_void = null_mut();
                    let sb_obj = psb as *mut IShellBrowserObj;
                    if ((*(*sb_obj).lpVtbl).QueryActiveShellView)(psb, &mut psv) >= 0
                        && !psv.is_null()
                    {
                        let mut pfv: *mut c_void = null_mut();
                        let sv_unk = psv as *mut IUnknownOnlyObj;
                        if ((*(*sv_unk).lpVtbl).QueryInterface)(psv, &IID_IFOLDER_VIEW, &mut pfv)
                            >= 0
                            && !pfv.is_null()
                        {
                            let fv_obj = pfv as *mut IFolderViewObj;
                            let mut sp = POINT { x: 96, y: 104 };
                            if ((*(*fv_obj).lpVtbl).GetDefaultSpacing)(pfv, &mut sp) < 0 {
                                sp = POINT { x: 96, y: 104 };
                            }
                            let step_x = sp.x.clamp(64, 240);
                            let step_y = sp.y.clamp(68, 240);
                            let max_cols = (((max_cx - base_client_pt.x) / step_x) + 1).clamp(1, 6);
                            let mut pts: Vec<POINT> = Vec::with_capacity(child_pidls.len());
                            for idx in 0..child_pidls.len() {
                                let col = (idx as i32) % max_cols;
                                let row = (idx as i32) / max_cols;
                                pts.push(POINT {
                                    x: (base_client_pt.x + col * step_x).clamp(min_cx, max_cx),
                                    y: (base_client_pt.y + row * step_y).clamp(min_cy, max_cy),
                                });
                            }
                            let hr = ((*(*fv_obj).lpVtbl).SelectAndPositionItems)(
                                pfv,
                                child_pidls.len() as u32,
                                child_pidls.as_mut_ptr(),
                                pts.as_mut_ptr(),
                                SVSI_POSITIONITEM | SVSI_SELECT | SVSI_DESELECTOTHERS,
                            );
                            ok = hr >= 0;
                            let _ = ((*(*fv_obj).lpVtbl).Release)(pfv);
                        }
                        let _ = ((*(*sv_unk).lpVtbl).Release)(psv);
                    }
                    let _ = ((*(*sb_obj).lpVtbl).Release)(psb);
                }
                let _ = ((*(*sp_obj).lpVtbl).Release)(psp);
            }
            let _ = ((*(*disp_unk).lpVtbl).Release)(pdisp);
        }
        let _ = ((*(*sw_obj).lpVtbl).Release)(psw);
    }

    for p in full_pidls {
        CoTaskMemFree(p);
    }
    ok
}

pub fn is_system_icon_hidden_in_reg(clsid_lower: &str) -> bool {
    let subkey = to_wide(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\HideDesktopIcons\\NewStartPanel",
    );
    let val_name = to_wide(clsid_lower);
    unsafe {
        let mut hk: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hk) != 0 || hk == 0 {
            return false;
        }
        let mut data: u32 = 0;
        let mut cb: u32 = 4;
        let mut ty: u32 = 0;
        let st = RegQueryValueExW(
            hk,
            val_name.as_ptr(),
            null_mut(),
            &mut ty,
            &mut data as *mut u32 as *mut u8,
            &mut cb,
        );
        let _ = RegCloseKey(hk);
        st == 0 && ty == REG_DWORD && data == 1
    }
}

/// 在 Windows 官方注册表 `HideDesktopIcons\NewStartPanel` 中控制五大桌面系统虚拟图标显隐（`hidden=true` 写 1 隐藏，`false` 写 0 还原）
pub fn set_system_icon_hidden_in_reg(clsid_braced_upper: &str, hidden: bool) -> bool {
    let subkey = to_wide(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\HideDesktopIcons\\NewStartPanel",
    );
    let val_name = to_wide(clsid_braced_upper);
    let data: u32 = if hidden { 1 } else { 0 };
    unsafe {
        let mut hk: HKEY = 0;
        let mut disp: u32 = 0;
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null_mut(),
            0,
            KEY_WRITE,
            null(),
            &mut hk,
            &mut disp,
        ) != 0
            || hk == 0
        {
            return false;
        }
        let st = RegSetValueExW(
            hk,
            val_name.as_ptr(),
            0,
            REG_DWORD,
            &data as *const u32 as *const u8,
            4,
        );
        let _ = RegCloseKey(hk);
        st == 0
    }
}

/// 即时刷新 Windows 原生桌面视图（向 `SHELLDLL_DefView` 派发 F5 刷新指令并辅以 Shell 通知，使系统图标显隐毫秒级生效）
pub fn refresh_native_desktop_view() {
    const FCIDM_SHVIEW_REFRESH: usize = 0x7103;
    const SHCNE_UPDATEDIR: i32 = 0x0000_1000;
    const SHCNF_PATHW: u32 = 0x0005;
    const SHCNF_FLUSHNOWAIT: u32 = 0x2000;
    unsafe {
        if let Some(chain) = find_verified_desktop_chain() {
            let _ = PostMessageW(chain.defview_hwnd, WM_COMMAND, FCIDM_SHVIEW_REFRESH, 0);
        }
        if let Ok(desk) = get_verified_user_desktop_dir() {
            let wdesk = os_to_wide(desk.as_os_str());
            SHChangeNotify(
                SHCNE_UPDATEDIR,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                wdesk.as_ptr() as *const c_void,
                null(),
            );
        }
    }
}

pub fn resolve_lnk_target(path: &Path) -> String {
    #[repr(C)]
    struct IShellLinkWVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        GetPath:
            unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> HRESULT,
    }
    #[repr(C)]
    struct IShellLinkWObj {
        lpVtbl: *const IShellLinkWVtbl,
    }
    #[repr(C)]
    struct IPersistFileVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        GetClassID: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
        IsDirty: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        Load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
    }
    #[repr(C)]
    struct IPersistFileObj {
        lpVtbl: *const IPersistFileVtbl,
    }

    const CLSID_SHELL_LINK: GUID = GUID {
        Data1: 0x00021401,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ISHELL_LINK_W: GUID = GUID {
        Data1: 0x000214F9,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IPERSIST_FILE: GUID = GUID {
        Data1: 0x0000010B,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    let Ok(_com) = ComApartmentGuard::init_sta() else {
        return String::new();
    };
    unsafe {
        let mut psl: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_SHELL_LINK, null_mut(), 1, &IID_ISHELL_LINK_W, &mut psl) < 0
            || psl.is_null()
        {
            return String::new();
        }
        let sl = psl as *mut IShellLinkWObj;
        let mut ppf: *mut c_void = null_mut();
        let mut out = String::new();
        if ((*(*sl).lpVtbl).QueryInterface)(psl, &IID_IPERSIST_FILE, &mut ppf) >= 0
            && !ppf.is_null()
        {
            let pf = ppf as *mut IPersistFileObj;
            let wpath = os_to_wide(path.as_os_str());
            if ((*(*pf).lpVtbl).Load)(ppf, wpath.as_ptr(), 0) >= 0 {
                let mut buf = [0u16; 1024];
                if ((*(*sl).lpVtbl).GetPath)(psl, buf.as_mut_ptr(), buf.len() as i32, null_mut(), 0)
                    == 0
                {
                    out = from_wide_nul(&buf);
                }
            }
            ((*(*pf).lpVtbl).Release)(ppf);
        }
        ((*(*sl).lpVtbl).Release)(psl);
        out
    }
}

/// 通过 `CreateStreamOnHGlobal` + `IPersistStream::Save` 在纯内存中合成 `.lnk` 字节流（零磁盘暂存文件），
/// 随后使用 `OpenOptions::write(true).create_new(true)` 独占句柄直接写入目标目录（失败通过同一句柄 `FileDispositionInfo` 销毁）
pub fn create_desktop_shortcut(src_path: &Path, desktop_dir: &Path) -> Result<PathBuf, String> {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct IShellLinkWVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        GetPath:
            unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> HRESULT,
        GetIDList: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
        SetIDList: unsafe extern "system" fn(*mut c_void, *const c_void) -> HRESULT,
        GetDescription: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> HRESULT,
        SetDescription: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        GetWorkingDirectory: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> HRESULT,
        SetWorkingDirectory: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        GetArguments: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> HRESULT,
        SetArguments: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        GetHotkey: unsafe extern "system" fn(*mut c_void, *mut u16) -> HRESULT,
        SetHotkey: unsafe extern "system" fn(*mut c_void, u16) -> HRESULT,
        GetShowCmd: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
        SetShowCmd: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
        GetIconLocation:
            unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut i32) -> HRESULT,
        SetIconLocation: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
        SetRelativePath: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
        Resolve: unsafe extern "system" fn(*mut c_void, HWND, u32) -> HRESULT,
        SetPath: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    }
    #[repr(C)]
    struct IShellLinkWObj {
        lpVtbl: *const IShellLinkWVtbl,
    }
    #[repr(C)]
    struct IPersistStreamVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        GetClassID: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
        IsDirty: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        Load: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
        Save: unsafe extern "system" fn(*mut c_void, *mut c_void, BOOL) -> HRESULT,
        GetSizeMax: unsafe extern "system" fn(*mut c_void, *mut u64) -> HRESULT,
    }
    #[repr(C)]
    struct IPersistStreamObj {
        lpVtbl: *const IPersistStreamVtbl,
    }
    #[repr(C)]
    struct IStreamVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        Read: usize,
        Write: usize,
        Seek: unsafe extern "system" fn(*mut c_void, i64, u32, *mut u64) -> HRESULT,
    }
    #[repr(C)]
    struct IStreamObj {
        lpVtbl: *const IStreamVtbl,
    }

    const CLSID_SHELL_LINK: GUID = GUID {
        Data1: 0x00021401,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ISHELL_LINK_W: GUID = GUID {
        Data1: 0x000214F9,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IPERSIST_STREAM: GUID = GUID {
        Data1: 0x00000109,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const STREAM_SEEK_CUR: u32 = 1;
    const GENERIC_WRITE_WITH_DELETE: u32 = 0x4000_0000 | 0x0001_0000;
    const FILE_DISPOSITION_INFO_CLASS: i32 = 4;

    if !desktop_dir.is_absolute() || !desktop_dir.is_dir() {
        return Err("无效的目标快捷方式目录".to_string());
    }
    let _com = ComApartmentGuard::init_sta()?;

    let raw_stem = src_path
        .file_stem()
        .or_else(|| src_path.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clean_stem: String = raw_stem
        .trim()
        .trim_end_matches('.')
        .chars()
        .filter(|&c| {
            (c as u32) >= 0x20
                && !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    let stem = if clean_stem.is_empty()
        || validate_windows_leaf_name(&format!("{}.lnk", clean_stem)).is_err()
    {
        "应用程序快捷方式".to_string()
    } else {
        clean_stem
    };

    let lnk_bytes = unsafe {
        let mut psl: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_SHELL_LINK, null_mut(), 1, &IID_ISHELL_LINK_W, &mut psl) < 0
            || psl.is_null()
        {
            return Err("无法创建 IShellLinkW 实例".to_string());
        }
        let sl = psl as *mut IShellLinkWObj;
        let wsrc = os_to_wide(src_path.as_os_str());
        let hr_path = ((*(*sl).lpVtbl).SetPath)(psl, wsrc.as_ptr());
        if hr_path < 0 {
            ((*(*sl).lpVtbl).Release)(psl);
            return Err(format!("IShellLinkW::SetPath 失败: 0x{:08X}", hr_path as u32));
        }
        if let Some(parent) = src_path.parent() {
            let wdir = os_to_wide(parent.as_os_str());
            let _ = ((*(*sl).lpVtbl).SetWorkingDirectory)(psl, wdir.as_ptr());
        }

        let mut pps: *mut c_void = null_mut();
        let mut out_bytes: Option<Vec<u8>> = None;
        if ((*(*sl).lpVtbl).QueryInterface)(psl, &IID_IPERSIST_STREAM, &mut pps) >= 0
            && !pps.is_null()
        {
            let ps = pps as *mut IPersistStreamObj;
            let mut pstm: *mut c_void = null_mut();
            if CreateStreamOnHGlobal(0, 1, &mut pstm) >= 0 && !pstm.is_null() {
                let stm = pstm as *mut IStreamObj;
                if ((*(*ps).lpVtbl).Save)(pps, pstm, 1) >= 0 {
                    let mut written_len: u64 = 0;
                    let mut hglob: HANDLE = 0;
                    if ((*(*stm).lpVtbl).Seek)(pstm, 0, STREAM_SEEK_CUR, &mut written_len) >= 0
                        && written_len > 0
                        && written_len <= (256 * 1024)
                        && GetHGlobalFromStream(pstm, &mut hglob) >= 0
                        && hglob != 0
                    {
                        let len = written_len as usize;
                        if GlobalSize(hglob) >= len {
                            let ptr = GlobalLock(hglob) as *const u8;
                            if !ptr.is_null() {
                                out_bytes = Some(std::slice::from_raw_parts(ptr, len).to_vec());
                                let _ = GlobalUnlock(hglob);
                            }
                        }
                    }
                }
                ((*(*stm).lpVtbl).Release)(pstm);
            }
            ((*(*ps).lpVtbl).Release)(pps);
        }
        ((*(*sl).lpVtbl).Release)(psl);

        out_bytes.ok_or_else(|| "在内存中合成快捷方式流失败".to_string())?
    };

    for seq in 1u32..=999 {
        let cand_leaf = if seq == 1 {
            format!("{}.lnk", stem)
        } else {
            format!("{} ({}).lnk", stem, seq)
        };
        validate_windows_leaf_name(&cand_leaf)?;
        let dst_lnk = desktop_dir.join(&cand_leaf);
        match OpenOptions::new()
            .write(true)
            .share_mode(0)
            .access_mode(GENERIC_WRITE_WITH_DELETE)
            .create_new(true)
            .open(&dst_lnk)
        {
            Ok(mut f) => {
                if let Err(e) = f.write_all(&lnk_bytes).and_then(|_| f.sync_all()) {
                    unsafe {
                        let disp: u8 = 1; // DeleteFile = TRUE（通过同一已打开句柄原子标记关闭即删除，零路径竞态）
                        let _ = SetFileInformationByHandle(
                            f.as_raw_handle() as HANDLE,
                            FILE_DISPOSITION_INFO_CLASS,
                            &disp as *const u8 as *const c_void,
                            1,
                        );
                    }
                    return Err(format!("写入目标快捷方式失败: {}", e));
                }
                return Ok(dst_lnk);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("创建目标快捷方式失败: {}", e)),
        }
    }
    Err("同名快捷方式超过 999 个，已终止创建".to_string())
}

pub fn pick_folder_dialog(owner: HWND, title: &str) -> Option<PathBuf> {
    #[repr(C)]
    struct IFileOpenDialogVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        Show: unsafe extern "system" fn(*mut c_void, HWND) -> HRESULT,
        SetFileTypes: usize,
        SetFileTypeIndex: usize,
        GetFileTypeIndex: usize,
        Advise: usize,
        Unadvise: usize,
        SetOptions: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
        GetOptions: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
        SetDefaultFolder: usize,
        SetFolder: usize,
        GetFolder: usize,
        GetCurrentSelection: usize,
        SetFileName: usize,
        GetFileName: usize,
        SetTitle: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        SetOkButtonLabel: usize,
        SetFileNameLabel: usize,
        GetResult: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    }
    #[repr(C)]
    struct IFileOpenDialogObj {
        lpVtbl: *const IFileOpenDialogVtbl,
    }

    #[repr(C)]
    struct IShellItemVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        BindToHandler: usize,
        GetParent: usize,
        GetDisplayName: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> HRESULT,
    }
    #[repr(C)]
    struct IShellItemObj {
        lpVtbl: *const IShellItemVtbl,
    }

    const CLSID_FILE_OPEN_DIALOG: GUID = GUID {
        Data1: 0xDC1C5A9C,
        Data2: 0xE88A,
        Data3: 0x4DDE,
        Data4: [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
    };
    const IID_IFILE_OPEN_DIALOG: GUID = GUID {
        Data1: 0xD57C7288,
        Data2: 0xD4AD,
        Data3: 0x4768,
        Data4: [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60],
    };
    const FOS_PICKFOLDERS: u32 = 0x0000_0020;
    const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
    const FOS_PATHMUSTEXIST: u32 = 0x0000_0800;
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;

    let _com = ComApartmentGuard::init_sta().ok()?;
    unsafe {
        let mut pdlg: *mut c_void = null_mut();
        if CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            null_mut(),
            1,
            &IID_IFILE_OPEN_DIALOG,
            &mut pdlg,
        ) < 0
            || pdlg.is_null()
        {
            return None;
        }
        let dlg = pdlg as *mut IFileOpenDialogObj;
        let mut opts: u32 = 0;
        let hr_get = ((*(*dlg).lpVtbl).GetOptions)(pdlg, &mut opts);
        let hr_set = ((*(*dlg).lpVtbl).SetOptions)(
            pdlg,
            opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        );
        if hr_get < 0 || hr_set < 0 {
            ((*(*dlg).lpVtbl).Release)(pdlg);
            return None;
        }
        let wtitle = to_wide(title);
        let _ = ((*(*dlg).lpVtbl).SetTitle)(pdlg, wtitle.as_ptr());

        let mut picked = None;
        if ((*(*dlg).lpVtbl).Show)(pdlg, owner) >= 0 {
            let mut psi: *mut c_void = null_mut();
            if ((*(*dlg).lpVtbl).GetResult)(pdlg, &mut psi) >= 0 && !psi.is_null() {
                let si = psi as *mut IShellItemObj;
                let mut psz: *mut u16 = null_mut();
                if ((*(*si).lpVtbl).GetDisplayName)(psi, SIGDN_FILESYSPATH, &mut psz) >= 0
                    && !psz.is_null()
                {
                    let mut len = 0usize;
                    while *psz.add(len) != 0 {
                        len += 1;
                    }
                    let os = OsString::from_wide(std::slice::from_raw_parts(psz, len));
                    CoTaskMemFree(psz as *mut c_void);
                    let candidate = PathBuf::from(os);
                    if candidate.is_dir() {
                        picked = Some(candidate);
                    }
                }
                ((*(*si).lpVtbl).Release)(psi);
            }
        }
        ((*(*dlg).lpVtbl).Release)(pdlg);
        picked
    }
}

pub fn shell_open_path(owner: HWND, os_path: &OsStr, is_clsid: bool, run_as_admin: bool) {
    unsafe {
        let verb = if run_as_admin {
            Some(to_wide("runas"))
        } else {
            None
        };
        if is_clsid {
            let wexplorer = to_wide("explorer.exe");
            let raw_s = os_path.to_string_lossy();
            let wparam = if raw_s.starts_with("::{") {
                to_wide(&format!("shell:{}", raw_s))
            } else {
                os_to_wide(os_path)
            };
            let _ = ShellExecuteW(
                owner,
                null(),
                wexplorer.as_ptr(),
                wparam.as_ptr(),
                null(),
                SW_SHOWNORMAL,
            );
        } else {
            let wfile = os_to_wide(os_path);
            let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
            sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            sei.hwnd = owner;
            sei.lpVerb = verb.as_ref().map_or(null(), |v| v.as_ptr());
            sei.lpFile = wfile.as_ptr();
            sei.nShow = SW_SHOWNORMAL;
            let _ = ShellExecuteExW(&mut sei);
        }
    }
}

pub fn shell_reveal_in_explorer(os_path: &OsStr, is_clsid: bool) {
    if is_clsid {
        shell_open_path(0, os_path, true, false);
        return;
    }
    let path_ref = Path::new(os_path);
    let actual: OsString = if path_ref
        .extension()
        .map(|e| e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
    {
        let resolved = resolve_lnk_target(path_ref);
        if !resolved.is_empty() && Path::new(&resolved).exists() {
            OsString::from(resolved)
        } else {
            os_path.to_os_string()
        }
    } else {
        os_path.to_os_string()
    };
    unsafe {
        let wexplorer = to_wide("explorer.exe");
        let mut arg: Vec<u16> = OsStr::new("/select,\"").encode_wide().collect();
        arg.extend(actual.encode_wide());
        arg.push(b'"' as u16);
        arg.push(0);
        let _ = ShellExecuteW(0, null(), wexplorer.as_ptr(), arg.as_ptr(), null(), SW_SHOWNORMAL);
    }
}

pub fn shell_show_properties(owner: HWND, os_path: &OsStr, is_clsid: bool) {
    if is_clsid {
        return;
    }
    unsafe {
        let verb = to_wide("properties");
        let wfile = os_to_wide(os_path);
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = 0x0000_000C; // SEE_MASK_INVOKEIDLIST
        sei.hwnd = owner;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = wfile.as_ptr();
        sei.nShow = SW_SHOWNORMAL;
        let _ = ShellExecuteExW(&mut sei);
    }
}

/// 通过现代 COM `IFileOperation` + `FOFX_RECYCLEONDELETE` + `PreDeleteItem` 身份复核批量或单文件强制执行回收站删除
pub fn shell_move_multiple_to_recycle_bin(
    owner: HWND,
    targets: &[(PathBuf, Option<(u32, u64)>)],
) -> Result<bool, String> {
    if targets.is_empty() {
        return Ok(false);
    }
    #[repr(C)]
    struct IFileOperationVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        Advise: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u32) -> HRESULT,
        Unadvise: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
        SetOperationFlags: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
        SetProgressMessage: usize,
        SetProgressDialog: usize,
        SetProperties: usize,
        SetOwnerWindow: unsafe extern "system" fn(*mut c_void, HWND) -> HRESULT,
        ApplyPropertiesToItem: usize,
        ApplyPropertiesToItems: usize,
        RenameItem: usize,
        RenameItems: usize,
        MoveItem: usize,
        MoveItems: usize,
        CopyItem: usize,
        CopyItems: usize,
        DeleteItem: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
        DeleteItems: usize,
        NewItem: usize,
        PerformOperations: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        GetAnyOperationsAborted: unsafe extern "system" fn(*mut c_void, *mut BOOL) -> HRESULT,
    }
    #[repr(C)]
    struct IFileOperationObj {
        lpVtbl: *const IFileOperationVtbl,
    }
    #[repr(C)]
    struct IShellItemVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        BindToHandler: usize,
        GetParent: usize,
        GetDisplayName: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> HRESULT,
        GetAttributes: usize,
        Compare: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut i32) -> HRESULT,
    }
    #[repr(C)]
    struct IShellItemObj {
        lpVtbl: *const IShellItemVtbl,
    }
    #[repr(C)]
    struct IUnknownVtbl {
        QueryInterface: usize,
        AddRef: usize,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
    }
    #[repr(C)]
    struct IUnknownObj {
        lpVtbl: *const IUnknownVtbl,
    }
    #[repr(C)]
    struct IDelProgressSinkVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        StartOperations: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        FinishOperations: unsafe extern "system" fn(*mut c_void, HRESULT) -> HRESULT,
        PreRenameItem:
            unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *const u16) -> HRESULT,
        PostRenameItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *const u16,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        PreMoveItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
        ) -> HRESULT,
        PostMoveItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        PreCopyItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
        ) -> HRESULT,
        PostCopyItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        PreDeleteItem: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> HRESULT,
        PostDeleteItem:
            unsafe extern "system" fn(*mut c_void, u32, *mut c_void, HRESULT, *mut c_void) -> HRESULT,
        PreNewItem:
            unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *const u16) -> HRESULT,
        PostNewItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *const u16,
            *const u16,
            u32,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        UpdateProgress: unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT,
        ResetTimer: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        PauseTimer: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        ResumeTimer: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    }
    struct GuardedDelEntry {
        root_item: *mut c_void,
        root_dir_prefix: Option<PathBuf>,
        expected_id: Option<(u32, u64)>,
        pin_handle: Option<OwnedHandle>,
        post_ok: bool,
    }
    #[repr(C)]
    struct DelProgressSink {
        lpVtbl: *const IDelProgressSinkVtbl,
        ref_count: std::sync::atomic::AtomicU32,
        entries: Vec<GuardedDelEntry>,
        identity_rejected: bool,
    }

    const IID_IUNKNOWN: GUID = GUID {
        Data1: 0x00000000,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IFILE_OPERATION_PROGRESS_SINK: GUID = GUID {
        Data1: 0x04B0F1A7,
        Data2: 0x9490,
        Data3: 0x44BC,
        Data4: [0x96, 0xE1, 0x42, 0x96, 0xA3, 0x12, 0x52, 0xE2],
    };
    const CLSID_FILE_OPERATION: GUID = GUID {
        Data1: 0x3AD05575,
        Data2: 0x8857,
        Data3: 0x4850,
        Data4: [0x92, 0x77, 0x11, 0xB8, 0x5B, 0xDB, 0x8E, 0x09],
    };
    const IID_IFILE_OPERATION: GUID = GUID {
        Data1: 0x947AAB5F,
        Data2: 0x0A5C,
        Data3: 0x4C13,
        Data4: [0xB4, 0xD6, 0x4B, 0xF7, 0x83, 0x6F, 0xC9, 0xF8],
    };
    const IID_ISHELL_ITEM: GUID = GUID {
        Data1: 0x43826D1E,
        Data2: 0xE718,
        Data3: 0x42EE,
        Data4: [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE],
    };
    const RECYCLE_FLAGS: u32 = 0x0040 | 0x0008_0000;
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
    const SICHINT_CANONICAL: u32 = 0x1000_0000;
    const E_ABORT: HRESULT = 0x8000_4004u32 as i32;

    fn guid_eq(a: &GUID, b: &GUID) -> bool {
        a.Data1 == b.Data1 && a.Data2 == b.Data2 && a.Data3 == b.Data3 && a.Data4 == b.Data4
    }
    unsafe extern "system" fn d_qi(
        this: *mut c_void,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        if ppv.is_null() {
            return 0x8000_4003u32 as i32;
        }
        if !riid.is_null()
            && (guid_eq(&*riid, &IID_IUNKNOWN)
                || guid_eq(&*riid, &IID_IFILE_OPERATION_PROGRESS_SINK))
        {
            *ppv = this;
            let _ = d_add(this);
            0
        } else {
            *ppv = null_mut();
            0x8000_4002u32 as i32
        }
    }
    unsafe extern "system" fn d_add(this: *mut c_void) -> u32 {
        let s = &*(this as *const DelProgressSink);
        s.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "system" fn d_rel(this: *mut c_void) -> u32 {
        let s = &*(this as *const DelProgressSink);
        let prev = s.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut DelProgressSink));
            0
        } else {
            prev - 1
        }
    }
    unsafe extern "system" fn d_0(_: *mut c_void) -> HRESULT {
        0
    }
    unsafe extern "system" fn d_hr(_: *mut c_void, _: HRESULT) -> HRESULT {
        0
    }
    unsafe extern "system" fn d_pre3(_: *mut c_void, _: u32, _: *mut c_void, _: *const u16) -> HRESULT {
        0
    }
    unsafe extern "system" fn d_post5(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *const u16,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn d_pre4(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *mut c_void,
        _: *const u16,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn d_post6(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *mut c_void,
        _: *const u16,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn d_pre_del(this: *mut c_void, flags: u32, item: *mut c_void) -> HRESULT {
        const TSF_DELETE_RECYCLE_IF_POSSIBLE: u32 = 0x0080;
        let s = &mut *(this as *mut DelProgressSink);
        if item.is_null() || s.entries.is_empty() {
            s.identity_rejected = true;
            return E_ABORT;
        }
        let si = item as *mut IShellItemObj;
        for ge in &mut s.entries {
            if ge.root_item.is_null() {
                continue;
            }
            let mut order: i32 = -1;
            let hr_cmp =
                ((*(*si).lpVtbl).Compare)(item, ge.root_item, SICHINT_CANONICAL, &mut order);
            if hr_cmp < 0 {
                // 比较接口失败时严禁盲目放行未知对象
                s.identity_rejected = true;
                return E_ABORT;
            }
            if hr_cmp == 0 && order == 0 {
                if (flags & TSF_DELETE_RECYCLE_IF_POSSIBLE) == 0 {
                    s.identity_rejected = true;
                    return E_ABORT;
                }
                let mut psz: *mut u16 = null_mut();
                if ((*(*si).lpVtbl).GetDisplayName)(item, SIGDN_FILESYSPATH, &mut psz) < 0
                    || psz.is_null()
                {
                    s.identity_rejected = true;
                    return E_ABORT;
                }
                let mut len = 0usize;
                while *psz.add(len) != 0 {
                    len += 1;
                }
                let p = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(psz, len)));
                CoTaskMemFree(psz as *mut c_void);
                if is_reparse_point(&p).unwrap_or(true) {
                    s.identity_rejected = true;
                    return E_ABORT;
                }
                if let Some(exp) = ge.expected_id {
                    if get_file_identity(&p, false) != Some(exp) {
                        s.identity_rejected = true;
                        return E_ABORT;
                    }
                }
                if p.is_dir() {
                    ge.root_dir_prefix = Some(p);
                }
                ge.pin_handle = None;
                return 0;
            }
        }

        // 非顶层项回调：必须证明该子项确实位于某个已通过预检的顶层删除目录子树之内，否则立即中止！
        let mut psz_sub: *mut u16 = null_mut();
        if ((*(*si).lpVtbl).GetDisplayName)(item, SIGDN_FILESYSPATH, &mut psz_sub) < 0
            || psz_sub.is_null()
        {
            s.identity_rejected = true;
            return E_ABORT;
        }
        let mut sub_len = 0usize;
        while *psz_sub.add(sub_len) != 0 {
            sub_len += 1;
        }
        let sub_p =
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(psz_sub, sub_len)));
        CoTaskMemFree(psz_sub as *mut c_void);

        let authorized_child = s.entries.iter().any(|ge| {
            ge.root_dir_prefix
                .as_ref()
                .map(|root| sub_p.starts_with(root) && &sub_p != root)
                .unwrap_or(false)
        });
        if !authorized_child {
            s.identity_rejected = true;
            return E_ABORT;
        }
        0
    }
    unsafe extern "system" fn d_post_del(
        this: *mut c_void,
        _flags: u32,
        item: *mut c_void,
        hr_del: HRESULT,
        psi_newly_created: *mut c_void,
    ) -> HRESULT {
        let s = &mut *(this as *mut DelProgressSink);
        if item.is_null() {
            return 0;
        }
        let si = item as *mut IShellItemObj;
        for ge in &mut s.entries {
            if ge.root_item.is_null() {
                continue;
            }
            let mut order: i32 = -1;
            if ((*(*si).lpVtbl).Compare)(item, ge.root_item, SICHINT_CANONICAL, &mut order) == 0
                && order == 0
            {
                if hr_del >= 0 && !psi_newly_created.is_null() {
                    if let Some(exp) = ge.expected_id {
                        let rsi = psi_newly_created as *mut IShellItemObj;
                        let mut psz: *mut u16 = null_mut();
                        if ((*(*rsi).lpVtbl).GetDisplayName)(
                            psi_newly_created,
                            SIGDN_FILESYSPATH,
                            &mut psz,
                        ) >= 0
                            && !psz.is_null()
                        {
                            let mut len = 0usize;
                            while *psz.add(len) != 0 {
                                len += 1;
                            }
                            let rp = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(
                                psz, len,
                            )));
                            CoTaskMemFree(psz as *mut c_void);
                            ge.post_ok = get_file_identity(&rp, false) == Some(exp);
                        }
                    } else {
                        ge.post_ok = true;
                    }
                }
                break;
            }
        }
        0
    }
    unsafe extern "system" fn d_post_new(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *const u16,
        _: *const u16,
        _: u32,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn d_prog(_: *mut c_void, _: u32, _: u32) -> HRESULT {
        0
    }

    static DEL_VTBL: IDelProgressSinkVtbl = IDelProgressSinkVtbl {
        QueryInterface: d_qi,
        AddRef: d_add,
        Release: d_rel,
        StartOperations: d_0,
        FinishOperations: d_hr,
        PreRenameItem: d_pre3,
        PostRenameItem: d_post5,
        PreMoveItem: d_pre4,
        PostMoveItem: d_post6,
        PreCopyItem: d_pre4,
        PostCopyItem: d_post6,
        PreDeleteItem: d_pre_del,
        PostDeleteItem: d_post_del,
        PreNewItem: d_pre3,
        PostNewItem: d_post_new,
        UpdateProgress: d_prog,
        ResetTimer: d_0,
        PauseTimer: d_0,
        ResumeTimer: d_0,
    };

    const FILE_LIST_OR_READ_DATA: u32 = 0x0001;
    const FILE_SHARE_READ_WRITE: u32 = 0x0001 | 0x0002;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    const INVALID_HANDLE_VALUE: HANDLE = -1;

    type LockedRecycleEntry = (PathBuf, Option<(u32, u64)>, OwnedHandle);
    let mut pin_handles: Vec<LockedRecycleEntry> = Vec::with_capacity(targets.len());
    for (p, exp_opt) in targets {
        if std::fs::symlink_metadata(p).is_err() {
            continue;
        }
        let owned_h = unsafe {
            let wp = os_to_wide(p.as_os_str());
            let raw_h = CreateFileW(
                wp.as_ptr(),
                FILE_LIST_OR_READ_DATA,
                FILE_SHARE_READ_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                0,
            );
            let Some(oh) = OwnedHandle::new(raw_h) else {
                return Err(format!(
                    "无法锁定待回收文件句柄（可能正被独占占用）: {}",
                    p.display()
                ));
            };
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            if GetFileInformationByHandle(oh.raw(), &mut info) == 0 {
                return Err("无法读取待回收文件的句柄元数据".to_string());
            }
            if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                return Err("安全保护：拒绝对符号链接或目录联接执行删除".to_string());
            }
            let actual_id = (
                info.dwVolumeSerialNumber,
                ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64),
            );
            if let Some(exp) = exp_opt {
                if actual_id != *exp {
                    return Err("目标文件在删除前已被替换，已中止操作".to_string());
                }
            }
            oh
        };
        pin_handles.push((p.clone(), *exp_opt, owned_h));
    }

    if pin_handles.is_empty() {
        return Ok(false);
    }

    let _com = ComApartmentGuard::init_sta()?;

    unsafe {
        let mut pfo: *mut c_void = null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_OPERATION,
            null_mut(),
            1,
            &IID_IFILE_OPERATION,
            &mut pfo,
        );
        if hr < 0 || pfo.is_null() {
            return Err("无法初始化系统回收站服务 IFileOperation".to_string());
        }
        let fo = pfo as *mut IFileOperationObj;
        let _ = ((*(*fo).lpVtbl).SetOwnerWindow)(pfo, owner);
        if ((*(*fo).lpVtbl).SetOperationFlags)(pfo, RECYCLE_FLAGS) < 0 {
            ((*(*fo).lpVtbl).Release)(pfo);
            return Err("设置强制回收站保护标志失败".to_string());
        }

        let mut shell_items: Vec<*mut c_void> = Vec::with_capacity(pin_handles.len());
        let mut guarded_entries: Vec<GuardedDelEntry> = Vec::with_capacity(pin_handles.len());

        // 注意：若中途某项绑定失败，pin_handles 剩余未迭代项及 guarded_entries 内已接管项均由 OwnedHandle 自动 Drop 关闭句柄，100% 零泄漏！
        for (p, exp_opt, oh) in pin_handles {
            let wpath = os_to_wide(p.as_os_str());
            let mut psi: *mut c_void = null_mut();
            let hr_item =
                SHCreateItemFromParsingName(wpath.as_ptr(), null_mut(), &IID_ISHELL_ITEM, &mut psi);
            if hr_item < 0 || psi.is_null() {
                drop(oh);
                drop(guarded_entries);
                for si in shell_items {
                    ((*(*(si as *mut IUnknownObj)).lpVtbl).Release)(si);
                }
                ((*(*fo).lpVtbl).Release)(pfo);
                return Err(format!("无法绑定目标文件: {}", p.display()));
            }
            shell_items.push(psi);
            guarded_entries.push(GuardedDelEntry {
                root_item: psi,
                root_dir_prefix: None,
                expected_id: exp_opt,
                pin_handle: Some(oh),
                post_ok: false,
            });
        }

        let sink_raw = Box::into_raw(Box::new(DelProgressSink {
            lpVtbl: &DEL_VTBL,
            ref_count: std::sync::atomic::AtomicU32::new(1),
            entries: guarded_entries,
            identity_rejected: false,
        }));
        let mut cookie: u32 = 0;
        let hr_adv = ((*(*fo).lpVtbl).Advise)(pfo, sink_raw as *mut c_void, &mut cookie);
        if hr_adv < 0 {
            for ge in &mut (*sink_raw).entries {
                ge.pin_handle = None;
            }
            let _ = d_rel(sink_raw as *mut c_void);
            for si in shell_items {
                ((*(*(si as *mut IUnknownObj)).lpVtbl).Release)(si);
            }
            ((*(*fo).lpVtbl).Release)(pfo);
            return Err("注册回收站安全校验回调失败".to_string());
        }

        let mut hr_enqueue_ok = true;
        for &psi in &shell_items {
            if ((*(*fo).lpVtbl).DeleteItem)(pfo, psi, null_mut()) < 0 {
                hr_enqueue_ok = false;
                break;
            }
        }

        let mut hr_perf = -1;
        let mut hr_aborted = -1;
        let mut aborted: BOOL = 0;
        if hr_enqueue_ok {
            hr_perf = ((*(*fo).lpVtbl).PerformOperations)(pfo);
            hr_aborted = ((*(*fo).lpVtbl).GetAnyOperationsAborted)(pfo, &mut aborted);
        }

        let _ = ((*(*fo).lpVtbl).Unadvise)(pfo, cookie);
        let mut any_post_ok = false;
        let mut all_post_ok = true;
        for ge in &mut (*sink_raw).entries {
            ge.root_item = null_mut();
            ge.pin_handle = None;
            if ge.post_ok {
                any_post_ok = true;
            } else {
                all_post_ok = false;
            }
        }
        let rejected = (*sink_raw).identity_rejected;
        let _ = d_rel(sink_raw as *mut c_void);

        for si in shell_items {
            ((*(*(si as *mut IUnknownObj)).lpVtbl).Release)(si);
        }
        ((*(*fo).lpVtbl).Release)(pfo);

        if rejected {
            Err("安全拦截：目标文件身份已变化、不支持回收站或为重解析点，已中止删除".to_string())
        } else if hr_enqueue_ok && hr_perf == 0 && hr_aborted >= 0 && aborted == 0 && all_post_ok {
            Ok(true)
        } else if hr_aborted >= 0 && aborted != 0 {
            Ok(any_post_ok)
        } else {
            Err("未能确认全部项目安全移入回收站，请刷新检查文件状态".to_string())
        }
    }
}

pub fn shell_move_to_recycle_bin(
    owner: HWND,
    os_path: &OsStr,
    is_clsid: bool,
    expected_id: Option<(u32, u64)>,
) -> Result<bool, String> {
    if is_clsid {
        return Ok(false);
    }
    shell_move_multiple_to_recycle_bin(owner, &[(PathBuf::from(os_path), expected_id)])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopHostChain {
    pub explorer_pid: u32,
    pub host_hwnd: HWND,
    pub defview_hwnd: HWND,
    pub listview_hwnd: HWND,
}

fn hwnd_process_id(hwnd: HWND) -> u32 {
    if hwnd == 0 {
        return 0;
    }
    let mut pid: u32 = 0;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, &mut pid);
    }
    pid
}

fn is_pid_explorer(pid: u32) -> bool {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    if pid == 0 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut sz = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut sz) != 0;
        let _ = CloseHandle(h);
        if !ok || sz == 0 {
            return false;
        }
        let full = OsString::from_wide(&buf[..(sz as usize).min(buf.len())]);
        Path::new(&full)
            .file_name()
            .map(|n| n.eq_ignore_ascii_case("explorer.exe"))
            .unwrap_or(false)
    }
}

fn get_hwnd_class_name(hwnd: HWND) -> String {
    if hwnd == 0 {
        return String::new();
    }
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        String::new()
    } else {
        OsString::from_wide(&buf[..(n as usize).min(buf.len())])
            .to_string_lossy()
            .into_owned()
    }
}

unsafe fn probe_verified_desktop_host(
    hwnd: HWND,
    expected_shell_pid: Option<u32>,
) -> Option<DesktopHostChain> {
    if hwnd == 0 || IsWindow(hwnd) == 0 {
        return None;
    }
    let cls = get_hwnd_class_name(hwnd);
    if cls != "Progman" && cls != "WorkerW" {
        return None;
    }
    let pid = hwnd_process_id(hwnd);
    if pid == 0 {
        return None;
    }
    if let Some(exp_pid) = expected_shell_pid {
        if pid != exp_pid {
            return None;
        }
    } else if !is_pid_explorer(pid) {
        return None;
    }

    let def_cls = to_wide("SHELLDLL_DefView");
    let lv_cls = to_wide("SysListView32");
    let dv = FindWindowExW(hwnd, 0, def_cls.as_ptr(), null());
    if dv == 0 || hwnd_process_id(dv) != pid {
        return None;
    }
    let lv = FindWindowExW(dv, 0, lv_cls.as_ptr(), null());
    if lv == 0 || hwnd_process_id(lv) != pid {
        return None;
    }
    Some(DesktopHostChain {
        explorer_pid: pid,
        host_hwnd: hwnd,
        defview_hwnd: dv,
        listview_hwnd: lv,
    })
}

struct EnumDesktopCtx {
    expected_shell_pid: Option<u32>,
    found: Option<DesktopHostChain>,
}

unsafe extern "system" fn find_defview_host_proc(hwnd: HWND, lparam: isize) -> BOOL {
    let ctx = &mut *(lparam as *mut EnumDesktopCtx);
    if let Some(chain) = probe_verified_desktop_host(hwnd, ctx.expected_shell_pid) {
        ctx.found = Some(chain);
        return 0;
    }
    1
}

/// 严格基于 `GetShellWindow()` 验证当前活跃 Explorer Shell 进程与完整三层桌面窗口链
pub fn find_verified_desktop_chain() -> Option<DesktopHostChain> {
    unsafe {
        let shell_wnd = GetShellWindow();
        if shell_wnd == 0 {
            return None;
        }
        let shell_pid = hwnd_process_id(shell_wnd);
        if shell_pid == 0 || !is_pid_explorer(shell_pid) {
            return None;
        }

        if let Some(chain) = probe_verified_desktop_host(shell_wnd, Some(shell_pid)) {
            return Some(chain);
        }
        let prog_cls = to_wide("Progman");
        let progman = FindWindowW(prog_cls.as_ptr(), null());
        if progman != 0 && progman != shell_wnd {
            if let Some(chain) = probe_verified_desktop_host(progman, Some(shell_pid)) {
                return Some(chain);
            }
        }

        let mut ctx = EnumDesktopCtx {
            expected_shell_pid: Some(shell_pid),
            found: None,
        };
        let _ = EnumWindows(find_defview_host_proc, (&mut ctx as *mut EnumDesktopCtx) as isize);
        ctx.found
    }
}

pub fn find_desktop_host_hwnd() -> HWND {
    find_verified_desktop_chain()
        .map(|c| c.host_hwnd)
        .unwrap_or(0)
}

/// 直接读取 `SysListView32` 自身的 `WS_VISIBLE` 窗口样式位（不受父窗口状态影响且零跨进程阻塞）
pub fn is_listview_style_visible(lv: HWND) -> bool {
    if lv == 0 {
        return false;
    }
    unsafe { IsWindow(lv) != 0 && ((GetWindowLongPtrW(lv, GWL_STYLE) as u32) & WS_VISIBLE) != 0 }
}

pub fn are_native_desktop_icons_visible() -> Option<bool> {
    find_verified_desktop_chain().map(|c| is_listview_style_visible(c.listview_hwnd))
}

/// 先以 `SendMessageTimeoutW(WM_NULL, SMTO_ABORTIFHUNG)` 确认 Explorer 桌面线程活跃响应，
/// 优先调用同步 `ShowWindow`，若跨进程子窗口未即时变更样式则跟进 `ShowWindowAsync` 并短轮询核实最终状态
pub fn set_verified_listview_visible(chain: DesktopHostChain, want_visible: bool) -> bool {
    const SMTO_BLOCK_ABORT: u32 = 0x0001 | 0x0002; // SMTO_BLOCK | SMTO_ABORTIFHUNG
    unsafe {
        if find_verified_desktop_chain() != Some(chain) {
            return false;
        }
        if is_listview_style_visible(chain.listview_hwnd) == want_visible {
            return true;
        }
        let mut dummy: usize = 0;
        if SendMessageTimeoutW(
            chain.listview_hwnd,
            WM_NULL,
            0,
            0,
            SMTO_BLOCK_ABORT,
            600,
            &mut dummy,
        ) == 0
        {
            return false;
        }
        if find_verified_desktop_chain() != Some(chain) {
            return false;
        }
        let cmd = if want_visible { SW_SHOW } else { SW_HIDE };
        let _ = ShowWindow(chain.listview_hwnd, cmd);
        if find_verified_desktop_chain() == Some(chain)
            && is_listview_style_visible(chain.listview_hwnd) == want_visible
        {
            return true;
        }
        let _ = ShowWindowAsync(chain.listview_hwnd, cmd);
        for _ in 0..16 {
            std::thread::sleep(std::time::Duration::from_millis(15));
            if find_verified_desktop_chain() != Some(chain) {
                return false;
            }
            if is_listview_style_visible(chain.listview_hwnd) == want_visible {
                return true;
            }
        }
        find_verified_desktop_chain() == Some(chain)
            && is_listview_style_visible(chain.listview_hwnd) == want_visible
    }
}

fn takeover_record_path() -> PathBuf {
    get_app_data_dir().join("takeover_state.json")
}

/// 独占创建唯一临时文件并落盘同步后原子更新 `takeover_state.json`（预写日志 WAL，写入失败返回 `Err` 以阻止无凭证隐藏）
pub fn save_takeover_state_file(record: Option<(u32, HWND)>) -> Result<(), String> {
    use std::io::Write;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0001;

    let app_dir = get_app_data_dir();
    let _pin = PinnedDirGuard::open_no_reparse(&app_dir)?;
    let path = app_dir.join("takeover_state.json");

    match record {
        Some((pid, lv)) => {
            if path.exists() && is_reparse_point(&path).unwrap_or(true) {
                return Err("恢复凭证目标文件状态异常（重解析点）".to_string());
            }
            let content = format!(
                "{{\"explorer_pid\":{},\"listview_hwnd\":\"{}\"}}\n",
                pid, lv
            );
            let seq = WIN_API_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp = app_dir.join(format!(
                ".takeover_{}_{}.tmp",
                std::process::id(),
                seq
            ));
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|e| format!("无法独占创建恢复凭证临时文件: {}", e))?;
            if let Err(e) = f.write_all(content.as_bytes()).and_then(|_| f.sync_all()) {
                drop(f);
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("写入桌面恢复凭证失败: {}", e));
            }
            drop(f);
            let wtmp = os_to_wide(tmp.as_os_str());
            let wdst = os_to_wide(path.as_os_str());
            unsafe {
                if MoveFileExW(wtmp.as_ptr(), wdst.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 {
                    let err = GetLastError();
                    let _ = std::fs::remove_file(&tmp);
                    return Err(format!("提交桌面恢复凭证失败 (Win32 Error {})", err));
                }
            }
            Ok(())
        }
        None => {
            if path.exists() && !is_reparse_point(&path).unwrap_or(true) {
                let _ = std::fs::remove_file(&path);
            }
            Ok(())
        }
    }
}

/// 启动时检查上次异常退出遗留的接管记录：只要 Explorer 实例与 ListView 句柄仍匹配，无条件保留并继承恢复责任（兼容迟到异步隐藏）
pub fn load_matching_takeover_state(chain: DesktopHostChain) -> bool {
    let path = takeover_record_path();
    let Ok(txt) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(val) = crate::json::parse_json(&txt) else {
        let _ = std::fs::remove_file(&path);
        return false;
    };
    let Some(obj) = val.as_obj() else {
        let _ = std::fs::remove_file(&path);
        return false;
    };
    let saved_pid = obj
        .get("explorer_pid")
        .and_then(|v| v.as_u32_exact())
        .filter(|&p| p > 0);
    let saved_lv = obj
        .get("listview_hwnd")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<isize>().ok())
        .filter(|&h| h != 0);
    if saved_pid == Some(chain.explorer_pid) && saved_lv == Some(chain.listview_hwnd) {
        true
    } else {
        let _ = std::fs::remove_file(&path);
        false
    }
}

struct GlobalMemGuard(HANDLE);
impl GlobalMemGuard {
    fn raw(&self) -> HANDLE {
        self.0
    }
    fn into_raw(mut self) -> HANDLE {
        let h = self.0;
        self.0 = 0;
        h
    }
}
impl Drop for GlobalMemGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = GlobalFree(self.0);
            }
        }
    }
}

struct ClipboardSessionGuard;
impl ClipboardSessionGuard {
    unsafe fn open(owner: HWND) -> Option<Self> {
        if OpenClipboard(owner) != 0 {
            Some(Self)
        } else {
            None
        }
    }
}
impl Drop for ClipboardSessionGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub const MAX_HDROP_FILES: usize = 512;
pub const MAX_SINGLE_PATH_WCHARS: usize = 4096;
pub const MAX_TOTAL_HDROP_WCHARS: usize = 131_072;

/// 将单个或多个真实文件以标准 `CF_HDROP` 多路径格式写入系统剪贴板（读写限额严格对称，超限明确报错不静默截断）
pub fn copy_files_to_clipboard_hdrop(owner: HWND, paths: &[PathBuf]) -> Result<(), String> {
    const MAX_CLIP_BYTES: usize = 512 * 1024;
    if paths.is_empty() {
        return Err("没有可复制的文件".to_string());
    }
    if paths.len() > MAX_HDROP_FILES {
        return Err(format!(
            "单次复制项目数 ({}) 超出安全上限 ({})",
            paths.len(),
            MAX_HDROP_FILES
        ));
    }
    let mut wide: Vec<u16> = Vec::with_capacity(paths.len() * 64 + 2);
    let mut total_path_wchars = 0usize;
    for path in paths {
        if !path.is_absolute() || std::fs::symlink_metadata(path).is_err() {
            return Err(format!("待复制的目标文件不存在或不可访问: {}", path.display()));
        }
        let seg: Vec<u16> = path.as_os_str().encode_wide().collect();
        if seg.is_empty() || seg.contains(&0) {
            return Err("文件路径包含无效的空字符".to_string());
        }
        if seg.len() > MAX_SINGLE_PATH_WCHARS {
            return Err(format!("单条文件路径长度超出系统安全上限: {}", path.display()));
        }
        total_path_wchars = total_path_wchars
            .checked_add(seg.len())
            .filter(|&n| n <= MAX_TOTAL_HDROP_WCHARS)
            .ok_or_else(|| "选中的文件路径总字符数超出剪贴板安全上限".to_string())?;
        wide.extend_from_slice(&seg);
        wide.push(0);
    }
    wide.push(0); // 列表末尾双 NUL 终止符

    let header_sz = std::mem::size_of::<DROPFILES>();
    let wide_bytes = wide
        .len()
        .checked_mul(2)
        .ok_or_else(|| "路径字节长度溢出".to_string())?;
    let total_bytes = header_sz
        .checked_add(wide_bytes)
        .filter(|&n| n <= MAX_CLIP_BYTES)
        .ok_or_else(|| "选中的文件路径总长度超出剪贴板安全容量上限".to_string())?;

    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, total_bytes);
        if hmem == 0 {
            return Err("分配剪贴板全局内存失败".to_string());
        }
        let mem_guard = GlobalMemGuard(hmem);
        let ptr = GlobalLock(mem_guard.raw()) as *mut u8;
        if ptr.is_null() {
            return Err("锁定剪贴板全局内存失败".to_string());
        }
        let df = DROPFILES {
            pFiles: header_sz as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: 0,
            fWide: 1,
        };
        std::ptr::copy_nonoverlapping(&df as *const DROPFILES as *const u8, ptr, header_sz);
        std::ptr::copy_nonoverlapping(
            wide.as_ptr() as *const u8,
            ptr.add(header_sz),
            wide_bytes,
        );
        let _ = GlobalUnlock(mem_guard.raw());

        if owner == 0 || IsWindow(owner) == 0 {
            return Err("无效的剪贴板宿主窗口句柄，已取消写入保护原剪贴板内容".to_string());
        }
        let Some(_clip) = ClipboardSessionGuard::open(owner) else {
            return Err("系统剪贴板正被其他程序占用，请稍后重试".to_string());
        };
        if EmptyClipboard() == 0 {
            return Err("无法接管清空系统剪贴板，原有内容未受影响".to_string());
        }
        if SetClipboardData(CF_HDROP, mem_guard.raw()) == 0 {
            return Err("写入系统剪贴板失败（原有剪贴板内容已被清空）".to_string());
        }
        let _ = mem_guard.into_raw();
        Ok(())
    }
}

pub fn copy_file_to_clipboard_hdrop(owner: HWND, path: &Path) -> Result<(), String> {
    copy_files_to_clipboard_hdrop(owner, &[path.to_path_buf()])
}

/// 校验 `DROPFILES` 内存块结构并有界提取路径，同时返回 `was_truncated` 指示是否存在超限截断或非法跳过项
pub unsafe fn extract_bounded_hdrop_paths_checked(hdrop: HDROP) -> (Vec<PathBuf>, bool) {
    const MAX_HDROP_BLOB_BYTES: usize = 1024 * 1024;

    if hdrop == 0 {
        return (Vec::new(), false);
    }
    let blob_sz = GlobalSize(hdrop);
    let hdr_sz = std::mem::size_of::<DROPFILES>();
    if blob_sz < hdr_sz + 2 || blob_sz > MAX_HDROP_BLOB_BYTES {
        return (Vec::new(), blob_sz > MAX_HDROP_BLOB_BYTES);
    }
    let base_ptr = GlobalLock(hdrop) as *const u8;
    if base_ptr.is_null() {
        return (Vec::new(), false);
    }
    let hdr = std::ptr::read_unaligned(base_ptr as *const DROPFILES);
    let p_files = hdr.pFiles as usize;
    let is_wide = hdr.fWide != 0;
    let payload_valid = if p_files < hdr_sz || p_files >= blob_sz {
        false
    } else if is_wide {
        if !p_files.is_multiple_of(2) || blob_sz < p_files + 4 {
            false
        } else {
            let tail = std::slice::from_raw_parts(base_ptr.add(p_files), blob_sz - p_files);
            let u16_cnt = tail.len() / 2;
            let mut prev_zero = false;
            let mut has_double_nul = false;
            for idx in 0..u16_cnt {
                let ch = u16::from_le_bytes([tail[idx * 2], tail[idx * 2 + 1]]);
                if ch == 0 {
                    if prev_zero || idx == 0 {
                        has_double_nul = idx > 0 || (u16_cnt >= 2 && tail[2] == 0 && tail[3] == 0);
                        if has_double_nul {
                            break;
                        }
                    }
                    prev_zero = true;
                } else {
                    prev_zero = false;
                }
            }
            has_double_nul
        }
    } else if blob_sz < p_files + 2 {
        false
    } else {
        let tail = std::slice::from_raw_parts(base_ptr.add(p_files), blob_sz - p_files);
        tail.windows(2).any(|w| w[0] == 0 && w[1] == 0)
    };
    let _ = GlobalUnlock(hdrop);
    if !payload_valid {
        return (Vec::new(), false);
    }

    let mut raw_paths = Vec::new();
    let raw_count = DragQueryFileW(hdrop, 0xFFFF_FFFF, null_mut(), 0) as usize;
    let mut truncated = raw_count > MAX_HDROP_FILES;
    let count = raw_count.min(MAX_HDROP_FILES) as u32;
    let mut total_wchars = 0usize;

    for i in 0..count {
        let len = DragQueryFileW(hdrop, i, null_mut(), 0);
        if len == 0 || (len as usize) > MAX_SINGLE_PATH_WCHARS {
            truncated = true;
            continue;
        }
        let Some(cch_buf) = len.checked_add(1) else {
            truncated = true;
            continue;
        };
        let Some(next_total) = total_wchars.checked_add(len as usize) else {
            truncated = true;
            break;
        };
        if next_total > MAX_TOTAL_HDROP_WCHARS {
            truncated = true;
            break;
        }
        let mut buf = vec![0u16; cch_buf as usize];
        let actual = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), cch_buf) as usize;
        if actual > 0 && actual <= (len as usize) {
            total_wchars = next_total;
            let os = OsString::from_wide(&buf[..actual]);
            raw_paths.push(PathBuf::from(os));
        }
    }
    (raw_paths, truncated)
}

pub unsafe fn extract_bounded_hdrop_paths(hdrop: HDROP) -> Vec<PathBuf> {
    extract_bounded_hdrop_paths_checked(hdrop).0
}

/// 读取 `WM_DROPFILES` 在栅栏窗口内的松手客户区坐标（必须在 `DragFinish` 前调用）
pub unsafe fn query_hdrop_client_point(hdrop: HDROP) -> Option<POINT> {
    if hdrop == 0 {
        return None;
    }
    let mut pt = POINT::default();
    if DragQueryPoint(hdrop, &mut pt) != 0 {
        Some(pt)
    } else {
        None
    }
}

/// 从系统剪贴板有界读取 `CF_HDROP` 文件列表并返回是否发生超限截断
pub fn read_clipboard_hdrop_files_checked(owner: HWND) -> (Vec<PathBuf>, bool) {
    let (raw_candidates, truncated) = unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) == 0 || owner == 0 || IsWindow(owner) == 0 {
            return (Vec::new(), false);
        }
        let Some(_clip) = ClipboardSessionGuard::open(owner) else {
            return (Vec::new(), false);
        };
        let hdrop = GetClipboardData(CF_HDROP);
        extract_bounded_hdrop_paths_checked(hdrop)
    }; // `_clip` 在此处 Drop，立即调用 CloseClipboard() 释放系统全局剪贴板！

    let valid = raw_candidates
        .into_iter()
        .filter(|p| p.is_absolute() && std::fs::symlink_metadata(p).is_ok())
        .collect();
    (valid, truncated)
}

pub fn read_clipboard_hdrop_files(owner: HWND) -> Vec<PathBuf> {
    read_clipboard_hdrop_files_checked(owner).0
}

/// 将外部文件真实移入或复制到目标桌面/门户目录：
/// - 同目录移动直接判为无操作；拒绝将文件夹移入或复制到其自身或子孙目录；
/// - 同卷移动采用不带覆盖标志的 `MoveFileExW(..., 0)` 原子防覆盖改名；
/// - 跨卷移动或复制采用 `IFileOperation` + `IFileOperationProgressSink` 读取真实创建的 `IShellItem` 路径与单项 `HRESULT`。
pub fn transfer_file_into_container_dir(
    src: &Path,
    dst_dir: &Path,
    move_item: bool,
) -> Result<PathBuf, String> {
    const ERROR_NOT_SAME_DEVICE: u32 = 17;
    const ERROR_FILE_EXISTS: u32 = 80;
    const ERROR_ALREADY_EXISTS: u32 = 183;

    if !src.is_absolute()
        || !dst_dir.is_absolute()
        || std::fs::symlink_metadata(src).is_err()
        || !dst_dir.is_dir()
    {
        return Err("源文件或目标容器目录不存在".to_string());
    }

    if is_reparse_point(dst_dir)? {
        return Err("安全拦截：拒绝向符号链接或目录联接目标移动文件".to_string());
    }
    let dst_dir_id = get_file_identity(dst_dir, false)
        .ok_or_else(|| "无法核实目标容器目录身份".to_string())?;
    if move_item {
        if let Some(src_parent_id) = src.parent().and_then(|p| get_file_identity(p, false)) {
            if src_parent_id == dst_dir_id {
                return Ok(src.to_path_buf());
            }
        }
    }

    if src.is_dir() {
        if let (Ok(canon_src), Ok(canon_dst)) =
            (std::fs::canonicalize(src), std::fs::canonicalize(dst_dir))
        {
            if canon_dst == canon_src || canon_dst.starts_with(&canon_src) {
                return Err("不能将文件夹移动或复制到其自身或子目录中".to_string());
            }
        }
    }

    let orig_leaf_os = src
        .file_name()
        .map(|s| s.to_os_string())
        .ok_or_else(|| "无效的源文件名".to_string())?;
    let orig_wide: Vec<u16> = orig_leaf_os.encode_wide().collect();
    if orig_wide.is_empty() || orig_wide.len() > 240 {
        return Err("源文件名称长度超出合法范围".to_string());
    }
    if let Some(valid_str) = orig_leaf_os.to_str() {
        validate_windows_leaf_name(valid_str)?;
    } else if orig_wide.iter().any(|&u| {
        u < 0x20
            || matches!(
                u,
                0x5C | 0x2F | 0x3A | 0x2A | 0x3F | 0x22 | 0x3C | 0x3E | 0x7C
            )
    }) || matches!(orig_wide.last(), Some(0x20 | 0x2E))
    {
        return Err("源文件名称包含非法路径分隔符、控制字符或尾随点/空格".to_string());
    }

    let is_dir_only = std::fs::symlink_metadata(src)
        .map(|m| m.is_dir())
        .unwrap_or(false);
    let (stem_wide, ext_wide): (Vec<u16>, Vec<u16>) = if is_dir_only {
        (orig_wide.clone(), Vec::new())
    } else if let Some(dot_pos) = orig_wide.iter().rposition(|&u| u == (b'.' as u16)) {
        if dot_pos > 0 {
            (orig_wide[..dot_pos].to_vec(), orig_wide[dot_pos..].to_vec())
        } else {
            (orig_wide.clone(), Vec::new())
        }
    } else {
        (orig_wide.clone(), Vec::new())
    };

    if move_item {
        let mut cross_device = false;
        let wsrc = os_to_wide(src.as_os_str());
        for seq in 1u32..=999 {
            let cand_leaf_os = if seq == 1 {
                orig_leaf_os.clone()
            } else {
                let mut cw = Vec::with_capacity(stem_wide.len() + ext_wide.len() + 8);
                cw.extend_from_slice(&stem_wide);
                for b in format!(" ({})", seq).encode_utf16() {
                    cw.push(b);
                }
                cw.extend_from_slice(&ext_wide);
                if cw.len() > 240 {
                    return Err("冲突重命名后的文件名长度超出上限".to_string());
                }
                OsString::from_wide(&cw)
            };
            let cand_dst = dst_dir.join(&cand_leaf_os);
            let wdst = os_to_wide(cand_dst.as_os_str());
            unsafe {
                // dwFlags = 0：严禁覆盖任何既有目标文件；仅在明确的跨卷错误 ERROR_NOT_SAME_DEVICE 上转入 IFileOperation
                if MoveFileExW(wsrc.as_ptr(), wdst.as_ptr(), 0) != 0 {
                    return Ok(cand_dst);
                }
                let err = GetLastError();
                if err == ERROR_FILE_EXISTS || err == ERROR_ALREADY_EXISTS {
                    continue;
                }
                if err == ERROR_NOT_SAME_DEVICE {
                    cross_device = true;
                    break;
                }
                return Err(format!("移动文件失败 (Win32 Error {})", err));
            }
        }
        if !cross_device {
            return Err("同名文件超过 999 个，已取消移动".to_string());
        }
    }

    // 跨卷移动或文件/文件夹复制：通过 IFileOperation + IFileOperationProgressSink 精确读取真实目标路径
    #[repr(C)]
    struct IFileOperationVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        Advise: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut u32) -> HRESULT,
        Unadvise: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
        SetOperationFlags: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
        SetProgressMessage: usize,
        SetProgressDialog: usize,
        SetProperties: usize,
        SetOwnerWindow: unsafe extern "system" fn(*mut c_void, HWND) -> HRESULT,
        ApplyPropertiesToItem: usize,
        ApplyPropertiesToItems: usize,
        RenameItem: usize,
        RenameItems: usize,
        MoveItem: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *mut c_void,
            *const u16,
            *mut c_void,
        ) -> HRESULT,
        MoveItems: usize,
        CopyItem: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *mut c_void,
            *const u16,
            *mut c_void,
        ) -> HRESULT,
        CopyItems: usize,
        DeleteItem: usize,
        DeleteItems: usize,
        NewItem: usize,
        PerformOperations: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        GetAnyOperationsAborted: unsafe extern "system" fn(*mut c_void, *mut BOOL) -> HRESULT,
    }
    #[repr(C)]
    struct IFileOperationObj {
        lpVtbl: *const IFileOperationVtbl,
    }
    #[repr(C)]
    struct IShellItemVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        BindToHandler: usize,
        GetParent: usize,
        GetDisplayName: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> HRESULT,
        GetAttributes: usize,
        Compare: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut i32) -> HRESULT,
    }
    #[repr(C)]
    struct IShellItemObj {
        lpVtbl: *const IShellItemVtbl,
    }
    #[repr(C)]
    struct IUnknownVtbl {
        QueryInterface: usize,
        AddRef: usize,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
    }
    #[repr(C)]
    struct IUnknownObj {
        lpVtbl: *const IUnknownVtbl,
    }

    #[repr(C)]
    struct IFileOperationProgressSinkVtbl {
        QueryInterface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
        Release: unsafe extern "system" fn(*mut c_void) -> u32,
        StartOperations: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        FinishOperations: unsafe extern "system" fn(*mut c_void, HRESULT) -> HRESULT,
        PreRenameItem:
            unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *const u16) -> HRESULT,
        PostRenameItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *const u16,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        PreMoveItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
        ) -> HRESULT,
        PostMoveItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        PreCopyItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
        ) -> HRESULT,
        PostCopyItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *mut c_void,
            *const u16,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        PreDeleteItem: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> HRESULT,
        PostDeleteItem:
            unsafe extern "system" fn(*mut c_void, u32, *mut c_void, HRESULT, *mut c_void) -> HRESULT,
        PreNewItem:
            unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *const u16) -> HRESULT,
        PostNewItem: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *mut c_void,
            *const u16,
            *const u16,
            u32,
            HRESULT,
            *mut c_void,
        ) -> HRESULT,
        UpdateProgress: unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT,
        ResetTimer: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        PauseTimer: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        ResumeTimer: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    }

    #[repr(C)]
    struct FileOpProgressSink {
        lpVtbl: *const IFileOperationProgressSinkVtbl,
        ref_count: std::sync::atomic::AtomicU32,
        root_src_item: *mut c_void,
        item_hr: Option<HRESULT>,
        created_path: Option<PathBuf>,
    }

    const IID_IUNKNOWN: GUID = GUID {
        Data1: 0x00000000,
        Data2: 0x0000,
        Data3: 0x0000,
        Data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IFILE_OPERATION_PROGRESS_SINK: GUID = GUID {
        Data1: 0x04B0F1A7,
        Data2: 0x9490,
        Data3: 0x44BC,
        Data4: [0x96, 0xE1, 0x42, 0x96, 0xA3, 0x12, 0x52, 0xE2],
    };
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;

    fn guid_eq(a: &GUID, b: &GUID) -> bool {
        a.Data1 == b.Data1 && a.Data2 == b.Data2 && a.Data3 == b.Data3 && a.Data4 == b.Data4
    }

    unsafe extern "system" fn sink_qi(
        this: *mut c_void,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        if ppv.is_null() {
            return 0x8000_4003u32 as i32; // E_POINTER
        }
        if !riid.is_null()
            && (guid_eq(&*riid, &IID_IUNKNOWN)
                || guid_eq(&*riid, &IID_IFILE_OPERATION_PROGRESS_SINK))
        {
            *ppv = this;
            let _ = sink_add_ref(this);
            0
        } else {
            *ppv = null_mut();
            0x8000_4002u32 as i32 // E_NOINTERFACE
        }
    }
    unsafe extern "system" fn sink_add_ref(this: *mut c_void) -> u32 {
        let s = &*(this as *const FileOpProgressSink);
        s.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "system" fn sink_release(this: *mut c_void) -> u32 {
        let s = &*(this as *const FileOpProgressSink);
        let prev = s.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut FileOpProgressSink));
            0
        } else {
            prev - 1
        }
    }
    unsafe extern "system" fn sink_noop0(_: *mut c_void) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_noop_hr(_: *mut c_void, _: HRESULT) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_pre_ren(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *const u16,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_post_ren(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *const u16,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_pre_xfer(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *mut c_void,
        _: *const u16,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_post_xfer(
        this: *mut c_void,
        _flags: u32,
        item: *mut c_void,
        _dst_folder: *mut c_void,
        _new_name: *const u16,
        hr_xfer: HRESULT,
        psi_created: *mut c_void,
    ) -> HRESULT {
        const SICHINT_CANONICAL: u32 = 0x1000_0000;
        let s = &mut *(this as *mut FileOpProgressSink);
        if item.is_null() || s.root_src_item.is_null() {
            return 0;
        }
        // 仅记录入队顶层源条目自身的最终状态与新路径，忽略目录操作期间子项触发的中间回调
        let si_src = item as *mut IShellItemObj;
        let mut cmp_order: i32 = -1;
        if ((*(*si_src).lpVtbl).Compare)(item, s.root_src_item, SICHINT_CANONICAL, &mut cmp_order)
            != 0
            || cmp_order != 0
        {
            return 0;
        }
        s.item_hr = Some(hr_xfer);
        s.created_path = None;
        if hr_xfer >= 0 && !psi_created.is_null() {
            let si = psi_created as *mut IShellItemObj;
            let mut psz: *mut u16 = null_mut();
            if ((*(*si).lpVtbl).GetDisplayName)(psi_created, SIGDN_FILESYSPATH, &mut psz) >= 0
                && !psz.is_null()
            {
                let mut len = 0usize;
                while *psz.add(len) != 0 {
                    len += 1;
                }
                let os = OsString::from_wide(std::slice::from_raw_parts(psz, len));
                CoTaskMemFree(psz as *mut c_void);
                s.created_path = Some(PathBuf::from(os));
            }
        }
        0
    }
    unsafe extern "system" fn sink_pre_del(_: *mut c_void, _: u32, _: *mut c_void) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_post_del(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_post_new(
        _: *mut c_void,
        _: u32,
        _: *mut c_void,
        _: *const u16,
        _: *const u16,
        _: u32,
        _: HRESULT,
        _: *mut c_void,
    ) -> HRESULT {
        0
    }
    unsafe extern "system" fn sink_prog(_: *mut c_void, _: u32, _: u32) -> HRESULT {
        0
    }

    static SINK_VTBL: IFileOperationProgressSinkVtbl = IFileOperationProgressSinkVtbl {
        QueryInterface: sink_qi,
        AddRef: sink_add_ref,
        Release: sink_release,
        StartOperations: sink_noop0,
        FinishOperations: sink_noop_hr,
        PreRenameItem: sink_pre_ren,
        PostRenameItem: sink_post_ren,
        PreMoveItem: sink_pre_xfer,
        PostMoveItem: sink_post_xfer,
        PreCopyItem: sink_pre_xfer,
        PostCopyItem: sink_post_xfer,
        PreDeleteItem: sink_pre_del,
        PostDeleteItem: sink_post_del,
        PreNewItem: sink_pre_ren,
        PostNewItem: sink_post_new,
        UpdateProgress: sink_prog,
        ResetTimer: sink_noop0,
        PauseTimer: sink_noop0,
        ResumeTimer: sink_noop0,
    };

    const CLSID_FILE_OPERATION: GUID = GUID {
        Data1: 0x3AD05575,
        Data2: 0x8857,
        Data3: 0x4850,
        Data4: [0x92, 0x77, 0x11, 0xB8, 0x5B, 0xDB, 0x8E, 0x09],
    };
    const IID_IFILE_OPERATION: GUID = GUID {
        Data1: 0x947AAB5F,
        Data2: 0x0A5C,
        Data3: 0x4C13,
        Data4: [0xB4, 0xD6, 0x4B, 0xF7, 0x83, 0x6F, 0xC9, 0xF8],
    };
    const IID_ISHELL_ITEM: GUID = GUID {
        Data1: 0x43826D1E,
        Data2: 0xE718,
        Data3: 0x42EE,
        Data4: [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE],
    };

    let _com = ComApartmentGuard::init_sta()?;
    unsafe {
        let mut pfo: *mut c_void = null_mut();
        if CoCreateInstance(
            &CLSID_FILE_OPERATION,
            null_mut(),
            1,
            &IID_IFILE_OPERATION,
            &mut pfo,
        ) < 0
            || pfo.is_null()
        {
            return Err("初始化 IFileOperation 失败".to_string());
        }
        let fo = pfo as *mut IFileOperationObj;
        // FOF_RENAMEONCOLLISION (0x0008) | FOF_ALLOWUNDO (0x0040)
        if ((*(*fo).lpVtbl).SetOperationFlags)(pfo, 0x0008 | 0x0040) < 0 {
            ((*(*fo).lpVtbl).Release)(pfo);
            return Err("设置 IFileOperation 冲突重命名标志失败".to_string());
        }

        let wsrc = os_to_wide(src.as_os_str());
        let wdst_dir = os_to_wide(dst_dir.as_os_str());
        let wnew_name = os_to_wide(orig_leaf_os.as_os_str());

        let mut psi_src: *mut c_void = null_mut();
        let mut psi_dst: *mut c_void = null_mut();
        let ok_src =
            SHCreateItemFromParsingName(wsrc.as_ptr(), null_mut(), &IID_ISHELL_ITEM, &mut psi_src)
                >= 0
                && !psi_src.is_null();
        let ok_dst = SHCreateItemFromParsingName(
            wdst_dir.as_ptr(),
            null_mut(),
            &IID_ISHELL_ITEM,
            &mut psi_dst,
        ) >= 0
            && !psi_dst.is_null();
        if !ok_src || !ok_dst {
            if !psi_src.is_null() {
                ((*(*(psi_src as *mut IUnknownObj)).lpVtbl).Release)(psi_src);
            }
            if !psi_dst.is_null() {
                ((*(*(psi_dst as *mut IUnknownObj)).lpVtbl).Release)(psi_dst);
            }
            ((*(*fo).lpVtbl).Release)(pfo);
            return Err("无法解析源文件或目标容器 Shell 条目".to_string());
        }

        let sink_raw = Box::into_raw(Box::new(FileOpProgressSink {
            lpVtbl: &SINK_VTBL,
            ref_count: std::sync::atomic::AtomicU32::new(1),
            root_src_item: psi_src,
            item_hr: None,
            created_path: None,
        }));
        let mut cookie: u32 = 0;
        let hr_adv = ((*(*fo).lpVtbl).Advise)(pfo, sink_raw as *mut c_void, &mut cookie);
        if hr_adv < 0 {
            let _ = sink_release(sink_raw as *mut c_void);
            ((*(*(psi_src as *mut IUnknownObj)).lpVtbl).Release)(psi_src);
            ((*(*(psi_dst as *mut IUnknownObj)).lpVtbl).Release)(psi_dst);
            ((*(*fo).lpVtbl).Release)(pfo);
            return Err("绑定文件操作进度监听器失败".to_string());
        }

        let hr_q = if move_item {
            ((*(*fo).lpVtbl).MoveItem)(pfo, psi_src, psi_dst, wnew_name.as_ptr(), null_mut())
        } else {
            ((*(*fo).lpVtbl).CopyItem)(pfo, psi_src, psi_dst, wnew_name.as_ptr(), null_mut())
        };
        let mut hr_op = -1;
        let mut hr_aborted = -1;
        let mut aborted: BOOL = 0;
        if hr_q >= 0 {
            hr_op = ((*(*fo).lpVtbl).PerformOperations)(pfo);
            hr_aborted = ((*(*fo).lpVtbl).GetAnyOperationsAborted)(pfo, &mut aborted);
        }

        let _ = ((*(*fo).lpVtbl).Unadvise)(pfo, cookie);
        (*sink_raw).root_src_item = null_mut();
        ((*(*(psi_src as *mut IUnknownObj)).lpVtbl).Release)(psi_src);
        ((*(*(psi_dst as *mut IUnknownObj)).lpVtbl).Release)(psi_dst);
        ((*(*fo).lpVtbl).Release)(pfo);

        let final_item_hr = (*sink_raw).item_hr;
        let final_created = (*sink_raw).created_path.take();
        let _ = sink_release(sink_raw as *mut c_void);

        if hr_q >= 0
            && hr_op >= 0
            && hr_aborted >= 0
            && aborted == 0
            && matches!(final_item_hr, Some(hr) if hr >= 0)
        {
            if let Some(actual_dst) = final_created.filter(|p| p.exists()) {
                return Ok(actual_dst);
            }
        }
        if hr_aborted >= 0 && aborted != 0 {
            Err("文件操作已被用户取消或跳过".to_string())
        } else {
            Err("转移文件至容器目录失败或被跳过".to_string())
        }
    }
}

/// 基于真实系统安装与运行时目录环境变量组件前缀判断：拖入此类 `.exe` 时创建快捷方式而非移走可执行程序本体
pub fn should_create_shortcut_instead_of_move(src: &Path) -> bool {
    let is_exe = src
        .extension()
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);
    if !is_exe {
        return false;
    }
    let canon_src = std::fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    for var_name in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "SystemRoot",
        "windir",
        "LOCALAPPDATA",
        "APPDATA",
    ] {
        if let Some(val) = std::env::var_os(var_name) {
            let root = PathBuf::from(val);
            let canon_root = std::fs::canonicalize(&root).unwrap_or(root);
            if canon_src.starts_with(&canon_root) {
                return true;
            }
        }
    }
    false
}

/// 基于已打开句柄的 `SetFileInformationByHandle(FileRenameInfo, ReplaceIfExists=FALSE)` 执行零竞态重命名：
/// 在同一内核文件句柄上直接校验非重解析点与预期文件身份，彻底消除关闭句柄后按路径改名的 TOCTOU 替换窗口
pub fn rename_real_desktop_file(
    old_path: &Path,
    expected_id: Option<(u32, u64)>,
    new_display_name: &str,
) -> Result<PathBuf, String> {
    const DELETE_ACCESS: u32 = 0x0001_0000;
    const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;
    const FILE_SHARE_ALL: u32 = 0x0001 | 0x0002 | 0x0004;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    const FILE_RENAME_INFO_CLASS: i32 = 3;
    const INVALID_HANDLE_VALUE: HANDLE = -1;

    struct FileHandleGuard(HANDLE);
    impl Drop for FileHandleGuard {
        fn drop(&mut self) {
            if self.0 != 0 && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    let trimmed = new_display_name.trim();
    if trimmed.is_empty() {
        return Err("名称不能为空".to_string());
    }
    let parent = old_path
        .parent()
        .ok_or_else(|| "无法解析父目录".to_string())?;

    unsafe {
        let wold = os_to_wide(old_path.as_os_str());
        let h = CreateFileW(
            wold.as_ptr(),
            DELETE_ACCESS | SYNCHRONIZE_ACCESS,
            FILE_SHARE_ALL,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            0,
        );
        if h == 0 || h == INVALID_HANDLE_VALUE {
            return Err("无法以重命名权限打开原文件（可能已被占用或移走）".to_string());
        }
        let _h_guard = FileHandleGuard(h);

        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if GetFileInformationByHandle(h, &mut info) == 0 {
            return Err("无法读取原文件句柄信息".to_string());
        }
        if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err("安全保护：不支持直接重命名符号链接或目录联接".to_string());
        }
        let cur_id = (
            info.dwVolumeSerialNumber,
            ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64),
        );
        if let Some(exp) = expected_id {
            if cur_id != exp {
                return Err("原文件在输入期间已被替换，已中止重命名保护数据".to_string());
            }
        }

        let is_dir = (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
        let old_ext = if is_dir {
            String::new()
        } else {
            old_path
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default()
        };

        let need_append_ext = !is_dir
            && !old_ext.is_empty()
            && (((old_ext.eq_ignore_ascii_case(".lnk") || old_ext.eq_ignore_ascii_case(".url"))
                && !trimmed.to_lowercase().ends_with(&old_ext.to_lowercase()))
                || !trimmed.contains('.'));
        let final_file_name = if need_append_ext {
            format!("{}{}", trimmed, old_ext)
        } else {
            trimmed.to_string()
        };
        validate_windows_leaf_name(&final_file_name)?;

        let dst = parent.join(&final_file_name);
        if dst.as_os_str() == old_path.as_os_str() {
            return Ok(dst);
        }
        if let Some(existing_dst_id) = get_file_identity(&dst, false) {
            if existing_dst_id != cur_id {
                return Err("目标名称已存在，请换一个名称".to_string());
            }
        }

        let wide_dst: Vec<u16> = dst.as_os_str().encode_wide().collect();
        let name_bytes_len = wide_dst
            .len()
            .checked_mul(2)
            .filter(|&n| n > 0 && n <= 32_768)
            .ok_or_else(|| "目标路径长度超出系统上限".to_string())?;

        // Win64 FILE_RENAME_INFO 精确内存布局：
        // [0..4] ReplaceIfExists = 0 (FALSE)
        // [4..8] 对齐填充 = 0
        // [8..16] RootDirectory = 0 (NULL)
        // [16..20] FileNameLength (UTF-16 字节数，不含末尾 NUL)
        // [20..20 + name_bytes_len] FileName UTF-16
        // [20 + name_bytes_len..22 + name_bytes_len] NUL 结尾
        let total_sz = (22 + name_bytes_len).max(24);
        let mut rename_buf = vec![0u8; total_sz];
        rename_buf[16..20].copy_from_slice(&(name_bytes_len as u32).to_ne_bytes());
        std::ptr::copy_nonoverlapping(
            wide_dst.as_ptr() as *const u8,
            rename_buf.as_mut_ptr().add(20),
            name_bytes_len,
        );

        if SetFileInformationByHandle(
            h,
            FILE_RENAME_INFO_CLASS,
            rename_buf.as_ptr() as *const c_void,
            rename_buf.len() as u32,
        ) != 0
        {
            Ok(dst)
        } else {
            let err = GetLastError();
            if err == 80 || err == 183 {
                Err("目标名称已存在，请换一个名称".to_string())
            } else {
                Err(format!("重命名文件失败 (Win32 Error {})", err))
            }
        }
    }
}

/// 在指定桌面或门户目录中独占创建真实文件夹或文本文档（严格校验名称，仅对 `AlreadyExists` 有界顺延重试）
pub fn create_new_real_item_in_dir(
    dir: &Path,
    base_name: &str,
    is_folder: bool,
) -> Result<PathBuf, String> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("目标容器目录不存在或不可访问".to_string());
    }
    let trimmed = base_name.trim();
    validate_windows_leaf_name(trimmed)?;

    if is_folder {
        for seq in 1u32..=999 {
            let leaf = if seq == 1 {
                trimmed.to_string()
            } else {
                format!("{} ({})", trimmed, seq)
            };
            validate_windows_leaf_name(&leaf)?;
            let cand = dir.join(&leaf);
            match std::fs::create_dir(&cand) {
                Ok(()) => return Ok(cand),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("新建文件夹失败: {}", e)),
            }
        }
        Err("同名文件夹超过 999 个，请指定其他名称".to_string())
    } else {
        let (stem, ext) = if trimmed.len() > 4 && trimmed.to_lowercase().ends_with(".txt") {
            (&trimmed[..trimmed.len() - 4], ".txt")
        } else if trimmed.contains('.') {
            (trimmed, "")
        } else {
            (trimmed, ".txt")
        };
        for seq in 1u32..=999 {
            let leaf = if seq == 1 {
                format!("{}{}", stem, ext)
            } else {
                format!("{} ({}){}", stem, seq, ext)
            };
            validate_windows_leaf_name(&leaf)?;
            let cand = dir.join(&leaf);
            match OpenOptions::new().write(true).create_new(true).open(&cand) {
                Ok(_) => return Ok(cand),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("新建文档失败: {}", e)),
            }
        }
        Err("同名文档超过 999 个，请指定其他名称".to_string())
    }
}

const AUTORUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const AUTORUN_VAL: &str = "PrismFence";

pub fn is_autorun_enabled() -> bool {
    unsafe {
        let sub = to_wide(AUTORUN_KEY);
        let val = to_wide(AUTORUN_VAL);
        let mut hk: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hk) != 0 || hk == 0 {
            return false;
        }
        let mut ty: u32 = 0;
        let mut cb: u32 = 0;
        let st = RegQueryValueExW(hk, val.as_ptr(), null_mut(), &mut ty, null_mut(), &mut cb);
        let _ = RegCloseKey(hk);
        st == 0 && ty == REG_SZ && cb > 2
    }
}

pub fn set_autorun_enabled(enable: bool) -> bool {
    unsafe {
        let sub = to_wide(AUTORUN_KEY);
        let val = to_wide(AUTORUN_VAL);
        let mut hk: HKEY = 0;
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            null_mut(),
            0,
            KEY_WRITE,
            null(),
            &mut hk,
            null_mut(),
        ) != 0
            || hk == 0
        {
            return false;
        }
        let ok = if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\" --silent", exe.display());
                let wcmd = to_wide(&cmd);
                RegSetValueExW(
                    hk,
                    val.as_ptr(),
                    0,
                    REG_SZ,
                    wcmd.as_ptr() as *const u8,
                    (wcmd.len() * 2) as u32,
                ) == 0
            } else {
                false
            }
        } else {
            let st = RegDeleteValueW(hk, val.as_ptr());
            st == 0 || st == 2
        };
        let _ = RegCloseKey(hk);
        ok
    }
}

/// 基于异步 Overlapped I/O 与手动重置停止事件的目录监控守卫（WaitForMultipleObjects 零竞态瞬时退出）
pub struct DirectoryWatcherGuard {
    stop_event: HANDLE,
    join: Option<JoinHandle<()>>,
}

impl DirectoryWatcherGuard {
    pub fn spawn(dir: PathBuf, notify_hwnd: HWND, watch_subtree: bool) -> Option<Self> {
        const FILE_LIST_DIRECTORY: u32 = 0x0001;
        const FILE_SHARE_ALL: u32 = 0x0001 | 0x0002 | 0x0004;
        const OPEN_EXISTING: u32 = 3;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
        const NOTIFY_FILTER: u32 = 0x0001 | 0x0002 | 0x0010;
        const INVALID_HANDLE_VALUE: HANDLE = -1;
        const ERROR_IO_PENDING: u32 = 997;
        const WAIT_OBJECT_0: u32 = 0;
        const INFINITE: u32 = 0xFFFF_FFFF;

        unsafe {
            let wdir = os_to_wide(dir.as_os_str());
            let hdir = CreateFileW(
                wdir.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_ALL,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                0,
            );
            if hdir == 0 || hdir == INVALID_HANDLE_VALUE {
                return None;
            }

            let stop_event = CreateEventW(null(), 1, 0, null());
            if stop_event == 0 {
                let _ = CloseHandle(hdir);
                return None;
            }

            let join = std::thread::spawn(move || {
                let io_event = CreateEventW(null(), 1, 0, null());
                if io_event == 0 {
                    let _ = CloseHandle(hdir);
                    return;
                }
                let mut buf = vec![0u32; 4096];
                loop {
                    let _ = ResetEvent(io_event);
                    let mut ov: OVERLAPPED = std::mem::zeroed();
                    ov.hEvent = io_event;
                    let mut bytes_ret: u32 = 0;
                    let ok = ReadDirectoryChangesW(
                        hdir,
                        buf.as_mut_ptr() as *mut c_void,
                        (buf.len() * 4) as u32,
                        if watch_subtree { 1 } else { 0 },
                        NOTIFY_FILTER,
                        &mut bytes_ret,
                        &mut ov as *mut OVERLAPPED as *mut c_void,
                        null(),
                    );
                    if ok == 0 && GetLastError() != ERROR_IO_PENDING {
                        break;
                    }

                    let handles = [stop_event, io_event];
                    let wait_rc = WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE);
                    if wait_rc == WAIT_OBJECT_0 {
                        // 收到退出信号：取消当前挂起的 Overlapped I/O 并等待内核排空缓冲区引用后再释放栈帧
                        let _ = CancelIoEx(hdir, &ov as *const OVERLAPPED as *const c_void);
                        let mut dummy: u32 = 0;
                        let _ = GetOverlappedResult(hdir, &mut ov, &mut dummy, 1);
                        break;
                    } else if wait_rc == WAIT_OBJECT_0 + 1 {
                        let mut transferred: u32 = 0;
                        if GetOverlappedResult(hdir, &mut ov, &mut transferred, 0) != 0 {
                            let _ = PostMessageW(notify_hwnd, WM_APP_FS_CHANGED, 0, 0);
                        } else {
                            break;
                        }
                    } else {
                        let _ = CancelIoEx(hdir, &ov as *const OVERLAPPED as *const c_void);
                        let mut dummy: u32 = 0;
                        let _ = GetOverlappedResult(hdir, &mut ov, &mut dummy, 1);
                        break;
                    }
                }
                let _ = CloseHandle(io_event);
                let _ = CloseHandle(hdir);
            });

            Some(Self {
                stop_event,
                join: Some(join),
            })
        }
    }
}

impl Drop for DirectoryWatcherGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop_event);
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        unsafe {
            let _ = CloseHandle(self.stop_event);
        }
    }
}

pub fn apply_win11_dark_round_window(hwnd: HWND, small_corner: bool) {
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const c_void,
            4,
        );
        let corner: u32 = if small_corner {
            DWMWCP_ROUNDSMALL
        } else {
            DWMWCP_ROUND
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const u32 as *const c_void,
            4,
        );
        let cap_color: u32 = 0x001A130F;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &cap_color as *const u32 as *const c_void,
            4,
        );
        let border_color: u32 = 0x00483528;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color as *const u32 as *const c_void,
            4,
        );
    }
}

/// 查询 Windows 任务栏当前是否为浅色主题（SystemUsesLightTheme != 0）
pub fn is_system_taskbar_light() -> bool {
    unsafe {
        let sub = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let val = to_wide("SystemUsesLightTheme");
        let mut hk: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hk) != 0 || hk == 0 {
            return true;
        }
        let mut data: u32 = 1;
        let mut cb: u32 = 4;
        let mut ty: u32 = 0;
        let st = RegQueryValueExW(
            hk,
            val.as_ptr(),
            null_mut(),
            &mut ty,
            &mut data as *mut u32 as *mut u8,
            &mut cb,
        );
        let _ = RegCloseKey(hk);
        if st == 0 && ty == REG_DWORD {
            data != 0
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_leaf_name_validator() {
        assert!(validate_windows_leaf_name("我的项目文档.txt").is_ok());
        assert!(validate_windows_leaf_name("PrismFence_v2").is_ok());
        assert!(validate_windows_leaf_name("").is_err());
        assert!(validate_windows_leaf_name(".").is_err());
        assert!(validate_windows_leaf_name("..").is_err());
        assert!(validate_windows_leaf_name("尾随句点.").is_err());
        assert!(validate_windows_leaf_name("尾随空格 ").is_err());
        assert!(validate_windows_leaf_name("CON").is_err());
        assert!(validate_windows_leaf_name("nul.txt").is_err());
        assert!(validate_windows_leaf_name("com1.log").is_err());
        assert!(validate_windows_leaf_name("CoM\u{00B9}.txt").is_err());
        assert!(validate_windows_leaf_name("lPt\u{00B3}").is_err());
        assert!(validate_windows_leaf_name("LPT9").is_err());
        assert!(validate_windows_leaf_name("a/b").is_err());
        assert!(validate_windows_leaf_name("a\\b").is_err());
        assert!(validate_windows_leaf_name("含控制符\x07.txt").is_err());
    }

    #[test]
    fn test_atomic_rename_case_only_and_no_overwrite() {
        let base = std::env::temp_dir().join(format!(
            "prism_fence_test_ops_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let f1 = create_new_real_item_in_dir(&base, "alpha", false).unwrap();
        assert_eq!(f1.file_name().unwrap().to_string_lossy(), "alpha.txt");
        let f1_dup = create_new_real_item_in_dir(&base, "alpha", false).unwrap();
        assert_eq!(f1_dup.file_name().unwrap().to_string_lossy(), "alpha (2).txt");

        std::fs::write(&f1, b"first").unwrap();
        std::fs::write(&f1_dup, b"second").unwrap();

        // 1. 纯大小写重命名必须成功且内容不丢
        let id1 = get_file_identity(&f1, false);
        let f1_upper = rename_real_desktop_file(&f1, id1, "ALPHA.txt").unwrap();
        assert_eq!(f1_upper.file_name().unwrap().to_string_lossy(), "ALPHA.txt");
        assert_eq!(std::fs::read(&f1_upper).unwrap(), b"first");

        // 2. 重命名到已存在的其他文件必须原子拒绝，绝不覆盖原文件
        let id1_now = get_file_identity(&f1_upper, false);
        assert!(rename_real_desktop_file(&f1_upper, id1_now, "alpha (2).txt").is_err());
        assert_eq!(std::fs::read(&f1_dup).unwrap(), b"second");

        // 3. 同目录拖入移动必须判为无操作，绝不把自身改成 (2)
        let same_res = transfer_file_into_container_dir(&f1_upper, &base, true).unwrap();
        assert_eq!(same_res, f1_upper);

        // 4. 跨子目录同卷移动遇到同名冲突自动顺延序号且不覆盖已有文件
        let sub = create_new_real_item_in_dir(&base, "sub_box", true).unwrap();
        let src_in_sub = sub.join("ALPHA.txt");
        std::fs::write(&src_in_sub, b"from_sub").unwrap();
        let moved = transfer_file_into_container_dir(&src_in_sub, &base, true).unwrap();
        assert_eq!(moved.file_name().unwrap().to_string_lossy(), "ALPHA (3).txt");
        assert_eq!(std::fs::read(&f1_upper).unwrap(), b"first");
        assert_eq!(std::fs::read(&moved).unwrap(), b"from_sub");

        // 5. 严禁将文件夹移入自身或子目录
        let nested = create_new_real_item_in_dir(&sub, "nested", true).unwrap();
        assert!(transfer_file_into_container_dir(&sub, &nested, true).is_err());

        // 6. PinnedDirGuard 锁定目录期间：禁止外部移动该目录本身，但内部子文件改名与创建畅通无阻
        {
            let pin = PinnedDirGuard::open_no_reparse(&sub).unwrap();
            let inner = create_new_real_item_in_dir(pin.final_path(), "pinned_note", false).unwrap();
            let inner_id = get_file_identity(&inner, false);
            let renamed = rename_real_desktop_file(&inner, inner_id, "pinned_note_v2.txt").unwrap();
            assert!(renamed.exists());
            // 目录自身被 PinnedDirGuard 锁定（无 FILE_SHARE_DELETE），试图移走目录本身必须被内核拦截
            assert!(std::fs::rename(&sub, base.join("sub_box_hijack")).is_err());

            // 7. 纯内存流合成 .lnk 快捷方式并独占句柄写入，校验 IShellLinkW 可完整解析还原目标路径且冲突自动顺延
            let dummy_exe = sub.join("DemoLauncher.exe");
            std::fs::write(&dummy_exe, b"MZ").unwrap();
            let lnk1 = create_desktop_shortcut(&dummy_exe, pin.final_path()).unwrap();
            assert_eq!(lnk1.file_name().unwrap().to_string_lossy(), "DemoLauncher.lnk");
            let resolved = resolve_lnk_target(&lnk1);
            assert!(
                resolved.to_lowercase().ends_with("demolauncher.exe"),
                "resolved target was: {}",
                resolved
            );
            let lnk2 = create_desktop_shortcut(&dummy_exe, pin.final_path()).unwrap();
            assert_eq!(
                lnk2.file_name().unwrap().to_string_lossy(),
                "DemoLauncher (2).lnk"
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_validate_cida_pidl_offsets_bounds_and_valid() {
        // 合法 CIDA: cidl = 1, parent_off = 12 (空 PIDL [0,0]), child_off = 14 (1 个 4 字节段 + [0,0])
        let mut valid = Vec::new();
        valid.extend_from_slice(&1u32.to_le_bytes());
        valid.extend_from_slice(&12u32.to_le_bytes());
        valid.extend_from_slice(&14u32.to_le_bytes());
        valid.extend_from_slice(&0u16.to_le_bytes()); // parent empty PIDL
        valid.extend_from_slice(&4u16.to_le_bytes()); // child SHITEMID cb=4
        valid.extend_from_slice(&[0x1F, 0x50]); // payload
        valid.extend_from_slice(&0u16.to_le_bytes()); // terminator
        let (po, childs, trunc) = validate_cida_pidl_offsets(&valid).expect("valid cida");
        assert_eq!(po, 12);
        assert_eq!(childs, vec![14]);
        assert!(!trunc);

        // 畸形越界偏移与无终止符必须被安全拒绝
        let mut bad_trunc = valid.clone();
        bad_trunc.pop();
        bad_trunc.pop();
        assert!(validate_cida_pidl_offsets(&bad_trunc).is_none());

        let mut bad_off = Vec::new();
        bad_off.extend_from_slice(&1u32.to_le_bytes());
        bad_off.extend_from_slice(&4u32.to_le_bytes()); // 重叠头部非法
        bad_off.extend_from_slice(&9999u32.to_le_bytes());
        assert!(validate_cida_pidl_offsets(&bad_off).is_none());
    }
}
