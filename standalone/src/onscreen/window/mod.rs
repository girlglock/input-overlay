#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
mod win32_framed;
#[cfg(target_os = "linux")]
mod x11;

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowConfig {
    //desktop coordinates, not tied to a monitor
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub locked: bool,
    pub framed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WindowEvent {
    Moved { x: i32, y: i32 },
    Resized { width: u32, height: u32 },
    CloseRequested,

    #[cfg(target_os = "linux")]
    Closed,

    //a new surface came up empty (eg the overlay hopped to another output) and needs a frame
    #[cfg(target_os = "linux")]
    Redraw,

    #[cfg(target_os = "linux")]
    CursorFound { x: i32, y: i32 },
}

pub trait OverlayWindow {
    fn pixel_size(&self) -> (u32, u32);
    fn present(&mut self, rgba: &[u8], width: u32, height: u32);
    fn configure(&mut self, cfg: &WindowConfig);
    fn poll(&mut self) -> Vec<WindowEvent>;
    fn refresh_hz(&self) -> f64;
    fn backend(&self) -> &'static str;
    fn monitors(&self) -> Vec<MonitorInfo>;
    fn find_cursor(&mut self) -> Option<(i32, i32)>;
}

pub fn create(cfg: &WindowConfig) -> Result<Box<dyn OverlayWindow>, String> {
    #[cfg(windows)]
    {
        if cfg.framed {
            win32::FramedWin32Window::create(cfg).map(|w| Box::new(w) as Box<dyn OverlayWindow>)
        } else {
            win32::Win32Window::create(cfg).map(|w| Box::new(w) as Box<dyn OverlayWindow>)
        }
    }

    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            match wayland::WaylandWindow::create(cfg) {
                Ok(w) => return Ok(Box::new(w)),

                Err(e) if std::env::var_os("DISPLAY").is_some() => {
                    tracing::warn!("overlay: wayland overlay unavailable ({e}), falling back to x11");
                }

                Err(e) => return Err(e),
            }
        }

        x11::X11Window::create(cfg).map(|w| Box::new(w) as Box<dyn OverlayWindow>)
    }
}

pub(crate) fn monitor_at(list: &[MonitorInfo], x: i32, y: i32) -> Option<&MonitorInfo> {
    let distance = |monitor: &MonitorInfo| {
        let right = monitor.x + monitor.width as i32;
        let bottom = monitor.y + monitor.height as i32;
        let outside_x = (monitor.x - x).max(x - (right - 1)).max(0) as i64;
        let outside_y = (monitor.y - y).max(y - (bottom - 1)).max(0) as i64;

        outside_x * outside_x + outside_y * outside_y
    };

    list.iter().min_by_key(|monitor| distance(monitor))
}

pub fn on_screen(x: i32, y: i32, width: u32, height: u32, monitors: &[MonitorInfo]) -> (i32, i32) {
    let center_x = x + width as i32 / 2;
    let center_y = y + height as i32 / 2;

    let Some(monitor) = monitor_at(monitors, center_x, center_y) else {
        return (x, y);
    };

    let right = monitor.x + monitor.width as i32;
    let bottom = monitor.y + monitor.height as i32;

    if (monitor.x..right).contains(&center_x) && (monitor.y..bottom).contains(&center_y) {
        return (x, y);
    }

    // chug it into top left if too big
    let max_x = (right - width as i32).max(monitor.x);
    let max_y = (bottom - height as i32).max(monitor.y);

    (x.clamp(monitor.x, max_x), y.clamp(monitor.y, max_y))
}

pub fn around_cursor(cursor_x: i32, cursor_y: i32, width: u32, height: u32, monitors: &[MonitorInfo]) -> (i32, i32) {
    let x = cursor_x - width as i32 / 2;
    let y = cursor_y - height as i32 / 2;

    let Some(monitor) = monitor_at(monitors, cursor_x, cursor_y) else {
        return (x, y);
    };

    let max_x = (monitor.x + monitor.width as i32 - width as i32).max(monitor.x);
    let max_y = (monitor.y + monitor.height as i32 - height as i32).max(monitor.y);

    (x.clamp(monitor.x, max_x), y.clamp(monitor.y, max_y))
}

pub(crate) const MIN_SIZE: i32 = 64;
const EDGE_GRAB: f64 = 8.0;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    //grope zones
    pub fn at(x: f64, y: f64, width: u32, height: u32) -> Self {
        let (width, height) = (width as f64, height as f64);
        let grab_x = EDGE_GRAB.min(width / 4.0);
        let grab_y = EDGE_GRAB.min(height / 4.0);

        Self {
            left: x < grab_x,
            right: x >= width - grab_x,
            top: y < grab_y,
            bottom: y >= height - grab_y,
        }
    }

    #[cfg(target_os = "linux")]
    pub fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }

    //new geo
    #[cfg(target_os = "linux")]
    pub fn apply(self, start: (i32, i32, u32, u32), delta_x: i32, delta_y: i32) -> (i32, i32, u32, u32) {
        let (mut x, mut y) = (start.0, start.1);
        let (mut width, mut height) = (start.2 as i32, start.3 as i32);

        if self.right {
            width = (width + delta_x).max(MIN_SIZE);
        }

        if self.bottom {
            height = (height + delta_y).max(MIN_SIZE);
        }

        if self.left {
            let new_width = (width - delta_x).max(MIN_SIZE);

            x += width - new_width;
            width = new_width;
        }

        if self.top {
            let new_height = (height - delta_y).max(MIN_SIZE);

            y += height - new_height;
            height = new_height;
        }

        (x, y, width as u32, height as u32)
    }
}

//premulted rgba to premulted bgra, which is what win32 dibs, x11 argb visuals and wl_shm argb8888 want
pub(crate) fn rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    let (out_pixels, _) = dst.as_chunks_mut::<4>();
    let (in_pixels, _) = src.as_chunks::<4>();

    for (out, [red, green, blue, alpha]) in out_pixels.iter_mut().zip(in_pixels) {
        *out = [*blue, *green, *red, *alpha];
    }
}
