use std::time::{Duration, Instant};

use crate::app::{App, VERSION};
use crate::onscreen::OverlayStatus;
use crate::services::config::{Config, OverlayConfig};
use crate::services::updater::UpdateInfo;
use crate::system::{self, open_url};
use crate::ui::{self, escape, Event, EventKind, Win};
use crate::ws_server::ServerStatus;

const TABS: [&str; 4] = ["overlay", "server", "input", "advanced"];
const LINKS: [(&str, &str); 6] = [
    ("link-configurator", system::CONFIGURATOR_URL),
    ("link-github", "https://github.com/girlglock/input-overlay"),
    ("link-twitter", "https://twitter.com/girlglock_"),
    ("link-website", "https://girlglock.com"),
    (
        "link-analogsense",
        "https://github.com/AnalogSense/JavaScript-SDK",
    ),
    (
        "link-analogsense-firmware",
        crate::services::analog::ANALOG_FIRMWARE_URL,
    ),
];
const TOKEN_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub struct SettingsView {
    pub win: Win,
    original: Config,
    whitelist: Vec<String>,
    dirty: bool,
    listening: bool,
    token_visible: bool,
    autostart: bool,
    http_enabled: bool,
    clients: Vec<String>,
    clients_text: String,
    notice_until: Option<Instant>,
    msg_until: Option<Instant>,
    update_info: Option<UpdateInfo>,
    updating: bool,
    notray: bool,
    gamepad_revision: Option<u64>,
    gamepad_poll_at: Option<Instant>,
    overlay_hz: f64,
}

impl SettingsView {
    pub fn open(app: &App, notray: bool) -> Option<Self> {
        let win = Win::open("Input Overlay - Settings", 720, 580, true, "settings.rml")?;
        let cfg = app.config();

        let mut view = Self {
            win,
            original: cfg.clone(),
            whitelist: Vec::new(),
            dirty: false,
            listening: false,
            token_visible: false,
            autostart: autostart_enabled(),
            http_enabled: cfg.http_enabled,
            clients: Vec::new(),
            clients_text: String::new(),
            notice_until: None,
            msg_until: None,
            update_info: None,
            updating: false,
            notray,
            gamepad_revision: None,
            gamepad_poll_at: None,
            overlay_hz: 0.0,
        };

        win.set_inner_rml(
            "version-label",
            &format!("Input Overlay | Version: {VERSION}<br/>(latest)"),
        );
        win.set_text("status-version", &format!("v{VERSION}"));
        view.apply_theme_label(app.dark_theme());
        view.init_analog_keyboards();
        crate::services::gamepad::ensure_running();
        view.init_overlay_monitors(&cfg.overlay.monitor);
        view.apply_config(&cfg);
        view.apply_overlay_status(&app.overlay_status);
        view.apply_status(&app.server_status());
        win.set_checked("autostart", view.autostart);

        #[cfg(windows)]
        win.set_hidden("cpu-affinity-row", false);

        if !system::is_admin() {
            win.set_hidden("admin-warning", false);
            win.set_disabled("autostart", true);
        }

        #[cfg(target_os = "linux")]
        view.init_linux_devices(&cfg);

        if let Some(info) = &app.update_info {
            view.apply_update_info(info);
        }

        Some(view)
    }

    fn apply_config(&mut self, cfg: &Config) {
        let w = self.win;

        self.original = cfg.clone();
        w.set_checked("ws-enabled", cfg.ws_enabled);
        w.set_value("host", &cfg.host);
        w.set_value("port", &cfg.port.to_string());
        w.set_value("auth-token", &cfg.auth_token);
        w.set_value("auth-token-shown", &cfg.auth_token);
        w.set_checked("send-mouse-move", cfg.send_mouse_move);
        w.set_value("flush-hz", &cfg.flush_hz.to_string());

        w.set_value(
            "cpu-affinity",
            &cfg.cpu_affinity
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        );

        let legacy_brand = crate::services::analog::ANALOG_BRANDS
            .iter()
            .any(|board| board.all_label.is_none() && board.id == cfg.analog_keyboard);

        w.set_value(
            "analog-keyboard",
            if legacy_brand {
                "auto"
            } else {
                &cfg.analog_keyboard
            },
        );
        w.set_checked("http-enabled", cfg.http_enabled);
        w.set_value("http-host", &cfg.host);
        w.set_value("http-port", &cfg.http_port.to_string());
        self.http_enabled = cfg.http_enabled;
        self.apply_http_enabled(cfg.http_enabled);
        w.set_value("kbd-device", &cfg.linux_evdev_keyboard_device);
        w.set_value("mouse-device", &cfg.linux_raw_mouse_device);
        self.refresh_gamepads(&cfg.gamepad_device);
        self.apply_overlay_config(&cfg.overlay);
        self.whitelist = cfg.key_whitelist.clone();
        self.render_key_list();
        self.set_dirty(false);
    }

