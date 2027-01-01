use std::path::{Path, PathBuf};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use iced::keyboard::key;
use iced::{event, keyboard, mouse, window, Element, Subscription, Task};
use io_ws_common::input_event::InputEvent;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;

use crate::onscreen::{Overlay, OverlayEvent, OverlayStatus};
use crate::services;
use crate::services::config::Config;
use crate::services::updater::UpdateInfo;
use crate::system;
use crate::views::{post_update, settings, update, PostUpdateView, SettingsView, UpdateView};
use crate::ws_server::{self, ServerStatus, WsState};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to start tokio runtime")
    })
}

pub enum AppMsg {
    Status(ServerStatus),
    UpdateAvailable(UpdateInfo),
    UpdateProgress { percent: u32, status: String },
    UpdateFailed(String),
    UpdateApplied,
    ToggleSettings,
    FocusSettings,
    ToggleWs,
    ToggleOverlay,
    ToggleOverlayLock,
    Overlay(OverlayEvent),
    OverlayFilePicked(PathBuf),
    Quit,
}

pub struct App {
    pub config: Arc<Mutex<Config>>,
    pub config_path: PathBuf,
    pub status: Arc<Mutex<ServerStatus>>,
    ws_state: Arc<WsState>,

    #[cfg(windows)]
    raw_input: Option<services::windows::raw_input::RawInputThread>,

    #[cfg(target_os = "linux")]
    evdev: Option<services::linux::evdev_input::EvdevInputThread>,
    analog: Option<services::analog::AnalogThread>,
    http: Option<services::http_server::HttpServer>,
    pub update_info: Option<UpdateInfo>,
    pub tx: UnboundedSender<AppMsg>,
    overlay: Overlay,
    pub overlay_status: OverlayStatus,
    quit: bool,
}

