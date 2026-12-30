mod analog;
mod blur;
mod color;
mod easing;
mod font;
mod font_loader;
pub use font_loader::set_fonts_dir;
mod gif_texture;
mod history;
mod joystick;
mod key_element;
mod label_image;
mod mouse_pad;
#[cfg(feature = "profiler")]
pub mod profiler;
mod scroller;
mod system_fonts;
mod text;
mod texture;
#[cfg(feature = "profiler")]
mod tiny_font;
mod transition;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use font::Font;
use font_loader::LoadedFont;
use tiny_skia::{Color, Pixmap, Rect};

use crate::overlay_link::{LayoutElementDef, OverlaySettings, StyleOverride};
use analog::{AnalogSmoother, AnalogVisual, DisplayMode, LegendMode};
use color::parse_hex_color;
use history::HistoryState;
use io_ws_common::services::consts::{mouse_button_name, vk_to_key_name};
use io_ws_common::input_event::InputEvent;
use joystick::JoystickElement;
use key_element::{draw_key_face, draw_key_glow, GlowCache, KeyStyle};
use label_image::LabelImageCache;
use mouse_pad::{MousePadConfig, MousePadState, PadMode};
use scroller::{ScrollDisplayDef, ScrollState};
use transition::Transition;

//overlayVisualiser.js:461-463/567-568
const UNIT: f32 = 50.0;

//index.html:648-678 setDynamicScale
const FIT_MAX_FILL: f32 = 0.85;

//overlayVisualiser.js:29
const MOUSEPAD_TRAIL_PX: f32 = 2.5;
//SCROLL_HISTORY_PULSE_MS in overlayVisualiser.js
const SCROLL_HISTORY_PULSE: Duration = Duration::from_millis(80);

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct FpsCaps {
    pub overlay: u32,
    pub pad_background: u32,
    pub pad_trail: u32,
    pub history: u32,
}

const FRAME_SLACK: Duration = Duration::from_millis(2);

pub fn frame_interval(cap: u32, canvas_fps: f64) -> Duration {
    let canvas = if canvas_fps.is_finite() && canvas_fps > 0.0 { canvas_fps } else { 60.0 };
    let fps = if cap == 0 { canvas } else { (cap as f64).min(canvas) };

    Duration::from_secs_f64(1.0 / fps)
        .saturating_sub(FRAME_SLACK)
        .max(Duration::from_millis(1))
}

struct PositionedElement {
    def: LayoutElementDef,
    rect: Rect,
}

#[derive(Clone, Copy)]
enum ElementKind {
    Key,
    Joystick(usize),
    MousePad,
    History(usize),
    Scroll(usize),
    Skip,
}

//w3c -> element.. gamepadManager.js GP_BUTTON_MAP
const GAMEPAD_BUTTONS: [&str; 17] = [
    "gp_a", "gp_b", "gp_x", "gp_y", "gp_lb", "gp_rb", "gp_lt", "gp_rt", "gp_select", "gp_start", "gp_ls", "gp_rs",
    "gp_up", "gp_down", "gp_left", "gp_right", "gp_guide",
];

fn is_gamepad_trigger(name: &str) -> bool {
    name == "gp_lt" || name == "gp_rt"
}

pub fn fetch_media(url: &str) -> Option<Vec<u8>> {
    texture::fetch_media(url)
}

pub fn local_media_path(url: &str) -> Option<std::path::PathBuf> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();

    if lower.starts_with("https://") || lower.starts_with("http://") || texture::is_network_path(url) {
        return None;
    }

    Some(std::path::PathBuf::from(url))
}