    fn read_config(&self, app: &App) -> Config {
        let w = self.win;
        let host = w.value("host").trim().to_string();
        let cpu = w.value("cpu-affinity");

        Config {
            ws_enabled: w.checked("ws-enabled"),
            host: if host.is_empty() {
                "localhost".into()
            } else {
                host
            },
            port: w.value("port").trim().parse().unwrap_or(4455),
            auth_token: w.value(self.token_field()).trim().to_string(),
            send_mouse_move: w.checked("send-mouse-move"),
            key_whitelist: self.whitelist.clone(),
            analog_keyboard: w.value("analog-keyboard"),
            gamepad_device: w.value("gamepad-device"),
            http_enabled: w.checked("http-enabled"),
            http_port: w.value("http-port").trim().parse().unwrap_or(4456),
            flush_hz: w.value("flush-hz").trim().parse().unwrap_or(125),
            cpu_affinity: cpu
                .split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect(),
            raw_mouse_min_delta: self.original.raw_mouse_min_delta,

            #[cfg(target_os = "linux")]
            linux_evdev_keyboard_device: w.value("kbd-device"),

            #[cfg(not(target_os = "linux"))]
            linux_evdev_keyboard_device: self.original.linux_evdev_keyboard_device.clone(),

            #[cfg(target_os = "linux")]
            linux_raw_mouse_device: w.value("mouse-device"),

            #[cfg(not(target_os = "linux"))]
            linux_raw_mouse_device: self.original.linux_raw_mouse_device.clone(),
            dismissed_update_versions: self.original.dismissed_update_versions.clone(),
            theme: Some(if app.dark_theme() { "dark" } else { "light" }.into()),
            overlay: self.read_overlay_config(),
        }
    }

    //overlay tab-----------------------------------------------------------------------
    fn init_overlay_monitors(&self, selected: &str) {
        let w = self.win;

        w.select_clear("overlay-monitor");
        w.select_add("overlay-monitor", "Primary", "");

        let monitors = crate::onscreen::window::list_monitors();

        for monitor in &monitors {
            w.select_add("overlay-monitor", &monitor.label, &monitor.id);
        }

        if !selected.is_empty() && !monitors.iter().any(|monitor| monitor.id == selected) {
            w.select_add(
                "overlay-monitor",
                &format!("{selected} (not connected)"),
                selected,
            );
        }
    }

    fn apply_overlay_config(&self, overlay: &OverlayConfig) {
        let w = self.win;

        w.set_checked("overlay-enabled", overlay.enabled);
        w.set_checked("overlay-use-link", overlay.use_link);
        w.set_value("overlay-json-file", &overlay.json_file);
        w.set_value("overlay-link", &overlay.link);
        w.set_value("overlay-resolution", &overlay.resolution);
        w.set_value("overlay-monitor", &overlay.monitor);
        w.set_value("overlay-x", &overlay.x.to_string());
        w.set_value("overlay-y", &overlay.y.to_string());
        w.set_checked("overlay-unlocked", !overlay.locked);
        w.set_checked("overlay-window-mode", overlay.window_mode);
        w.set_value("overlay-background", &overlay.background);
        self.apply_overlay_window_mode(overlay.window_mode);
        self.apply_background_swatch(&overlay.background);
        w.set_value("overlay-fps-overlay", &overlay.fps_cap_overlay.to_string());
        w.set_value(
            "overlay-fps-pad-bg",
            &overlay.fps_cap_pad_background.to_string(),
        );
        w.set_value(
            "overlay-fps-pad-trail",
            &overlay.fps_cap_pad_trail.to_string(),
        );
        w.set_value("overlay-fps-history", &overlay.fps_cap_history.to_string());
        self.apply_overlay_source_rows(overlay.use_link);
    }

    fn apply_overlay_window_mode(&self, window_mode: bool) {
        self.win.set_hidden("overlay-unlock-group", window_mode);
        self.win.set_hidden("overlay-background-row", !window_mode);
    }