impl App {
    pub fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }

    pub fn server_status(&self) -> ServerStatus {
        self.status.lock().unwrap().clone()
    }

    pub fn save_config(&mut self, new_cfg: Config) -> Result<(), String> {
        let need_overlay = self.config.lock().unwrap().overlay != new_cfg.overlay;

        let (need_rebind, need_analog, need_http, need_evdev, need_raw, need_affinity, need_gamepad) = {
            let old = self.config.lock().unwrap();

            (
                old.host != new_cfg.host || old.port != new_cfg.port || old.ws_enabled != new_cfg.ws_enabled,
                old.analog_keyboard != new_cfg.analog_keyboard || old.flush_hz != new_cfg.flush_hz,
                old.http_enabled != new_cfg.http_enabled || old.http_port != new_cfg.http_port || old.host != new_cfg.host,

                old.linux_evdev_keyboard_device != new_cfg.linux_evdev_keyboard_device
                    || old.linux_raw_mouse_device != new_cfg.linux_raw_mouse_device
                    || old.flush_hz != new_cfg.flush_hz,

                old.flush_hz != new_cfg.flush_hz,
                old.cpu_affinity != new_cfg.cpu_affinity,
                old.gamepad_device != new_cfg.gamepad_device || old.flush_hz != new_cfg.flush_hz,
            )
        };

        services::config::save(&self.config_path, &new_cfg).map_err(|e| e.to_string())?;
        *self.config.lock().unwrap() = new_cfg.clone();
        services::http_server::set_ws_port(new_cfg.port);

        if need_affinity {
            apply_cpu_affinity(&new_cfg.cpu_affinity);
        }

        if need_overlay {
            self.overlay.apply(&new_cfg.overlay);
        }

        if need_rebind {
            let _ = self.ws_state.rebind_tx.send(());
        }

        if need_analog {
            self.analog = None;

            if !new_cfg.analog_keyboard.is_empty() {
                self.analog = Some(services::analog::AnalogThread::start(
                    self.ws_state.input_tx.clone(),
                    &new_cfg.analog_keyboard,
                    new_cfg.flush_hz,
                ));
            }
        }

        if need_gamepad {
            services::gamepad::set_output(self.ws_state.input_tx.clone(), &new_cfg.gamepad_device, new_cfg.flush_hz);
        }

        if need_http {
            self.http = None;

            if new_cfg.http_enabled {
                self.http = services::http_server::HttpServer::start(&new_cfg.host, new_cfg.http_port);
            }
        }

        #[cfg(target_os = "linux")]
        {
            let _ = need_raw;

            if need_evdev {
                self.evdev = None;

                self.evdev = Some(services::linux::evdev_input::EvdevInputThread::start(
                    self.ws_state.input_tx.clone(),
                    &new_cfg.linux_evdev_keyboard_device,
                    &new_cfg.linux_raw_mouse_device,
                    new_cfg.raw_mouse_min_delta,
                    new_cfg.flush_hz,
                ));
            }
        }

        #[cfg(windows)]
        {
            let _ = need_evdev;

            if need_raw {
                self.raw_input = None;

                self.raw_input = Some(services::windows::raw_input::RawInputThread::start(
                    self.ws_state.input_tx.clone(),
                    new_cfg.raw_mouse_min_delta,
                    new_cfg.flush_hz,
                    true,
                ));
            }
        }

        Ok(())
    }

    pub fn apply_bind(&mut self, host: String, port: u16) {
        {
            let mut cfg = self.config.lock().unwrap();

            cfg.host = host;
            cfg.port = port;
        }

        let _ = self.ws_state.rebind_tx.send(());
    }

    pub fn toggle_http(&mut self, enabled: bool, host: &str, port: u16) -> Result<(), String> {
        self.http = None;

        if enabled {
            self.http = services::http_server::HttpServer::start(host, port);
        }

        let mut cfg = self.config.lock().unwrap();

        cfg.http_enabled = enabled;
        cfg.http_port = port;

        services::config::save(&self.config_path, &cfg).map_err(|e| e.to_string())
    }

    //overlay-----------------------------------------------------------------------
    pub fn overlay_to_cursor(&mut self) {
        self.overlay.move_to_cursor();
    }

    pub fn set_overlay_locked(&mut self, locked: bool) -> Result<(), String> {
        let cfg = {
            let mut cfg = self.config.lock().unwrap();

            cfg.overlay.locked = locked;

            cfg.clone()
        };

        self.overlay.apply(&cfg.overlay);

        services::config::save(&self.config_path, &cfg).map_err(|e| e.to_string())
    }

    fn overlay_resized(&mut self, width: u32, height: u32) {
        let mut cfg = self.config.lock().unwrap();

        cfg.overlay.resolution = format!("{width}x{height}");

        if let Err(e) = services::config::save(&self.config_path, &cfg) {
            tracing::warn!("failed to save the overlay size: {e}");
        }
    }

    fn overlay_close_requested(&mut self) {
        self.set_overlay_enabled(false);
    }

    //eg. from tray toggle
    fn set_overlay_enabled(&mut self, enabled: bool) {
        let cfg = {
            let mut cfg = self.config.lock().unwrap();

            cfg.overlay.enabled = enabled;
            cfg.clone()
        };

        self.overlay.apply(&cfg.overlay);

        if let Err(e) = services::config::save(&self.config_path, &cfg) {
            tracing::warn!("failed to save the overlay state: {e}");
        }
    }

    fn set_ws_enabled(&mut self, enabled: bool) {
        let cfg = {
            let mut cfg = self.config.lock().unwrap();

            cfg.ws_enabled = enabled;

            cfg.clone()
        };

        let _ = self.ws_state.rebind_tx.send(());

        if let Err(e) = services::config::save(&self.config_path, &cfg) {
            tracing::warn!("failed to save the ws server state: {e}");
        }
    }

    fn tray_state(&self) -> crate::tray::TrayState {
        let cfg = self.config.lock().unwrap();

        crate::tray::TrayState {
            ws_enabled: cfg.ws_enabled,
            overlay_enabled: cfg.overlay.enabled,
            overlay_unlocked: !cfg.overlay.locked,
            overlay_lockable: cfg.overlay.enabled && !cfg.overlay.window_mode,
        }
    }

    pub fn pick_overlay_file(&self) {
        let tx = self.tx.clone();

        runtime().spawn(async move {
            let picked = rfd::AsyncFileDialog::new()
                .set_title("Overlay config file")
                .add_filter("Overlay config (JSON)", &["json"])
                .pick_file()
                .await;

            if let Some(file) = picked {
                let _ = tx.send(AppMsg::OverlayFilePicked(file.path().to_path_buf()));
            }
        });
    }

    fn overlay_moved(&mut self, x: i32, y: i32) {
        let mut cfg = self.config.lock().unwrap();

        cfg.overlay.x = x;
        cfg.overlay.y = y;

        if let Err(e) = services::config::save(&self.config_path, &cfg) {
            tracing::warn!("failed to save the overlay position: {e}");
        }
    }

    //updater-----------------------------------------------------------------------
    pub fn dismiss_update(&mut self, version: &str) {
        let mut cfg = self.config.lock().unwrap();

        if !cfg.dismissed_update_versions.iter().any(|dismissed| dismissed == version) {
            cfg.dismissed_update_versions.push(version.to_string());

            let _ = services::config::save(&self.config_path, &cfg);
        }
    }

    pub fn apply_update(&self, info: &UpdateInfo) {
        let Some(download) = info.download.clone() else {
            return;
        };

        let tx = self.tx.clone();
        let version = info.version.clone();

        runtime().spawn(async move {
            let progress_tx = tx.clone();

            let progress = move |percent: u32, status: &str| {
                let _ = progress_tx.send(AppMsg::UpdateProgress { percent, status: status.to_string() });
            };

            #[cfg(windows)]
            let result = match std::env::current_exe() {
                Ok(exe) => services::windows::updater::download_and_apply(&download, &version, &exe, &progress).await,
                Err(e) => Err(e.to_string()),
            };

            #[cfg(target_os = "linux")]
            let result = services::linux::updater::download_and_apply(&download, &version, &progress).await;

            let _ = tx.send(match result {
                Ok(()) => AppMsg::UpdateApplied,
                Err(e) => AppMsg::UpdateFailed(e),
            });
        });
    }

    pub fn quit(&mut self) {
        tracing::info!("shutting down");
        self.quit = true;
    }
}

