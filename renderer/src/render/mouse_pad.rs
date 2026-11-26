use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform,
};

use super::gif_texture::GifTexture;
use super::key_element::{clip_to_rounded_rect, draw_box};
use super::text::{draw_text_right_aligned_bottom, TextFont};
use super::texture;

const HARD_CAP: usize = 5000;
const STEPS: u32 = 6;
const TAPER_PTS: usize = 12;
const CHECKER_SIZE: f32 = 12.0; //overlayVisualiser.js:1153
const TINT_ALPHA: f32 = 0.13;

#[derive(Clone, Copy, PartialEq)]
pub enum PadMode {
    Wrap,
    Pan,
}

pub struct MousePadDrawParams<'a> {
    pub trail_px: f32,
    pub active_color: Color,
    pub font_color: Color,
    pub max_age_ms: f32,
    pub background: Color,
    pub outline: Color,
    pub border_radius: f32,
    pub border_width: f32,
    pub font: Option<TextFont<'a>>,
}

pub struct MousePadConfig {
    pub mode: PadMode,
    pub m1_highlight: bool,
    pub show_distance: bool,
    pub dpi: f32,
    pub reset_distance_after_fade: bool,
    pub texture_url: String,
    pub texture_zoom: f32,
    pub texture_opacity: f32,
}

struct TrailPoint {
    x: f32,
    y: f32,
    delta_x: f32,
    delta_y: f32,
    time: Instant,
    m1: bool,
    distance: f32,
}

struct ContentCache {
    pixmap: Pixmap,
    rendered_at: Instant,
    had_trail: bool,
}

pub struct MousePadState {
    mode: PadMode,
    cursor_x: f32,
    cursor_y: f32,
    pending_recenter: bool,
    trail: VecDeque<Option<TrailPoint>>,
    local_width: f32,
    local_height: f32,
    pan_x: f32,
    pan_y: f32,
    total_distance_px: f32,
    was_live_trail: bool,
    texture: Option<Pixmap>,
    video_size: Option<(f32, f32)>,
    texture_rx: Option<Receiver<Option<Pixmap>>>,
    gif: Option<GifTexture>,
    video_url: Option<String>,
    active_color: Color,
    texture_zoom: f32,
    texture_opacity: f32,
    m1_highlight: bool,
    show_distance: bool,
    dpi: f32,
    reset_distance_after_fade: bool,
    bg_interval: Duration,
    trail_interval: Duration,
    last_bg_update: Option<Instant>,
    content_cache: Option<ContentCache>,
    content_dirty: bool,
}

impl MousePadState {
    pub fn new(local_width: f32, local_height: f32, config: &MousePadConfig, active_color: Color) -> Self {
        let url = config.texture_url.trim();
        let video_url = texture::is_video(url).then(|| url.to_string());

        let (texture_rx, gif) = if url.is_empty() || video_url.is_some() {
            (None, None)
        } else if texture::is_gif(url) {
            (None, Some(GifTexture::spawn(url.to_string(), active_color)))
        } else {
            let url = url.to_string();
            let (tx, rx) = std::sync::mpsc::channel();

            let spawned = std::thread::Builder::new()
                .name("MousePadTexture".into())
                .spawn(move || {
                    let _ = tx.send(texture::load(&url, active_color));
                })
                .is_ok();

            (spawned.then_some(rx), None)
        };

        MousePadState {
            mode: config.mode,
            cursor_x: local_width / 2.0,
            cursor_y: local_height / 2.0,
            pending_recenter: false,
            trail: VecDeque::new(),
            local_width,
            local_height,
            pan_x: 0.0,
            pan_y: 0.0,
            total_distance_px: 0.0,
            was_live_trail: false,
            texture: None,
            video_size: None,
            texture_rx,
            gif,
            video_url,
            active_color,
            texture_zoom: config.texture_zoom.max(0.01),
            texture_opacity: config.texture_opacity,
            m1_highlight: config.m1_highlight,
            show_distance: config.show_distance,
            dpi: config.dpi.max(1.0),
            reset_distance_after_fade: config.reset_distance_after_fade,
            bg_interval: Duration::ZERO,
            trail_interval: Duration::ZERO,
            last_bg_update: None,
            content_cache: None,
            content_dirty: true,
        }
    }

