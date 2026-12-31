use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_callback, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, EventQueue, QueueHandle};
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::cursor_shape::CursorShapeManager;
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::xdg::window::{
    Window, WindowConfigure, WindowDecorations, WindowHandler,
};
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_registry, registry_handlers};

use super::{monitor_at, rgba_to_bgra, Edges, MonitorInfo, OverlayWindow, WindowConfig, WindowEvent};

//linux input event code for the left mouse button
const BTN_LEFT: u32 = 0x110;
//a framed window gets a stream of configures while it's resized, report the size once it settles
const RESIZE_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);
const CATCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

//x, y, w, h in desktop coords
type Rect = (i32, i32, u32, u32);

fn output_monitor(info: &smithay_client_toolkit::output::OutputInfo) -> MonitorInfo {
    let id = info
        .name
        .clone()
        .unwrap_or_else(|| format!("output-{}", info.id));

    let (x, y) = info.logical_position.unwrap_or((0, 0));

    let (width, height) = info.logical_size.unwrap_or_else(|| {
        info.modes
            .iter()
            .find(|mode| mode.current)
            .map_or((0, 0), |mode| mode.dimensions)
    });

    let refresh_hz = info
        .modes
        .iter()
        .find(|mode| mode.current)
        .map(|mode| mode.refresh_rate as f64 / 1000.0)
        .filter(|hz| *hz > 1.0)
        .unwrap_or(60.0);

    MonitorInfo {
        id,
        x,
        y,
        width: width.max(0) as u32,
        height: height.max(0) as u32,
        refresh_hz,
    }
}

//TODO: refactor all this bs
fn intersect(rect: Rect, monitor: &MonitorInfo) -> Option<Rect> {
    let left = rect.0.max(monitor.x);
    let top = rect.1.max(monitor.y);
    let right = (rect.0 + rect.2 as i32).min(monitor.x + monitor.width as i32);
    let bottom = (rect.1 + rect.3 as i32).min(monitor.y + monitor.height as i32);

    (right > left && bottom > top).then(|| (left, top, (right - left) as u32, (bottom - top) as u32))
}

fn cursor_shape(edges: Edges) -> Shape {
    match (edges.left, edges.right, edges.top, edges.bottom) {
        (true, _, true, _) => Shape::NwResize,
        (_, true, true, _) => Shape::NeResize,
        (true, _, _, true) => Shape::SwResize,
        (_, true, _, true) => Shape::SeResize,
        (true, ..) => Shape::WResize,
        (_, true, ..) => Shape::EResize,
        (_, _, true, _) => Shape::NResize,
        (_, _, _, true) => Shape::SResize,
        _ => Shape::Move,
    }
}

#[derive(Clone, Copy)]
struct Drag {
    //wher the mouse pointer was then starting a drag 
    press: (f64, f64),
    start: Rect,
    edges: Edges,
}

//layer can only be on one monitor at once (?).. slice TODO: revisit this bs aswell
struct Piece {
    output: wl_output::WlOutput,
    layer: LayerSurface,
    rect: Rect,
    output_origin: (i32, i32),
    configured: bool,
}

impl Piece {
    fn apply_geometry(&self) {
        self.layer.set_size(self.rect.2.max(1), self.rect.3.max(1));

        self.layer.set_margin(
            self.rect.1 - self.output_origin.1,
            0,
            0,
            self.rect.0 - self.output_origin.0,
        );
    }
}

struct Catcher {
    layer: LayerSurface,
    output_origin: (i32, i32),
}

//overlay surface------------------------------------------------------------------

struct State {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    shm: Shm,
    layer_shell: Option<LayerShell>,
    xdg_shell: Option<XdgShell>,
    pool: Option<SlotPool>,
    pieces: Vec<Piece>,

    //framed mode
    window: Option<Window>,
    window_configured: bool,
    close_requested: bool,
    resized_at: Option<std::time::Instant>,

    pointer: Option<wl_pointer::WlPointer>,
    cursor_shapes: Option<CursorShapeManager>,
    shape_device: Option<WpCursorShapeDeviceV1>,
    enter_serial: Option<u32>,
    shown_shape: Option<Shape>,
    needs_redraw: bool,
    needs_reslice: bool,
    needs_layout: bool,
    closed: bool,
    scale: i32,
    cfg: WindowConfig,