//cpu affinity-----------------------------------------------------------------------
#[cfg(windows)]
fn apply_cpu_affinity(cores: &[u32]) {
    if cores.is_empty() {
        return;
    }

    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessAffinityMask};

    let mask: usize = cores.iter().fold(0usize, |acc, &core| acc | (1 << core));

    unsafe {
        if let Err(e) = SetProcessAffinityMask(GetCurrentProcess(), mask) {
            tracing::warn!("SetProcessAffinityMask failed: {e}");
        } else {
            tracing::info!("cpu affinity set: cores {cores:?} mask=0x{mask:x}");
        }
    }
}

#[cfg(target_os = "linux")]
fn apply_cpu_affinity(_cores: &[u32]) {}

const DATA_DIR_NAME: &str = "input-overlay";

fn exe_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .expect("failed to get exe path")
        .parent()
        .expect("exe has no parent dir")
        .to_path_buf();

    //for appimage  use the dir where the appimage is in, not the temp dir it runs in :path
    #[cfg(target_os = "linux")]
    let exe_dir = std::env::var("APPIMAGE")
        .ok()
        .and_then(|path| PathBuf::from(path).parent().map(|path| path.to_path_buf()))
        .unwrap_or(exe_dir);

    exe_dir
}

//%APPDATA% on bimbows, $XDG_CONFIG_HOME or ~/.config on linux
fn config_home() -> Option<PathBuf> {
    let non_empty = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);

    #[cfg(windows)]
    let home = non_empty("APPDATA");

    #[cfg(target_os = "linux")]
    let home = non_empty("XDG_CONFIG_HOME").or_else(|| non_empty("HOME").map(|home| home.join(".config")));

    home
}

fn prepare_data_dir() -> (PathBuf, Option<String>) {
    let exe_dir = exe_dir();

    let Some(data_dir) = config_home().map(|home| home.join(DATA_DIR_NAME)) else {
        return (exe_dir, Some("couldnt find the config folder, using the exe folder".to_string()));
    };

    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        return (exe_dir, Some(format!("couldn't create {}: {e}, using the exe's folder", data_dir.display())));
    }

    let note = migrate_config(&exe_dir, &data_dir);

    (data_dir, note)
}

//1.8.2 and older kept config.json right next to the exe/appimage, only move it if it really really really is from input overlay
fn migrate_config(exe_dir: &Path, data_dir: &Path) -> Option<String> {
    let old_config = exe_dir.join("config.json");
    let new_config = data_dir.join("config.json");

    if new_config.exists() || !is_our_config(&old_config) {
        return None;
    }

    let moved = std::fs::rename(&old_config, &new_config).or_else(|_| {
        std::fs::copy(&old_config, &new_config)?;
        std::fs::remove_file(&old_config)
    });

    match moved {
        Ok(()) => Some(format!("moved {} to {}", old_config.display(), new_config.display())),
        Err(e) => Some(format!("couldn't move {}: {e}", old_config.display())),
    }
}

