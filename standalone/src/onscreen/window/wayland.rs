use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_callback, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, EventQueue, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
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

use super::{rgba_to_bgra, MonitorInfo, OverlayWindow, WindowConfig, WindowEvent};

//linux input event code for the left mouse button
const BTN_LEFT: u32 = 0x110;
//a framed window gets a stream of configures while it's resized, report the size once it settles
const RESIZE_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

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

    let desc = info
        .description
        .clone()
        .filter(|desc| !desc.is_empty() && *desc != id);

    MonitorInfo {
        label: match desc {
            Some(desc) => format!("{id} - {desc} ({width}x{height} @ {refresh_hz:.0}Hz)"),
            None => format!("{id} ({width}x{height} @ {refresh_hz:.0}Hz)"),
        },

        id,
        x,
        y,
        width: width.max(0) as u32,
        height: height.max(0) as u32,
        refresh_hz,
        primary: false,
    }
}

//monitor listing------------------------------------------------------------------

struct ListState {
    registry: RegistryState,
    outputs: OutputState,
}

impl OutputHandler for ListState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ProvidesRegistryState for ListState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState];
}

delegate_registry!(ListState);
smithay_client_toolkit::delegate_dispatch2!(ListState);

pub fn list_monitors() -> Option<Vec<MonitorInfo>> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<ListState>(&conn).ok()?;
    let qh = queue.handle();

    //only meaningful when the overlay can actually be shown here
    let has_layer_shell = globals.contents().with_list(|list| {
        list.iter()
            .any(|global| global.interface == "zwlr_layer_shell_v1")
    });

    if !has_layer_shell {
        return None;
    }

    let mut state = ListState {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
    };

    queue.roundtrip(&mut state).ok()?;
    queue.roundtrip(&mut state).ok()?;

    let mut list: Vec<MonitorInfo> = state
        .outputs
        .outputs()
        .filter_map(|output| state.outputs.info(&output))
        .map(|info| output_monitor(&info))
        .collect();

    list.sort_by_key(|monitor| (monitor.x, monitor.y));

    if let Some(first) = list.first_mut() {
        first.primary = true;
    }

    Some(list)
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
    layer: Option<LayerSurface>,

    //framed mode
    window: Option<Window>,
    close_requested: bool,
    resized_at: Option<std::time::Instant>,
    pointer: Option<wl_pointer::WlPointer>,

    entered_output: Option<wl_output::WlOutput>,
    target_output: Option<wl_output::WlOutput>,
    configured: bool,
    closed: bool,
    scale: i32,
    cfg: WindowConfig,

    drag: Option<(f64, f64)>,

    move_in_flight: bool,
    moved: Option<(i32, i32)>,
}

impl State {
    fn find_output(&self, id: &str) -> Option<wl_output::WlOutput> {
        let matching = (!id.is_empty())
            .then(|| {
                self.outputs.outputs().find(|output| {
                    self.outputs.info(output).is_some_and(|info| {
                        info.name.as_deref() == Some(id) || format!("output-{}", info.id) == id
                    })
                })
            })
            .flatten();

        matching.or_else(|| {
            self.outputs
                .outputs()
                .filter_map(|output| {
                    self.outputs
                        .info(&output)
                        .map(|info| (info.logical_position.unwrap_or((0, 0)), output))
                })
                .min_by_key(|(pos, _)| *pos)
                .map(|(_, output)| output)
        })
    }

    fn surface(&self) -> Option<&wl_surface::WlSurface> {
        self.layer
            .as_ref()
            .map(|layer| layer.wl_surface())
            .or_else(|| self.window.as_ref().map(|window| window.wl_surface()))
    }

    fn create_surface(&mut self, qh: &QueueHandle<Self>) {
        self.layer = None;

        self.window = None;
        self.configured = false;
        self.entered_output = None;
        self.target_output = self.find_output(&self.cfg.monitor);

        if self.cfg.framed {
            self.create_window(qh);
        } else {
            self.create_layer(qh);
        }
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

    fn create_layer(&mut self, qh: &QueueHandle<Self>) {
        let Some(layer_shell) = &self.layer_shell else {
            return;
        };

        let surface = self.compositor.create_surface(qh);

        let layer = layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("input-overlay"),
            self.target_output.as_ref(),
        );

        layer.set_anchor(Anchor::TOP | Anchor::LEFT);

        //-1: ignore panels exclusive zones.. the position is always from the outputs corner
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_size(self.cfg.width.max(1), self.cfg.height.max(1));
        layer.set_margin(self.cfg.y, 0, 0, self.cfg.x);
        self.layer = Some(layer);
        self.apply_input_region();

        if let Some(layer) = &self.layer {
            layer.commit();
        }
    }

