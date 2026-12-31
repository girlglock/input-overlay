use std::time::{Duration, Instant};

use iced::widget::{
    button, column, container, image, mouse_area, pick_list, progress_bar, rich_text, row, scrollable, slider, space, span, stack, text, text_input,
    Column, Row,
};
use iced::{Alignment, Color, Element, Length, Task};

use crate::app::{App, VERSION};
use crate::onscreen::OverlayStatus;
use crate::services::config::{Config, OverlayConfig};
use crate::services::updater::UpdateInfo;
use crate::system::{self, open_url};
use crate::ui;
use crate::ws_server::ServerStatus;

const TABS: [&str; 3] = ["On-Screen", "WS Server", "Input"];
const SIDE_WIDTH: f32 = 270.0;
const STEAMHAPPY_PNG: &[u8] = include_bytes!("../../ui/assets/steamhappy.png");
const TOKEN_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const GITHUB_URL: &str = "https://github.com/girlglock/input-overlay";
const TWITTER_URL: &str = "https://twitter.com/girlglock_";
const WEBSITE_URL: &str = "https://girlglock.com";
const SOUP_URL: &str = "https://github.com/calamity-inc/Soup";

#[cfg(windows)]
const ADMIN_WARNING: [&str; 3] = [
    "Not running as admin! Port binding issues may occur.",
    "Windows won't post WM_INPUT messages to a non-admin process while an admin app is in focus, so the overlay might not work when tabbed into an elevated app or game.",
    "Consider restarting as admin. Setting \"Start with Windows\" will automatically start with admin rights on next boot.",
];

#[derive(Clone, Default)]
struct Form {
    ws_enabled: bool,
    host: String,
    port: String,
    auth_token: String,
    send_mouse_move: bool,
    whitelist: Vec<String>,
    flush_hz: String,
    cpu_affinity: String,
    analog_keyboard: String,
    gamepad_device: String,
    http_enabled: bool,
    http_port: String,
    keyboard_device: String,
    mouse_device: String,

    overlay_enabled: bool,
    overlay_use_link: bool,
    overlay_link: String,
    overlay_json_file: String,
    overlay_unlocked: bool,
    overlay_window_mode: bool,
    overlay_background: String,
    fps_overlay: String,
    fps_history: String,
    fps_pad_background: String,
    fps_pad_trail: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    Host,
    Port,
    HttpPort,
    Token,
    OverlayLink,
    OverlayFile,
    Background,
    FpsOverlay,
    FpsHistory,
    FpsPadBackground,
    FpsPadTrail,
    FlushHz,
    CpuAffinity,
}

#[derive(Clone, Copy)]
pub enum Toggle {
    OverlayEnabled,
    WsEnabled,
    UseLink,
    WindowMode,
    SendMouseMove,
}

#[derive(Clone, Copy)]
pub enum Pick {
    Keyboard,
    Mouse,
    Gamepad,
    Analog,
}

#[derive(Clone)]
pub enum Msg {
    Tab(usize),
    HoverTab(Option<usize>),
    Edit(Field, String),
    Submit(Field),
    Toggle(Toggle, bool),
    Pick(Pick, String),
    Autostart(bool),
    HttpEnabled(bool),
    OverlayUnlocked(bool),
    ShowToken,
    CopyToken,
    RegenerateToken,
    OpenHttp,
    AddKey,
    RemoveKey(usize),
    Browse,
    OverlayToCursor,
    PickColor,
    Hue(f32),
    Saturation(f32),
    Brightness(f32),
    ColorOk,
    Save,
    Cancel,
    ShowClients,
    CloseDialog,
    Discard,
    UpdateNow,
    UpdateLater,
    OpenUrl(String),
}

enum Dialog {
    None,
    Clients,
    Discard,
    Color { hue: f32, saturation: f32, brightness: f32, hex: String },
}

#[derive(Default)]
struct Choices {
    values: Vec<String>,
    labels: Vec<String>,
}

impl Choices {
    fn push(&mut self, value: &str, label: &str) {
        self.values.push(value.to_string());
        self.labels.push(label.to_string());
    }

    fn label_of(&self, value: &str) -> Option<&String> {
        let index = self.values.iter().position(|known| known == value)?;

        self.labels.get(index)
    }

    fn value_of(&self, label: &str) -> Option<&String> {
        let index = self.labels.iter().position(|known| known == label)?;

        self.values.get(index)
    }
}

pub struct SettingsView {
    original: Config,
    form: Form,
    tab: usize,
    hovered_tab: Option<usize>,
    dialog: Dialog,
    autostart: bool,
    admin: bool,
    notray: bool,
    token_visible: bool,
    listening: bool,
    clients: Vec<String>,
    clients_text: String,
    port_error: Option<String>,
    notice: Option<(String, Instant)>,
    msg: Option<(String, bool, Instant)>,
    update_info: Option<UpdateInfo>,
    update_bar: bool,
    updating: Option<(u32, String)>,
    overlay_hz: f64,
    overlay_footer: &'static str,
    overlay_error: Option<String>,
    analog: Choices,
    gamepads: Choices,
    gamepad_revision: Option<u64>,
    gamepad_poll_at: Option<Instant>,
    keyboards: Choices,
    mice: Choices,
    warnings: Vec<String>,
    steamhappy: Option<image::Handle>,

    //debounced otherwise :catSighExplode:
    pending: Option<Field>,
    close_now: bool,
}

impl SettingsView {
    pub fn window() -> iced::window::Settings {
        ui::window_settings(1045.0, 713.0, (740.0, 520.0), true)
    }