    drag: Option<Drag>,

    grab_surface: Option<wl_surface::WlSurface>,
    move_in_flight: bool,
    moved: Option<(i32, i32)>,
    resized: Option<(u32, u32)>,

    catchers: Vec<Catcher>,
    catcher_pool: Option<SlotPool>,
    catch_started: Option<std::time::Instant>,
    cursor_found: Option<(i32, i32)>,
}

impl State {
    fn monitors(&self) -> Vec<(MonitorInfo, wl_output::WlOutput)> {
        self.outputs
            .outputs()
            .filter_map(|output| {
                let info = self.outputs.info(&output)?;

                Some((output_monitor(&info), output))
            })
            .collect()
    }

    fn monitor_infos(&self) -> Vec<MonitorInfo> {
        self.monitors().into_iter().map(|(info, _)| info).collect()
    }

    fn overlay_rect(&self) -> Rect {
        (self.cfg.x, self.cfg.y, self.cfg.width.max(1), self.cfg.height.max(1))
    }

    //preventing the overlay from going outside the monitor
    fn keep_reachable(&self, rect: Rect) -> Rect {
        let (x, y, width, height) = rect;
        let center_x = x + width as i32 / 2;
        let center_y = y + height as i32 / 2;
        let infos = self.monitor_infos();

        let Some(monitor) = monitor_at(&infos, center_x, center_y) else {
            return rect;
        };

        let (right, bottom) = (monitor.x + monitor.width as i32, monitor.y + monitor.height as i32);

        if (monitor.x..right).contains(&center_x) && (monitor.y..bottom).contains(&center_y) {
            return rect;
        }

        let width = (width as i32).min(monitor.width.max(1) as i32);
        let height = (height as i32).min(monitor.height.max(1) as i32);

        (
            x.clamp(monitor.x, right - width),
            y.clamp(monitor.y, bottom - height),
            width as u32,
            height as u32,
        )
    }

    fn piece_at(&self, surface: &wl_surface::WlSurface) -> Option<&Piece> {
        self.pieces.iter().find(|piece| piece.layer.wl_surface() == surface)
    }

    fn layout(&mut self, qh: &QueueHandle<Self>) {
        if self.cfg.framed || self.layer_shell.is_none() {
            return;
        }

        let overlay = self.overlay_rect();

        let wanted: Vec<(MonitorInfo, wl_output::WlOutput, Rect)> = self
            .monitors()
            .into_iter()
            .filter_map(|(info, output)| intersect(overlay, &info).map(|rect| (info, output, rect)))
            .collect();

        let grab = self.grab_surface.clone();

        //a grabbed piece stays until mouse lets go
        self.pieces.retain_mut(|piece| {
            let still_wanted = wanted.iter().any(|(_, output, _)| *output == piece.output);
            let grabbed = grab.as_ref() == Some(piece.layer.wl_surface());

            if !still_wanted && grabbed && (piece.rect.2, piece.rect.3) != (1, 1) {
                piece.rect = (piece.rect.0, piece.rect.1, 1, 1);
                piece.apply_geometry();
                piece.layer.commit();
            }

            still_wanted || grabbed
        });

        for (info, output, rect) in wanted {
            let existing = self.pieces.iter_mut().find(|piece| piece.output == output);

            match existing {
                Some(piece) if piece.rect == rect => {}

                Some(piece) => {
                    if (piece.rect.2, piece.rect.3) != (rect.2, rect.3) {
                        self.needs_reslice = true;
                    }

                    piece.rect = rect;
                    piece.apply_geometry();
                    piece.layer.commit();
                }

                None => {
                    if let Some(piece) = self.create_piece(output, (info.x, info.y), rect, qh) {
                        self.pieces.push(piece);
                    }
                }
            }
        }
    }

    fn create_piece(
        &self,
        output: wl_output::WlOutput,
        output_origin: (i32, i32),
        rect: Rect,
        qh: &QueueHandle<Self>,
    ) -> Option<Piece> {
        let layer_shell = self.layer_shell.as_ref()?;
        let surface = self.compositor.create_surface(qh);

        let layer = layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("input-overlay"),
            Some(&output),
        );

        layer.set_anchor(Anchor::TOP | Anchor::LEFT);

