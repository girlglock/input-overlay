use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::randr::{self, ConnectionExt as _, ModeFlag};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ColormapAlloc, ConfigureWindowAux, ConnectionExt as _, CreateGCAux,
    CreateWindowAux, EventMask, ImageFormat, PropMode, Rectangle, StackMode, VisualClass, Window,
    WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{find_monitor, rgba_to_bgra, MonitorInfo, OverlayWindow, WindowConfig, WindowEvent};

const TOPMOST_EVERY: Duration = Duration::from_secs(2);
const MONITOR_REFRESH_EVERY: Duration = Duration::from_secs(5);
const BUTTON_LEFT: u8 = 1;

const RESIZE_SETTLE: Duration = Duration::from_millis(300);

fn mode_refresh_hz(mode: &randr::ModeInfo) -> f64 {
    let flags = u32::from(mode.mode_flags);
    let mut vtotal = mode.vtotal as f64;

    if flags & u32::from(ModeFlag::DOUBLE_SCAN) != 0 {
        vtotal *= 2.0;
    }

    if flags & u32::from(ModeFlag::INTERLACE) != 0 {
        vtotal /= 2.0;
    }

    if mode.htotal == 0 || vtotal <= 0.0 {
        return 60.0;
    }

    mode.dot_clock as f64 / (mode.htotal as f64 * vtotal)
}

fn monitors_of(conn: &RustConnection, root: Window) -> Option<Vec<MonitorInfo>> {
    let resources = conn
        .randr_get_screen_resources_current(root)
        .ok()?
        .reply()
        .ok()?;
    let primary = conn
        .randr_get_output_primary(root)
        .ok()?
        .reply()
        .ok()
        .map_or(0, |reply| reply.output);
    let mut list = Vec::new();

    for &output in &resources.outputs {
        let Ok(info) = conn
            .randr_get_output_info(output, resources.config_timestamp)
            .ok()?
            .reply()
        else {
            continue;
        };

        if info.crtc == x11rb::NONE || info.connection != randr::Connection::CONNECTED {
            continue;
        }

        let Ok(crtc) = conn
            .randr_get_crtc_info(info.crtc, resources.config_timestamp)
            .ok()?
            .reply()
        else {
            continue;
        };

        let refresh_hz = resources
            .modes
            .iter()
            .find(|mode| mode.id == crtc.mode)
            .map_or(60.0, mode_refresh_hz);
        let id = String::from_utf8_lossy(&info.name).into_owned();
        let is_primary = output == primary;

        list.push(MonitorInfo {
            label: format!(
                "{id} ({}x{} @ {refresh_hz:.0}Hz{})",
                crtc.width,
                crtc.height,
                if is_primary { ", primary" } else { "" }
            ),

            id,
            x: crtc.x as i32,
            y: crtc.y as i32,
            width: crtc.width as u32,
            height: crtc.height as u32,
            refresh_hz,
            primary: is_primary,
        });
    }

    if !list.iter().any(|monitor| monitor.primary) {
        if let Some(first) = list.first_mut() {
            first.primary = true;
        }
    }

    Some(list)
}

pub fn list_monitors() -> Vec<MonitorInfo> {
    let Ok((conn, screen)) = x11rb::connect(None) else {
        return Vec::new();
    };

    let root = conn.setup().roots[screen].root;

    monitors_of(&conn, root).unwrap_or_default()
}

struct Drag {
    root_start: (i32, i32),
    window_start: (i32, i32),
}

pub struct X11Window {
    conn: RustConnection,
    root: Window,
    window: Window,
    gc: u32,
    cfg: WindowConfig,
    pos: (i32, i32),
    monitors: Vec<MonitorInfo>,
    monitors_at: Instant,
    raised_at: Instant,
    drag: Option<Drag>,
    last_frame: Vec<u8>,
    last_size: (u32, u32),
    closed: bool,
    wm_delete_window: u32,
    resized_at: Option<Instant>,
}