    pub fn new(app: &App, notray: bool) -> Self {
        let cfg = app.config();
        let mut analog = Choices::default();

        analog.push("", "Disabled");

        for choice in crate::services::analog::analog_choices() {
            analog.push(choice.id, &choice.label);
        }

        crate::services::gamepad::ensure_running();

        let mut view = Self {
            original: cfg.clone(),
            form: Form::default(),
            tab: 0,
            hovered_tab: None,
            dialog: Dialog::None,
            autostart: autostart_enabled(),
            admin: system::is_admin(),
            notray,
            token_visible: false,
            listening: false,
            clients: Vec::new(),
            clients_text: String::new(),
            port_error: None,
            notice: None,
            msg: None,
            update_info: None,
            update_bar: false,
            updating: None,
            overlay_hz: 0.0,
            overlay_footer: "on-screen overlay is off",
            overlay_error: None,
            analog,
            gamepads: Choices::default(),
            gamepad_revision: None,
            gamepad_poll_at: None,
            keyboards: Choices::default(),
            mice: Choices::default(),
            warnings: Vec::new(),
            steamhappy: ui::picture(STEAMHAPPY_PNG, 96),
            pending: None,
            close_now: false,
        };

        view.apply_config(&cfg);
        view.apply_overlay_status(&app.overlay_status);
        view.apply_status(&app.server_status());

        #[cfg(target_os = "linux")]
        view.init_linux_devices();

        if let Some(info) = &app.update_info {
            view.apply_update_info(info);
        }

        view
    }

    pub fn wants_close(&self) -> bool {
        self.close_now
    }

    pub fn close_requested(&mut self, app: &mut App) {
        self.request_close(app);
    }

    pub fn closed(&mut self, app: &mut App) {
        self.close(app);
    }

    //whitelist
    pub fn listening(&self) -> bool {
        self.listening
    }

    pub fn listened(&mut self, name: Option<&str>) {
        if let Some(name) = name {
            self.add_to_whitelist(name);
        }

        self.listening = false;
    }

    pub fn update(&mut self, msg: Msg, app: &mut App) -> Task<Msg> {
        // typing into another input or clicking away
        if let Some(field) = self.pending {
            let stays = matches!(&msg, Msg::Edit(edited, _) if *edited == field) || matches!(msg, Msg::HoverTab(_));

            if !stays {
                self.pending = None;
                self.field_left(field, app);
            }
        }

        match msg {
            Msg::Tab(tab) => self.tab = tab,
            Msg::HoverTab(tab) => self.hovered_tab = tab,

            Msg::Edit(field, value) => {
                if matches!(field, Field::Host | Field::Port | Field::HttpPort) {
                    self.pending = Some(field);
                }

                *self.text_mut(field) = value;
            }

            Msg::Submit(field) => {
                if matches!(field, Field::Host | Field::Port | Field::HttpPort) {
                    self.field_left(field, app);
                }
            }

            Msg::Toggle(toggle, value) => {
                let form = &mut self.form;

                let target = match toggle {
                    Toggle::OverlayEnabled => &mut form.overlay_enabled,
                    Toggle::WsEnabled => &mut form.ws_enabled,
                    Toggle::UseLink => &mut form.overlay_use_link,
                    Toggle::WindowMode => &mut form.overlay_window_mode,
                    Toggle::SendMouseMove => &mut form.send_mouse_move,
                };

                *target = value;
            }

            Msg::Pick(pick, label) => {
                let (choices, target) = match pick {
                    Pick::Keyboard => (&self.keyboards, &mut self.form.keyboard_device),
                    Pick::Mouse => (&self.mice, &mut self.form.mouse_device),
                    Pick::Gamepad => (&self.gamepads, &mut self.form.gamepad_device),
                    Pick::Analog => (&self.analog, &mut self.form.analog_keyboard),
                };

                if let Some(value) = choices.value_of(&label) {
                    *target = value.clone();
                }
            }

            Msg::Autostart(enabled) => {
                self.autostart = enabled;
                set_autostart(enabled, self.notray);
            }

            Msg::HttpEnabled(enabled) => {
                self.form.http_enabled = enabled;
                self.toggle_http(app);
            }

            Msg::OverlayUnlocked(unlocked) => {
                self.form.overlay_unlocked = unlocked;
                self.set_overlay_unlocked(app, unlocked);
            }

            Msg::ShowToken => self.token_visible = !self.token_visible,

            Msg::CopyToken => {
                self.show_msg("token copied", false);

                return iced::clipboard::write(self.form.auth_token.trim().to_string());
            }

            Msg::RegenerateToken => self.regenerate_token(),
            Msg::OpenHttp => self.open_http(),
            Msg::AddKey => self.listening = !self.listening,

            Msg::RemoveKey(index) => {
                if index < self.form.whitelist.len() {
                    self.form.whitelist.remove(index);
                }
            }

            Msg::Browse => app.pick_overlay_file(),
            Msg::OverlayToCursor => app.overlay_to_cursor(),
            Msg::PickColor => self.open_color_picker(),

            Msg::Hue(value) => self.move_color(|hue, _, _| *hue = value),
            Msg::Saturation(value) => self.move_color(|_, saturation, _| *saturation = value),
            Msg::Brightness(value) => self.move_color(|_, _, brightness| *brightness = value),

            Msg::ColorOk => {
                if let Dialog::Color { hex, .. } = &self.dialog {
                    self.form.overlay_background = hex.clone();
                }

                self.dialog = Dialog::None;
            }

            Msg::Save => self.save(app),
            Msg::Cancel => self.request_close(app),
            Msg::ShowClients if !self.clients.is_empty() => self.dialog = Dialog::Clients,
            Msg::ShowClients => {}
            Msg::CloseDialog => self.dialog = Dialog::None,
            Msg::Discard => self.discard(app),

            Msg::UpdateNow => {
                if let Some(info) = self.update_info.clone() {
                    self.updating = Some((0, "starting...".into()));
                    app.apply_update(&info);
                }
            }

            Msg::UpdateLater => self.update_bar = false,
            Msg::OpenUrl(url) => open_url(&url),
        }

        Task::none()
    }