        //-1: ignore panels exclusive zones.. the position is always from the outputs corner
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);

        let piece = Piece {
            output,
            layer,
            rect,
            output_origin,
            configured: false,
        };

        piece.apply_geometry();
        self.apply_input_region(&piece);
        piece.layer.commit();

        Some(piece)
    }

    fn surface(&self) -> Option<&wl_surface::WlSurface> {
        self.pieces
            .first()
            .map(|piece| piece.layer.wl_surface())
            .or_else(|| self.window.as_ref().map(|window| window.wl_surface()))
    }

    fn create_surface(&mut self, qh: &QueueHandle<Self>) {
        self.pieces.clear();
        self.window = None;
        self.window_configured = false;
        self.grab_surface = None;
        self.enter_serial = None;
        self.shown_shape = None;

        if self.cfg.framed {
            self.create_window(qh);
            return;
        }

        //IMPORTANT: for when a monitor is gone, reposition the overlay somewhere safe
        let (x, y, width, height) = self.keep_reachable(self.overlay_rect());

        if (x, y) != (self.cfg.x, self.cfg.y) {
            self.moved = Some((x, y));
        }

        self.cfg.x = x;
        self.cfg.y = y;
        self.cfg.width = width;
        self.cfg.height = height;
        self.layout(qh);
    }

    fn create_window(&mut self, qh: &QueueHandle<Self>) {
        let Some(xdg_shell) = &self.xdg_shell else {
            return;
        };

        let surface = self.compositor.create_surface(qh);
        let window = xdg_shell.create_window(surface, WindowDecorations::RequestServer, qh);

        window.set_title("Input Overlay");
        window.set_app_id("input-overlay-ws");
        window.set_min_size(Some((64, 64)));
        window.commit();
        self.window = Some(window);
    }

    //click passthrough
    fn apply_input_region(&self, piece: &Piece) {
        let surface = piece.layer.wl_surface();

        if self.cfg.locked {
            if let Ok(region) = Region::new(&self.compositor) {
                surface.set_input_region(Some(region.wl_region()));
            }
        } else {
            surface.set_input_region(None);
        }
    }

    fn start_catching(&mut self, qh: &QueueHandle<Self>) {
        self.stop_catching();

        let Some(layer_shell) = self.layer_shell.as_ref() else {
            return;
        };

        let mut catchers = Vec::new();

        for (info, output) in self.monitors() {
            let surface = self.compositor.create_surface(qh);

            let layer = layer_shell.create_layer_surface(
                qh,
                surface,
                Layer::Overlay,
                Some("input-overlay-cursor"),
                Some(&output),
            );

            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();

            catchers.push(Catcher {
                layer,
                output_origin: (info.x, info.y),
            });
        }

        self.catchers = catchers;
        self.catch_started = Some(std::time::Instant::now());
    }

    fn stop_catching(&mut self) {
        self.catchers.clear();
        self.catcher_pool = None;
        self.catch_started = None;
    }

    //invis
    fn map_catcher(&mut self, layer: &LayerSurface, size: (u32, u32)) {
        let width = size.0.max(1) as i32;
        let height = size.1.max(1) as i32;

        if self.catcher_pool.is_none() {
            self.catcher_pool = SlotPool::new((width * height * 4) as usize, &self.shm).ok();
        }

        let Some(pool) = self.catcher_pool.as_mut() else {
            return;
        };

        //fresh pool memory is zeroed, which is already transparent
        if let Ok((buffer, _)) = pool.create_buffer(width, height, width * 4, wl_shm::Format::Argb8888) {
            let surface = layer.wl_surface();

            if buffer.attach_to(surface).is_ok() {
                surface.commit();
            }
        }
    }

    fn update_cursor(&mut self, overlay_local: (f64, f64)) {
        let edges = Edges::at(overlay_local.0, overlay_local.1, self.cfg.width, self.cfg.height);
        let shape = cursor_shape(edges);

        if self.shown_shape == Some(shape) {
            return;
        }

        if let (Some(device), Some(serial)) = (&self.shape_device, self.enter_serial) {
            device.set_shape(serial, shape);
            self.shown_shape = Some(shape);
        }
    }

    fn drag_to(&mut self, pointer: (f64, f64), drag: Drag, conn: &Connection, qh: &QueueHandle<Self>) {
        let delta_x = (pointer.0 - drag.press.0).round() as i32;
        let delta_y = (pointer.1 - drag.press.1).round() as i32;
        let (start_x, start_y, start_width, start_height) = drag.start;

        let rect = if drag.edges.any() {
            drag.edges.apply(drag.start, delta_x, delta_y)
        } else {
            (start_x + delta_x, start_y + delta_y, start_width, start_height)
        };

        let (x, y, width, height) = self.keep_reachable(rect);

        if (x, y, width, height) == self.overlay_rect() {
            return;
        }

        if (width, height) != (self.cfg.width, self.cfg.height) {
            self.needs_redraw = true;
        }

        self.cfg.x = x;
        self.cfg.y = y;
        self.cfg.width = width;
        self.cfg.height = height;
        self.layout(qh);

        conn.display().sync(qh, MoveSynced);
        self.move_in_flight = true;
    }

    fn finish_drag(&mut self, drag: Drag, qh: &QueueHandle<Self>) {
        self.grab_surface = None;
        self.layout(qh);

        if (self.cfg.x, self.cfg.y) != (drag.start.0, drag.start.1) {
            self.moved = Some((self.cfg.x, self.cfg.y));
        }

        if (self.cfg.width, self.cfg.height) != (drag.start.2, drag.start.3) {
            self.resized = Some((self.cfg.width, self.cfg.height));
        }
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        factor: i32,
    ) {
        if factor.max(1) != self.scale {
            self.scale = factor.max(1);
            self.needs_redraw = true;
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    //IMPORTANT: wne the monitors change orientation during overlay being on
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.needs_layout = true;
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.needs_layout = true;
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.needs_layout = true;
    }
}