pub struct Renderer {
    elements: Vec<PositionedElement>,
    element_order: Vec<ElementKind>,
    has_overlap: Vec<bool>,
    content_bounds: Option<Rect>,
    active: HashSet<String>,
    element_styles: Vec<KeyStyle>,
    active_color: Color,
    font_color: Color,
    mouse_pad: Option<(MousePadState, Rect)>,
    mouse_sensitivity: f32,
    mouse_trail_length: f32,
    mouse_trail_fadeout_ms: f32,
    histories: Vec<(HistoryState, Rect)>,
    glow_cache: GlowCache,
    scroll_displays: Vec<(ScrollDisplayDef, Rect)>,
    scroll: ScrollState,
    scroll_hold_ms: f32,
    hide_scroll_count: bool,
    custom_font: Option<Font>,
    custom_font_real_bold: bool,
    font_rx: Option<Receiver<Option<LoadedFont>>>,
    bold_font: bool,
    label_images: LabelImageCache,
    key_transitions: Vec<Transition>,
    scroll_transitions: Vec<Transition>,
    anim_duration_secs: f32,
    analog_target: HashMap<String, f32>,
    analog_smoothers: Vec<AnalogSmoother>,
    analog_mode: bool,
    force_disable_analog: bool,
    analog_smoothing: bool,
    analog_display_mode: DisplayMode,
    analog_legend_mode: LegendMode,
    sticks: [(f32, f32); 2],
    joysticks: Vec<JoystickElement>,
}

fn merge_style_override(base: &KeyStyle, style_override: Option<&StyleOverride>) -> KeyStyle {
    let Some(style_override) = style_override else {
        return *base;
    };

    let mut merged = *base;

    if let Some(color) = &style_override.key_inactive_bg_color {
        merged.background = parse_hex_color(color, 255);
    }

    if let Some(color) = &style_override.key_active_bg_color {
        merged.active_background = parse_hex_color(color, 255);
    }

    if let Some(color) = &style_override.key_outline_color {
        merged.outline = parse_hex_color(color, 255);
    }

    if let Some(color) = &style_override.key_glow_color {
        merged.active_outline = parse_hex_color(color, 255);
        merged.glow = parse_hex_color(color, 255);
    }

    if let Some(color) = &style_override.key_active_font_color {
        merged.font_color = parse_hex_color(color, 255);
    }

    if let Some(color) = &style_override.key_inactive_font_color {
        merged.inactive_font_color = parse_hex_color(color, 255);
    }

    if let Some(radius) = style_override.key_border_radius_idle {
        merged.border_radius = radius as f32;
    }

    if let Some(radius) = style_override.key_border_radius_pressed {
        merged.pressed_radius = radius as f32;
    }

    if let Some(radius) = style_override.key_glow_radius {
        merged.glow_radius = radius as f32;
    }

    if let Some(width) = style_override.key_outline_width_idle {
        merged.outline_width_unpressed = width as f32;
    }

    if let Some(width) = style_override.key_outline_width_pressed {
        merged.outline_width_pressed = width as f32;
    }

    if let Some(scale_percent) = style_override.key_press_scale {
        merged.press_scale = (scale_percent / 100.0) as f32;
    }

    merged
}

impl Renderer {
    pub fn mouse_pad_video_url(&self) -> Option<String> {
        self.mouse_pad.as_ref().and_then(|(pad, _)| pad.video_url().map(str::to_string))
    }

    pub fn set_mouse_pad_video_frame(&mut self, url: &str, frame: &image::RgbaImage, native_size: (u32, u32)) {
        if let Some((pad, _)) = self.mouse_pad.as_mut() {
            pad.set_video_frame(url, frame, native_size);
        }
    }