fn is_our_config(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };

    let Ok(serde_json::Value::Object(settings)) = serde_json::from_str(text.trim_start_matches('\u{feff}')) else {
        return false;
    };

    ["host", "port", "auth_token", "key_whitelist"].iter().any(|key| settings.contains_key(*key))
}

fn init_logging(data_dir: &std::path::Path) -> tracing_appender::non_blocking::WorkerGuard {
    use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

    let log_dir = data_dir.join("logs");

    std::fs::create_dir_all(&log_dir).ok();

    let log_filename = format!("{}.log", chrono::Local::now().format("%Y-%m-%d_%H-%M-%S"));
    let file_appender = tracing_appender::rolling::never(&log_dir, &log_filename);
    let (non_blocking_file, guard) = tracing_appender::non_blocking(file_appender);

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_ansi(false).with_writer(non_blocking_file))
        .with(tracing_subscriber::fmt::layer())
        .init();

    guard
}

//msgs from tray
static RECEIVER: Mutex<Option<UnboundedReceiver<AppMsg>>> = Mutex::new(None);

fn app_messages() -> impl futures_util::Stream<Item = Message> {
    let receiver = RECEIVER.lock().unwrap().take();

    futures_util::stream::unfold(receiver, |receiver| async move {
        let mut receiver = receiver?;
        let msg = receiver.recv().await?;

        Some((Message::App(msg), Some(receiver)))
    })
}

//whitelist adder
fn listen_input(event: iced::Event, status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            physical_key: key::Physical::Code(code),
            ..
        }) => Some(Message::Listened(system::key_name(code))),

        iced::Event::Mouse(mouse::Event::ButtonPressed(button)) if status == event::Status::Ignored => {
            Some(Message::Listened(system::mouse_button_name(button)))
        }

        iced::Event::Mouse(mouse::Event::WheelScrolled { .. }) => Some(Message::Listened(Some("mouse_wheel"))),
        _ => None,
    }
}

enum Message {
    App(AppMsg),
    Tick,
    Opened,
    CloseRequested(window::Id),
    Listened(Option<&'static str>),
    Settings(settings::Msg),
    Update(update::Msg),
    PostUpdate(post_update::Msg),
}

struct Main {
    app: App,
    notray: bool,
    tray: Option<crate::tray::Tray>,
    settings: Option<(window::Id, SettingsView)>,
    update: Option<(window::Id, UpdateView)>,
    post_update: Option<(window::Id, PostUpdateView)>,
}

impl Main {
    fn open_settings(&mut self) -> Task<Message> {
        if let Some((id, _)) = &self.settings {
            return window::gain_focus(*id);
        }

        let (id, opened) = window::open(SettingsView::window());

        self.settings = Some((id, SettingsView::new(&self.app, self.notray)));

        opened.map(|_| Message::Opened)
    }

    fn open_update(&mut self, info: &UpdateInfo) -> Task<Message> {
        if self.update.is_some() {
            return Task::none();
        }

        let (id, opened) = window::open(UpdateView::window());

        self.update = Some((id, UpdateView::new(info)));

        opened.map(|_| Message::Opened)
    }

    fn open_post_update(&mut self, version: &str) -> Task<Message> {
        let (id, opened) = window::open(PostUpdateView::window());

        self.post_update = Some((id, PostUpdateView::new(version)));

        opened.map(|_| Message::Opened)
    }

