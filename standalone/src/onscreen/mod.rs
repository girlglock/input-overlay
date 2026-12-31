mod video;
pub mod window;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use io_ws_common::input_event::InputEvent;
use io_ws_common::services::config::OverlayConfig;
use renderer::overlay_link::{
    decode_json_config, decode_link, default_layout, default_settings, DecodedLink,
};
use renderer::render::{frame_interval, FpsCaps, Renderer};
use tiny_skia::{Color, Paint, Pixmap, PixmapPaint, Rect, Transform};
use tokio::sync::broadcast;
use video::VideoBackground;
use window::{OverlayWindow, WindowConfig, WindowEvent};

const POLL_INTERVAL: Duration = Duration::from_millis(2);
const DEFAULT_SIZE: (u32, u32) = (512, 512);
const MIN_DIMENSION: u32 = 64;
const MAX_DIMENSION: u32 = 7680;

#[derive(rust_embed::Embed)]
#[folder = "$CARGO_MANIFEST_DIR/../obs-plugin/fonts"]
struct OverlayFonts;

#[derive(Clone, Debug, Default)]
pub struct OverlayStatus {
    pub running: bool,
    pub refresh_hz: f64,
    pub error: Option<String>,
}

pub enum OverlayEvent {
    Moved { x: i32, y: i32 },
    Resized { width: u32, height: u32 },
    CloseRequested,
    Status(OverlayStatus),
}

type Notify = Arc<dyn Fn(OverlayEvent) + Send + Sync>;

enum Command {
    Configure(OverlayConfig),
    MoveToCursor,
}

pub struct Overlay {
    bus: broadcast::Sender<InputEvent>,
    data_dir: PathBuf,
    notify: Notify,
    worker: Option<(Sender<Command>, JoinHandle<()>)>,
}

impl Overlay {
    pub fn new(
        bus: broadcast::Sender<InputEvent>,
        data_dir: PathBuf,
        notify: impl Fn(OverlayEvent) + Send + Sync + 'static,
    ) -> Self {
        Self {
            bus,
            data_dir,
            notify: Arc::new(notify),
            worker: None,
        }
    }

    pub fn apply(&mut self, cfg: &OverlayConfig) {
        if !cfg.enabled {
            if self.worker.is_some() {
                self.stop();
            }

            (self.notify)(OverlayEvent::Status(OverlayStatus::default()));
            return;
        }

        if self
            .worker
            .as_ref()
            .is_some_and(|(_, handle)| handle.is_finished())
        {
            self.stop();
        }

        if let Some((tx, _)) = &self.worker {
            if tx.send(Command::Configure(cfg.clone())).is_ok() {
                return;
            }

            self.stop();
        }

        let (tx, rx) = std::sync::mpsc::channel();
        let (cfg, events, notify, data_dir) = (
            cfg.clone(),
            self.bus.subscribe(),
            self.notify.clone(),
            self.data_dir.clone(),
        );

        match std::thread::Builder::new()
            .name("ScreenOverlay".into())
            .spawn(move || run(cfg, rx, events, notify, &data_dir))
        {
            Ok(handle) => self.worker = Some((tx, handle)),

            Err(e) => {
                tracing::error!("overlay: failed to spawn thread: {e}");
                (self.notify)(OverlayEvent::Status(OverlayStatus {
                    error: Some(e.to_string()),
                    ..Default::default()
                }));
            }
        }
    }

    // for when everything else poops itself and you gotta do it manually
    pub fn move_to_cursor(&mut self) {
        if let Some((tx, _)) = &self.worker {
            let _ = tx.send(Command::MoveToCursor);
        }
    }