    pub fn new(layout: &[LayoutElementDef], settings: &OverlaySettings) -> Self {
        let elements = layout_elements(layout);
        let content_bounds = union_bounds(&elements);

        let style = KeyStyle {
            background: parse_hex_color(&settings.key_inactive_bg_color, 255),
            active_background: parse_hex_color(&settings.key_active_bg_color, 255),
            outline: parse_hex_color(&settings.key_outline_color, 255),
            active_outline: parse_hex_color(&settings.key_glow_color, 255),
            glow: parse_hex_color(&settings.key_glow_color, 255),
            font_color: parse_hex_color(&settings.key_active_font_color, 255),
            inactive_font_color: parse_hex_color(&settings.key_inactive_font_color, 255),
            border_radius: settings.key_border_radius_idle as f32,
            pressed_radius: settings.key_border_radius_pressed as f32,
            outline_width_unpressed: settings.key_outline_width_idle as f32,
            outline_width_pressed: settings.key_outline_width_pressed as f32,
            press_scale: (settings.key_press_scale / 100.0) as f32,
            glow_radius: settings.key_glow_radius as f32,
            font_size: 16.0, //overlayVisualiser.js style.css:1580
            label_padding: 8.0,
        };

        let active_color = parse_hex_color(&settings.key_glow_color, 255);

        let mouse_pad_config = MousePadConfig {
            mode: if settings.mouse_trail_mode == "pan" {
                PadMode::Pan
            } else {
                PadMode::Wrap
            },

            m1_highlight: settings.mouse_trail_highlight_m1,
            show_distance: settings.mouse_show_distance,
            dpi: settings.mouse_distance_dpi as f32,
            reset_distance_after_fade: settings.mouse_reset_distance_after_fade,
            texture_url: settings.mouse_pad_texture_url.clone(),
            texture_zoom: settings.mouse_pad_texture_zoom as f32,
            texture_opacity: settings.mouse_pad_texture_opacity as f32,
        };

        let mut mouse_pad = None;
        let mut histories = Vec::new();
        let mut scroll_displays = Vec::new();
        let mut joysticks = Vec::new();
        let mut element_order = Vec::with_capacity(elements.len());

        for element in &elements {
            let base_type = element.def.type_.split('|').next().unwrap_or(&element.def.type_);

            let kind = match base_type {
                "mouse_pad" if mouse_pad.is_none() => {
                    let state = MousePadState::new(
                        element.rect.width(),
                        element.rect.height(),
                        &mouse_pad_config,
                        active_color,
                    );

                    mouse_pad = Some((state, element.rect));

                    ElementKind::MousePad
                }

                "input_history" => {
                    let history = HistoryState::new(
                        element.def.tracked_keys.clone(),
                        element.def.vertical,
                        element.def.scroll_speed as f32,
                        element.def.highlight_overlap,
                        element.def.reverse_direction,
                        element.def.perfect_gap_ms as f32,
                    );

                    let idx = histories.len();

                    histories.push((history, element.rect));

                    ElementKind::History(idx)
                }

                "gp_joystick_ls" | "gp_joystick_rs" => {
                    let stick = if base_type == "gp_joystick_ls" { 0 } else { 1 };
                    let idx = joysticks.len();

                    joysticks.push(JoystickElement::new(stick, &element.def, settings));

                    ElementKind::Joystick(idx)
                }

                "scroller" => {
                    let idx = scroll_displays.len();

                    scroll_displays.push((ScrollDisplayDef::scroller(&element.def.labels), element.rect));

                    ElementKind::Scroll(idx)
                }

                "scroll_updown" => {
                    let idx = scroll_displays.len();

                    scroll_displays
                        .push((ScrollDisplayDef::scroll_updown(&element.def.labels), element.rect));

                    ElementKind::Scroll(idx)
                }

                "scroll_up" => {
                    let idx = scroll_displays.len();

                    scroll_displays.push((
                        ScrollDisplayDef::scroll_up(element.def.label.as_deref()),
                        element.rect,
                    ));

                    ElementKind::Scroll(idx)
                }

                "scroll_down" => {
                    let idx = scroll_displays.len();

                    scroll_displays.push((
                        ScrollDisplayDef::scroll_down(element.def.label.as_deref()),
                        element.rect,
                    ));

                    ElementKind::Scroll(idx)
                }

                _ if element.def.label.is_some() => ElementKind::Key,
                _ => ElementKind::Skip,
            };

            element_order.push(kind);
        }

        let element_styles: Vec<KeyStyle> = elements
            .iter()
            .map(|element| merge_style_override(&style, element.def.style_override.as_ref()))
            .collect();

        let has_overlap = compute_overlaps(&elements);
        let key_transitions = elements.iter().map(|_| Transition::new()).collect();
        let scroll_transitions = scroll_displays.iter().map(|_| Transition::new()).collect();
        let analog_smoothers = elements.iter().map(|_| AnalogSmoother::new()).collect();
        
        let anim_duration_secs = if settings.key_animation_speed <= 0.0 { //overlayVisualiser.js:154
            0.0
        } else {
            0.15 * (100.0 / settings.key_animation_speed as f32)
        };

        let mut label_images = LabelImageCache::new();

        for element in &elements {
            if let Some(label) = &element.def.label {
                if let Some(tag) = text::parse_img_tag(label) {
                    label_images.ensure_loading(tag.src);
                }
            }
        }

        for (def, _) in &scroll_displays {
            for label in def.all_labels() {
                if let Some(tag) = text::parse_img_tag(label) {
                    label_images.ensure_loading(tag.src);
                }
            }
        }

        let font_rx = font_loader::spawn_load(
            &settings.key_font_family,
            &settings.key_font_file_path,
            settings.key_bold_font,
        );

        Renderer {
            elements,
            element_order,
            has_overlap,
            content_bounds,
            active: HashSet::new(),
            element_styles,
            active_color,
            font_color: parse_hex_color(&settings.key_active_font_color, 255),
            mouse_pad,
            mouse_sensitivity: (settings.mouse_trail_sensitivity / 100.0) as f32,
            mouse_trail_length: settings.mouse_trail_length as f32,
            mouse_trail_fadeout_ms: settings.mouse_trail_fade_duration as f32,
            histories,
            glow_cache: GlowCache::new(),
            scroll_displays,
            scroll: ScrollState::new(),
            scroll_hold_ms: 250.0 * (100.0 / (settings.key_animation_speed as f32).max(1.0)), //overlayVisualiser.js:163
            hide_scroll_count: settings.scroll_hide_combo,
            custom_font: None,
            custom_font_real_bold: false,
            font_rx,
            bold_font: settings.key_bold_font,
            key_transitions,
            scroll_transitions,
            anim_duration_secs,
            analog_target: HashMap::new(),
            analog_smoothers,
            analog_mode: false,
            force_disable_analog: settings.analog_force_disable,
            analog_smoothing: settings.analog_smoothing,
            analog_display_mode: DisplayMode::parse(&settings.analog_display_mode),
            analog_legend_mode: LegendMode::parse(&settings.analog_legend_fill_mode),
            label_images,
            sticks: [(0.0, 0.0); 2],
            joysticks,
        }
    }

