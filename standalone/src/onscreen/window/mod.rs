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
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowConfig {
    pub monitor: String,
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
}

pub trait OverlayWindow {
    fn pixel_size(&self) -> (u32, u32);
    fn present(&mut self, rgba: &[u8], width: u32, height: u32);
    fn configure(&mut self, cfg: &WindowConfig);
    fn poll(&mut self) -> Vec<WindowEvent>;
    fn refresh_hz(&self) -> f64;
    fn backend(&self) -> &'static str;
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

pub fn list_monitors() -> Vec<MonitorInfo> {
    #[cfg(windows)]
    {
        win32::list_monitors()
    }

    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            if let Some(list) = wayland::list_monitors() {
                return list;
            }
        }

        x11::list_monitors()
    }
}

pub(crate) fn find_monitor<'a>(list: &'a [MonitorInfo], id: &str) -> Option<&'a MonitorInfo> {
    list.iter()
        .find(|monitor| !id.is_empty() && monitor.id == id)
        .or_else(|| list.iter().find(|monitor| monitor.primary))
        .or_else(|| list.first())
}

//premulted rgba to premulted bgra, which is what win32 dibs, x11 argb visuals and wl_shm argb8888 want
pub(crate) fn rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    let (out_pixels, _) = dst.as_chunks_mut::<4>();
    let (in_pixels, _) = src.as_chunks::<4>();

    for (out, [red, green, blue, alpha]) in out_pixels.iter_mut().zip(in_pixels) {
        *out = [*blue, *green, *red, *alpha];
    }
}
