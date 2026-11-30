use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub ws_enabled: bool,
    pub host: String,
    pub port: u16,
    pub auth_token: String,
    pub key_whitelist: Vec<String>,
    pub raw_mouse_min_delta: i32,
    pub send_mouse_move: bool,
    pub cpu_affinity: Vec<u32>,
    pub analog_keyboard: String,
    pub gamepad_device: String,
    pub http_enabled: bool,
    pub http_port: u16,
    pub linux_evdev_keyboard_device: String,
    pub linux_raw_mouse_device: String,
    pub dismissed_update_versions: Vec<String>,
    pub flush_hz: u32,

    #[serde(skip_serializing_if = "OverlayConfig::is_default")]
    pub overlay: OverlayConfig,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct OverlayConfig {
    pub enabled: bool,
    pub use_link: bool,
    pub link: String,
    pub json_file: String,
    pub resolution: String,

    //desktop coords
    pub x: i32,
    pub y: i32,
    pub locked: bool,

    pub window_mode: bool,
    pub background: String,

    //0 is the monitors hz.. whatever is the hz is also max
    pub fps_cap_overlay: u32,
    pub fps_cap_pad_background: u32,
    pub fps_cap_pad_trail: u32,
    pub fps_cap_history: u32,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            use_link: false,
            link: String::new(),
            json_file: String::new(),
            resolution: "512x512".to_string(),
            x: 40,
            y: 40,
            locked: true,
            window_mode: false,
            background: "#00ff00".to_string(),
            fps_cap_overlay: 0,
            fps_cap_pad_background: 0,
            fps_cap_pad_trail: 0,
            fps_cap_history: 0,
        }
    }
}

impl OverlayConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ws_enabled: true,
            host: "localhost".to_string(),
            port: 4455,
            auth_token: String::new(),
            key_whitelist: Vec::new(),
            raw_mouse_min_delta: 0,
            send_mouse_move: true,
            cpu_affinity: vec![0, 1],
            analog_keyboard: String::new(),
            gamepad_device: String::new(),
            http_enabled: false,
            http_port: 4456,
            linux_evdev_keyboard_device: String::new(),
            linux_raw_mouse_device: String::new(),
            dismissed_update_versions: Vec::new(),
            flush_hz: 125,
            overlay: OverlayConfig::default(),
        }
    }
}

pub fn load(path: &Path) -> Config {
    if path.exists() {
        match std::fs::read_to_string(path) {
            Ok(s) => match serde_json::from_str::<Config>(s.trim_start_matches('\u{feff}')) {
                Ok(mut cfg) => {
                    //older configs to disabled
                    let offered = crate::services::analog::analog_choices().iter().any(|choice| choice.id == cfg.analog_keyboard);

                    if !offered {
                        cfg.analog_keyboard.clear();
                    }

                    return cfg;
                }

                Err(e) => tracing::error!("config parse error: {e}"),
            },

            Err(e) => tracing::error!("config read error: {e}"),
        }
    }

    Config::default()
}

pub fn save(path: &Path, config: &Config) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(config).expect("config serialize failed");

    std::fs::write(path, json)
}