impl LayerShellHandler for State {
    //schizocat
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.catchers.retain(|catcher| catcher.layer.wl_surface() != layer.wl_surface());
        self.pieces.retain(|piece| piece.layer.wl_surface() != layer.wl_surface());
        self.needs_layout = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if self.catchers.iter().any(|catcher| catcher.layer.wl_surface() == layer.wl_surface()) {
            self.map_catcher(layer, configure.new_size);
            return;
        }

        let piece = self
            .pieces
            .iter_mut()
            .find(|piece| piece.layer.wl_surface() == layer.wl_surface());

        if let Some(piece) = piece {
            if !piece.configured {
                piece.configured = true;
                self.needs_reslice = true;
            }
        }
    }
}

impl WindowHandler for State {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.close_requested = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        if let (Some(width), Some(height)) = configure.new_size {
            let size = (width.get(), height.get());

            if size != (self.cfg.width, self.cfg.height) {
                self.cfg.width = size.0;
                self.cfg.height = size.1;
                self.resized_at = Some(std::time::Instant::now());
            }
        }

        if !self.window_configured {
            self.needs_redraw = true;
        }

        self.window_configured = true;
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();

            self.shape_device = match (&self.cursor_shapes, &self.pointer) {
                (Some(shapes), Some(pointer)) => Some(shapes.get_shape_device(pointer, qh)),
                _ => None,
            };
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(device) = self.shape_device.take() {
                device.destroy();
            }

            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for State {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let catcher_origin = self
                .catchers
                .iter()
                .find(|catcher| catcher.layer.wl_surface() == &event.surface)
                .map(|catcher| catcher.output_origin);

            if let Some(origin) = catcher_origin {
                let located = matches!(
                    event.kind,
                    PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } | PointerEventKind::Press { .. }
                );

                if located {
                    self.cursor_found = Some((
                        origin.0 + event.position.0.round() as i32,
                        origin.1 + event.position.1.round() as i32,
                    ));

                    self.stop_catching();
                }

                continue;
            }

            let Some(piece_origin) = self.piece_at(&event.surface).map(|piece| (piece.rect.0, piece.rect.1)) else {
                continue;
            };

            let pointer = (
                piece_origin.0 as f64 + event.position.0,
                piece_origin.1 as f64 + event.position.1,
            );

            let overlay_local = (pointer.0 - self.cfg.x as f64, pointer.1 - self.cfg.y as f64);