    pub fn set_frame_intervals(&mut self, background: Duration, trail: Duration) {
        self.bg_interval = background;
        self.trail_interval = trail;
    }

    pub fn handle_move(
        &mut self,
        delta_x: f32,
        delta_y: f32,
        sensitivity: f32,
        max_trail_length: f32,
        m1_active: bool,
    ) {
        let (width, height) = (self.local_width, self.local_height);

        if width <= 0.0 || height <= 0.0 {
            return;
        }

        if self.pending_recenter {
            self.cursor_x = width / 2.0;
            self.cursor_y = height / 2.0;
            self.pending_recenter = false;
            return;
        }

        let scale = ((width * height) / (300.0 * 200.0)).sqrt();
        let base_sensitivity = 0.05 * sensitivity;
        let m1 = self.m1_highlight && m1_active;
        let now = Instant::now();

        self.total_distance_px += (delta_x * delta_x + delta_y * delta_y).sqrt();//overlayVisualiser.js:1013 & 1030

        match self.mode {
            PadMode::Pan => {
                let move_x = delta_x * base_sensitivity * scale;
                let move_y = delta_y * base_sensitivity * scale;

                self.pan_x -= move_x;
                self.pan_y -= move_y;

                let segment_length = (move_x * move_x + move_y * move_y).sqrt();

                let prev_distance = self
                    .trail
                    .back()
                    .and_then(|point| point.as_ref())
                    .map(|point| point.distance)
                    .unwrap_or(0.0);

                self.trail.push_back(Some(TrailPoint {
                    x: 0.0,
                    y: 0.0,
                    delta_x: move_x,
                    delta_y: move_y,
                    time: now,
                    m1,
                    distance: prev_distance + segment_length,
                }));
            }

            PadMode::Wrap => {
                let prev_x = self.cursor_x;
                let prev_y = self.cursor_y;

                self.cursor_x = (self.cursor_x + delta_x * base_sensitivity * scale).rem_euclid(width);
                self.cursor_y = (self.cursor_y + delta_y * base_sensitivity * scale).rem_euclid(height);

                let wrapped = (self.cursor_x - prev_x).abs() > width / 2.0
                    || (self.cursor_y - prev_y).abs() > height / 2.0;

                if wrapped {
                    self.trail.push_back(None);
                }

                let segment_length = if wrapped {
                    0.0
                } else {
                    ((self.cursor_x - prev_x).powi(2) + (self.cursor_y - prev_y).powi(2)).sqrt()
                };

                let prev_distance = self
                    .trail
                    .iter()
                    .rev()
                    .find_map(|point| point.as_ref())
                    .map(|point| point.distance)
                    .unwrap_or(0.0);

                self.trail.push_back(Some(TrailPoint {
                    x: self.cursor_x,
                    y: self.cursor_y,
                    delta_x: 0.0,
                    delta_y: 0.0,
                    time: now,
                    m1,
                    distance: prev_distance + segment_length,
                }));
            }
        }

        let tip_distance = self
            .trail
            .back()
            .and_then(|point| point.as_ref())
            .map(|point| point.distance)
            .unwrap_or(0.0);

        while self.trail.len() > 1 {
            let first_distance = match self.trail.front() {
                Some(Some(point)) => point.distance,

                _ => self
                    .trail
                    .get(1)
                    .and_then(|point| point.as_ref())
                    .map(|point| point.distance)
                    .unwrap_or(tip_distance),
            };

            if tip_distance - first_distance > max_trail_length {
                self.trail.pop_front();
            } else {
                break;
            }
        }

        if self.trail.len() > HARD_CAP {
            self.trail.pop_front();
        }
    }