    fn apply_background_swatch(&self, background: &str) {
        let color = crate::onscreen::parse_background(background).to_color_u8();

        self.win.set_property(
            "overlay-background-swatch",
            "background-color",
            &format!(
                "#{:02x}{:02x}{:02x}",
                color.red(),
                color.green(),
                color.blue()
            ),
        );
    }

    fn apply_overlay_source_rows(&self, use_link: bool) {
        self.win.set_hidden("overlay-file-row", use_link);
        self.win.set_hidden("overlay-link-row", !use_link);
    }

    fn read_overlay_config(&self) -> OverlayConfig {
        let w = self.win;
        let original = &self.original.overlay;
        let parse_cap =
            |id: &str, fallback: u32| w.value(id).trim().parse::<u32>().unwrap_or(fallback);
        let resolution = w.value("overlay-resolution").trim().to_string();

        OverlayConfig {
            enabled: w.checked("overlay-enabled"),
            use_link: w.checked("overlay-use-link"),
            link: w.value("overlay-link").trim().to_string(),
            json_file: w.value("overlay-json-file").trim().to_string(),
            resolution: if resolution.is_empty() {
                OverlayConfig::default().resolution
            } else {
                resolution
            },
            monitor: w.value("overlay-monitor"),
            x: w.value("overlay-x").trim().parse().unwrap_or(original.x),
            y: w.value("overlay-y").trim().parse().unwrap_or(original.y),

            //applied live from the checkbox
            locked: original.locked,
            window_mode: w.checked("overlay-window-mode"),

            background: {
                let background = w.value("overlay-background").trim().to_string();

                if background.is_empty() {
                    OverlayConfig::default().background
                } else {
                    background
                }
            },

            fps_cap_overlay: parse_cap("overlay-fps-overlay", 0),
            fps_cap_pad_background: parse_cap("overlay-fps-pad-bg", 0),
            fps_cap_pad_trail: parse_cap("overlay-fps-pad-trail", 0),
            fps_cap_history: parse_cap("overlay-fps-history", 0),
        }
    }

    pub fn apply_overlay_status(&mut self, status: &OverlayStatus) {
        let w = self.win;

        let footer = match (&status.error, status.running) {
            (Some(_), _) => "on-screen overlay: ERROR",
            (None, true) => "on-screen overlay: ON",
            (None, false) => "on-screen overlay: OFF",
        };

        w.set_text("overlay-status", footer);
        w.set_class("overlay-status", "overlay-error", status.error.is_some());

        match &status.error {
            Some(err) => {
                w.set_text("overlay-error", &format!("overlay error: {err}"));
                w.set_hidden("overlay-error", false);
            }

            None => w.set_hidden("overlay-error", true),
        }

        if status.running {
            self.overlay_hz = status.refresh_hz;
        }

        let note = if self.overlay_hz > 0.0 {
            format!("0 = the monitor's refresh rate ({:.0} Hz, also the max). Video mousepad backgrounds need OBS.", self.overlay_hz)
        } else {
            "0 = the monitor's refresh rate (also the max). Video mousepad backgrounds need OBS."
                .to_string()
        };

        w.set_text("overlay-fps-note", &note);
    }

    pub fn overlay_file_picked(&mut self, app: &App, path: &std::path::Path) {
        self.win
            .set_value("overlay-json-file", &path.to_string_lossy());
        self.refresh_dirty(app);
    }

    //colour picker------------------------------------------------------------------
    fn open_color_picker(&self) {
        let color =
            crate::onscreen::parse_background(&self.win.value("overlay-background")).to_color_u8();
        let (hue, saturation, brightness) = rgb_to_hsv(color.red(), color.green(), color.blue());

        self.win.set_value("color-hue", &format!("{hue:.0}"));
        self.win
            .set_value("color-saturation", &format!("{:.0}", saturation * 100.0));
        self.win
            .set_value("color-brightness", &format!("{:.0}", brightness * 100.0));
        self.color_from_sliders();
        self.win.set_hidden("color-modal", false);
    }

    fn picker_value(&self, id: &str) -> f64 {
        self.win.value(id).trim().parse().unwrap_or(0.0)
    }