    pub fn apply_event(&mut self, event: &InputEvent) -> bool {
        match event {
            InputEvent::KeyPress { rawcode, .. } => self.set_active(vk_to_key_name(*rawcode), true),

            InputEvent::KeyRelease { rawcode, .. } => {
                self.set_active(vk_to_key_name(*rawcode), false)
            }

            InputEvent::MouseButton {
                button, pressed, ..
            } => self.set_active(mouse_button_name(*button), *pressed),

            InputEvent::MouseMove { dx, dy, .. } => {
                let m1_active = self.active.contains("mouse_left");

                let Some((pad, _)) = self.mouse_pad.as_mut() else {
                    return false;
                };

                pad.handle_move(
                    *dx as f32,
                    *dy as f32,
                    self.mouse_sensitivity,
                    self.mouse_trail_length,
                    m1_active,
                );

                true
            }

            InputEvent::MouseScroll { rotation, .. } => {
                let name = if *rotation < 0 { "scroll_up" } else { "scroll_down" };
                let mut changed = false;
                
                for (history, _) in self.histories.iter_mut() {
                    if history.tracks(name) {
                        history.pulse(name, SCROLL_HISTORY_PULSE);
                        changed = true;
                    }
                }
                
                if self.scroll_displays.is_empty() {
                    return changed;
                }
                
                self.scroll.handle_scroll(*rotation, self.scroll_hold_ms);
                
                true
            }

            InputEvent::AnalogDepth { rawcode, depth, .. } => {
                if self.force_disable_analog {
                    return false;
                }

                let Some(name) = vk_to_key_name(*rawcode) else {
                    return false;
                };

                self.analog_target.insert(name.to_string(), *depth);
                self.analog_mode = true;

                true
            }

            InputEvent::GamepadButton { button, pressed, value, .. } => {
                let Some(name) = GAMEPAD_BUTTONS.get(*button as usize).copied() else {
                    return false;
                };
                
                let mut changed = self.set_active(Some(name), *pressed);
                
                if is_gamepad_trigger(name) {
                    let depth = if *pressed { value.clamp(0.0, 1.0) } else { 0.0 };

                    changed |= self.analog_target.insert(name.to_string(), depth) != Some(depth);
                }
                
                changed
            }

            InputEvent::GamepadAxis { axis, value, .. } => {
                let index = (*axis / 2) as usize;

                let Some(stick) = self.sticks.get_mut(index) else {
                    return false;
                };

                let slot = if *axis % 2 == 0 { &mut stick.0 } else { &mut stick.1 };

                if *slot == *value {
                    return false;
                }

                *slot = *value;

                let raw = *stick;
                let mut moved = false;

                for joystick in self.joysticks.iter_mut().filter(|joystick| joystick.stick == index) {
                    moved |= joystick.update(raw);
                }

                moved
            }
        }
    }