    fn settings_view(&mut self) -> Option<&mut SettingsView> {
        self.settings.as_mut().map(|(_, view)| view)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = match message {
            Message::App(msg) => self.handle(msg),
            Message::Opened => Task::none(),

            Message::Tick => {
                if let Some(view) = self.settings_view() {
                    view.tick(Instant::now());
                }

                Task::none()
            }

            Message::CloseRequested(id) => self.close_requested(id),

            Message::Listened(name) => {
                if let Some(view) = self.settings_view() {
                    view.listened(name);
                }

                Task::none()
            }

            Message::Settings(msg) => match &mut self.settings {
                Some((_, view)) => view.update(msg, &mut self.app).map(Message::Settings),
                None => Task::none(),
            },

            Message::Update(msg) => {
                let done = self.update.as_mut().is_some_and(|(_, view)| !view.update(msg, &mut self.app));

                match self.update.take_if(|_| done) {
                    Some((id, _)) => self.close_window(id),
                    None => Task::none(),
                }
            }

            Message::PostUpdate(msg) => {
                let done = self.post_update.as_mut().is_some_and(|(_, view)| !view.update(msg));

                match self.post_update.take_if(|_| done) {
                    Some((id, _)) => self.close_window(id),
                    None => Task::none(),
                }
            }
        };

        let closed = self.close_settings_if_done();

        self.sync();

        if self.app.quit {
            return Task::batch([task, closed, iced::exit()]);
        }

        Task::batch([task, closed])
    }

    fn close_requested(&mut self, id: window::Id) -> Task<Message> {
        if let Some((_, view)) = self.settings.as_mut().filter(|(settings_id, _)| *settings_id == id) {
            view.close_requested(&mut self.app);

            return Task::none();
        }

        if self.update.as_ref().is_some_and(|(update_id, view)| *update_id == id && view.can_close()) {
            self.update = None;

            return self.close_window(id);
        }

        if self.post_update.as_ref().is_some_and(|(post_update_id, _)| *post_update_id == id) {
            self.post_update = None;

            return self.close_window(id);
        }

        Task::none()
    }

    fn close_settings_if_done(&mut self) -> Task<Message> {
        if !self.settings.as_ref().is_some_and(|(_, view)| view.wants_close()) {
            return Task::none();
        }

        let Some((id, mut view)) = self.settings.take() else {
            return Task::none();
        };

        view.closed(&mut self.app);

        self.close_window(id)
    }

    fn close_window(&self, id: window::Id) -> Task<Message> {
        if self.settings.is_none() && self.update.is_none() && self.post_update.is_none() {
            trim_memory();
        }

        window::close(id)
    }

    fn sync(&mut self) {
        if self.notray && self.settings.is_none() {
            self.app.quit();
        }

        if let Some(tray) = self.tray.as_mut() {
            tray.sync(self.app.tray_state());
        }
    }

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        let page = iced::widget::stack![self.page(id)].push_under(crate::ui::carbon_backdrop());

        iced::widget::container(page)
            .width(iced::Length::Fill)
            .height(iced::Length::Fill)
            .style(crate::ui::style::window)
            .into()
    }

    fn page(&self, id: window::Id) -> Element<'_, Message> {
        if let Some((_, view)) = self.settings.as_ref().filter(|(settings_id, _)| *settings_id == id) {
            return view.view().map(Message::Settings);
        }

        if let Some((_, view)) = self.update.as_ref().filter(|(update_id, _)| *update_id == id) {
            return view.view().map(Message::Update);
        }

        if let Some((_, view)) = self.post_update.as_ref().filter(|(post_update_id, _)| *post_update_id == id) {
            return view.view().map(Message::PostUpdate);
        }