    // !!! bimportant overlayVisualiser.js:1169-1178
    fn prune_by_age(&mut self, max_age_ms: f32) {
        if max_age_ms <= 0.0 {
            return;
        }

        while let Some(front) = self.trail.front() {
            match front {
                None => {
                    self.trail.pop_front();
                }

                Some(point) => {
                    if point.time.elapsed().as_secs_f32() * 1000.0 >= max_age_ms {
                        self.trail.pop_front();
                    } else {
                        break;
                    }
                }
            }
        }
    }

    // !!! bimportant overlayVisualiser.js:1323-1324
    fn trail_is_live(&self, max_age_ms: f32) -> bool {
        if self.trail.is_empty() {
            return false;
        }

        let visually_live = max_age_ms <= 0.0
            || self
                .trail
                .back()
                .and_then(|point| point.as_ref())
                .is_some_and(|point| point.time.elapsed().as_secs_f32() * 1000.0 < max_age_ms);

        visually_live || self.show_distance
    }

    //like is_live but false when the cached content is still fresh under the fps caps
    pub fn needs_redraw(&self, max_age_ms: f32) -> bool {
        if self.content_dirty || self.texture_rx.is_some() {
            return true;
        }
        
        let gif_due = self.gif.as_ref().is_some_and(|gif| gif.is_live())
            && self.last_bg_update.is_none_or(|time| time.elapsed() >= self.bg_interval);
        
        let had_trail = self.content_cache.as_ref().is_some_and(|cache| cache.had_trail);

        let trail_due = (self.trail_is_live(max_age_ms) || had_trail)
            && self.content_cache.as_ref().is_none_or(|cache| cache.rendered_at.elapsed() >= self.trail_interval);
        
        gif_due || trail_due
    }

    pub fn video_url(&self) -> Option<&str> {
        self.video_url.as_deref()
    }

    pub fn set_video_frame(&mut self, url: &str, frame: &image::RgbaImage, native_size: (u32, u32)) {
        if self.video_url.as_deref() != Some(url) {
            return;
        }

        self.texture = texture::rgba_to_tinted_pixmap(frame, self.active_color);

        self.video_size = Some((native_size.0 as f32, native_size.1 as f32));
        self.content_dirty = true;
    }

    fn poll_texture(&mut self) {
        if let Some(gif) = &self.gif {
            if self.last_bg_update.is_none_or(|time| time.elapsed() >= self.bg_interval) {
                self.texture = gif.latest_frame();
                self.last_bg_update = Some(Instant::now());
                self.content_dirty = true;
            }

            return;
        }

        let Some(rx) = &self.texture_rx else {
            return;
        };

        match rx.try_recv() {
            Ok(texture) => {
                self.texture = texture;
                self.texture_rx = None;
                self.content_dirty = true;
            }

            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.texture_rx = None,
        }
    }

