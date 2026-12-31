use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DEVMODEW, DIB_RGB_COLORS,
    ENUM_CURRENT_SETTINGS, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowLongPtrW,
    GetWindowRect, LoadCursorW, PeekMessageW, RegisterClassExW, SetCursor, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, UpdateLayeredWindow, GWLP_USERDATA, GWL_EXSTYLE,
    HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, IDC_SIZEALL, MA_NOACTIVATE, MINMAXINFO,
    MSG, PM_REMOVE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_MOUSEACTIVATE,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
};

use super::{rgba_to_bgra, Edges, MonitorInfo, OverlayWindow, WindowConfig, WindowEvent, MIN_SIZE};

pub use super::win32_framed::FramedWin32Window;

//checking if the overlay isnt below something
const TOPMOST_EVERY: Duration = Duration::from_secs(2);
const REFRESH_CHECK_EVERY: Duration = Duration::from_secs(5);

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());

    String::from_utf16_lossy(&buf[..end])
}

struct Shared {
    locked: Cell<bool>,
    moved: Cell<bool>,
}

unsafe fn hit_test(hwnd: HWND, lparam: LPARAM) -> u32 {
    let mut rect: RECT = std::mem::zeroed();

    if GetWindowRect(hwnd, &mut rect) == 0 {
        return HTCAPTION;
    }

    let cursor_x = (lparam & 0xffff) as i16 as i32 - rect.left;
    let cursor_y = ((lparam >> 16) & 0xffff) as i16 as i32 - rect.top;
    let width = (rect.right - rect.left).max(1) as u32;
    let height = (rect.bottom - rect.top).max(1) as u32;
    let edges = Edges::at(cursor_x as f64, cursor_y as f64, width, height);

    match (edges.left, edges.right, edges.top, edges.bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => HTCAPTION,
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let shared = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Shared;

    if let Some(shared) = shared.as_ref() {
        match msg {
            //windows is not real.
            WM_NCHITTEST => {
                return if shared.locked.get() {
                    HTTRANSPARENT as LRESULT
                } else {
                    hit_test(hwnd, lparam) as LRESULT
                };
            }

            WM_SETCURSOR if !shared.locked.get() && (lparam & 0xffff) as u32 == HTCAPTION => {
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                return 1;
            }

            //only there so windows it be resized
            WM_NCCALCSIZE if wparam != 0 => return 0,

            WM_GETMINMAXINFO => {
                let info = &mut *(lparam as *mut MINMAXINFO);

                info.ptMinTrackSize.x = MIN_SIZE;
                info.ptMinTrackSize.y = MIN_SIZE;

                return 0;
            }

            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_EXITSIZEMOVE => shared.moved.set(true),
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn class_name() -> &'static [u16] {
    static CLASS: OnceLock<Vec<u16>> = OnceLock::new();

    CLASS.get_or_init(|| {
        let name = wide("InputOverlayWsOverlay");

        unsafe {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(null()),
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: name.as_ptr(),
                hIconSm: null_mut(),
            };

            RegisterClassExW(&class);
        }

        name
    })
}

fn device_refresh_hz(device: &[u16]) -> f64 {
    unsafe {
        let mut mode: DEVMODEW = std::mem::zeroed();

        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;

        if EnumDisplaySettingsW(device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0
            && mode.dmDisplayFrequency > 1
        {
            mode.dmDisplayFrequency as f64
        } else {
            60.0
        }
    }
}

pub(crate) unsafe fn monitor_info(monitor: HMONITOR) -> Option<MonitorInfo> {
    let mut info: MONITORINFOEXW = std::mem::zeroed();

    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

    if GetMonitorInfoW(
        monitor,
        &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
    ) == 0
    {
        return None;
    }

    let rect = info.monitorInfo.rcMonitor;

    Some(MonitorInfo {
        id: from_wide(&info.szDevice),
        x: rect.left,
        y: rect.top,
        width: (rect.right - rect.left).max(0) as u32,
        height: (rect.bottom - rect.top).max(0) as u32,
        refresh_hz: device_refresh_hz(&info.szDevice),
    })
}

pub(crate) fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT { x: 0, y: 0 };

    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

pub(crate) fn all_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> windows_sys::core::BOOL {
        let list = &mut *(list as *mut Vec<MonitorInfo>);

        if let Some(info) = monitor_info(monitor) {
            list.push(info);
        }

        1
    }

    let mut list: Vec<MonitorInfo> = Vec::new();

    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(collect), &mut list as *mut Vec<MonitorInfo> as LPARAM);
    }

    list
}

pub struct Win32Window {
    hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
    dib_size: (u32, u32),
    shared: Box<Shared>,
    cfg: WindowConfig,
    refresh_checked_at: Instant,
    refresh_hz: f64,
    shown: bool,
    topmost_at: Instant,
}