impl X11Window {
    pub fn create(cfg: &WindowConfig) -> Result<Self, String> {
        let (conn, screen_num) = x11rb::connect(None).map_err(|e| format!("x11 connect: {e}"))?;
        let screen = conn.setup().roots[screen_num].clone();
        let root = screen.root;

        let visual = screen
            .allowed_depths
            .iter()
            .filter(|depth| depth.depth == 32)
            .flat_map(|depth| depth.visuals.iter())
            .find(|visual| visual.class == VisualClass::TRUE_COLOR)
            .map(|visual| visual.visual_id)
            .ok_or("x11: no 32 bit argb visual (is a compositor running?)")?;

        if !cfg.framed
            && conn
                .extension_information(shape::X11_EXTENSION_NAME)
                .ok()
                .flatten()
                .is_none()
        {
            return Err(
                "x11: the SHAPE extension is missing, can't make the overlay click-through".into(),
            );
        }

        let monitors = monitors_of(&conn, root).unwrap_or_default();
        let pos = absolute_pos(&monitors, cfg);

        let colormap = conn.generate_id().map_err(|e| e.to_string())?;

        conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)
            .map_err(|e| e.to_string())?;

        let window = conn.generate_id().map_err(|e| e.to_string())?;

        let aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(colormap);

        let aux = if cfg.framed {
            aux.event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY)
        } else {
            aux.override_redirect(1).event_mask(
                EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::BUTTON1_MOTION
                    | EventMask::EXPOSURE
                    | EventMask::VISIBILITY_CHANGE,
            )
        };

        conn.create_window(
            32,
            window,
            root,
            pos.0 as i16,
            pos.1 as i16,
            cfg.width.max(1) as u16,
            cfg.height.max(1) as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &aux,
        )
        .map_err(|e| e.to_string())?;

        let _ = conn.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"input-overlay-ws-overlay\0input-overlay-ws\0",
        );

        let _ = conn.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"Input Overlay",
        );
        let intern = |name: &[u8]| {
            conn.intern_atom(false, name)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .map_or(0, |reply| reply.atom)
        };
        let wm_delete_window = intern(b"WM_DELETE_WINDOW");

        if cfg.framed {
            let (protocols, net_wm_name, utf8) = (
                intern(b"WM_PROTOCOLS"),
                intern(b"_NET_WM_NAME"),
                intern(b"UTF8_STRING"),
            );
            let _ = conn.change_property32(
                PropMode::REPLACE,
                window,
                protocols,
                AtomEnum::ATOM,
                &[wm_delete_window],
            );
            let _ = conn.change_property8(
                PropMode::REPLACE,
                window,
                net_wm_name,
                utf8,
                b"Input Overlay",
            );
            let mut hints = WmSizeHints::new();

            hints.position = Some((WmSizeHintsSpecification::UserSpecified, pos.0, pos.1));
            hints.size = Some((
                WmSizeHintsSpecification::UserSpecified,
                cfg.width.max(1) as i32,
                cfg.height.max(1) as i32,
            ));
            hints.min_size = Some((64, 64));

            let _ = hints.set_normal_hints(&conn, window);
        }

        let gc = conn.generate_id().map_err(|e| e.to_string())?;

        conn.create_gc(gc, window, &CreateGCAux::new())
            .map_err(|e| e.to_string())?;

        let this = Self {
            conn,
            root,
            window,
            gc,
            cfg: cfg.clone(),
            pos,
            monitors,
            monitors_at: Instant::now(),
            raised_at: Instant::now(),
            drag: None,
            last_frame: Vec::new(),
            last_size: (0, 0),
            closed: false,
            wm_delete_window,
            resized_at: None,
        };

        if !cfg.framed {
            this.apply_input_shape();
        }

        this.conn.map_window(window).map_err(|e| e.to_string())?;
        this.conn.flush().map_err(|e| e.to_string())?;

        Ok(this)
    }

    //click passthrough
    fn apply_input_shape(&self) {
        let rects: Vec<Rectangle> = if self.cfg.locked {
            Vec::new()
        } else {
            vec![Rectangle {
                x: 0,
                y: 0,
                width: self.cfg.width.max(1) as u16,
                height: self.cfg.height.max(1) as u16,
            }]
        };

        let _ = self.conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            self.window,
            0,
            0,
            &rects,
        );
    }

    fn put_frame(&self) {
        let (width, height) = self.last_size;

        if width == 0 || height == 0 || self.last_frame.is_empty() {
            return;
        }

        let row = width as usize * 4;

        //stay under the server's request size limit by sending the image in strips
        let max_bytes = self
            .conn
            .maximum_request_bytes()
            .saturating_sub(64)
            .max(row);
        let rows_per = (max_bytes / row).clamp(1, height as usize);
        let mut y = 0usize;

        while y < height as usize {
            let rows = rows_per.min(height as usize - y);
            let data = &self.last_frame[y * row..(y + rows) * row];

            let _ = self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.window,
                self.gc,
                width as u16,
                rows as u16,
                0,
                y as i16,
                0,
                32,
                data,
            );

            y += rows;
        }

        let _ = self.conn.flush();
    }

    fn monitor_origin(&self) -> (i32, i32) {
        find_monitor(&self.monitors, &self.cfg.monitor)
            .map_or((0, 0), |monitor| (monitor.x, monitor.y))
    }

    fn refresh_monitors(&mut self) {
        if let Some(list) = monitors_of(&self.conn, self.root) {
            self.monitors = list;
        }

        self.monitors_at = Instant::now();
    }

    fn raise(&self) {
        let _ = self.conn.configure_window(
            self.window,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        );
        let _ = self.conn.flush();
    }
}