    //the sliders changed
    fn color_from_sliders(&self) {
        let w = self.win;
        let hue = self.picker_value("color-hue");
        let saturation = self.picker_value("color-saturation") / 100.0;
        let brightness = self.picker_value("color-brightness") / 100.0;

        let hex = hex_color(hsv_to_rgb(hue, saturation, brightness));
        let unsaturated = hex_color(hsv_to_rgb(hue, 0.0, brightness));
        let saturated = hex_color(hsv_to_rgb(hue, 1.0, brightness));
        let brightest = hex_color(hsv_to_rgb(hue, saturation, 1.0));

        w.set_property("color-preview", "background-color", &hex);
        w.set_property(
            "color-saturation",
            "decorator",
            &format!("linear-gradient(90deg, {unsaturated}, {saturated})"),
        );
        w.set_property(
            "color-brightness",
            "decorator",
            &format!("linear-gradient(90deg, #000000, {brightest})"),
        );
        w.set_value("color-hex", &hex);
    }

    fn color_from_hex(&self) {
        let text = self.win.value("color-hex");
        let digits = text.trim().trim_start_matches('#');

        if digits.len() != 6 || !digits.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return;
        }

        let color = crate::onscreen::parse_background(&text).to_color_u8();
        let (hue, saturation, brightness) = rgb_to_hsv(color.red(), color.green(), color.blue());