    fn text_mut(&mut self, field: Field) -> &mut String {
        let form = &mut self.form;

        match field {
            Field::Host => &mut form.host,
            Field::Port => &mut form.port,
            Field::HttpPort => &mut form.http_port,
            Field::Token => &mut form.auth_token,
            Field::OverlayLink => &mut form.overlay_link,
            Field::OverlayFile => &mut form.overlay_json_file,
            Field::Background => &mut form.overlay_background,
            Field::FpsOverlay => &mut form.fps_overlay,
            Field::FpsHistory => &mut form.fps_history,
            Field::FpsPadBackground => &mut form.fps_pad_background,
            Field::FpsPadTrail => &mut form.fps_pad_trail,
            Field::FlushHz => &mut form.flush_hz,
            Field::CpuAffinity => &mut form.cpu_affinity,
        }
    }

    //app events--------------------------------------------------------------------

    pub fn update_progress(&mut self, percent: u32, status: &str) {
        if self.updating.is_some() {
            self.updating = Some((percent, status.to_string()));
        }
    }

    pub fn update_failed(&mut self, err: &str) {
        if self.updating.take().is_some() {
            self.show_msg(&format!("update failed: {err}"), true);
        }
    }

    pub fn overlay_file_picked(&mut self, path: &std::path::Path) {
        self.form.overlay_json_file = path.to_string_lossy().into_owned();
    }

    pub fn overlay_resized(&mut self, width: u32, height: u32) {
        self.original.overlay.resolution = format!("{width}x{height}");
    }

    pub fn overlay_moved(&mut self, x: i32, y: i32) {
        self.original.overlay.x = x;
        self.original.overlay.y = y;
    }

    //turned on or off from the tray or window doid
    pub fn overlay_toggled(&mut self, enabled: bool) {
        self.form.overlay_enabled = enabled;
        self.original.overlay.enabled = enabled;
    }

    //unlocked or locked from the tray
    pub fn overlay_lock_toggled(&mut self, unlocked: bool) {
        self.form.overlay_unlocked = unlocked;
        self.original.overlay.locked = !unlocked;
    }

    pub fn ws_toggled(&mut self, enabled: bool) {
        self.form.ws_enabled = enabled;
        self.original.ws_enabled = enabled;
    }

    pub fn tick(&mut self, now: Instant) {
        if self.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.notice = None;
        }

        if self.msg.as_ref().is_some_and(|(_, _, until)| now >= *until) {
            self.msg = None;
        }