    fn stop(&mut self) {
        if let Some((tx, handle)) = self.worker.take() {
            drop(tx);

            let _ = handle.join();
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.stop();
    }
}

//fonts---------------------------------------------------------------------------

//plugin has its fonts in a dir next to dll, the standalone poops them out of the exe
fn prepare_fonts(dir: &Path) {
    static DONE: OnceLock<()> = OnceLock::new();

    DONE.get_or_init(|| {
        if let Err(e) = std::fs::create_dir_all(dir) {
            tracing::error!("overlay: can't create {}: {e}", dir.display());
            return;
        }

        for name in OverlayFonts::iter() {
            let Some(file) = OverlayFonts::get(&name) else {
                continue;
            };

            let path = dir.join(name.as_ref());

            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }

            let up_to_date =
                std::fs::metadata(&path).is_ok_and(|meta| meta.len() == file.data.len() as u64);

            if !up_to_date {
                if let Err(e) = std::fs::write(&path, &file.data) {
                    tracing::warn!("overlay: failed to write font {}: {e}", path.display());
                }
            }
        }

        renderer::render::set_fonts_dir(dir.to_path_buf());
    });
}

//config--------------------------------------------------------------------------

pub fn parse_resolution(text: &str) -> (u32, u32) {
    let text = text.trim().to_lowercase();

    if let Some((width, height)) = text.split_once('x') {
        if let (Ok(width), Ok(height)) = (width.trim().parse::<u32>(), height.trim().parse::<u32>())
        {
            return (
                width.clamp(MIN_DIMENSION, MAX_DIMENSION),
                height.clamp(MIN_DIMENSION, MAX_DIMENSION),
            );
        }
    }

    DEFAULT_SIZE
}

fn keep_on_screen(window: &mut dyn OverlayWindow, cfg: &mut OverlayConfig, notify: &Notify) {
    let (width, height) = parse_resolution(&cfg.resolution);
    let (x, y) = window::on_screen(cfg.x, cfg.y, width, height, &window.monitors());

    if (x, y) == (cfg.x, cfg.y) {
        return;
    }

    tracing::info!("overlay: ({}, {}) is off screen, moved it to ({x}, {y})", cfg.x, cfg.y);
    move_to(window, cfg, notify, x, y);
}

fn move_around_cursor(window: &mut dyn OverlayWindow, cfg: &mut OverlayConfig, notify: &Notify, cursor_x: i32, cursor_y: i32) {
    let (width, height) = parse_resolution(&cfg.resolution);
    let (x, y) = window::around_cursor(cursor_x, cursor_y, width, height, &window.monitors());

    tracing::info!("overlay: moved to the cursor at ({x}, {y})");
    move_to(window, cfg, notify, x, y);
}

fn move_to(window: &mut dyn OverlayWindow, cfg: &mut OverlayConfig, notify: &Notify, x: i32, y: i32) {
    cfg.x = x;
    cfg.y = y;
    window.configure(&window_config(cfg));
    notify(OverlayEvent::Moved { x, y });
}

fn window_config(cfg: &OverlayConfig) -> WindowConfig {
    let (width, height) = parse_resolution(&cfg.resolution);

    WindowConfig {
        x: cfg.x,
        y: cfg.y,
        width,
        height,
        locked: cfg.locked,
        framed: cfg.window_mode,
    }
}

//"#rrggbb" or "rrggbb", anything else back to green
pub fn parse_background(text: &str) -> Color {
    let hex = text.trim().trim_start_matches('#');
    let channel = |start: usize| {
        hex.get(start..start + 2)
            .and_then(|digits| u8::from_str_radix(digits, 16).ok())
    };

    match (hex.len(), channel(0), channel(2), channel(4)) {
        (6, Some(r), Some(g), Some(b)) => Color::from_rgba8(r, g, b, 255),
        _ => Color::from_rgba8(0, 255, 0, 255),
    }
}

fn fps_caps(cfg: &OverlayConfig) -> FpsCaps {
    FpsCaps {
        overlay: cfg.fps_cap_overlay,
        pad_background: cfg.fps_cap_pad_background,
        pad_trail: cfg.fps_cap_pad_trail,
        history: cfg.fps_cap_history,
    }
}

fn source_key(cfg: &OverlayConfig) -> (bool, &str, &str) {
    (cfg.use_link, cfg.link.trim(), cfg.json_file.trim())
}