fn absolute_pos(monitors: &[MonitorInfo], cfg: &WindowConfig) -> (i32, i32) {
    let (monitor_x, monitor_y) =
        find_monitor(monitors, &cfg.monitor).map_or((0, 0), |monitor| (monitor.x, monitor.y));

    (monitor_x + cfg.x, monitor_y + cfg.y)
}

impl OverlayWindow for X11Window {
    fn pixel_size(&self) -> (u32, u32) {
        (self.cfg.width.max(1), self.cfg.height.max(1))
    }

    fn present(&mut self, rgba: &[u8], width: u32, height: u32) {
        let len = width as usize * height as usize * 4;

        if width == 0 || height == 0 || rgba.len() < len {
            return;
        }

        self.last_frame.resize(len, 0);
        rgba_to_bgra(&rgba[..len], &mut self.last_frame);
        self.last_size = (width, height);
        self.put_frame();
    }

    fn configure(&mut self, cfg: &WindowConfig) {
        let locked_changed = cfg.locked != self.cfg.locked;
        let size_changed = (cfg.width, cfg.height) != (self.cfg.width, self.cfg.height);

        self.cfg = cfg.clone();
        self.refresh_monitors();
        self.pos = absolute_pos(&self.monitors, cfg);

        let aux = ConfigureWindowAux::new()
            .x(self.pos.0)
            .y(self.pos.1)
            .width(cfg.width.max(1))
            .height(cfg.height.max(1));
        let aux = if cfg.framed {
            aux
        } else {
            aux.stack_mode(StackMode::ABOVE)
        };
        let _ = self.conn.configure_window(self.window, &aux);

        if !cfg.framed && (locked_changed || size_changed) {
            self.apply_input_shape();
        }

        if locked_changed {
            self.drag = None;
        }

        let _ = self.conn.flush();
    }