impl Win32Window {
    pub fn create(cfg: &WindowConfig) -> Result<Self, String> {
        unsafe {
            //without this windows scales the window on scaled displays and it gets blurry
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            let (x, y) = (cfg.x, cfg.y);
            let mut ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

            if cfg.locked {
                ex_style |= WS_EX_TRANSPARENT;
            }

            let title = wide("Input Overlay");

            let hwnd = CreateWindowExW(
                ex_style,
                class_name().as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_THICKFRAME,
                x,
                y,
                cfg.width.max(1) as i32,
                cfg.height.max(1) as i32,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );

            if hwnd.is_null() {
                return Err("CreateWindowExW failed".into());
            }

            let shared = Box::new(Shared {
                locked: Cell::new(cfg.locked),
                moved: Cell::new(false),
            });

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*shared as *const Shared as isize);

            let mem_dc = CreateCompatibleDC(null_mut());

            let mut window = Self {
                hwnd,
                mem_dc,
                dib: null_mut(),
                old_bitmap: null_mut(),
                bits: null_mut(),
                dib_size: (0, 0),
                shared,
                cfg: cfg.clone(),
                refresh_checked_at: Instant::now(),
                refresh_hz: 60.0,
                shown: false,
                topmost_at: Instant::now(),
            };

            window.update_refresh();

            Ok(window)
        }
    }

    fn update_refresh(&mut self) {
        unsafe {
            let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);

            if let Some(info) = monitor_info(monitor) {
                self.refresh_hz = info.refresh_hz;
            }
        }
    }

    unsafe fn ensure_dib(&mut self, width: u32, height: u32) -> bool {
        if self.dib_size == (width, height) && !self.bits.is_null() {
            return true;
        }

        self.free_dib();

        let mut bmi: BITMAPINFO = std::mem::zeroed();

        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };

        let mut bits: *mut std::ffi::c_void = null_mut();
        let dib = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);

        if dib.is_null() || bits.is_null() {
            return false;
        }

        self.old_bitmap = SelectObject(self.mem_dc, dib);
        self.dib = dib;
        self.bits = bits as *mut u8;
        self.dib_size = (width, height);

        true
    }

    unsafe fn free_dib(&mut self) {
        if !self.dib.is_null() {
            SelectObject(self.mem_dc, self.old_bitmap);
            DeleteObject(self.dib);
        }

        self.dib = null_mut();
        self.bits = null_mut();
        self.dib_size = (0, 0);
    }

}

impl OverlayWindow for Win32Window {
    fn pixel_size(&self) -> (u32, u32) {
        (self.cfg.width.max(1), self.cfg.height.max(1))
    }

    fn present(&mut self, rgba: &[u8], width: u32, height: u32) {
        let len = width as usize * height as usize * 4;

        if width == 0 || height == 0 || rgba.len() < len {
            return;
        }

        unsafe {
            if !self.ensure_dib(width, height) {
                return;
            }

            rgba_to_bgra(&rgba[..len], std::slice::from_raw_parts_mut(self.bits, len));

            let size = SIZE {
                cx: width as i32,
                cy: height as i32,
            };
            let src = POINT { x: 0, y: 0 };

            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                null(),
                &size,
                self.mem_dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            );

            if !self.shown {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
        }
    }

    fn configure(&mut self, cfg: &WindowConfig) {
        unsafe {
            if cfg.locked != self.cfg.locked {
                self.shared.locked.set(cfg.locked);

                let mut ex_style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);

                if cfg.locked {
                    ex_style |= WS_EX_TRANSPARENT as isize;
                } else {
                    ex_style &= !(WS_EX_TRANSPARENT as isize);
                }

                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex_style);
            }

            self.cfg = cfg.clone();

            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                cfg.x,
                cfg.y,
                cfg.width.max(1) as i32,
                cfg.height.max(1) as i32,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        self.update_refresh();
    }

    fn poll(&mut self) -> Vec<WindowEvent> {
        let mut events = Vec::new();

        unsafe {
            let mut msg: MSG = std::mem::zeroed();

            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            //resize/drag end
            if self.shared.moved.replace(false) {
                let mut rect: RECT = std::mem::zeroed();

                if GetWindowRect(self.hwnd, &mut rect) != 0 {
                    let width = (rect.right - rect.left).max(1) as u32;
                    let height = (rect.bottom - rect.top).max(1) as u32;

                    if (rect.left, rect.top) != (self.cfg.x, self.cfg.y) {
                        self.cfg.x = rect.left;
                        self.cfg.y = rect.top;

                        events.push(WindowEvent::Moved {
                            x: self.cfg.x,
                            y: self.cfg.y,
                        });
                    }

                    if (width, height) != (self.cfg.width, self.cfg.height) {
                        self.cfg.width = width;
                        self.cfg.height = height;

                        events.push(WindowEvent::Resized { width, height });
                    }
                }

                self.update_refresh();
            }

            if self.topmost_at.elapsed() >= TOPMOST_EVERY {
                self.topmost_at = Instant::now();
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }

        if self.refresh_checked_at.elapsed() >= REFRESH_CHECK_EVERY {
            self.refresh_checked_at = Instant::now();
            self.update_refresh();
        }

        events
    }

    fn refresh_hz(&self) -> f64 {
        self.refresh_hz
    }

    fn backend(&self) -> &'static str {
        "win32"
    }

    fn monitors(&self) -> Vec<MonitorInfo> {
        all_monitors()
    }

    fn find_cursor(&mut self) -> Option<(i32, i32)> {
        cursor_position()
    }
}

impl Drop for Win32Window {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
            self.free_dib();
            DeleteDC(self.mem_dc);
        }
    }
}