            match event.kind {
                PointerEventKind::Enter { serial } => {
                    self.enter_serial = Some(serial);
                    self.shown_shape = None;

                    if !self.cfg.locked {
                        self.update_cursor(overlay_local);
                    }
                }

                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } if !self.cfg.locked => {
                    self.drag = Some(Drag {
                        press: pointer,
                        start: self.overlay_rect(),
                        edges: Edges::at(overlay_local.0, overlay_local.1, self.cfg.width, self.cfg.height),
                    });

                    self.grab_surface = Some(event.surface.clone());
                    self.move_in_flight = false;
                }

                PointerEventKind::Motion { .. } => match self.drag {
                    Some(_) if self.move_in_flight => {}

                    //only the dragged slice moves
                    Some(drag) if self.grab_surface.as_ref() == Some(&event.surface) => {
                        self.drag_to(pointer, drag, conn, qh);
                    }

                    Some(_) => {}
                    None if !self.cfg.locked => self.update_cursor(overlay_local),
                    None => {}
                },

                PointerEventKind::Release {
                    button: BTN_LEFT, ..
                } => {
                    if let Some(drag) = self.drag.take() {
                        self.finish_drag(drag, qh);
                    }
                }

                _ => {}
            }
        }
    }
}

struct MoveSynced;

impl smithay_client_toolkit::dispatch2::Dispatch2<wl_callback::WlCallback, State> for MoveSynced {
    fn event(
        &self,
        state: &mut State,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.move_in_flight = false;
        }
    }
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);

pub struct WaylandWindow {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    closed_reported: bool,

    last_frame: Vec<u8>,
    last_frame_size: (u32, u32),

    refresh_hz: f64,
}

impl WaylandWindow {
    pub fn create(cfg: &WindowConfig) -> Result<Self, String> {
        let conn = Connection::connect_to_env().map_err(|e| format!("wayland connect: {e}"))?;

        let (globals, mut queue) =
            registry_queue_init::<State>(&conn).map_err(|e| format!("wayland registry: {e}"))?;

        let qh = queue.handle();

        let compositor =
            CompositorState::bind(&globals, &qh).map_err(|e| format!("wl_compositor: {e}"))?;

        let layer_shell = LayerShell::bind(&globals, &qh).ok();

        if layer_shell.is_none() && !cfg.framed {
            return Err("the compositor doesn't support wlr-layer-shell".to_string());
        }

        let xdg_shell = XdgShell::bind(&globals, &qh).ok();

        if xdg_shell.is_none() && cfg.framed {
            return Err("the compositor doesn't support xdg-shell".to_string());
        }

        let shm = Shm::bind(&globals, &qh).map_err(|e| format!("wl_shm: {e}"))?;

        let cursor_shapes = CursorShapeManager::bind(&globals, &qh).ok();

        let mut state = State {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
            seats: SeatState::new(&globals, &qh),
            compositor,
            shm,
            layer_shell,
            xdg_shell,
            pool: None,
            pieces: Vec::new(),
            window: None,
            window_configured: false,
            close_requested: false,
            resized_at: None,
            pointer: None,
            cursor_shapes,
            shape_device: None,
            enter_serial: None,
            shown_shape: None,
            needs_redraw: false,
            needs_reslice: false,
            needs_layout: false,
            closed: false,
            scale: 1,
            cfg: cfg.clone(),
            drag: None,
            grab_surface: None,
            move_in_flight: false,
            moved: None,
            resized: None,
            catchers: Vec::new(),
            catcher_pool: None,
            catch_started: None,
            cursor_found: None,
        };

        //one for globals nd one for the output names&pos
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        state.needs_layout = false;
        state.create_surface(&qh);
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;

        let mut window = Self {
            conn,
            queue,
            state,
            closed_reported: false,
            last_frame: Vec::new(),
            last_frame_size: (0, 0),
            refresh_hz: 60.0,
        };

        window.update_refresh();

        Ok(window)
    }

    //monitor under the overlay center
    fn update_refresh(&mut self) {
        let (x, y, width, height) = self.state.overlay_rect();
        let infos = self.state.monitor_infos();

        self.refresh_hz = monitor_at(&infos, x + width as i32 / 2, y + height as i32 / 2)
            .map_or(60.0, |monitor| monitor.refresh_hz);
    }