        if self.gamepad_poll_at.is_some_and(|deadline| now >= deadline) {
            if Some(crate::services::gamepad::devices().0) != self.gamepad_revision {
                let current = self.form.gamepad_device.clone();

                self.refresh_gamepads(&current);
            } else {
                self.gamepad_poll_at = Some(now + Duration::from_secs(1));
            }
        }
    }

    //color picker-------------------------------------------------------------------

    fn open_color_picker(&mut self) {
        let color = crate::onscreen::parse_background(&self.form.overlay_background).to_color_u8();
        let (hue, saturation, brightness) = rgb_to_hsv(color.red(), color.green(), color.blue());

        self.dialog = Dialog::Color {
            hue,
            saturation,
            brightness,
            hex: hex_color(hsv_to_rgb(hue, saturation, brightness)),
        };
    }

    fn move_color(&mut self, change: impl FnOnce(&mut f32, &mut f32, &mut f32)) {
        if let Dialog::Color { hue, saturation, brightness, hex } = &mut self.dialog {
            change(hue, saturation, brightness);
            *hex = hex_color(hsv_to_rgb(*hue, *saturation, *brightness));
        }
    }

    //config-----------------------------------------------------------------

    fn apply_config(&mut self, cfg: &Config) {
        let overlay = &cfg.overlay;

        self.original = cfg.clone();

        self.form = Form {
            ws_enabled: cfg.ws_enabled,
            host: cfg.host.clone(),
            port: cfg.port.to_string(),
            auth_token: cfg.auth_token.clone(),
            send_mouse_move: cfg.send_mouse_move,
            whitelist: cfg.key_whitelist.clone(),
            flush_hz: cfg.flush_hz.to_string(),
            cpu_affinity: cfg.cpu_affinity.iter().map(u32::to_string).collect::<Vec<_>>().join(", "),
            analog_keyboard: cfg.analog_keyboard.clone(),
            gamepad_device: cfg.gamepad_device.clone(),
            http_enabled: cfg.http_enabled,
            http_port: cfg.http_port.to_string(),
            keyboard_device: cfg.linux_evdev_keyboard_device.clone(),
            mouse_device: cfg.linux_raw_mouse_device.clone(),

            overlay_enabled: overlay.enabled,
            overlay_use_link: overlay.use_link,
            overlay_link: overlay.link.clone(),
            overlay_json_file: overlay.json_file.clone(),
            overlay_unlocked: !overlay.locked,
            overlay_window_mode: overlay.window_mode,
            overlay_background: overlay.background.clone(),
            fps_overlay: overlay.fps_cap_overlay.to_string(),
            fps_history: overlay.fps_cap_history.to_string(),
            fps_pad_background: overlay.fps_cap_pad_background.to_string(),
            fps_pad_trail: overlay.fps_cap_pad_trail.to_string(),
        };

        self.refresh_gamepads(&cfg.gamepad_device);
    }

    fn read_config(&self) -> Config {
        let form = &self.form;

        Config {
            ws_enabled: form.ws_enabled,
            host: host_or_default(&form.host),
            port: form.port.trim().parse().unwrap_or(4455),
            auth_token: form.auth_token.trim().to_string(),
            send_mouse_move: form.send_mouse_move,
            key_whitelist: form.whitelist.clone(),
            analog_keyboard: form.analog_keyboard.clone(),
            gamepad_device: form.gamepad_device.clone(),
            http_enabled: form.http_enabled,
            http_port: form.http_port.trim().parse().unwrap_or(4456),
            flush_hz: form.flush_hz.trim().parse().unwrap_or(125),
            cpu_affinity: form.cpu_affinity.split(',').filter_map(|part| part.trim().parse().ok()).collect(),
            raw_mouse_min_delta: self.original.raw_mouse_min_delta,

            #[cfg(target_os = "linux")]
            linux_evdev_keyboard_device: form.keyboard_device.clone(),

            #[cfg(not(target_os = "linux"))]
            linux_evdev_keyboard_device: self.original.linux_evdev_keyboard_device.clone(),

            #[cfg(target_os = "linux")]
            linux_raw_mouse_device: form.mouse_device.clone(),

            #[cfg(not(target_os = "linux"))]
            linux_raw_mouse_device: self.original.linux_raw_mouse_device.clone(),
            dismissed_update_versions: self.original.dismissed_update_versions.clone(),
            overlay: self.read_overlay_config(),
        }
    }

    fn read_overlay_config(&self) -> OverlayConfig {
        let form = &self.form;
        let original = &self.original.overlay;
        let parse_cap = |text: &str| text.trim().parse::<u32>().unwrap_or(0);
        let background = form.overlay_background.trim().to_string();

        OverlayConfig {
            enabled: form.overlay_enabled,
            use_link: form.overlay_use_link,
            link: form.overlay_link.trim().to_string(),
            json_file: form.overlay_json_file.trim().to_string(),

            //follow the window, moved and resized on screen
            resolution: original.resolution.clone(),
            x: original.x,
            y: original.y,

            //applied live from the checkbox
            locked: original.locked,
            window_mode: form.overlay_window_mode,

            background: if background.is_empty() {
                OverlayConfig::default().background
            } else {
                background
            },

            fps_cap_overlay: parse_cap(&form.fps_overlay),
            fps_cap_pad_background: parse_cap(&form.fps_pad_background),
            fps_cap_pad_trail: parse_cap(&form.fps_pad_trail),
            fps_cap_history: parse_cap(&form.fps_history),
        }
    }

    fn dirty(&self) -> bool {
        let mut original = self.original.clone();

        original.host = host_or_default(&original.host);

        !configs_equal(&self.read_config(), &original)
    }

    //status-----------------------------------------------------------

    pub fn apply_status(&mut self, status: &ServerStatus) {
        self.port_error = if status.running || status.disabled {
            None
        } else {
            Some(match status.bind_error.as_deref() {
                Some("inuse") => format!("Port {} is already in use - try a different port", status.port),
                Some("denied") => format!("Access to {}:{} was denied", status.host, status.port),
                _ => format!("Could not bind to {}:{}", status.host, status.port),
            })
        };

        self.clients = status.clients.clone();

        self.clients_text = match self.clients.len() {
            _ if status.disabled => "websocket server is off".into(),
            0 => "no clients connected".into(),
            1 => "1 client connected".into(),
            count => format!("{count} clients connected"),
        };
    }

    pub fn apply_overlay_status(&mut self, status: &OverlayStatus) {
        self.overlay_footer = match (&status.error, status.running) {
            (Some(_), _) => "on-screen overlay: ERROR",
            (None, true) => "on-screen overlay is on",
            (None, false) => "on-screen overlay is off",
        };

        self.overlay_error = status.error.as_ref().map(|err| format!("overlay error: {err}"));

        if status.running {
            self.overlay_hz = status.refresh_hz;
        }
    }

    pub fn apply_update_info(&mut self, info: &UpdateInfo) {
        if self.update_info.as_ref().is_some_and(|known| known.version == info.version) {
            return;
        }

        self.update_info = Some(info.clone());
        self.update_bar = true;
    }

    fn refresh_gamepads(&mut self, selected: &str) {
        use crate::services::gamepad::{devices, ALL_GAMEPADS};

        let (revision, list) = devices();
        let mut gamepads = Choices::default();

        self.gamepad_revision = Some(revision);
        self.gamepad_poll_at = Some(Instant::now() + Duration::from_secs(1));
        gamepads.push("", "Disabled");
        gamepads.push(ALL_GAMEPADS, "All gamepads");

        for pad in &list {
            let suffix = pad
                .id
                .split_once('#')
                .map(|(_, number)| format!(" ({number})"))
                .unwrap_or_default();

            gamepads.push(&pad.id, &format!("{}{suffix}", pad.name));
        }

        let known = selected.is_empty() || selected == ALL_GAMEPADS || list.iter().any(|pad| pad.id == selected);

        if !known {
            gamepads.push(selected, "Saved gamepad (not connected)");
        }

        self.gamepads = gamepads;
    }

    #[cfg(target_os = "linux")]
    fn init_linux_devices(&mut self) {
        use crate::services::linux::evdev_input;

        for (choices, devices) in [
            (&mut self.keyboards, evdev_input::enum_keyboards()),
            (&mut self.mice, evdev_input::enum_mice()),
        ] {
            choices.push("", "Auto-detect");

            for (path, name) in devices {
                choices.push(&path, &name);
            }
        }

        self.warnings = evdev_input::check_permissions();
    }

    //msgs----------------------------------------------------------------------

    fn show_msg(&mut self, text: &str, is_error: bool) {
        self.msg = Some((text.to_string(), is_error, Instant::now() + Duration::from_secs(3)));
    }

    fn notice(&mut self, text: String) {
        self.notice = Some((text, Instant::now() + Duration::from_secs(5)));
    }

    fn request_close(&mut self, app: &mut App) {
        if self.dirty() {
            self.dialog = Dialog::Discard;
        } else {
            self.close_now = true;
        }

        let _ = app;
    }

    fn close(&mut self, app: &mut App) {
        if self.form.overlay_unlocked {
            self.form.overlay_unlocked = false;
            self.set_overlay_unlocked(app, false);
        }
    }

    fn set_overlay_unlocked(&mut self, app: &mut App, unlocked: bool) {
        if let Err(e) = app.set_overlay_locked(!unlocked) {
            self.show_msg(&e, true);
        }

        self.original.overlay.locked = !unlocked;
    }

    fn field_left(&mut self, field: Field, app: &mut App) {
        match field {
            Field::Host => {
                let host = host_or_default(&self.form.host);

                self.apply_bind_if_valid(app, format!("host changed to: {host}"));
            }

            Field::Port => {
                let port = self.form.port.clone();

                self.apply_bind_if_valid(app, format!("port changed to: {port}"));
            }

            Field::HttpPort => {
                if let Ok(port) = self.form.http_port.trim().parse::<u16>() {
                    if port >= 1 {
                        self.notice(format!("http port changed to: {port}"));

                        let host = host_or_default(&self.form.host);
                        let _ = app.toggle_http(self.form.http_enabled, &host, port);
                    }
                }
            }

            _ => {}
        }
    }

    fn apply_bind_if_valid(&mut self, app: &mut App, notice: String) {
        let host = host_or_default(&self.form.host);

        if let Ok(port) = self.form.port.trim().parse::<u16>() {
            if port >= 1 {
                self.notice(notice);
                app.apply_bind(host, port);
            }
        }
    }

    fn toggle_http(&mut self, app: &mut App) {
        let enabled = self.form.http_enabled;
        let host = host_or_default(&self.form.host);
        let port = self.form.http_port.trim().parse().unwrap_or(4456);

        if let Err(e) = app.toggle_http(enabled, &host, port) {
            self.show_msg(&e, true);
        }

        self.original.http_enabled = enabled;
        self.original.http_port = port;
    }

    fn save(&mut self, app: &mut App) {
        match app.save_config(self.read_config()) {
            Ok(()) => {
                self.original = app.config();
                self.show_msg("settings saved", false);
            }

            Err(e) => self.show_msg(&e, true),
        }
    }

    fn discard(&mut self, app: &mut App) {
        let original = self.original.clone();

        app.apply_bind(original.host.clone(), original.port);
        self.apply_config(&original);
        self.dialog = Dialog::None;
        self.close_now = true;
    }

    fn regenerate_token(&mut self) {
        use rand::Rng;

        let mut rng = rand::thread_rng();

        self.form.auth_token = (0..32).map(|_| TOKEN_CHARS[rng.gen_range(0..TOKEN_CHARS.len())] as char).collect();
    }

    fn open_http(&self) {
        let host = self.form.host.trim();

        //browser needs actual address
        let host = match host {
            "" => "localhost".to_string(),

            "0.0.0.0" | "::" | "[::]" => system::local_ipv4()
                .map(|ip| ip.to_string())
                .unwrap_or_else(|| "localhost".to_string()),

            _ => host.to_string(),
        };

        let port = self.form.http_port.trim().parse::<u16>().unwrap_or(4456);

        open_url(&format!("http://{host}:{port}"));
    }

    fn add_to_whitelist(&mut self, name: &str) {
        if !self.form.whitelist.iter().any(|key| key == name) {
            self.form.whitelist.push(name.to_string());
        }
    }

    //window----------------------------------------------------------------------

    pub fn view(&self) -> Element<'_, Msg> {
        let mut notices = column![].spacing(6);

        if let Some(bar) = self.update_bar() {
            notices = notices.push(bar);
        }

        for line in self.warning_lines() {
            notices = notices.push(text(format!("\u{26A0} {line}")).style(text::danger));
        }

        let columns = row![
            self.side(),
            container(space::vertical()).width(1).height(Length::Fill).style(ui::style::divider),
            self.main(),
        ];

        // dark inside light
        let frame = container(container(columns).padding(1).style(ui::style::frame))
            .padding(1)
            .style(ui::style::frame_outline);

        let body = column![notices, frame].spacing(8).padding([0, 10]).height(Length::Fill);
        let page = column![self.nav(), body, self.footer()];

        if let Some((percent, status)) = &self.updating {
            let dialog = column![
                text("Updating...").size(18),
                text(status),
                progress_bar(0.0..=100.0, *percent as f32).style(ui::style::progress),
            ]
            .spacing(8)
            .width(300);

            return ui::modal(page, dialog);
        }

        match &self.dialog {
            Dialog::None => page.into(),

            Dialog::Clients => {
                let mut list = column![text("Connected Clients").size(18)].spacing(6);

                for client in &self.clients {
                    list = list.push(text(client));
                }

                ui::modal(page, list.push(right(ui::button("OK").on_press(Msg::CloseDialog))).width(260))
            }

            Dialog::Discard => {
                let dialog = column![
                    text("Unsaved Changes").size(18),
                    text("You have unsaved changes. Discard them?"),

                    right(
                        row![
                            ui::button("Keep Editing").on_press(Msg::CloseDialog),
                            ui::button("Discard").on_press(Msg::Discard),
                        ]
                        .spacing(8)
                    ),
                ]
                .spacing(10)
                .width(300);

                ui::modal(page, dialog)
            }

            Dialog::Color { hue, saturation, brightness, hex } => {
                let (red, green, blue) = hsv_to_rgb(*hue, *saturation, *brightness);

                let dialog = column![
                    text("Background Color").size(18),
                    swatch(Color::from_rgb8(red, green, blue), Length::Fill, 32.0),
                    text("Hue"),
                    slider(0.0..=360.0, *hue, Msg::Hue),
                    text("Saturation"),
                    slider(0.0..=1.0, *saturation, Msg::Saturation).step(0.01_f32),
                    text("Brightness"),
                    slider(0.0..=1.0, *brightness, Msg::Brightness).step(0.01_f32),
                    text(hex),

                    right(
                        row![
                            ui::button("Cancel").on_press(Msg::CloseDialog),
                            ui::primary_button("OK").on_press(Msg::ColorOk),
                        ]
                        .spacing(8)
                    ),
                ]
                .spacing(6)
                .width(300);

                ui::modal(page, dialog)
            }
        }
    }

    fn update_bar(&self) -> Option<Element<'_, Msg>> {
        let info = self.update_info.as_ref().filter(|_| self.update_bar)?;

        let bar = row![
            text(format!("update available: v{}", info.version)),
            ui::primary_button("Update Now").on_press(Msg::UpdateNow),
            ui::button("Later").on_press(Msg::UpdateLater),
            ui::link("What's New", Msg::OpenUrl(info.release_url.clone())),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        Some(bar.into())
    }

    fn warning_lines(&self) -> Vec<&str> {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut lines: Vec<&str> = self.warnings.iter().map(String::as_str).collect();

        #[cfg(windows)]
        if !self.admin {
            lines.extend(ADMIN_WARNING);
        }

        lines
    }

    fn nav(&self) -> Element<'_, Msg> {
        let mut tabs = row![].spacing(10);

        for (index, name) in TABS.iter().enumerate() {
            let label: Element<'_, Msg> = if index == self.tab || self.hovered_tab == Some(index) {
                ui::glow(name.to_uppercase(), 24.0)
            } else {
                container(text(name.to_uppercase()).size(24)).padding(6).into()
            };

            let tab = mouse_area(button(label).padding(0).style(ui::style::nav).on_press(Msg::Tab(index)))
                .on_enter(Msg::HoverTab(Some(index)))
                .on_exit(Msg::HoverTab(None));

            tabs = tabs.push(tab);
        }

        container(tabs).padding(iced::Padding { top: 14.0, right: 10.0, bottom: 8.0, left: 6.0 }).into()
    }

    fn footer(&self) -> Element<'_, Msg> {
        let clients_text = self.notice.as_ref().map(|(notice, _)| notice.as_str()).unwrap_or(&self.clients_text);
        let clients_text = clients_text.to_uppercase();

        let clients: Element<'_, Msg> = if self.clients.is_empty() || self.notice.is_some() {
            text(clients_text).size(12).into()
        } else {
            small_link(clients_text, Msg::ShowClients)
        };

        let overlay = match &self.overlay_error {
            Some(_) => text(self.overlay_footer.to_uppercase()).size(12).style(text::danger),
            None => text(self.overlay_footer.to_uppercase()).size(12),
        };

        let configurator = small_link("OPEN OVERLAY CONFIGURATOR".to_string(), Msg::OpenUrl(system::CONFIGURATOR_URL.to_string()));

        let dirty = self.dirty();

        let message: Element<'_, Msg> = match &self.msg {
            Some((message, true, _)) => text(message).style(text::danger).into(),
            Some((message, false, _)) => text(message).into(),
            None if dirty => text("you have unsaved changes pending").style(text::warning).into(),
            None => space::horizontal().width(0).into(),
        };

        let bar = row![
            clients,
            text("|").size(12),
            overlay,
            text("|").size(12),
            configurator,
            space::horizontal(),
            message,
            ui::primary_button(if dirty { "\u{25CF} Save" } else { "Save" }).on_press(Msg::Save),
            ui::button("Cancel").on_press(Msg::Cancel),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        container(bar)
            .padding([10, 10])
            .width(Length::Fill)
            .style(ui::style::footer)
            .into()
    }

    fn side(&self) -> Element<'_, Msg> {
        let autostart_label = if cfg!(windows) { "Start with Windows" } else { "Start on login" };

        let general = column![
            ui::checkbox(self.autostart)
                .label(autostart_label)
                .on_toggle_maybe(self.admin.then_some(Msg::Autostart)),

            ui::checkbox(self.form.overlay_enabled)
                .label("Show the on-screen overlay")
                .on_toggle(|value| Msg::Toggle(Toggle::OverlayEnabled, value)),

            ui::hint(
                ui::checkbox(self.form.ws_enabled)
                    .label("Enable WebSocket Server")
                    .on_toggle(|value| Msg::Toggle(Toggle::WsEnabled, value)),
                "Sends your inputs to browser sources and web overlays. Not needed for the on-screen overlay.",
            ),
        ]
        .spacing(6);

        let version: Element<'_, Msg> = match &self.update_info {
            Some(info) => ui::link(format!("\u{2192} v{} available", info.version), Msg::OpenUrl(info.release_url.clone())),
            None => muted("(latest)").into(),
        };

        let links = column![
            muted(format!("Version: {VERSION}")),
            version,
            space::vertical().height(6),
            ui::link("GitHub", Msg::OpenUrl(GITHUB_URL.to_string())),
            ui::link("Twitter", Msg::OpenUrl(TWITTER_URL.to_string())),
            ui::link("girlglock.com", Msg::OpenUrl(WEBSITE_URL.to_string())),
        ]
        .spacing(2);

        // steamhappy behind stuff
        let mut about = stack![links].width(Length::Fill);

        if let Some(steamhappy) = &self.steamhappy {
            about = about.push_under(container(image(steamhappy.clone())).align_right(Length::Fill).align_bottom(Length::Fill));
        }

        column![
            ui::group("General", general),
            ui::group("About", about),
        ]
        .spacing(8)
        .padding(8)
        .width(SIDE_WIDTH)
        .height(Length::Fill)
        .into()
    }

    fn main(&self) -> Element<'_, Msg> {
        let content = match self.tab {
            0 => self.overlay_tab(),
            1 => self.server_tab(),
            _ => self.input_tab(),
        };

        let title = container(text(TABS[self.tab]).size(27).color(ui::style::TEXT_HOVER))
            .padding([4, 10])
            .style(ui::style::panel);

        let page = column![
            title,

            scrollable(content.spacing(8).padding(iced::Padding::default().right(14)))
                .style(ui::style::scrollbar)
                .height(Length::Fill),
        ]
        .spacing(8);

        container(page)
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    //tabs--------------------------------------------------------------------------

    fn overlay_tab(&self) -> Column<'_, Msg> {
        let form = &self.form;
        let mut tab = column![];

        if let Some(error) = &self.overlay_error {
            tab = tab.push(text(error).style(text::danger));
        }

        let source = if form.overlay_use_link {
            column![text("Overlay link"), field(Field::OverlayLink, &form.overlay_link)]
        } else {
            column![
                text("Config file (exported JSON)"),
                row![field(Field::OverlayFile, &form.overlay_json_file), ui::button("Browse...").on_press(Msg::Browse)].spacing(6),
            ]
        };

        let config = column![
            source.spacing(4),

            ui::checkbox(form.overlay_use_link)
                .label("Use web link instead")
                .on_toggle(|value| Msg::Toggle(Toggle::UseLink, value)),
        ]
        .spacing(6);

        let mut placement = column![].spacing(6);

        if !form.overlay_window_mode {
            let unlock = ui::checkbox(form.overlay_unlocked).label("Unlock overlay").on_toggle(Msg::OverlayUnlocked);

            placement = placement.push(ui::hint(unlock, "Unlocked you are able to move and resize it."));
        }

        let window_mode = ui::checkbox(form.overlay_window_mode)
            .label("Show window frame & bg")
            .on_toggle(|value| Msg::Toggle(Toggle::WindowMode, value));

        placement = placement.push(ui::hint(window_mode, "For window capture / greenscreen. Closing it turns the overlay off."));

        if form.overlay_window_mode {
            let color = crate::onscreen::parse_background(&form.overlay_background).to_color_u8();

            let background = row![
                text("Background"),
                field(Field::Background, &form.overlay_background).width(100),
                button(swatch(Color::from_rgb8(color.red(), color.green(), color.blue()), Length::Fixed(24.0), 20.0))
                    .padding(0)
                    .style(button::text)
                    .on_press(Msg::PickColor),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            placement = placement.push(background);
        }

        let to_cursor = ui::button("Move to cursor").on_press(Msg::OverlayToCursor);

        placement = placement.push(ui::hint(to_cursor, "This is really just for the case when it somehow gets offscreen :p"));

        let note = if self.overlay_hz > 0.0 {
            format!("0 = the monitor's refresh rate ({:.0} Hz, also the max)", self.overlay_hz)
        } else {
            "0 = the monitor's refresh rate (also the max)".to_string()
        };

        let caps = column![
            two_fields(("Entire overlay", Field::FpsOverlay, &form.fps_overlay), ("Input history", Field::FpsHistory, &form.fps_history)),

            two_fields(
                ("Mousepad background", Field::FpsPadBackground, &form.fps_pad_background),
                ("Mousepad trail", Field::FpsPadTrail, &form.fps_pad_trail),
            ),

            muted(note),
        ]
        .spacing(6);

        tab.push(ui::group("Overlay Config", config))
            .push(ui::group("Placement", placement))
            .push(ui::group("FPS Caps", caps))
    }

    fn server_tab(&self) -> Column<'_, Msg> {
        let form = &self.form;

        let mut address = column![two_fields(("Host", Field::Host, &form.host), ("Port", Field::Port, &form.port))].spacing(6);

        if let Some(error) = &self.port_error {
            address = address.push(text(error).style(text::danger));
        }

        let authentication = column![
            text("Auth Token"),
            field(Field::Token, &form.auth_token).secure(!self.token_visible),

            row![
                ui::button("Show / Hide").on_press(Msg::ShowToken),
                ui::button("Copy").on_press(Msg::CopyToken),
                ui::button("Regenerate").on_press(Msg::RegenerateToken),
            ]
            .spacing(6),
        ]
        .spacing(6);

        let http_port = text_input("", &form.http_port)
            .style(ui::style::field)
            .on_input_maybe(form.http_enabled.then_some(|value| Msg::Edit(Field::HttpPort, value)))
            .on_submit(Msg::Submit(Field::HttpPort));

        let http = column![
            ui::checkbox(form.http_enabled).label("Enable HTTP server").on_toggle(Msg::HttpEnabled),

            row![
                column![text("Host"), text_input("", &form.host).style(ui::style::field)].spacing(4).width(Length::Fill),
                column![text("Port"), http_port].spacing(4).width(Length::Fill),
            ]
            .spacing(8),

            ui::button("Open in Browser").on_press_maybe(form.http_enabled.then_some(Msg::OpenHttp)),
        ]
        .spacing(6);

        let tags: Element<'_, Msg> = if form.whitelist.is_empty() {
            muted("all keys allowed").into()
        } else {
            let buttons = form
                .whitelist
                .iter()
                .enumerate()
                .map(|(index, key)| ui::button(key).on_press(Msg::RemoveKey(index)).into());

            Row::with_children(buttons).spacing(4).wrap().vertical_spacing(4).into()
        };

        let add_key = ui::button(if self.listening { "Listening..." } else { "Add Key" })
            .width(Length::Fill)
            .on_press(Msg::AddKey);

        let whitelist = column![
            ui::hint(add_key, "Click Add Key then press the key or mouse button to add it. Empty list means all keys are allowed."),
            tags,

            ui::checkbox(form.send_mouse_move)
                .label("Enable mouse movement")
                .on_toggle(|value| Msg::Toggle(Toggle::SendMouseMove, value)),
        ]
        .spacing(6);

        column![
            ui::group("Address", address),
            ui::group("Authentication", authentication),
            ui::group("Local HTTP Server", http),
            ui::group("Key Whitelist", whitelist),
        ]
    }

    fn input_tab(&self) -> Column<'_, Msg> {
        let form = &self.form;
        let mut devices = column![].spacing(4);

        if cfg!(target_os = "linux") {
            devices = devices
                .push(text("Keyboard device"))
                .push(choice(&self.keyboards, &form.keyboard_device, Pick::Keyboard))
                .push(text("Mouse device"))
                .push(choice(&self.mice, &form.mouse_device, Pick::Mouse));
        }

        devices = devices
            .push(text("Gamepad"))
            .push(choice(&self.gamepads, &form.gamepad_device, Pick::Gamepad));

        let firmware = Msg::OpenUrl(crate::services::analog::ANALOG_FIRMWARE_URL.to_string());

        let analog = column![
            text("Analog keyboard"),
            choice(&self.analog, &form.analog_keyboard, Pick::Analog),
            note("ᴿ", muted("Razer Synapse needs to be installed and running for analogue inputs to be received from this keyboard.")),
            note("ᴾ", muted("The official firmware only supports polling, which can lead to lag and missed inputs.")),
            note("ᶠ", ui::link("Custom firmware with full analog report functionality is available.", firmware)),

            rich_text![
                span("Analog support comes from "),
                span("Soup").link(Msg::OpenUrl(SOUP_URL.to_string())),
                span(". Together with AnalogSense it provides a pretty large range of supported boards, show them some love and PR new boards if you can!"),
            ]
            .on_link_click(std::convert::identity),
        ]
        .spacing(6);

        let mut performance = column![text("Input flush rate (Hz)"), field(Field::FlushHz, &form.flush_hz)].spacing(4);

        if cfg!(windows) {
            performance = performance
                .push(text("CPU core affinity (comma-separated, empty = all)"))
                .push(field(Field::CpuAffinity, &form.cpu_affinity));
        }

        column![
            ui::group("Input Devices", devices),
            ui::group("Analog Input", analog),
            ui::group("Performance", performance),
        ]
    }

}