    pub fn set_frame_intervals(&mut self, caps: FpsCaps, canvas_fps: f64) {
        if let Some((pad, _)) = self.mouse_pad.as_mut() {
            pad.set_frame_intervals(
                frame_interval(caps.pad_background, canvas_fps),
                frame_interval(caps.pad_trail, canvas_fps),
            );
        }
        
        let history = frame_interval(caps.history, canvas_fps);
        
        for (entry, _) in self.histories.iter_mut() {
            entry.set_frame_interval(history);
        }
    }

    pub fn needs_constant_redraw(&self) -> bool {
        let mouse_pad_live = self
            .mouse_pad
            .as_ref()
            .is_some_and(|(pad, _)| pad.needs_redraw(self.mouse_trail_fadeout_ms));

        let history_live = self.histories.iter().any(|(history, _)| history.needs_redraw());

        let transitions_live = self.key_transitions.iter().any(Transition::is_animating)
            || self.scroll_transitions.iter().any(Transition::is_animating);

        let analog_live = self.analog_smoothers.iter().any(AnalogSmoother::is_animating);

        mouse_pad_live
            || history_live
            || self.scroll.is_live()
            || self.font_rx.is_some()
            || self.label_images.any_loading()
            || transitions_live
            || analog_live
    }

    fn set_active(&mut self, name: Option<&'static str>, pressed: bool) -> bool {
        let Some(name) = name else {
            return false;
        };

        for (history, _) in self.histories.iter_mut() {
            if history.tracks(name) {
                history.record_edge(name, pressed);
            }
        }

        if pressed {
            self.active.insert(name.to_string())
        } else {
            self.active.remove(name)
        }
    }

