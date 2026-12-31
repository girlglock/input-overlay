use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::randr::{self, ConnectionExt as _, ModeFlag};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClipOrdering, ColormapAlloc, ConfigureWindowAux,
    ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, PropMode, Rectangle,
    StackMode, VisualClass, Window, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{monitor_at, rgba_to_bgra, Edges, MonitorInfo, OverlayWindow, WindowConfig, WindowEvent};

const TOPMOST_EVERY: Duration = Duration::from_secs(2);
const MONITOR_REFRESH_EVERY: Duration = Duration::from_secs(5);
const BUTTON_LEFT: u8 = 1;

const RESIZE_SETTLE: Duration = Duration::from_millis(300);

//cursor font
const CURSOR_ARROW: u16 = 68;
const CURSOR_MOVE: u16 = 52;
const CURSOR_LEFT: u16 = 70;
const CURSOR_RIGHT: u16 = 96;
const CURSOR_TOP: u16 = 138;
const CURSOR_BOTTOM: u16 = 16;
const CURSOR_TOP_LEFT: u16 = 134;
const CURSOR_TOP_RIGHT: u16 = 136;
const CURSOR_BOTTOM_LEFT: u16 = 12;
const CURSOR_BOTTOM_RIGHT: u16 = 14;

fn cursor_glyph(edges: Edges, unlocked: bool) -> u16 {
    if !unlocked {
        return CURSOR_ARROW;
    }

    match (edges.left, edges.right, edges.top, edges.bottom) {
        (true, _, true, _) => CURSOR_TOP_LEFT,
        (_, true, true, _) => CURSOR_TOP_RIGHT,
        (true, _, _, true) => CURSOR_BOTTOM_LEFT,
        (_, true, _, true) => CURSOR_BOTTOM_RIGHT,
        (true, ..) => CURSOR_LEFT,
        (_, true, ..) => CURSOR_RIGHT,
        (_, _, true, _) => CURSOR_TOP,
        (_, _, _, true) => CURSOR_BOTTOM,
        _ => CURSOR_MOVE,
    }
}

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

        list.push(MonitorInfo {
            id: String::from_utf8_lossy(&info.name).into_owned(),
            x: crtc.x as i32,
            y: crtc.y as i32,
            width: crtc.width as u32,
            height: crtc.height as u32,
            refresh_hz,
        });
    }

    Some(list)
}

struct Drag {
    root_start: (i32, i32),
    window_start: (i32, i32),
    size_start: (u32, u32),
    edges: Edges,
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
    refresh_hz: f64,
    cursor_font: Option<u32>,
    cursors: std::collections::HashMap<u16, u32>,
    shown_cursor: u16,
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
        let pos = (cfg.x, cfg.y);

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
                    | EventMask::POINTER_MOTION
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

        let cursor_font = conn.generate_id().ok().filter(|font| {
            conn.open_font(*font, b"cursor")
                .is_ok_and(|cookie| cookie.check().is_ok())
        });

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
            refresh_hz: 60.0,
            cursor_font,
            cursors: std::collections::HashMap::new(),
            shown_cursor: CURSOR_ARROW,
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

    fn set_cursor(&mut self, glyph: u16) {
        if glyph == self.shown_cursor {
            return;
        }

        let Some(font) = self.cursor_font else {
            return;
        };

        let cursor = match self.cursors.get(&glyph) {
            Some(cursor) => *cursor,

            None => {
                let Ok(cursor) = self.conn.generate_id() else {
                    return;
                };

                let created = self.conn.create_glyph_cursor(
                    cursor, font, font, glyph, glyph + 1, 0, 0, 0, 0xffff, 0xffff, 0xffff,
                );

                if created.is_err() {
                    return;
                }

                self.cursors.insert(glyph, cursor);

                cursor
            }
        };

        let _ = self.conn.change_window_attributes(
            self.window,
            &ChangeWindowAttributesAux::new().cursor(cursor),
        );

        let _ = self.conn.flush();
        self.shown_cursor = glyph;
    }

