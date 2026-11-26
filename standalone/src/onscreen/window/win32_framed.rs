use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetDC, MonitorFromWindow, ReleaseDC, SetDIBitsToDevice, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetWindowLongPtrW, GetWindowRect, LoadCursorW, PeekMessageW, RegisterClassExW,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, GWLP_USERDATA, HWND_TOP,
    IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_CLOSE, WM_ENTERSIZEMOVE,
    WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_PAINT, WM_SIZE, WNDCLASSEXW, WS_EX_APPWINDOW,
    WS_OVERLAPPEDWINDOW,
};

use super::win32::{list_monitors, monitor_info, screen_pos, wide};
use super::{find_monitor, rgba_to_bgra, MonitorInfo, OverlayWindow, WindowConfig, WindowEvent};

const MONITOR_REFRESH_EVERY: Duration = Duration::from_secs(5);

struct Shared {
    //last frame as bgra on WM_PAINT
    frame: RefCell<Vec<u8>>,
    frame_size: Cell<(u32, u32)>,
    client_size: Cell<(u32, u32)>,
    in_size_move: Cell<bool>,
    size_changed: Cell<bool>,
    geometry_done: Cell<bool>,
    close_requested: Cell<bool>,
}

fn bitmap_info(width: u32, height: u32) -> BITMAPINFO {
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };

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

    bmi
}

unsafe fn blit(hdc: HDC, shared: &Shared) {
    let (width, height) = shared.frame_size.get();
    let frame = shared.frame.borrow();

    if width == 0 || height == 0 || frame.len() < width as usize * height as usize * 4 {
        return;
    }

    let bmi = bitmap_info(width, height);

    SetDIBitsToDevice(
        hdc,
        0,
        0,
        width,
        height,
        0,
        0,
        0,
        height,
        frame.as_ptr() as *const _,
        &bmi,
        DIB_RGB_COLORS,
    );
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let shared = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Shared;

    if let Some(shared) = shared.as_ref() {
        match msg {
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut paint);

                blit(hdc, shared);
                EndPaint(hwnd, &paint);

                return 0;
            }

            //skipping the erase avoids flickering
            WM_ERASEBKGND => return 1,

            WM_SIZE => {
                let (width, height) = ((lparam & 0xffff) as u32, ((lparam >> 16) & 0xffff) as u32);

                if width > 0 && height > 0 {
                    shared.client_size.set((width, height));
                    shared.size_changed.set(true);

                    if !shared.in_size_move.get() {
                        shared.geometry_done.set(true);
                    }
                }
            }

            WM_ENTERSIZEMOVE => shared.in_size_move.set(true),

            WM_EXITSIZEMOVE => {
                shared.in_size_move.set(false);
                shared.geometry_done.set(true);
            }

            WM_CLOSE => {
                shared.close_requested.set(true);
                return 0;
            }

            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn class_name() -> &'static [u16] {
    static CLASS: OnceLock<Vec<u16>> = OnceLock::new();

    CLASS.get_or_init(|| {
        let name = wide("InputOverlayWsWindow");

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

fn outer_size(width: u32, height: u32) -> (i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width.max(1) as i32,
        bottom: height.max(1) as i32,
    };

    unsafe {
        AdjustWindowRectEx(&mut rect, WS_OVERLAPPEDWINDOW, 0, WS_EX_APPWINDOW);
    }

    (rect.right - rect.left, rect.bottom - rect.top)
}

pub struct FramedWin32Window {
    hwnd: HWND,
    shared: Box<Shared>,
    cfg: WindowConfig,
    monitors: Vec<MonitorInfo>,
    monitors_at: Instant,
    refresh_hz: f64,
}

impl FramedWin32Window {
    pub fn create(cfg: &WindowConfig) -> Result<Self, String> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            let monitors = list_monitors();
            let (x, y) = screen_pos(&monitors, cfg);
            let (outer_width, outer_height) = outer_size(cfg.width, cfg.height);
            let title = wide("Input Overlay");

            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name().as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                outer_width,
                outer_height,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );

            if hwnd.is_null() {
                return Err("CreateWindowExW failed".into());
            }

            let shared = Box::new(Shared {
                frame: RefCell::new(Vec::new()),
                frame_size: Cell::new((0, 0)),
                client_size: Cell::new((cfg.width.max(1), cfg.height.max(1))),
                in_size_move: Cell::new(false),
                size_changed: Cell::new(false),
                geometry_done: Cell::new(false),
                close_requested: Cell::new(false),
            });

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*shared as *const Shared as isize);

            let mut rect: RECT = std::mem::zeroed();

            if GetClientRect(hwnd, &mut rect) != 0 && rect.right > 0 && rect.bottom > 0 {
                shared
                    .client_size
                    .set((rect.right as u32, rect.bottom as u32));
            }

            ShowWindow(hwnd, SW_SHOW);

            let mut window = Self {
                hwnd,
                shared,
                cfg: cfg.clone(),
                monitors,
                monitors_at: Instant::now(),
                refresh_hz: 60.0,
            };

            window.update_refresh();

            Ok(window)
        }
    }

    fn update_refresh(&mut self) {
        unsafe {
            if let Some(info) = monitor_info(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST))
            {
                self.refresh_hz = info.refresh_hz;
            }
        }
    }
}