    pub fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        mut mark: impl FnMut(&'static str, Option<Duration>),
    ) {
        pixmap.fill(Color::TRANSPARENT);

        let (scale, offset_x, offset_y) = self.fit_transform(pixmap.width() as f32, pixmap.height() as f32);
        let styles: Vec<KeyStyle> = self.element_styles.iter().map(|style| style.scaled(scale)).collect();

        self.poll_font();
        self.label_images.poll();
        
        let primary_font = match &self.custom_font {
            Some(font) => Some((font, self.custom_font_real_bold)),
            None => text::load_system_font(self.bold_font).map(|default| (&default.font, default.real_bold)),
        };
        
        let font = primary_font.map(|(primary, real_bold)| text::TextFont {
            primary,
            fallback: text::load_symbol_fallback_font(),
            bold: self.bold_font && !real_bold,
        });

        let font = font.as_ref();

        let mut key_progress: Vec<f32> = Vec::with_capacity(self.elements.len());

        for (i, element) in self.elements.iter().enumerate() {
            let active = self.is_active(element);

            self.key_transitions[i].set_active(active);
            key_progress.push(self.key_transitions[i].update(self.anim_duration_secs));
        }

        let mut key_analog: Vec<Option<AnalogVisual>> = Vec::with_capacity(self.elements.len());

        for (i, element) in self.elements.iter().enumerate() {
            let keys: &[String] = if element.def.keys.is_empty() {
                std::slice::from_ref(&element.def.type_)
            } else {
                &element.def.keys
            };
            
            //anal keys only when needed, gamepad always for now
            let is_analog = |key: &String| (self.analog_mode && key.starts_with("key_")) || is_gamepad_trigger(key);
            
            if !keys.iter().any(is_analog) {
                key_analog.push(None);
                continue;
            }

            let explicit = keys
                .iter()
                .filter(|key| is_analog(key))
                .map(|key| self.analog_target.get(key.as_str()).copied().unwrap_or(0.0))
                .fold(0.0f32, f32::max);

            let target = if explicit > 0.0 {
                explicit
            } else if self.is_active(element) {
                1.0
            } else {
                0.0
            };

            let raw = self.analog_smoothers[i].update(target, self.analog_smoothing);

            key_analog.push(Some(AnalogVisual {
                depth: raw,
                effective_depth: analog::effective_depth(raw),
                display_mode: self.analog_display_mode,
                legend_mode: self.analog_legend_mode,
            }));
        }

        self.scroll.prune_expired();

        let mouse_middle_held = self.active.contains("mouse_middle");
        let mut scroll_key_held = vec![false; self.scroll_displays.len()];

        for (i, element) in self.elements.iter().enumerate() {
            if let ElementKind::Scroll(idx) = self.element_order[i] {
                scroll_key_held[idx] = element.def.keys.iter().skip(1).any(|key| self.active.contains(key));
            }
        }

        let mut scroll_progress: Vec<f32> = Vec::with_capacity(self.scroll_displays.len());

        for (i, (def, _)) in self.scroll_displays.iter().enumerate() {
            let active = self.scroll.is_active(def, mouse_middle_held) || scroll_key_held[i];

            self.scroll_transitions[i].set_active(active);
            scroll_progress.push(self.scroll_transitions[i].update(self.anim_duration_secs));
        }

        let mut keys_time = Duration::ZERO;
        let mut pad_time = Duration::ZERO;
        let mut history_time = Duration::ZERO;
        let mut scroll_time = Duration::ZERO;
        let mut glow_time = Duration::ZERO;

        for (i, element) in self.elements.iter().enumerate() {
            match self.element_order[i] {
                ElementKind::Skip => {}
                
                ElementKind::Joystick(idx) => {
                    let started = Instant::now();
                    let rect = fit_rect(&element.rect, scale, offset_x, offset_y);
                    let (x, y) = self.joysticks[idx].shown;

                    joystick::draw_joystick(pixmap, &rect, &styles[i], x, y);
                    keys_time += started.elapsed();
                }
                
                ElementKind::Key => {
                    let started = Instant::now();
                    let progress = key_progress[i];
                    let glowing = progress > 0.0 && styles[i].glow_radius > 0.0;

                    if !glowing || self.has_overlap[i] {
                        let label = element.def.label.as_deref().unwrap_or_default();
                        let rect = fit_rect(&element.rect, scale, offset_x, offset_y);

                        if glowing {
                            draw_key_glow(
                                pixmap,
                                &rect,
                                &styles[i],
                                progress,
                                key_analog[i],
                                &mut self.glow_cache,
                                &mut glow_time,
                            );
                        }

                        draw_key_face(
                            pixmap,
                            &rect,
                            &styles[i],
                            progress,
                            label,
                            font,
                            key_analog[i],
                            scale,
                            &self.label_images,
                        );
                    }

                    keys_time += started.elapsed();
                }

                ElementKind::MousePad => {
                    let started = Instant::now();

                    if let Some((pad, rect)) = self.mouse_pad.as_mut() {
                        let screen_rect = fit_rect(rect, scale, offset_x, offset_y);

                        let params = mouse_pad::MousePadDrawParams {
                            trail_px: MOUSEPAD_TRAIL_PX,
                            active_color: self.active_color,
                            font_color: self.font_color,
                            max_age_ms: self.mouse_trail_fadeout_ms,
                            background: styles[i].background,
                            outline: styles[i].outline,
                            border_radius: styles[i].border_radius,
                            border_width: styles[i].outline_width_unpressed,
                            font: font.copied(),
                        };

                        pad.draw(pixmap, &screen_rect, scale, &params);
                    }

                    pad_time += started.elapsed();
                }

                ElementKind::History(idx) => {
                    let started = Instant::now();
                    let (history, rect) = &mut self.histories[idx];
                    let screen_rect = fit_rect(rect, scale, offset_x, offset_y);

                    let params = history::HistoryDrawParams {
                        outline_color: styles[i].outline,
                        active_color: styles[i].active_background,
                        highlight_color: styles[i].font_color,
                        perfect_color: styles[i].glow,
                        background: styles[i].background,
                        border_radius: styles[i].border_radius,
                        border_width: styles[i].outline_width_unpressed,
                    };

                    history.draw(pixmap, &screen_rect, scale, &params);
                    history_time += started.elapsed();
                }

                ElementKind::Scroll(idx) => {
                    let started = Instant::now();
                    let progress = scroll_progress[idx];
                    let glowing = progress > 0.0 && styles[i].glow_radius > 0.0;

                    if !glowing || self.has_overlap[i] {
                        let (def, rect) = &self.scroll_displays[idx];
                        let screen_rect = fit_rect(rect, scale, offset_x, offset_y);

                        if glowing {
                            draw_key_glow(
                                pixmap,
                                &screen_rect,
                                &styles[i],
                                progress,
                                None,
                                &mut self.glow_cache,
                                &mut glow_time,
                            );
                        }

                        scroller::draw_scroll_display(
                            pixmap,
                            &screen_rect,
                            &styles[i],
                            def,
                            &self.scroll,
                            progress,
                            self.hide_scroll_count,
                            scale,
                            font,
                            &self.label_images,
                        );
                    }

                    scroll_time += started.elapsed();
                }
            }
        }

        mark("ELEMENTS", None);
        mark("KEYS", Some(keys_time));
        mark("PAD", Some(pad_time));
        mark("HIST", Some(history_time));
        mark("SCROLL", Some(scroll_time));

        for (i, element) in self.elements.iter().enumerate() {
            if self.has_overlap[i] {
                continue;
            }

            match self.element_order[i] {
                ElementKind::Key => {
                    let progress = key_progress[i];

                    if progress > 0.0 && styles[i].glow_radius > 0.0 {
                        let label = element.def.label.as_deref().unwrap_or_default();
                        let rect = fit_rect(&element.rect, scale, offset_x, offset_y);

                        draw_key_glow(
                            pixmap,
                            &rect,
                            &styles[i],
                            progress,
                            key_analog[i],
                            &mut self.glow_cache,
                            &mut glow_time,
                        );

                        draw_key_face(
                            pixmap,
                            &rect,
                            &styles[i],
                            progress,
                            label,
                            font,
                            key_analog[i],
                            scale,
                            &self.label_images,
                        );
                    }
                }

                ElementKind::Scroll(idx) => {
                    let progress = scroll_progress[idx];

                    if progress > 0.0 && styles[i].glow_radius > 0.0 {
                        let (def, rect) = &self.scroll_displays[idx];
                        let screen_rect = fit_rect(rect, scale, offset_x, offset_y);

                        draw_key_glow(
                            pixmap,
                            &screen_rect,
                            &styles[i],
                            progress,
                            None,
                            &mut self.glow_cache,
                            &mut glow_time,
                        );

                        scroller::draw_scroll_display(
                            pixmap,
                            &screen_rect,
                            &styles[i],
                            def,
                            &self.scroll,
                            progress,
                            self.hide_scroll_count,
                            scale,
                            font,
                            &self.label_images,
                        );
                    }
                }

                ElementKind::MousePad | ElementKind::History(_) | ElementKind::Joystick(_) | ElementKind::Skip => {}
            }
        }

        mark("GLOWPASS", None);
        mark("GLOW", Some(glow_time));
    }