fn small_link<'a>(label: String, on_press: Msg) -> Element<'a, Msg> {
    button(text(label).size(12)).padding(0).style(ui::style::link).on_press(on_press).into()
}

fn muted<'a>(value: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(value).color(ui::style::LABEL)
}

fn field(which: Field, value: &str) -> iced::widget::TextInput<'_, Msg> {
    text_input("", value)
        .style(ui::style::field)
        .on_input(move |value| Msg::Edit(which, value))
        .on_submit(Msg::Submit(which))
}

fn two_fields<'a>(left: (&'a str, Field, &'a str), right: (&'a str, Field, &'a str)) -> Element<'a, Msg> {
    let column_of = |(label, which, value): (&'a str, Field, &'a str)| column![text(label), field(which, value)].spacing(4).width(Length::Fill);

    row![column_of(left), column_of(right)].spacing(8).into()
}

fn choice<'a>(choices: &'a Choices, value: &str, which: Pick) -> Element<'a, Msg> {
    pick_list(choices.labels.as_slice(), choices.label_of(value), move |label: String| Msg::Pick(which, label))
        .style(ui::style::dropdown)
        .menu_style(ui::style::dropdown_menu)
        .width(Length::Fill)
        .into()
}

fn note<'a>(mark: &'a str, content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    row![muted(mark), content.into()].spacing(6).into()
}