    fn reslice(&mut self) {
        let fits = !self.last_frame.is_empty() && self.last_frame_size == self.pixel_size();

        if !fits || self.state.cfg.framed {
            self.state.needs_redraw = true;
            return;
        }

        let frame = std::mem::take(&mut self.last_frame);
        let (width, height) = self.last_frame_size;

        self.present_pieces(&frame, width, height);
        self.last_frame = frame;

        let _ = self.conn.flush();
    }

    fn present_pieces(&mut self, rgba: &[u8], width: u32, height: u32) {
        let scale = self.state.scale.max(1);
        let (overlay_x, overlay_y) = (self.state.cfg.x, self.state.cfg.y);

        let Some(pool) = self.state.pool.as_mut() else {
            return;
        };

        for piece in self.state.pieces.iter().filter(|piece| piece.configured) {
            let piece_width = piece.rect.2 as i32 * scale;
            let piece_height = piece.rect.3 as i32 * scale;
            let offset_x = (piece.rect.0 - overlay_x) * scale;
            let offset_y = (piece.rect.1 - overlay_y) * scale;

            let (buffer, canvas) = match pool.create_buffer(
                piece_width,
                piece_height,
                piece_width * 4,
                wl_shm::Format::Argb8888,
            ) {
                Ok(created) => created,

                Err(e) => {
                    tracing::error!("overlay: wayland buffer: {e}");
                    continue;
                }
            };

            canvas.fill(0);

            let first_column = offset_x.max(0);
            let last_column = (offset_x + piece_width).min(width as i32);

            if last_column > first_column {
                let row_bytes = (last_column - first_column) as usize * 4;

                for row in 0..piece_height {
                    let frame_row = offset_y + row;

                    if frame_row < 0 || frame_row >= height as i32 {
                        continue;
                    }

                    let src_start = (frame_row as usize * width as usize + first_column as usize) * 4;
                    let dst_start = (row as usize * piece_width as usize + (first_column - offset_x) as usize) * 4;

                    rgba_to_bgra(
                        &rgba[src_start..src_start + row_bytes],
                        &mut canvas[dst_start..dst_start + row_bytes],
                    );
                }
            }

            let surface = piece.layer.wl_surface();

            surface.set_buffer_scale(scale);
            surface.damage_buffer(0, 0, piece_width, piece_height);

            if buffer.attach_to(surface).is_ok() {
                surface.commit();
            }
        }
    }

    fn present_window(&mut self, rgba: &[u8], width: u32, height: u32) {
        let len = width as usize * height as usize * 4;
        let scale = self.state.scale.max(1);

        let (Some(pool), Some(window)) = (self.state.pool.as_mut(), self.state.window.as_ref()) else {
            return;
        };

        let (buffer, canvas) = match pool.create_buffer(
            width as i32,
            height as i32,
            width as i32 * 4,
            wl_shm::Format::Argb8888,
        ) {
            Ok(created) => created,

            Err(e) => {
                tracing::error!("overlay: wayland buffer: {e}");
                return;
            }
        };

        rgba_to_bgra(&rgba[..len], &mut canvas[..len]);

        let surface = window.wl_surface();

        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, width as i32, height as i32);

        if buffer.attach_to(surface).is_ok() {
            surface.commit();
        }
    }
}

impl OverlayWindow for WaylandWindow {
    fn pixel_size(&self) -> (u32, u32) {
        let scale = self.state.scale.max(1) as u32;

        (
            self.state.cfg.width.max(1) * scale,
            self.state.cfg.height.max(1) * scale,
        )
    }

    fn present(&mut self, rgba: &[u8], width: u32, height: u32) {
        let len = width as usize * height as usize * 4;

        if width == 0 || height == 0 || rgba.len() < len {
            return;
        }

        if self.state.pool.is_none() {
            match SlotPool::new(len, &self.state.shm) {
                Ok(pool) => self.state.pool = Some(pool),

                Err(e) => {
                    tracing::error!("overlay: wayland shm pool: {e}");
                    return;
                }
            }
        }

        if self.state.cfg.framed {
            if self.state.window_configured {
                self.present_window(rgba, width, height);
            }
        } else {
            self.present_pieces(rgba, width, height);

            self.last_frame.clear();
            self.last_frame.extend_from_slice(&rgba[..len]);
            self.last_frame_size = (width, height);
        }

        let _ = self.conn.flush();
    }