    fn poll_font(&mut self) {
        let Some(rx) = &self.font_rx else {
            return;
        };

        match rx.try_recv() {
            Ok(loaded) => {
                self.custom_font_real_bold = loaded.as_ref().is_some_and(|loaded| loaded.real_bold);
                self.custom_font = loaded.map(|loaded| loaded.font);
                self.font_rx = None;
            }

            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.font_rx = None,
        }
    }

    fn is_active(&self, element: &PositionedElement) -> bool {
        if element.def.keys.is_empty() {
            self.active.contains(&element.def.type_)
        } else {
            element.def.keys.iter().any(|key| self.active.contains(key))
        }
    }

    fn fit_transform(&self, canvas_width: f32, canvas_height: f32) -> (f32, f32, f32) {
        let Some(bounds) = self.content_bounds else {
            return (1.0, 0.0, 0.0);
        };

        let total_width = bounds.width().max(1.0);
        let total_height = bounds.height().max(1.0);
        let scale = (canvas_width / total_width).min(canvas_height / total_height) * FIT_MAX_FILL;
        let center_x = bounds.x() + total_width / 2.0;
        let center_y = bounds.y() + total_height / 2.0;
        let offset_x = canvas_width / 2.0 - center_x * scale;
        let offset_y = canvas_height / 2.0 - center_y * scale;

        (scale, offset_x, offset_y)
    }
}