    pub fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        screen_rect: &Rect,
        scale: f32,
        params: &MousePadDrawParams,
    ) {
        self.poll_texture();

        let content_rect = draw_box(
            pixmap,
            screen_rect,
            params.border_radius,
            params.border_width,
            params.background,
            params.outline,
        );

        let max_age_ms = params.max_age_ms;

        self.prune_by_age(max_age_ms);

        if !self.trail.is_empty() && self.trail.iter().all(|point| point.is_none()) {
            self.trail.clear();
        }

        let trail_empty = self.trail.is_empty();

        let last_point_age_ms = self
            .trail
            .iter()
            .rev()
            .find_map(|point| point.as_ref())
            .map(|point| point.time.elapsed().as_secs_f32() * 1000.0);

        let no_fadeout = max_age_ms <= 0.0;

        let idle_fade = if no_fadeout {
            if last_point_age_ms.is_some() {
                1.0
            } else {
                0.0
            }
        } else {
            last_point_age_ms
                .map(|age| (1.0 - age / max_age_ms).max(0.0))
                .unwrap_or(0.0)
        };

        let trail_visually_live = !trail_empty && (no_fadeout || idle_fade > 0.0);

        if self.reset_distance_after_fade && !trail_visually_live {
            self.total_distance_px = 0.0;
        }

        if self.was_live_trail && !trail_visually_live {
            self.trail.clear();

            if self.mode != PadMode::Pan {
                self.pending_recenter = true;
            }
        }

        self.was_live_trail = trail_visually_live;

        let buffer_width = content_rect.width().round().max(1.0) as u32;
        let buffer_height = content_rect.height().round().max(1.0) as u32;
        let trail_live = self.trail_is_live(max_age_ms);
        
        let reuse = !self.content_dirty
            && self.content_cache.as_ref().is_some_and(|cache| {
                cache.pixmap.width() == buffer_width
                    && cache.pixmap.height() == buffer_height
                    && (cache.rendered_at.elapsed() < self.trail_interval || !(trail_live || cache.had_trail))
            });
        
        if !reuse {
            let Some(content) = self.render_content(buffer_width, buffer_height, scale, params, idle_fade) else {
                return;
            };
            
            self.content_cache = Some(ContentCache {
                pixmap: content,
                rendered_at: Instant::now(),
                had_trail: trail_live,
            });
            
            self.content_dirty = false;
        }
        
        let Some(cache) = &self.content_cache else {
            return;
        };
        
        pixmap.draw_pixmap(
            content_rect.x().round() as i32,
            content_rect.y().round() as i32,
            cache.pixmap.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    fn render_content(
        &self,
        buffer_width: u32,
        buffer_height: u32,
        scale: f32,
        params: &MousePadDrawParams,
        idle_fade: f32,
    ) -> Option<Pixmap> {
        let (active_color, font_color) = (params.active_color, params.font_color);
        let mut content = Pixmap::new(buffer_width, buffer_height)?;

        let content_radius = (params.border_radius - params.border_width).max(0.0);

        self.draw_background(
            &mut content,
            buffer_width as f32,
            buffer_height as f32,
            scale,
            active_color,
        );

        let to_local = |point: &TrailPoint, cursor_x: f32, cursor_y: f32| match self.mode {
            PadMode::Wrap => (point.x * scale, point.y * scale),
            PadMode::Pan => (cursor_x * scale, cursor_y * scale),
        };

        let trail_width = params.trail_px * scale;

        match self.mode {
            PadMode::Pan => {
                let total_len = self.trail.len();

                if total_len == 1 {
                    if let Some(Some(point)) = self.trail.back() {
                        let tip = to_local(point, self.local_width / 2.0, self.local_height / 2.0);

                        draw_tip(
                            &mut content,
                            tip,
                            idle_fade,
                            point.m1,
                            active_color,
                            font_color,
                            trail_width,
                        );
                    }
                } else if total_len > 1 {
                    let mut points: Vec<((f32, f32), bool)> = vec![((0.0, 0.0), false); total_len];
                    let (mut cursor_x, mut cursor_y) = (self.local_width / 2.0, self.local_height / 2.0);

                    let items: Vec<&TrailPoint> =
                        self.trail.iter().filter_map(|point| point.as_ref()).collect();

                    if let Some(last) = items.last() {
                        points[total_len - 1] = (to_local(last, cursor_x, cursor_y), last.m1);
                    }

                    for i in (0..total_len - 1).rev() {
                        let next = items[i + 1];

                        cursor_x -= next.delta_x;
                        cursor_y -= next.delta_y;
                        points[i] = ((cursor_x * scale, cursor_y * scale), items[i].m1);
                    }

                    draw_smoothed_run(
                        &mut content,
                        &points,
                        idle_fade,
                        active_color,
                        font_color,
                        trail_width,
                        true,
                    );
                }
            }

            PadMode::Wrap => {
                let mut run: Vec<((f32, f32), bool)> = Vec::new();

                for point in &self.trail {
                    match point {
                        None => {
                            //overlayVisualiser.js:1337
                            if run.len() > 1 {
                                draw_smoothed_run(
                                    &mut content,
                                    &run,
                                    idle_fade,
                                    active_color,
                                    font_color,
                                    trail_width,
                                    false,
                                );
                            }

                            run.clear();
                        }

                        Some(point) => run.push((to_local(point, 0.0, 0.0), point.m1)),
                    }
                }

                if run.len() == 1 {
                    draw_tip(
                        &mut content,
                        run[0].0,
                        idle_fade,
                        run[0].1,
                        active_color,
                        font_color,
                        trail_width,
                    );
                } else if run.len() > 1 {
                    draw_smoothed_run(
                        &mut content,
                        &run,
                        idle_fade,
                        active_color,
                        font_color,
                        trail_width,
                        true,
                    );
                }
            }
        }

        if self.show_distance {
            self.draw_distance(
                &mut content,
                buffer_width as f32,
                buffer_height as f32,
                active_color,
                params.font,
            );
        }

        clip_to_rounded_rect(&mut content, content_radius);

        Some(content)
    }

    fn draw_background(
        &self,
        content: &mut Pixmap,
        width: f32,
        height: f32,
        scale: f32,
        active_color: Color,
    ) {
        let pan = if self.mode == PadMode::Pan {
            Some((self.pan_x, self.pan_y))
        } else {
            None
        };

        if let Some(texture) = &self.texture {
            let size = self
                .video_size
                .unwrap_or((texture.width() as f32, texture.height() as f32));

            draw_tiled_texture(
                content,
                (width, height),
                texture,
                size,
                self.texture_zoom,
                self.texture_opacity,
                scale,
                pan,
            );
        } else if self.mode == PadMode::Pan {
            draw_checkerboard(content, width, height, scale, self.pan_x, self.pan_y, active_color);
        }
    }

    fn draw_distance(
        &self,
        content: &mut Pixmap,
        width: f32,
        height: f32,
        active_color: Color,
        font: Option<TextFont>,
    ) {
        let Some(font) = font else {
            return;
        };

        let inches_total = self.total_distance_px / self.dpi;
        let cm_total = inches_total * 2.54;

        let distance_text = if cm_total >= 100_000.0 {
            format!("{:.2} km", cm_total / 100_000.0)
        } else if cm_total >= 100.0 {
            format!("{:.2} m", cm_total / 100.0)
        } else {
            format!("{cm_total:.1} cm")
        };

        let font_size = (width.min(height) * 0.085).round().max(9.0);
        let pad = (font_size * 0.5).round();
        let right_x = width - pad;
        let bottom_y = height - pad * 0.55;
        let color = with_alpha(active_color, 0.92);

        draw_text_right_aligned_bottom(
            content, &distance_text, right_x, bottom_y, font_size, color, &font, None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tiled_texture(
    content: &mut Pixmap,
    (width, height): (f32, f32),
    texture: &Pixmap,
    (texture_width, texture_height): (f32, f32),
    zoom: f32,
    opacity: f32,
    scale: f32,
    pan: Option<(f32, f32)>,
) {
    let tile_width = (texture_width * zoom * scale).max(1.0);
    let tile_height = (texture_height * zoom * scale).max(1.0);
    let (pan_x, pan_y) = pan.unwrap_or((0.0, 0.0));

    let center_offset_x = width / 2.0 - tile_width / 2.0;
    let center_offset_y = height / 2.0 - tile_height / 2.0;
    let wrap_x = (center_offset_x + pan_x * scale).rem_euclid(tile_width);
    let wrap_y = (center_offset_y + pan_y * scale).rem_euclid(tile_height);

    let paint = PixmapPaint {
        opacity: opacity.clamp(0.0, 1.0),
        quality: FilterQuality::Bilinear,
        ..Default::default()
    };

    let scale_x = tile_width / texture.width() as f32;
    let scale_y = tile_height / texture.height() as f32;

    let mut y = wrap_y - tile_height;

    while y < height {
        let mut x = wrap_x - tile_width;

        while x < width {
            let transform = Transform::from_scale(scale_x, scale_y).post_translate(x, y);

            content.draw_pixmap(0, 0, texture.as_ref(), &paint, transform, None);
            x += tile_width;
        }

        y += tile_height;
    }
}

fn draw_checkerboard(
    content: &mut Pixmap,
    width: f32,
    height: f32,
    scale: f32,
    pan_x: f32,
    pan_y: f32,
    active_color: Color,
) {
    let cell_size = CHECKER_SIZE * scale;
    let period = cell_size * 2.0;
    let offset_x = (pan_x * scale).rem_euclid(period);
    let offset_y = (pan_y * scale).rem_euclid(period);

    let color = with_alpha(active_color, TINT_ALPHA);
    let rows = (height / cell_size).ceil() as i32 + 2;
    let cols = (width / cell_size).ceil() as i32 + 2;

    for row in -1..rows {
        for col in -1..cols {
            if (row + col) % 2 == 0 {
                continue;
            }

            let x = (col as f32 * cell_size + offset_x - cell_size).floor();
            let y = (row as f32 * cell_size + offset_y - cell_size).floor();

            if let Some(rect) = Rect::from_xywh(x, y, cell_size, cell_size) {
                fill_rect(content, &rect, color);
            }
        }
    }
}

fn catmull_rom(
    before: (f32, f32),
    start: (f32, f32),
    end: (f32, f32),
    after: (f32, f32),
    progress: f32,
) -> (f32, f32) {
    let progress_squared = progress * progress;
    let progress_cubed = progress_squared * progress;

    let x = 0.5
        * ((2.0 * start.0)
            + (-before.0 + end.0) * progress
            + (2.0 * before.0 - 5.0 * start.0 + 4.0 * end.0 - after.0) * progress_squared
            + (-before.0 + 3.0 * start.0 - 3.0 * end.0 + after.0) * progress_cubed);

    let y = 0.5
        * ((2.0 * start.1)
            + (-before.1 + end.1) * progress
            + (2.0 * before.1 - 5.0 * start.1 + 4.0 * end.1 - after.1) * progress_squared
            + (-before.1 + 3.0 * start.1 - 3.0 * end.1 + after.1) * progress_cubed);

    (x, y)
}

fn pad_color(m1: bool, fade: f32, active_color: Color, font_color: Color) -> Color {
    if m1 {
        with_alpha(font_color, (fade * 1.2).min(1.0))
    } else {
        with_alpha(active_color, fade)
    }
}

// !!! bimportant overlayVisualiser.js:1201-1259 & 1252 & 1337 drawTipDot
fn draw_smoothed_run(
    pixmap: &mut Pixmap,
    points: &[((f32, f32), bool)],
    fade: f32,
    active_color: Color,
    font_color: Color,
    base_width: f32,
    draw_tip_dot: bool,
) {
    if points.len() < 2 {
        return;
    }

    let taper_end = (points.len() - 1).min(TAPER_PTS);
    let point_at = |i: i64| -> (f32, f32) { points[i.clamp(0, points.len() as i64 - 1) as usize].0 };

    let mut samples: Vec<((f32, f32), f32, bool)> =
        Vec::with_capacity((points.len() - 1) * STEPS as usize + 1);

    for i in 0..points.len() - 1 {
        let is_m1 = points[i].1 || points[i + 1].1;

        let (before, start, end, after) = (
            point_at(i as i64 - 1),
            point_at(i as i64),
            point_at(i as i64 + 1),
            point_at(i as i64 + 2),
        );

        let start_step = if i == 0 { 0 } else { 1 };

        for step in start_step..=STEPS {
            let frac = step as f32 / STEPS as f32;
            let point = catmull_rom(before, start, end, after, frac);
            let taper_pos = i as f32 + frac;
            let width = sample_width(taper_pos, taper_end as f32, is_m1, base_width);

            samples.push((point, width / 2.0, is_m1));
        }
    }

    let mut run_start = 0;

    for i in 1..samples.len() {
        if samples[i].2 != samples[run_start].2 {
            fill_run(
                pixmap,
                &samples[run_start..=i],
                fade,
                active_color,
                font_color,
            );

            run_start = i;
        }
    }

    fill_run(
        pixmap,
        &samples[run_start..],
        fade,
        active_color,
        font_color,
    );

    if draw_tip_dot {
        let (tip, tip_m1) = points[points.len() - 1];

        draw_tip(
            pixmap,
            tip,
            fade,
            tip_m1,
            active_color,
            font_color,
            base_width,
        );
    }
}

fn sample_width(taper_pos: f32, taper_end: f32, is_m1: bool, base_width: f32) -> f32 {
    let m1_factor = if is_m1 { 1.5 } else { 1.0 };

    let taper_factor = if taper_end > 0.0 {
        (taper_pos / taper_end).min(1.0)
    } else {
        1.0
    };

    base_width * m1_factor * taper_factor
}

fn fill_run(
    pixmap: &mut Pixmap,
    samples: &[((f32, f32), f32, bool)],
    fade: f32,
    active_color: Color,
    font_color: Color,
) {
    if samples.len() < 2 {
        return;
    }

    let color = pad_color(samples[0].2, fade, active_color, font_color);
    let points: Vec<(f32, f32)> = samples.iter().map(|sample| sample.0).collect();
    let half_widths: Vec<f32> = samples.iter().map(|sample| sample.1).collect();

    fill_ribbon(pixmap, &points, &half_widths, color);
}

fn fill_ribbon(pixmap: &mut Pixmap, points: &[(f32, f32)], half_widths: &[f32], color: Color) {
    if points.len() < 2 {
        return;
    }

    let mut left = Vec::with_capacity(points.len());
    let mut right = Vec::with_capacity(points.len());

    for i in 0..points.len() {
        let (delta_x, delta_y) = if i == 0 {
            (points[1].0 - points[0].0, points[1].1 - points[0].1)
        } else if i == points.len() - 1 {
            (points[i].0 - points[i - 1].0, points[i].1 - points[i - 1].1)
        } else {
            (
                points[i + 1].0 - points[i - 1].0,
                points[i + 1].1 - points[i - 1].1,
            )
        };

        let len = (delta_x * delta_x + delta_y * delta_y).sqrt().max(1e-6);
        let (normal_x, normal_y) = (-delta_y / len, delta_x / len);
        let half_width = half_widths[i];

        left.push((points[i].0 + normal_x * half_width, points[i].1 + normal_y * half_width));
        right.push((points[i].0 - normal_x * half_width, points[i].1 - normal_y * half_width));
    }

    let mut builder = PathBuilder::new();

    builder.move_to(left[0].0, left[0].1);

    for point in &left[1..] {
        builder.line_to(point.0, point.1);
    }

    for point in right.iter().rev() {
        builder.line_to(point.0, point.1);
    }

    builder.close();

    let Some(path) = builder.finish() else {
        return;
    };

    let mut paint = Paint::default();

    paint.set_color(color);
    paint.anti_alias = true;

    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn draw_tip(
    pixmap: &mut Pixmap,
    tip: (f32, f32),
    fade: f32,
    m1: bool,
    active_color: Color,
    font_color: Color,
    base_width: f32,
) {
    let width = base_width * if m1 { 1.5 } else { 1.0 };
    let radius = width * 1.2;

    if radius <= 0.0 {
        return;
    }

    let Some(path) = PathBuilder::from_circle(tip.0, tip.1, radius) else {
        return;
    };

    let mut paint = Paint::default();

    paint.set_color(pad_color(m1, fade, active_color, font_color));
    paint.anti_alias = true;

    pixmap.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn fill_rect(pixmap: &mut Pixmap, rect: &Rect, color: Color) {
    let mut paint = Paint::default();

    paint.set_color(color);
    pixmap.fill_rect(*rect, &paint, Transform::identity(), None);
}

fn with_alpha(color: Color, alpha: f32) -> Color {
    let rgba = color.to_color_u8();

    Color::from_rgba8(
        rgba.red(),
        rgba.green(),
        rgba.blue(),
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    )
}