        iced::widget::space().into()
    }

    fn title(&self, id: window::Id) -> String {
        let title = if self.settings.as_ref().is_some_and(|(settings_id, _)| *settings_id == id) {
            "Input Overlay - Settings"
        } else if self.update.as_ref().is_some_and(|(update_id, _)| *update_id == id) {
            "Update Available"
        } else {
            "Update Complete"
        };

        title.to_string()
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            Subscription::run(app_messages),
            window::close_requests().map(Message::CloseRequested),
        ];

        if let Some((_, view)) = &self.settings {
            subscriptions.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick));

            if view.listening() {
                subscriptions.push(event::listen_with(listen_input));
            }
        }

        Subscription::batch(subscriptions)
    }

    fn handle(&mut self, msg: AppMsg) -> Task<Message> {
        match msg {
            AppMsg::Status(status) => {
                if let Some(view) = self.settings_view() {
                    view.apply_status(&status);
                }
            }

            AppMsg::UpdateAvailable(info) => {
                self.app.update_info = Some(info.clone());

                if let Some(view) = self.settings_view() {
                    view.apply_update_info(&info);
                }

                return self.open_update(&info);
            }

            AppMsg::UpdateProgress { percent, status } => {
                if let Some((_, view)) = self.update.as_mut() {
                    view.progress(percent, &status);
                }

                if let Some(view) = self.settings_view() {
                    view.update_progress(percent, &status);
                }
            }

            AppMsg::UpdateFailed(err) => {
                if let Some((_, view)) = self.update.as_mut() {
                    view.failed(&err);
                }

                if let Some(view) = self.settings_view() {
                    view.update_failed(&err);
                }
            }

            AppMsg::UpdateApplied => self.app.quit(),
            AppMsg::ToggleSettings | AppMsg::FocusSettings => return self.open_settings(),

            AppMsg::ToggleWs => {
                let enabled = !self.app.config().ws_enabled;

                self.app.set_ws_enabled(enabled);

                if let Some(view) = self.settings_view() {
                    view.ws_toggled(enabled);
                }
            }

            AppMsg::ToggleOverlay => {
                let enabled = !self.app.config().overlay.enabled;

                self.app.set_overlay_enabled(enabled);

                if let Some(view) = self.settings_view() {
                    view.overlay_toggled(enabled);
                }
            }

            AppMsg::ToggleOverlayLock => {
                let unlocked = self.app.config().overlay.locked;

                if let Err(e) = self.app.set_overlay_locked(!unlocked) {
                    tracing::warn!("failed to save the overlay lock: {e}");
                }

                if let Some(view) = self.settings_view() {
                    view.overlay_lock_toggled(unlocked);
                }
            }

            AppMsg::Overlay(OverlayEvent::Moved { x, y }) => {
                self.app.overlay_moved(x, y);

                if let Some(view) = self.settings_view() {
                    view.overlay_moved(x, y);
                }
            }

            AppMsg::Overlay(OverlayEvent::Resized { width, height }) => {
                self.app.overlay_resized(width, height);

                if let Some(view) = self.settings_view() {
                    view.overlay_resized(width, height);
                }
            }

            AppMsg::Overlay(OverlayEvent::CloseRequested) => {
                self.app.overlay_close_requested();

                if let Some(view) = self.settings_view() {
                    view.overlay_toggled(false);
                }
            }

            AppMsg::OverlayFilePicked(path) => {
                if let Some(view) = self.settings_view() {
                    view.overlay_file_picked(&path);
                }
            }

            AppMsg::Overlay(OverlayEvent::Status(status)) => {
                if let Some(view) = self.settings_view() {
                    view.apply_overlay_status(&status);
                }

                self.app.overlay_status = status;
            }

            AppMsg::Quit => self.app.quit(),
        }

        Task::none()
    }
}




struct AppExecutor;

impl iced::Executor for AppExecutor {
    fn new() -> Result<Self, std::io::Error> {
        Ok(AppExecutor)
    }

    fn spawn(&self, future: impl std::future::Future<Output = ()> + Send + 'static) {
        runtime().spawn(future);
    }

    fn block_on<T>(&self, future: impl std::future::Future<Output = T>) -> T {
        runtime().block_on(future)
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = runtime().enter();

        f()
    }
}

fn trim_memory() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