fn load_source(cfg: &OverlayConfig) -> Option<DecodedLink> {
    if cfg.use_link {
        let link = cfg.link.trim();

        return (!link.is_empty()).then(|| decode_link(link));
    }

    let path = cfg.json_file.trim().trim_matches('"');

    if path.is_empty() {
        return None;
    }

    match std::fs::read_to_string(path) {
        Ok(json) => {
            let decoded = decode_json_config(&json);

            if decoded.is_none() {
                tracing::error!("overlay: failed to parse JSON config file {path}");
            }

            decoded
        }

        Err(e) => {
            tracing::error!("overlay: failed to read JSON config file {path}: {e}");

            None
        }
    }
}

fn build_renderer(cfg: &OverlayConfig) -> Renderer {
    match load_source(cfg) {
        Some(decoded) => Renderer::new(&decoded.layout, &decoded.settings),
        None => Renderer::new(&default_layout(), &default_settings()),
    }
}

fn sync_video(
    video: &mut Option<VideoBackground>,
    renderer: &Renderer,
    caps: &FpsCaps,
    cache_dir: &Path,
) {
    let wanted = renderer.mouse_pad_video_url();

    let up_to_date = match (&*video, &wanted) {
        (None, None) => true,
        (Some(playing), Some(url)) => {
            playing.url() == url && playing.fps_cap() == caps.pad_background
        }
        _ => false,
    };

    if !up_to_date {
        *video = wanted.map(|url| VideoBackground::start(&url, cache_dir, caps.pad_background));
    }
}