    fn configure(&mut self, cfg: &WindowConfig) {
        let framed_changed = cfg.framed != self.state.cfg.framed;
        let locked_changed = cfg.locked != self.state.cfg.locked;

        self.state.cfg = cfg.clone();
        self.state.drag = None;
        self.state.grab_surface = None;
        self.state.shown_shape = None;

        let qh = self.queue.handle();

        if framed_changed || self.state.surface().is_none() {
            self.state.create_surface(&qh);
        } else if !cfg.framed {
            let (x, y, width, height) = self.state.keep_reachable(self.state.overlay_rect());

            self.state.cfg.x = x;
            self.state.cfg.y = y;
            self.state.cfg.width = width;
            self.state.cfg.height = height;
            self.state.layout(&qh);

            if locked_changed {
                for piece in &self.state.pieces {
                    self.state.apply_input_region(piece);
                    piece.layer.commit();
                }
            }
        }

        let _ = self.conn.flush();
    }

    fn poll(&mut self) -> Vec<WindowEvent> {
        let mut events = Vec::new();
        let _ = self.conn.flush();

        if let Some(guard) = self.queue.prepare_read() {
            if let Err(e) = guard.read() {
                let would_block = matches!(
                    &e,

                    smithay_client_toolkit::reexports::client::backend::WaylandError::Io(io)
                        if io.kind() == std::io::ErrorKind::WouldBlock
                );

                if !would_block {
                    tracing::error!("overlay: wayland read: {e}");
                    self.state.closed = true;
                }
            }
        }

        if let Err(e) = self.queue.dispatch_pending(&mut self.state) {
            tracing::error!("overlay: wayland dispatch: {e}");
            self.state.closed = true;
        }

        //monitor changed or a slice was dropped by de
        if std::mem::take(&mut self.state.needs_layout) && !self.state.cfg.framed && self.state.drag.is_none() {
            let qh = self.queue.handle();
            let (x, y, width, height) = self.state.keep_reachable(self.state.overlay_rect());

            if (x, y) != (self.state.cfg.x, self.state.cfg.y) {
                self.state.moved = Some((x, y));
            }

            self.state.cfg.x = x;
            self.state.cfg.y = y;
            self.state.cfg.width = width;
            self.state.cfg.height = height;
            self.state.layout(&qh);
        }

        if std::mem::take(&mut self.state.needs_reslice) {
            self.reslice();
        }

        if self.state.catch_started.is_some_and(|started| started.elapsed() >= CATCH_TIMEOUT) {
            tracing::warn!("overlay: the mouse never touched the cursor catcher, giving up");
            self.state.stop_catching();
        }

        if let Some((x, y)) = self.state.cursor_found.take() {
            events.push(WindowEvent::CursorFound { x, y });
        }

        if self.state.drag.is_none() {
            self.update_refresh();
        }

        if let Some((x, y)) = self.state.moved.take() {
            events.push(WindowEvent::Moved { x, y });
        }

        if let Some((width, height)) = self.state.resized.take() {
            events.push(WindowEvent::Resized { width, height });
        }

        if std::mem::take(&mut self.state.close_requested) {
            events.push(WindowEvent::CloseRequested);
        }

        if std::mem::take(&mut self.state.needs_redraw) {
            events.push(WindowEvent::Redraw);
        }

        if self
            .state
            .resized_at
            .is_some_and(|resized| resized.elapsed() >= RESIZE_SETTLE)
        {
            self.state.resized_at = None;

            events.push(WindowEvent::Resized {
                width: self.state.cfg.width,
                height: self.state.cfg.height,
            });
        }

        if self.state.closed && !self.closed_reported {
            self.closed_reported = true;
            events.push(WindowEvent::Closed);
        }

        events
    }

    fn refresh_hz(&self) -> f64 {
        self.refresh_hz
    }

    fn backend(&self) -> &'static str {
        "wayland"
    }

    fn monitors(&self) -> Vec<MonitorInfo> {
        self.state.monitor_infos()
    }

    fn find_cursor(&mut self) -> Option<(i32, i32)> {
        let qh = self.queue.handle();

        self.state.start_catching(&qh);

        let _ = self.conn.flush();

        None
    }
}