fn right<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    row![space::horizontal(), content.into()].into()
}

fn swatch<'a>(color: Color, width: Length, height: f32) -> Element<'a, Msg> {
    container(space::horizontal().width(width).height(height))
        .style(ui::style::swatch(color))
        .into()
}

fn host_or_default(host: &str) -> String {
    let host = host.trim();

    if host.is_empty() {
        "localhost".into()
    } else {
        host.into()
    }
}

fn configs_equal(left: &Config, right: &Config) -> bool {
    serde_json::to_value(left).ok() == serde_json::to_value(right).ok()
}

fn autostart_enabled() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::services::linux::autostart::is_enabled()
    }

    #[cfg(windows)]
    {
        crate::services::windows::autostart::is_enabled()
    }
}

//started with --notray.. so start on login with --notray too
fn set_autostart(enabled: bool, notray: bool) -> bool {
    let args: &[&str] = if notray { &["--notray"] } else { &[] };

    #[cfg(target_os = "linux")]
    {
        //autostart the appimage itself
        let exe = crate::services::linux::updater::appimage_path()
            .or_else(|| std::env::current_exe().ok())
            .unwrap_or_default();

        crate::services::linux::autostart::set_enabled(enabled, &exe, args)
    }

    #[cfg(windows)]
    {
        let exe = std::env::current_exe().unwrap_or_default();

        crate::services::windows::autostart::set_enabled(enabled, &exe, args)
    }
}