fn compute_overlaps(elements: &[PositionedElement]) -> Vec<bool> {
    let mut overlaps = vec![false; elements.len()];

    for i in 0..elements.len() {
        for j in (i + 1)..elements.len() {
            if rects_intersect(&elements[i].rect, &elements[j].rect) {
                overlaps[i] = true;
                overlaps[j] = true;
            }
        }
    }

    overlaps
}

fn rects_intersect(first: &Rect, second: &Rect) -> bool {
    first.left() < second.right() && second.left() < first.right() && first.top() < second.bottom() && second.top() < first.bottom()
}

fn layout_elements(defs: &[LayoutElementDef]) -> Vec<PositionedElement> {
    defs.iter()
        .map(|def| {
            let x = def.x as f32;
            let y = def.y as f32;
            let width = (def.width as f32 * UNIT).max(1.0);
            let height = (def.height as f32 * UNIT).max(1.0);

            let rect =
                Rect::from_xywh(x, y, width, height).unwrap_or(Rect::from_xywh(0.0, 0.0, 1.0, 1.0).unwrap());

            PositionedElement {
                def: def.clone(),
                rect,
            }
        })
        .collect()
}

fn union_bounds(elements: &[PositionedElement]) -> Option<Rect> {
    let mut rest = elements.iter();
    let first = rest.next()?.rect;

    let (mut left, mut top, mut right, mut bottom) =
        (first.left(), first.top(), first.right(), first.bottom());

    for element in rest {
        left = left.min(element.rect.left());
        top = top.min(element.rect.top());
        right = right.max(element.rect.right());
        bottom = bottom.max(element.rect.bottom());
    }

    Rect::from_ltrb(left, top, right, bottom)
}

fn fit_rect(rect: &Rect, scale: f32, offset_x: f32, offset_y: f32) -> Rect {
    Rect::from_xywh(
        rect.x() * scale + offset_x,
        rect.y() * scale + offset_y,
        rect.width() * scale,
        rect.height() * scale,
    )
    .unwrap_or(*rect)
}