    fn poll(&mut self) -> Vec<WindowEvent> {
        let mut events = Vec::new();

        loop {
            match self.conn.poll_for_event() {
                Ok(Some(event)) => match event {
                    Event::ButtonPress(event)
                        if event.detail == BUTTON_LEFT && !self.cfg.locked =>
                    {
                        self.drag = Some(Drag {
                            root_start: (event.root_x as i32, event.root_y as i32),
                            window_start: self.pos,
                        });
                    }

                    Event::MotionNotify(event) => {
                        if let Some(drag) = &self.drag {
                            let offset_x = event.root_x as i32 - drag.root_start.0;
                            let offset_y = event.root_y as i32 - drag.root_start.1;
                            let (x, y) = (
                                drag.window_start.0 + offset_x,
                                drag.window_start.1 + offset_y,
                            );

                            if (x, y) != self.pos {
                                self.pos = (x, y);

                                let _ = self.conn.configure_window(
                                    self.window,
                                    &ConfigureWindowAux::new().x(x).y(y),
                                );
                                let _ = self.conn.flush();
                            }
                        }
                    }

                    Event::ButtonRelease(event) if event.detail == BUTTON_LEFT => {
                        if self.drag.take().is_some() {
                            let (monitor_x, monitor_y) = self.monitor_origin();

                            self.cfg.x = self.pos.0 - monitor_x;
                            self.cfg.y = self.pos.1 - monitor_y;
                            events.push(WindowEvent::Moved {
                                x: self.cfg.x,
                                y: self.cfg.y,
                            });
                        }
                    }

                    Event::Expose(event) if event.count == 0 => self.put_frame(),
                    Event::VisibilityNotify(_) if !self.cfg.framed => self.raise(),

                    Event::ConfigureNotify(event)
                        if self.cfg.framed && event.window == self.window =>
                    {
                        let size = (event.width as u32, event.height as u32);

                        if size.0 > 0 && size.1 > 0 && size != (self.cfg.width, self.cfg.height) {
                            self.cfg.width = size.0;
                            self.cfg.height = size.1;
                            self.resized_at = Some(Instant::now());
                        }
                    }

                    Event::ClientMessage(event)
                        if self.cfg.framed
                            && event.format == 32
                            && event.data.as_data32()[0] == self.wm_delete_window =>
                    {
                        events.push(WindowEvent::CloseRequested);
                    }

                    _ => {}
                },

                Ok(None) => break,

                Err(e) => {
                    if !self.closed {
                        tracing::error!("overlay: x11 connection lost: {e}");
                        self.closed = true;
                        events.push(WindowEvent::Closed);
                    }

                    break;
                }
            }
        }

        if self
            .resized_at
            .is_some_and(|resized| resized.elapsed() >= RESIZE_SETTLE)
        {
            self.resized_at = None;
            events.push(WindowEvent::Resized {
                width: self.cfg.width,
                height: self.cfg.height,
            });
        }

        if !self.cfg.framed && self.raised_at.elapsed() >= TOPMOST_EVERY && self.drag.is_none() {
            self.raised_at = Instant::now();
            self.raise();
        }

        if self.monitors_at.elapsed() >= MONITOR_REFRESH_EVERY {
            self.refresh_monitors();
        }

        events
    }

    fn refresh_hz(&self) -> f64 {
        let (center_x, center_y) = (
            self.pos.0 + self.cfg.width as i32 / 2,
            self.pos.1 + self.cfg.height as i32 / 2,
        );

        self.monitors
            .iter()
            .find(|monitor| {
                center_x >= monitor.x
                    && center_y >= monitor.y
                    && center_x < monitor.x + monitor.width as i32
                    && center_y < monitor.y + monitor.height as i32
            })
            .or_else(|| find_monitor(&self.monitors, &self.cfg.monitor))
            .map_or(60.0, |monitor| monitor.refresh_hz)
    }

    fn backend(&self) -> &'static str {
        "x11"
    }
}

impl Drop for X11Window {
    fn drop(&mut self) {
        let _ = self.conn.destroy_window(self.window);
        let _ = self.conn.flush();
    }
}