//app init-----------------------------------------------------------------------
pub fn run() {
    let args: Vec<String> = std::env::args().collect();

    let post_update_version: Option<String> =
        args.iter().position(|arg| arg == "--post-update").and_then(|i| args.get(i + 1).cloned());

    let notray = args.iter().any(|arg| arg == "--notray" || arg == "-notray");

    let (data_dir, migration_note) = prepare_data_dir();
    let _log_guard = init_logging(&data_dir);

    if let Some(note) = migration_note {
        tracing::info!("data folder: {note}");
    }

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<AppMsg>();

    {
        let tx = tx.clone();

        if !crate::single_instance::init(move |_argv, _cwd| {
            let _ = tx.send(AppMsg::FocusSettings);
        }) {
            return;
        }
    }

    let config_path = data_dir.join("config.json");
    
    //on first ever start
    let first_run = !config_path.exists();
    
    let mut cfg = services::config::load(&config_path);

    if cfg.auth_token.is_empty() {
        use rand::Rng;

        cfg.auth_token = rand::thread_rng()
            .sample_iter(rand::distributions::Alphanumeric)
            .take(32)
            .map(char::from)
            .collect();

        let _ = services::config::save(&config_path, &cfg);

        tracing::info!("generated auth token: {}****", &cfg.auth_token[..4]);
    }

    apply_cpu_affinity(&cfg.cpu_affinity);

    let config = Arc::new(Mutex::new(cfg.clone()));
    let status = Arc::new(Mutex::new(ServerStatus::default()));
    let (rebind_tx, rebind_rx) = watch::channel(());
    let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel::<InputEvent>();
    let ws_state = Arc::new(WsState { rebind_tx, input_tx: input_tx.clone() });
    let (overlay_bus, _) = tokio::sync::broadcast::channel::<InputEvent>(1024);

    {
        let (cfg, status, tx, bus) = (Arc::clone(&config), Arc::clone(&status), tx.clone(), overlay_bus.clone());

        runtime().spawn(async move {
            ws_server::run(cfg, input_rx, bus, status, rebind_rx, move |server_status| {
                let _ = tx.send(AppMsg::Status(server_status.clone()));
            })
            .await;
        });
    }

    #[cfg(windows)]
    let raw_input = Some(services::windows::raw_input::RawInputThread::start(
        input_tx.clone(),
        cfg.raw_mouse_min_delta,
        cfg.flush_hz,
        true,
    ));

    #[cfg(target_os = "linux")]
    let evdev = Some(services::linux::evdev_input::EvdevInputThread::start(
        input_tx.clone(),
        &cfg.linux_evdev_keyboard_device,
        &cfg.linux_raw_mouse_device,
        cfg.raw_mouse_min_delta,
        cfg.flush_hz,
    ));

    if !cfg.gamepad_device.is_empty() {
        services::gamepad::set_output(input_tx.clone(), &cfg.gamepad_device, cfg.flush_hz);
    }

    let analog = (!cfg.analog_keyboard.is_empty())
        .then(|| services::analog::AnalogThread::start(input_tx, &cfg.analog_keyboard, cfg.flush_hz));

    services::http_server::set_ws_port(cfg.port);
    services::http_server::set_user_mount_dir(data_dir.join("user_mount"));

    let http = if cfg.http_enabled {
        services::http_server::HttpServer::start(&cfg.host, cfg.http_port)
    } else {
        None
    };

    let mut overlay = {
        let tx = tx.clone();

        Overlay::new(overlay_bus, data_dir.clone(), move |event| {
            let _ = tx.send(AppMsg::Overlay(event));
        })
    };

    overlay.apply(&cfg.overlay);

    let app = App {
        config,
        config_path,
        status,
        ws_state,

        #[cfg(windows)]
        raw_input,

        #[cfg(target_os = "linux")]
        evdev,
        analog,
        http,
        update_info: None,
        tx: tx.clone(),
        overlay,
        overlay_status: OverlayStatus::default(),
        quit: false,
    };

    let tray = (!notray).then(|| crate::tray::Tray::spawn(tx.clone(), app.tray_state()));

    let mut main = Main {
        app,
        notray,
        tray,
        settings: None,
        update: None,
        post_update: None,
    };

    let mut first_windows = Vec::new();

    if notray || first_run {
        first_windows.push(main.open_settings());
    }

    if let Some(version) = post_update_version {
        first_windows.push(main.open_post_update(&version));
    }

    {
        let (dismissed, tx) = (cfg.dismissed_update_versions.clone(), tx.clone());

        runtime().spawn(async move {
            #[cfg(windows)]
            let check = services::windows::updater::check(VERSION, &dismissed).await;

            #[cfg(target_os = "linux")]
            let check = services::linux::updater::check(VERSION, &dismissed).await;

            if let Some(info) = check {
                let _ = tx.send(AppMsg::UpdateAvailable(info));
            }
        });
    }

    *RECEIVER.lock().unwrap() = Some(rx);

    let booted = RefCell::new(Some((main, Task::batch(first_windows))));
    let boot = move || booted.borrow_mut().take().expect("the ui boots once");

    let result = iced::daemon(boot, Main::update, Main::view)
        .title(Main::title)
        .subscription(Main::subscription)
        .theme(crate::ui::style::theme())
        .settings(iced::Settings {
            default_font: crate::ui::style::FONT,
            default_text_size: 14.into(),
            ..iced::Settings::default()
        })
        .executor::<AppExecutor>()
        .run();

    if let Err(e) = result {
        tracing::error!("the ui failed: {e}");
    }

    crate::single_instance::destroy();
}