      //monitor under the overlay center
    fn update_refresh(&mut self) {
        let center_x = self.pos.0 + self.cfg.width as i32 / 2;
        let center_y = self.pos.1 + self.cfg.height as i32 / 2;

        self.refresh_hz = monitor_at(&self.monitors, center_x, center_y).map_or(60.0, |monitor| monitor.refresh_hz);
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
        self.pos = (cfg.x, cfg.y);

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
            self.set_cursor(cursor_glyph(Edges::default(), !cfg.locked));
        }

        let _ = self.conn.flush();
    }

    fn poll(&mut self) -> Vec<WindowEvent> {
        let mut events = Vec::new();

        loop {
            match self.conn.poll_for_event() {
                Ok(Some(event)) => match event {
                    Event::ButtonPress(event)
                        if event.detail == BUTTON_LEFT && !self.cfg.locked && !self.cfg.framed =>
                    {
                        let size = (self.cfg.width.max(1), self.cfg.height.max(1));

                        self.drag = Some(Drag {
                            root_start: (event.root_x as i32, event.root_y as i32),
                            window_start: self.pos,
                            size_start: size,
                            edges: Edges::at(event.event_x as f64, event.event_y as f64, size.0, size.1),
                        });
                    }

                    Event::MotionNotify(event) => match &self.drag {
                        Some(drag) => {
                            let delta_x = event.root_x as i32 - drag.root_start.0;
                            let delta_y = event.root_y as i32 - drag.root_start.1;

                            let start = (
                                drag.window_start.0,
                                drag.window_start.1,
                                drag.size_start.0,
                                drag.size_start.1,
                            );

                            let (x, y, width, height) = if drag.edges.any() {
                                drag.edges.apply(start, delta_x, delta_y)
                            } else {
                                (start.0 + delta_x, start.1 + delta_y, start.2, start.3)
                            };

                            let resized = (width, height) != (self.cfg.width, self.cfg.height);

                            if (x, y) != self.pos || resized {
                                self.pos = (x, y);
                                self.cfg.width = width;
                                self.cfg.height = height;

                                let aux = ConfigureWindowAux::new()
                                    .x(x)
                                    .y(y)
                                    .width(width)
                                    .height(height);

                                let _ = self.conn.configure_window(self.window, &aux);

                                if resized {
                                    self.apply_input_shape();
                                }

                                let _ = self.conn.flush();
                            }
                        }

                        None if !self.cfg.locked && !self.cfg.framed => {
                            let edges = Edges::at(
                                event.event_x as f64,
                                event.event_y as f64,
                                self.cfg.width,
                                self.cfg.height,
                            );

                            self.set_cursor(cursor_glyph(edges, true));
                        }

                        None => {}
                    },

                    Event::ButtonRelease(event) if event.detail == BUTTON_LEFT => {
                        if let Some(drag) = self.drag.take() {
                            if self.pos != (self.cfg.x, self.cfg.y) {
                                self.cfg.x = self.pos.0;
                                self.cfg.y = self.pos.1;

                                events.push(WindowEvent::Moved {
                                    x: self.cfg.x,
                                    y: self.cfg.y,
                                });
                            }

                            if (self.cfg.width, self.cfg.height) != drag.size_start {
                                events.push(WindowEvent::Resized {
                                    width: self.cfg.width,
                                    height: self.cfg.height,
                                });
                            }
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

        if self.drag.is_none() {
            self.update_refresh();
        }

        events
    }

    fn refresh_hz(&self) -> f64 {
        self.refresh_hz
    }

    fn backend(&self) -> &'static str {
        "x11"
    }

    fn monitors(&self) -> Vec<MonitorInfo> {
        self.monitors.clone()
    }

    fn find_cursor(&mut self) -> Option<(i32, i32)> {
        let reply = self.conn.query_pointer(self.root).ok()?.reply().ok()?;

        Some((reply.root_x as i32, reply.root_y as i32))
    }
}

impl Drop for X11Window {
    fn drop(&mut self) {
        let _ = self.conn.destroy_window(self.window);
        let _ = self.conn.flush();
    }
}