impl OverlayWindow for FramedWin32Window {
    fn pixel_size(&self) -> (u32, u32) {
        self.shared.client_size.get()
    }

    fn present(&mut self, rgba: &[u8], width: u32, height: u32) {
        let len = width as usize * height as usize * 4;

        if width == 0 || height == 0 || rgba.len() < len {
            return;
        }

        {
            let mut frame = self.shared.frame.borrow_mut();

            frame.resize(len, 0);
            rgba_to_bgra(&rgba[..len], &mut frame);
        }

        self.shared.frame_size.set((width, height));

        unsafe {
            let hdc = GetDC(self.hwnd);

            if !hdc.is_null() {
                blit(hdc, &self.shared);
                ReleaseDC(self.hwnd, hdc);
            }
        }
    }

    fn configure(&mut self, cfg: &WindowConfig) {
        self.monitors = list_monitors();
        self.monitors_at = Instant::now();
        self.cfg = cfg.clone();

        let (x, y) = screen_pos(&self.monitors, cfg);
        let (outer_width, outer_height) = outer_size(cfg.width, cfg.height);

        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOP,
                x,
                y,
                outer_width,
                outer_height,
                SWP_NOACTIVATE | SWP_NOZORDER,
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

            if self.shared.close_requested.replace(false) {
                events.push(WindowEvent::CloseRequested);
            }

            if self.shared.geometry_done.replace(false) {
                let mut rect: RECT = std::mem::zeroed();

                if GetWindowRect(self.hwnd, &mut rect) != 0 {
                    let (monitor_x, monitor_y) = find_monitor(&self.monitors, &self.cfg.monitor)
                        .map_or((0, 0), |monitor| (monitor.x, monitor.y));

                    let (x, y) = (rect.left - monitor_x, rect.top - monitor_y);

                    if (x, y) != (self.cfg.x, self.cfg.y) {
                        self.cfg.x = x;
                        self.cfg.y = y;
                        events.push(WindowEvent::Moved { x, y });
                    }
                }

                if self.shared.size_changed.replace(false) {
                    let (width, height) = self.shared.client_size.get();

                    if (width, height) != (self.cfg.width, self.cfg.height) {
                        self.cfg.width = width;
                        self.cfg.height = height;
                        events.push(WindowEvent::Resized { width, height });
                    }
                }

                self.update_refresh();
            }
        }

        if self.monitors_at.elapsed() >= MONITOR_REFRESH_EVERY {
            self.monitors = list_monitors();
            self.monitors_at = Instant::now();
            self.update_refresh();
        }

        events
    }

    fn refresh_hz(&self) -> f64 {
        self.refresh_hz
    }

    fn backend(&self) -> &'static str {
        "win32 window"
    }
}

impl Drop for FramedWin32Window {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
    }
}