        self.win.set_value("color-hue", &format!("{hue:.0}"));
        self.win
            .set_value("color-saturation", &format!("{:.0}", saturation * 100.0));
        self.win
            .set_value("color-brightness", &format!("{:.0}", brightness * 100.0));
        self.color_from_sliders();
    }

    fn apply_picked_color(&mut self, app: &App) {
        let hex = self.win.value("color-hex");

        self.win.set_value("overlay-background", &hex);
        self.apply_background_swatch(&hex);
        self.win.set_hidden("color-modal", true);
        self.refresh_dirty(app);
    }

    pub fn overlay_resized(&mut self, width: u32, height: u32) {
        let resolution = format!("{width}x{height}");

        self.win.set_value("overlay-resolution", &resolution);
        self.original.overlay.resolution = resolution;
    }

    //turned on or off from the tray or window doid
    pub fn overlay_toggled(&mut self, enabled: bool) {
        self.win.set_checked("overlay-enabled", enabled);
        self.original.overlay.enabled = enabled;
    }

    //unlocked or locked from the tray
    pub fn overlay_lock_toggled(&mut self, unlocked: bool) {
        self.win.set_checked("overlay-unlocked", unlocked);
        self.original.overlay.locked = !unlocked;
    }

    pub fn ws_toggled(&mut self, enabled: bool) {
        self.win.set_checked("ws-enabled", enabled);
        self.original.ws_enabled = enabled;
    }

    pub fn overlay_moved(&mut self, x: i32, y: i32) {
        self.win.set_value("overlay-x", &x.to_string());
        self.win.set_value("overlay-y", &y.to_string());
        self.original.overlay.x = x;
        self.original.overlay.y = y;
    }

    fn set_overlay_unlocked(&mut self, app: &mut App, unlocked: bool) {
        if let Err(e) = app.set_overlay_locked(!unlocked) {
            self.show_msg(&e, true);
        }

        self.original.overlay.locked = !unlocked;
    }

    fn close(&mut self, app: &mut App) {
        if self.win.checked("overlay-unlocked") {
            self.win.set_checked("overlay-unlocked", false);
            self.set_overlay_unlocked(app, false);
        }

        self.win.close();
    }

    fn refresh_dirty(&mut self, app: &App) {
        let mut current = self.read_config(app);

        current.theme = self.original.theme.clone();

        let mut original = self.original.clone();

        original.host = if original.host.trim().is_empty() {
            "localhost".into()
        } else {
            original.host.trim().into()
        };

        let dirty = !configs_equal(&current, &original);

        self.set_dirty(dirty);
    }

    fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;

        let w = self.win;

        w.set_class("save-btn", "dirty", dirty);
        w.set_text("save-btn", if dirty { "\u{25CF} Save" } else { "Save" });

        if self.msg_until.is_none() {
            self.show_dirty_msg();
        }
    }

    fn show_dirty_msg(&self) {
        let w = self.win;

        w.remove_property("save-msg", "color");
        w.set_class("save-msg", "dirty-msg", self.dirty);
        w.set_text(
            "save-msg",
            if self.dirty {
                "you have unsaved changes pending"
            } else {
                ""
            },
        );
    }

    fn show_msg(&mut self, text: &str, is_error: bool) {
        let w = self.win;

        w.set_class("save-msg", "dirty-msg", false);
        w.set_text("save-msg", text);
        w.set_property(
            "save-msg",
            "color",
            if is_error { "#bf5e5e" } else { "#003c74" },
        );
        self.msg_until = Some(Instant::now() + Duration::from_secs(3));
    }

    fn notice(&mut self, text: &str) {
        self.win.set_text("clients-count", text);
        self.notice_until = Some(Instant::now() + Duration::from_secs(5));
    }

    pub fn apply_status(&mut self, status: &ServerStatus) {
        let w = self.win;

        if status.running || status.disabled {
            w.set_hidden("port-error", true);
        } else {
            let text = match status.bind_error.as_deref() {
                Some("inuse") => format!(
                    "Port {} is already in use - try addr different port",
                    status.port
                ),
                Some("denied") => format!("Access to {}:{} was denied", status.host, status.port),
                _ => format!("Could not bind to {}:{}", status.host, status.port),
            };

            w.set_text("port-error", &text);
            w.set_hidden("port-error", false);
        }

        self.clients = status.clients.clone();

        let count = self.clients.len();

        self.clients_text = match count {
            _ if status.disabled => "websocket server is off".into(),
            0 => "no clients connected".into(),
            1 => "1 client connected".into(),
            _ => format!("{count} clients connected"),
        };

        w.set_class("clients-count", "has-clients", count > 0);

        let items: String = self
            .clients
            .iter()
            .map(|addr| format!("<li>{}</li>", escape(addr)))
            .collect();

        w.set_inner_rml("clients-list", &items);

        if self.notice_until.is_none() {
            w.set_text("clients-count", &self.clients_text);
        }
    }

    fn render_key_list(&self) {
        let rml = if self.whitelist.is_empty() {
            "<span class=\"key-empty\">all keys allowed</span>".to_string()
        } else {
            self.whitelist
                .iter()
                .enumerate()
                .map(|(i, key)| {
                    format!(
                        "<button class=\"key-tag\" id=\"key-tag-{i}\">{}</button>",
                        escape(&key.to_uppercase())
                    )
                })
                .collect()
        };

        self.win.set_inner_rml("key-list", &rml);
    }

    fn add_to_whitelist(&mut self, app: &App, name: &str) {
        if !self.whitelist.iter().any(|key| key == name) {
            self.whitelist.push(name.to_string());
            self.render_key_list();
            self.refresh_dirty(app);
        }
    }

    fn set_listening(&mut self, listening: bool) {
        self.listening = listening;
        self.win.set_text(
            "add-key-btn",
            if listening { "LISTENING..." } else { "ADD KEY" },
        );
        self.win.set_class("add-key-btn", "listening", listening);

        if listening {
            self.win.blur();
        }
    }

    fn token_field(&self) -> &'static str {
        if self.token_visible {
            "auth-token-shown"
        } else {
            "auth-token"
        }
    }

    fn apply_http_enabled(&self, enabled: bool) {
        for id in ["http-host", "http-port", "open-http-btn"] {
            self.win.set_disabled(id, !enabled);
        }
    }

    fn apply_theme_label(&self, dark: bool) {
        self.win
            .set_text("theme-toggle", if dark { "dark" } else { "light" });
        self.win.set_class("theme-toggle", "active", dark);
    }

    fn select_tab(&self, tab: &str) {
        for name in TABS {
            self.win.set_attr(
                &format!("tab-btn-{name}"),
                "aria-selected",
                if name == tab { "true" } else { "false" },
            );
            self.win.set_hidden(&format!("tab-{name}"), name != tab);
        }
    }

    fn apply_bind_if_valid(&mut self, app: &mut App, notice: String) {
        let host = self.win.value("host").trim().to_string();
        let host = if host.is_empty() {
            "localhost".to_string()
        } else {
            host
        };

        if let Ok(port) = self.win.value("port").trim().parse::<u16>() {
            if port >= 1 {
                self.notice(&notice);
                app.apply_bind(host, port);
            }
        }
    }

    fn request_close(&mut self, app: &mut App) {
        if self.dirty {
            self.win.set_hidden("discard-modal", false);
        } else {
            self.close(app);
        }
    }

    fn regenerate_token(&mut self, app: &App) {
        use rand::Rng;

        let mut rng = rand::thread_rng();
        let token: String = (0..32)
            .map(|_| TOKEN_CHARS[rng.gen_range(0..TOKEN_CHARS.len())] as char)
            .collect();

        self.win.set_value("auth-token", &token);
        self.win.set_value("auth-token-shown", &token);
        self.refresh_dirty(app);
    }

    pub fn apply_update_info(&mut self, info: &UpdateInfo) {
        if self
            .update_info
            .as_ref()
            .is_some_and(|i| i.version == info.version)
        {
            return;
        }

        self.update_info = Some(info.clone());

        let w = self.win;

        w.set_text(
            "update-text",
            &format!("update available: v{}", info.version),
        );
        w.set_hidden("update-bar", false);

        w.set_inner_rml(
            "version-label",

            &format!(
                "Input Overlay | Version: {VERSION}<br/><a class=\"accent-link\" id=\"update-version-link\">\u{2192} v{} available</a>",
                escape(&info.version)
            ),
        );
    }

    pub fn update_progress(&mut self, percent: u32, status: &str) {
        if self.updating {
            self.win
                .set_attr("update-progress-fill", "value", &percent.to_string());
            self.win.set_text("update-progress-status", status);
        }
    }

    pub fn update_failed(&mut self, err: &str) {
        if self.updating {
            self.updating = false;
            self.win.set_hidden("update-progress-modal", true);
            self.show_msg(&format!("update failed: {err}"), true);
        }
    }

    fn refresh_gamepads(&mut self, selected: &str) {
        use crate::services::gamepad::{devices, ALL_GAMEPADS};

        let w = self.win;
        let (revision, list) = devices();

        self.gamepad_revision = Some(revision);
        self.gamepad_poll_at = Some(Instant::now() + Duration::from_secs(1));

        w.select_clear("gamepad-device");
        w.select_add("gamepad-device", "Disabled", "");
        w.select_add("gamepad-device", "All gamepads", ALL_GAMEPADS);

        for pad in &list {
            let suffix = pad
                .id
                .split_once('#')
                .map(|(_, number)| format!(" ({number})"))
                .unwrap_or_default();

            w.select_add("gamepad-device", &format!("{}{suffix}", pad.name), &pad.id);
        }

        let known = selected.is_empty()
            || selected == ALL_GAMEPADS
            || list.iter().any(|pad| pad.id == selected);

        if !known {
            w.select_add("gamepad-device", "Saved gamepad (not connected)", selected);
        }

        w.set_value("gamepad-device", selected);
    }

    fn init_analog_keyboards(&self) {
        use crate::services::analog::ANALOG_BRANDS;

        let w = self.win;

        for brand in ANALOG_BRANDS {
            w.select_add_ex("analog-keyboard", &brand.label(), "", false, "option-group");

            if let Some(all) = brand.all_label {
                w.select_add_ex("analog-keyboard", all, brand.id, true, "option-indent");
            }

            for model in brand.models {
                w.select_add_ex(
                    "analog-keyboard",
                    model.name,
                    model.id,
                    true,
                    "option-indent",
                );
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn init_linux_devices(&self, cfg: &Config) {
        use crate::services::linux::evdev_input;

        let w = self.win;

        w.set_text("autostart-label", "Start on login");
        w.set_hidden("linux-devices", false);

        for (id, devices, current) in [
            (
                "kbd-device",
                evdev_input::enum_keyboards(),
                &cfg.linux_evdev_keyboard_device,
            ),
            (
                "mouse-device",
                evdev_input::enum_mice(),
                &cfg.linux_raw_mouse_device,
            ),
        ] {
            for (path, name) in devices {
                w.select_add(id, &name, &path);
            }

            w.set_value(id, current);
        }

        let perms = evdev_input::check_permissions();

        if !perms.is_empty() {
            let rml: String = perms
                .iter()
                .map(|message| {
                    format!(
                        "<span class=\"warn-line\"><span class=\"warn-icon\">\u{26A0}</span><span class=\"warn-text\">{}</span></span>",
                        escape(message)
                    )
                })
                .collect();

            w.set_inner_rml("linux-perm-warning", &rml);
            w.set_hidden("linux-perm-warning", false);
        }
    }

    pub fn handle(&mut self, app: &mut App, ev: &Event) {
        if self.listening {
            match ev.kind {
                EventKind::KeyDown(key) => {
                    if let Some(name) = system::key_name(key) {
                        self.add_to_whitelist(app, name);
                    }

                    self.set_listening(false);
                    return;
                }

                EventKind::MouseDown(button) if ev.id != "add-key-btn" => {
                    if let Some(name) = system::mouse_button_name(button) {
                        self.add_to_whitelist(app, name);
                    }

                    self.set_listening(false);
                    return;
                }

                EventKind::Wheel => {
                    self.add_to_whitelist(app, "mouse_wheel");
                    self.set_listening(false);
                    return;
                }

                EventKind::Click if ev.id != "add-key-btn" => return,
                _ => {}
            }
        }

        match ev.kind {
            EventKind::Click => self.on_click(app, &ev.id),
            EventKind::Change => self.on_change(app, &ev.id),
            EventKind::Blur => self.on_blur(app, &ev.id),
            EventKind::Close => self.request_close(app),
            _ => {}
        }
    }

    fn on_click(&mut self, app: &mut App, id: &str) {
        if let Some(tab) = id.strip_prefix("tab-btn-") {
            self.select_tab(tab);
            return;
        }

        if let Some(idx) = id
            .strip_prefix("key-tag-")
            .and_then(|i| i.parse::<usize>().ok())
        {
            if idx < self.whitelist.len() {
                self.whitelist.remove(idx);
                self.render_key_list();
                self.refresh_dirty(app);
            }

            return;
        }

        if let Some((_, url)) = LINKS.iter().find(|(link, _)| *link == id) {
            open_url(url);
            return;
        }

        match id {
            "min-btn" => self.win.minimize(),
            "close-title-btn" | "cancel-btn" => self.request_close(app),
            "clients-count" if !self.clients.is_empty() => {
                self.win.set_hidden("clients-modal", false)
            }
            "clients-modal-close" | "clients-modal-ok" => {
                self.win.set_hidden("clients-modal", true)
            }

            "theme-toggle" => {
                let dark = !app.dark_theme();
                let _ = app.set_theme(dark);

                self.apply_theme_label(dark);
            }

            "show-token" => {
                let token = self.win.value(self.token_field());

                self.token_visible = !self.token_visible;
                self.win.set_value(self.token_field(), &token);
                self.win.set_hidden("auth-token", self.token_visible);
                self.win.set_hidden("auth-token-shown", !self.token_visible);
            }

            "copy-token" => {
                ui::set_clipboard(&self.win.value(self.token_field()));
                self.show_msg("token copied", false);
            }

            "regen-token" => self.regenerate_token(app),
            "add-key-btn" => self.set_listening(!self.listening),

            "open-http-btn" if self.http_enabled => {
                let host = self.win.value("http-host").trim().to_string();

                //browser needs actual address
                let host = match host.as_str() {
                    "" => "localhost".to_string(),

                    "0.0.0.0" | "::" | "[::]" => system::local_ipv4()
                        .map(|ip| ip.to_string())
                        .unwrap_or_else(|| "localhost".to_string()),

                    _ => host,
                };

                let port = self
                    .win
                    .value("http-port")
                    .trim()
                    .parse::<u16>()
                    .unwrap_or(4456);

                open_url(&format!("http://{host}:{port}"));
            }

            "save-btn" => match app.save_config(self.read_config(app)) {
                Ok(()) => {
                    self.original = app.config();
                    self.set_dirty(false);
                    self.show_msg("settings saved", false);
                }

                Err(e) => self.show_msg(&e, true),
            },

            "modal-keep-btn" => self.win.set_hidden("discard-modal", true),
            "overlay-browse-btn" => app.pick_overlay_file(),
            "overlay-background-swatch" => self.open_color_picker(),
            "color-ok-btn" => self.apply_picked_color(app),
            "color-cancel-btn" => self.win.set_hidden("color-modal", true),

            "modal-discard-btn" => {
                self.win.set_hidden("discard-modal", true);

                let original = self.original.clone();

                app.apply_bind(original.host.clone(), original.port);
                self.apply_config(&original);
                self.close(app);
            }

            "update-now-btn" => {
                if let Some(info) = self.update_info.clone() {
                    self.updating = true;
                    self.win.set_hidden("update-progress-modal", false);
                    self.win.set_text("update-progress-status", "starting...");
                    self.win.set_attr("update-progress-fill", "value", "0");
                    app.apply_update(&info);
                }
            }

            "update-later-btn" => {
                self.win.set_hidden("update-bar", true);
                self.update_info = None;
            }

            "update-notes-link" | "update-version-link" => {
                if let Some(info) = &app.update_info {
                    open_url(&info.release_url);
                }
            }

            _ => {}
        }
    }

    fn on_change(&mut self, app: &mut App, id: &str) {
        match id {
            "autostart" => {
                let enabled = self.win.checked("autostart");

                if enabled != self.autostart {
                    self.autostart = enabled;
                    set_autostart(enabled, self.notray);
                }
            }

            "http-enabled" => {
                let enabled = self.win.checked("http-enabled");

                if enabled != self.http_enabled {
                    self.http_enabled = enabled;
                    self.apply_http_enabled(enabled);

                    let host = self.win.value("host").trim().to_string();
                    let host = if host.is_empty() {
                        "localhost".to_string()
                    } else {
                        host
                    };
                    let port = self.win.value("http-port").trim().parse().unwrap_or(4456);

                    if let Err(e) = app.toggle_http(enabled, &host, port) {
                        self.show_msg(&e, true);
                    }

                    self.original.http_enabled = enabled;
                    self.original.http_port = port;
                }
            }

            "host" => {
                let host = self.win.value("host");

                self.win.set_value("http-host", &host);
                self.refresh_dirty(app);
            }

            "overlay-use-link" => {
                self.apply_overlay_source_rows(self.win.checked("overlay-use-link"));
                self.refresh_dirty(app);
            }

            "color-hue" | "color-saturation" | "color-brightness" => self.color_from_sliders(),
            "color-hex" => self.color_from_hex(),
            "overlay-window-mode" => {
                self.apply_overlay_window_mode(self.win.checked("overlay-window-mode"));
                self.refresh_dirty(app);
            }

            "overlay-background" => {
                self.apply_background_swatch(&self.win.value("overlay-background"));
                self.refresh_dirty(app);
            }

            "overlay-unlocked" => {
                let unlocked = self.win.checked("overlay-unlocked");

                self.set_overlay_unlocked(app, unlocked);
            }

            _ => self.refresh_dirty(app),
        }
    }

    fn on_blur(&mut self, app: &mut App, id: &str) {
        match id {
            "host" => {
                let host = self.win.value("host").trim().to_string();
                let host = if host.is_empty() {
                    "localhost".to_string()
                } else {
                    host
                };

                self.apply_bind_if_valid(app, format!("host changed to: {host}"));
            }

            "port" => {
                let port = self.win.value("port");

                self.apply_bind_if_valid(app, format!("port changed to: {port}"));
            }

            "http-port" => {
                if let Ok(port) = self.win.value("http-port").trim().parse::<u16>() {
                    if port >= 1 {
                        self.notice(&format!("http port changed to: {port}"));

                        let host = self.win.value("host").trim().to_string();
                        let host = if host.is_empty() {
                            "localhost".to_string()
                        } else {
                            host
                        };
                        let _ = app.toggle_http(self.http_enabled, &host, port);
                    }
                }
            }

            _ => {}
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        [self.notice_until, self.msg_until, self.gamepad_poll_at]
            .into_iter()
            .flatten()
            .min()
    }

    pub fn tick(&mut self, now: Instant) {
        if self.notice_until.is_some_and(|deadline| now >= deadline) {
            self.notice_until = None;
            self.win.set_text("clients-count", &self.clients_text);
        }

        if self.msg_until.is_some_and(|deadline| now >= deadline) {
            self.msg_until = None;
            self.show_dirty_msg();
        }

        if self.gamepad_poll_at.is_some_and(|deadline| now >= deadline) {
            if Some(crate::services::gamepad::devices().0) != self.gamepad_revision {
                let current = self.win.value("gamepad-device");

                self.refresh_gamepads(&current);
            } else {
                self.gamepad_poll_at = Some(now + Duration::from_secs(1));
            }
        }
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
fn hsv_to_rgb(hue: f64, saturation: f64, brightness: f64) -> (u8, u8, u8) {
    let chroma = brightness * saturation;
    let sector = (hue.rem_euclid(360.0)) / 60.0;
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
    let to_byte = |channel: f64| ((channel + lift) * 255.0).round().clamp(0.0, 255.0) as u8;

    (to_byte(red), to_byte(green), to_byte(blue))
}

fn rgb_to_hsv(red: u8, green: u8, blue: u8) -> (f64, f64, f64) {
    let (red, green, blue) = (
        red as f64 / 255.0,
        green as f64 / 255.0,
        blue as f64 / 255.0,
    );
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

    let saturation = if brightest == 0.0 {
        0.0
    } else {
        spread / brightest
    };

    (hue, saturation, brightest)
}

fn hex_color((red, green, blue): (u8, u8, u8)) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}