fn draw_unlocked_hint(pixmap: &mut Pixmap) {
    let (width, height) = (pixmap.width() as f32, pixmap.height() as f32);
    let mut paint = Paint::default();

    paint.set_color_rgba8(70, 150, 255, 36);

    if let Some(rect) = Rect::from_xywh(0.0, 0.0, width, height) {
        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }

    let border = 2.0f32.min(width / 2.0).min(height / 2.0);
    let inner_height = height - 2.0 * border;

    let edges = [
        (0.0, 0.0, width, border),
        (0.0, height - border, width, border),
        (0.0, border, border, inner_height),
        (width - border, border, border, inner_height),
    ];

    paint.set_color_rgba8(70, 150, 255, 220);

    for (x, y, edge_width, edge_height) in edges {
        if let Some(rect) = Rect::from_xywh(x, y, edge_width, edge_height) {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
}

//render thread--------------------------------------------------------------------

fn status_of(window: &dyn OverlayWindow) -> OverlayStatus {
    OverlayStatus {
        running: true,
        refresh_hz: window.refresh_hz(),
        error: None,
    }
}

fn run(
    mut cfg: OverlayConfig,
    commands: Receiver<Command>,
    mut events: broadcast::Receiver<InputEvent>,
    notify: Notify,
    data_dir: &Path,
) {
    prepare_fonts(&data_dir.join("overlay-fonts"));

    let cache_dir = data_dir.join("cache");

    let mut window = match window::create(&window_config(&cfg)) {
        Ok(window) => window,

        Err(e) => {
            tracing::error!("overlay: couldn't open the overlay window: {e}");
            notify(OverlayEvent::Status(OverlayStatus {
                error: Some(e),
                ..Default::default()
            }));
            return;
        }
    };

    tracing::info!(
        "overlay: showing on screen at ({}, {}) ({}, {:.0} Hz)",
        cfg.x,
        cfg.y,
        window.backend(),
        window.refresh_hz()
    );

    keep_on_screen(window.as_mut(), &mut cfg, &notify);

    let mut status = status_of(window.as_ref());

    notify(OverlayEvent::Status(status.clone()));

    let mut renderer = build_renderer(&cfg);
    let mut caps = fps_caps(&cfg);
    let mut video = None;
    let mut last_draw: Option<Instant> = None;
    let mut drawn_size = (0, 0);
    let mut pending = true;

    loop {
        let mut changed = false;

        loop {
            match commands.try_recv() {
                Ok(Command::Configure(new)) => {
                    if source_key(&new) != source_key(&cfg) {
                        renderer = build_renderer(&new);
                        changed = true;
                    }

                    if new.window_mode != cfg.window_mode {
                        drop(window);

                        window = match window::create(&window_config(&new)) {
                            Ok(window) => window,

                            Err(e) => {
                                tracing::error!("overlay: couldn't open the overlay window: {e}");
                                notify(OverlayEvent::Status(OverlayStatus {
                                    error: Some(e),
                                    ..Default::default()
                                }));
                                return;
                            }
                        };

                        status = status_of(window.as_ref());
                        notify(OverlayEvent::Status(status.clone()));
                        changed = true;
                    } else if window_config(&new) != window_config(&cfg) {
                        if new.locked != cfg.locked {
                            changed = true;
                        }

                        window.configure(&window_config(&new));
                    }

                    if new.background != cfg.background {
                        changed = true;
                    }

                    caps = fps_caps(&new);
                    cfg = new;
                    keep_on_screen(window.as_mut(), &mut cfg, &notify);
                }

                Ok(Command::MoveToCursor) => {
                    if let Some((cursor_x, cursor_y)) = window.find_cursor() {
                        move_around_cursor(window.as_mut(), &mut cfg, &notify, cursor_x, cursor_y);
                        changed = true;
                    }
                }

                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        for event in window.poll() {
            match event {
                WindowEvent::Moved { x, y } => {
                    cfg.x = x;
                    cfg.y = y;
                    notify(OverlayEvent::Moved { x, y });
                }

                WindowEvent::Resized { width, height } => {
                    cfg.resolution = format!("{width}x{height}");
                    notify(OverlayEvent::Resized { width, height });
                }

                WindowEvent::CloseRequested => notify(OverlayEvent::CloseRequested),

                #[cfg(target_os = "linux")]
                WindowEvent::Closed => {
                    notify(OverlayEvent::Status(OverlayStatus {
                        error: Some("the overlay window was closed".into()),
                        ..Default::default()
                    }));

                    return;
                }

                #[cfg(target_os = "linux")]
                WindowEvent::Redraw => changed = true,

                #[cfg(target_os = "linux")]
                WindowEvent::CursorFound { x, y } => {
                    move_around_cursor(window.as_mut(), &mut cfg, &notify, x, y);
                    changed = true;
                }
            }
        }

        loop {
            match events.try_recv() {
                Ok(event) => changed |= renderer.apply_event(&event),
                Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }

        sync_video(&mut video, &renderer, &caps, &cache_dir);

        if let Some(playing) = &video {
            if let Some((frame, native_size)) = playing.take_frame() {
                renderer.set_mouse_pad_video_frame(playing.url(), &frame, native_size);
                changed = true;
            }
        }

        let refresh = window.refresh_hz();

        if (refresh - status.refresh_hz).abs() > 0.5 {
            tracing::info!("overlay: refresh rate is now {refresh:.0} Hz");
            status = status_of(window.as_ref());
            notify(OverlayEvent::Status(status.clone()));
        }

        renderer.set_frame_intervals(caps, refresh);

        let min_frame_time = frame_interval(caps.overlay, refresh);
        let size = window.pixel_size();

        changed = changed || pending || size != drawn_size || renderer.needs_constant_redraw();

        if changed {
            let too_soon = last_draw.is_some_and(|last| last.elapsed() < min_frame_time);

            pending = too_soon;
            changed = !too_soon;
        }

        if changed {
            let (width, height) = size;

            if let Some(mut pixmap) = Pixmap::new(width.max(1), height.max(1)) {
                renderer.draw(&mut pixmap, |_, _| {});

                if cfg.window_mode {
                    //the renderer leaves everything around the elements transparent, put it on the solid
                    //background so the window can be keyed out
                    if let Some(mut backed) = Pixmap::new(pixmap.width(), pixmap.height()) {
                        backed.fill(parse_background(&cfg.background));
                        backed.draw_pixmap(
                            0,
                            0,
                            pixmap.as_ref(),
                            &PixmapPaint::default(),
                            Transform::identity(),
                            None,
                        );
                        pixmap = backed;
                    }
                } else if !cfg.locked {
                    draw_unlocked_hint(&mut pixmap);
                }

                window.present(pixmap.data(), pixmap.width(), pixmap.height());
                drawn_size = size;
                last_draw = Some(Instant::now());
            }
        }

        std::thread::sleep(POLL_INTERVAL);
    }
}