//hue 0..360, saturation and brightness 0..1
fn hsv_to_rgb(hue: f32, saturation: f32, brightness: f32) -> (u8, u8, u8) {
    let chroma = brightness * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let secondary = chroma * (1.0 - (sector % 2.0 - 1.0).abs());

    let (red, green, blue) = match sector as u32 {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };

    let lift = brightness - chroma;
    let to_byte = |channel: f32| ((channel + lift) * 255.0).round().clamp(0.0, 255.0) as u8;

    (to_byte(red), to_byte(green), to_byte(blue))
}

fn rgb_to_hsv(red: u8, green: u8, blue: u8) -> (f32, f32, f32) {
    let (red, green, blue) = (red as f32 / 255.0, green as f32 / 255.0, blue as f32 / 255.0);
    let brightest = red.max(green).max(blue);
    let darkest = red.min(green).min(blue);
    let spread = brightest - darkest;

    let hue = if spread == 0.0 {
        0.0
    } else if brightest == red {
        60.0 * ((green - blue) / spread).rem_euclid(6.0)
    } else if brightest == green {
        60.0 * ((blue - red) / spread + 2.0)
    } else {
        60.0 * ((red - green) / spread + 4.0)
    };

    let saturation = if brightest == 0.0 { 0.0 } else { spread / brightest };

    (hue, saturation, brightest)
}

fn hex_color((red, green, blue): (u8, u8, u8)) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}