    //click passthrough
    fn apply_input_region(&self) {
        let Some(layer) = &self.layer else {
            return;
        };

        if self.cfg.locked {
            if let Ok(region) = Region::new(&self.compositor) {
                layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
        } else {
            layer.wl_surface().set_input_region(None);
        }
    }

    fn output_size(&self) -> Option<(i32, i32)> {
        let output = self
            .entered_output
            .as_ref()
            .or(self.target_output.as_ref())?;

        self.outputs.info(output)?.logical_size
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
        self.scale = factor.max(1);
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
        output: &wl_output::WlOutput,
    ) {
        self.entered_output = Some(output.clone());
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

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.configured = true;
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

        self.configured = true;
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
        let Some(layer) = &self.layer else {
            return;
        };

        for event in events {
            if &event.surface != layer.wl_surface() {
                continue;
            }

            match event.kind {
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } if !self.cfg.locked => {
                    self.drag = Some(event.position);
                    self.move_in_flight = false;
                }

                PointerEventKind::Motion { .. } => {
                    let Some(press_spot) = self.drag else {
                        continue;
                    };

                    if self.move_in_flight {
                        continue;
                    }

                    let offset_x = (event.position.0 - press_spot.0).round() as i32;
                    let offset_y = (event.position.1 - press_spot.1).round() as i32;
                    let mut x = self.cfg.x + offset_x;
                    let mut y = self.cfg.y + offset_y;

                    if let Some((output_width, output_height)) = self.output_size() {
                        x = x.clamp(0, (output_width - self.cfg.width as i32).max(0));
                        y = y.clamp(0, (output_height - self.cfg.height as i32).max(0));
                    } else {
                        x = x.max(0);
                        y = y.max(0);
                    }

                    if (x, y) != (self.cfg.x, self.cfg.y) {
                        self.cfg.x = x;
                        self.cfg.y = y;

                        layer.set_margin(y, 0, 0, x);
                        layer.commit();

                        conn.display().sync(qh, MoveSynced);
                        self.move_in_flight = true;
                    }
                }

                PointerEventKind::Release {
                    button: BTN_LEFT, ..
                }
                | PointerEventKind::Leave { .. }
                    if self.drag.take().is_some() =>
                {
                    self.moved = Some((self.cfg.x, self.cfg.y));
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

        let mut state = State {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
            seats: SeatState::new(&globals, &qh),
            compositor,
            shm,
            layer_shell,
            xdg_shell,
            pool: None,
            layer: None,
            window: None,
            close_requested: false,
            resized_at: None,
            pointer: None,
            entered_output: None,
            target_output: None,
            configured: false,
            closed: false,
            scale: 1,
            cfg: cfg.clone(),
            drag: None,
            move_in_flight: false,
            moved: None,
        };

        //one for globals nd one for the output names
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        state.create_surface(&qh);
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;

        Ok(Self {
            conn,
            queue,
            state,
            closed_reported: false,
        })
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

        if !self.state.configured || width == 0 || height == 0 || rgba.len() < len {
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

        let surface = self
            .state
            .layer
            .as_ref()
            .map(|layer| layer.wl_surface())
            .or_else(|| self.state.window.as_ref().map(|window| window.wl_surface()));

        let (Some(pool), Some(surface)) = (self.state.pool.as_mut(), surface) else {
            return;
        };

        let (buffer, canvas) = match pool.create_buffer(
            width as i32,
            height as i32,
            width as i32 * 4,
            wl_shm::Format::Argb8888,
        ) {
            Ok(b) => b,

            Err(e) => {
                tracing::error!("overlay: wayland buffer: {e}");
                return;
            }
        };

        rgba_to_bgra(&rgba[..len], &mut canvas[..len]);

        surface.set_buffer_scale(self.state.scale.max(1));
        surface.damage_buffer(0, 0, width as i32, height as i32);

        if buffer.attach_to(surface).is_err() {
            return;
        }

        surface.commit();

        let _ = self.conn.flush();
    }

    fn configure(&mut self, cfg: &WindowConfig) {
        let recreate = cfg.framed != self.state.cfg.framed
            || (!cfg.framed && cfg.monitor != self.state.cfg.monitor);

        self.state.cfg = cfg.clone();
        self.state.drag = None;

        let qh = self.queue.handle();

        if recreate || self.state.surface().is_none() {
            self.state.create_surface(&qh);
        } else if let Some(layer) = &self.state.layer {
            layer.set_size(cfg.width.max(1), cfg.height.max(1));
            layer.set_margin(cfg.y, 0, 0, cfg.x);
            self.state.apply_input_region();
            layer.commit();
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

        if let Some((x, y)) = self.state.moved.take() {
            events.push(WindowEvent::Moved { x, y });
        }

        if std::mem::take(&mut self.state.close_requested) {
            events.push(WindowEvent::CloseRequested);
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
        self.state
            .entered_output
            .as_ref()
            .or(self.state.target_output.as_ref())
            .and_then(|output| self.state.outputs.info(output))
            .map(|info| output_monitor(&info).refresh_hz)
            .unwrap_or(60.0)
    }

    fn backend(&self) -> &'static str {
        "wayland"
    }
}
