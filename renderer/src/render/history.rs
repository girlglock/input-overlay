use std::collections::VecDeque;
use std::time::{Duration, Instant};

use tiny_skia::{Color, Pixmap, PixmapPaint, Rect, Transform};

use super::key_element::{clip_to_rounded_rect, draw_box};

//overlayVisualiser.js:1413-1471
struct LogEntry {
    key: String,
    start: Instant,
    end: Option<Instant>,
}

pub struct HistoryDrawParams {
    pub outline_color: Color,
    pub active_color: Color,
    pub highlight_color: Color,
    pub perfect_color: Color,
    pub background: Color,
    pub border_radius: f32,
    pub border_width: f32,
}

pub struct HistoryState {
    tracked_keys: Vec<String>,
    vertical: bool,
    scroll_speed: f32,
    highlight_overlap: bool,
    reverse_direction: bool,
    perfect_gap_ms: f32,
    log: VecDeque<LogEntry>,
    cache: Option<(Pixmap, Instant)>,
    interval: Duration,
    dirty: bool,
}

impl HistoryState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        tracked_keys: Vec<String>,
        vertical: bool,
        scroll_speed: f32,
        highlight_overlap: bool,
        reverse_direction: bool,
        perfect_gap_ms: f32,
    ) -> Self {
        HistoryState {
            tracked_keys,
            vertical,
            scroll_speed,
            highlight_overlap,
            reverse_direction,
            perfect_gap_ms,
            log: VecDeque::new(),
            cache: None,
            interval: Duration::ZERO,
            dirty: true,
        }
    }

    pub fn set_frame_interval(&mut self, interval: Duration) {
        self.interval = interval;
    }

    pub fn tracks(&self, key: &str) -> bool {
        self.tracked_keys.iter().any(|tracked| tracked == key)
    }

    //overlayVisualiser.js:125-142
    pub fn record_edge(&mut self, key: &str, is_press: bool) {
        self.dirty = true;
        
        if is_press {
            self.log.push_back(LogEntry {
                key: key.to_string(),
                start: Instant::now(),
                end: None,
            });
        } else {
            for entry in self.log.iter_mut().rev() {
                if entry.key == key && entry.end.is_none() {
                    entry.end = Some(Instant::now());
                    break;
                }
            }
        }
    }

    //min duration for a scroll or other 0tick inputs
    pub fn pulse(&mut self, key: &str, duration: Duration) {
        let now = Instant::now();

        self.dirty = true;
        
        if let Some(entry) = self.log.iter_mut().rev().find(|entry| entry.key == key) {
            if entry.end.is_some_and(|end| end >= now) {
                entry.end = Some(now + duration);
                return;
            }
        }
        
        self.log.push_back(LogEntry {
            key: key.to_string(),
            start: now,
            end: Some(now + duration),
        });
    }

    pub fn needs_redraw(&self) -> bool {
        self.dirty
            || (!self.log.is_empty()
                && self.cache.as_ref().is_none_or(|(_, rendered_at)| rendered_at.elapsed() >= self.interval))
    }

    pub fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        screen_rect: &Rect,
        scale: f32,
        params: &HistoryDrawParams,
    ) {
        let content_rect = draw_box(
            pixmap,
            screen_rect,
            params.border_radius,
            params.border_width,
            params.background,
            params.outline_color,
        );

        if self.tracked_keys.is_empty() {
            return;
        }

        let buffer_width = content_rect.width().round().max(1.0) as u32;
        let buffer_height = content_rect.height().round().max(1.0) as u32;
        
        let reuse = !self.dirty
            && self.cache.as_ref().is_some_and(|(cached, rendered_at)| {
                cached.width() == buffer_width
                    && cached.height() == buffer_height
                    && rendered_at.elapsed() < self.interval
            });
        
        if !reuse {
            let Some(content) = self.render_content(buffer_width, buffer_height, scale, params) else {
                return;
            };

            self.cache = Some((content, Instant::now()));
            self.dirty = false;
        }
        
        let Some((content, _)) = &self.cache else {
            return;
        };
        
        pixmap.draw_pixmap(
            content_rect.x().round() as i32,
            content_rect.y().round() as i32,
            content.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    fn render_content(
        &mut self,
        buffer_width: u32,
        buffer_height: u32,
        scale: f32,
        params: &HistoryDrawParams,
    ) -> Option<Pixmap> {
        let mut content = Pixmap::new(buffer_width, buffer_height)?;
        let (width, height) = (buffer_width as f32, buffer_height as f32);

        let now = Instant::now();
        let px_per_ms = self.scroll_speed * scale / 1000.0;
        let (scroll_axis_size, cross_axis_size) = if self.vertical { (height, width) } else { (width, height) };
        let lane_size = cross_axis_size / self.tracked_keys.len() as f32;
        let bar_thickness = (lane_size - 1.0).max(1.0);
        let lane_inset = (lane_size - bar_thickness) / 2.0;

        let ago_px = |time: Instant| time.elapsed().as_secs_f32() * 1000.0 * px_per_ms;

        let position_of = |time: Instant| {
            if self.reverse_direction {
                scroll_axis_size - ago_px(time)
            } else {
                ago_px(time)
            }
        };

        let bar_range = |start: Instant, end: Instant| {
            let start_pos = position_of(start);
            let end_pos = position_of(end);

            (start_pos.min(end_pos), (end_pos - start_pos).abs().max(1.0))
        };

        self.log
            .retain(|entry| ago_px(entry.end.unwrap_or(now)) <= scroll_axis_size);

        for i in 1..self.tracked_keys.len() {
            let lane_edge = i as f32 * lane_size;

            let rect = if self.vertical {
                Rect::from_xywh(lane_edge - 0.5, 0.0, 1.0, height)
            } else {
                Rect::from_xywh(0.0, lane_edge - 0.5, width, 1.0)
            };

            if let Some(rect) = rect {
                fill_rect(&mut content, &rect, with_alpha(params.outline_color, 0.5));
            }
        }

        let perfect_indices = if self.perfect_gap_ms > 0.0 {
            perfect_linked_indices(&self.log, Duration::from_secs_f32(self.perfect_gap_ms / 1000.0))
        } else {
            std::collections::HashSet::new()
        };

        let bar_color = with_alpha(params.active_color, 0.9);
        let perfect_color = with_alpha(params.perfect_color, 0.9);

        for (i, key_name) in self.tracked_keys.iter().enumerate() {
            let lane_start = i as f32 * lane_size + lane_inset;

            for (log_idx, entry) in self.log.iter().enumerate() {
                if &entry.key != key_name {
                    continue;
                }

                let (bar_start, bar_len) = bar_range(entry.start, entry.end.unwrap_or(now));

                let rect = if self.vertical {
                    Rect::from_xywh(lane_start, bar_start, bar_thickness, bar_len)
                } else {
                    Rect::from_xywh(bar_start, lane_start, bar_len, bar_thickness)
                };

                if let Some(rect) = rect {
                    let color = if perfect_indices.contains(&log_idx) {
                        perfect_color
                    } else {
                        bar_color
                    };

                    fill_rect(&mut content, &rect, color);
                }
            }
        }

        if self.highlight_overlap {
            let ranges = overlap_ranges(&self.log, now);

            if !ranges.is_empty() {
                for (i, key_name) in self.tracked_keys.iter().enumerate() {
                    let lane_start = i as f32 * lane_size + lane_inset;

                    for entry in self.log.iter().filter(|entry| &entry.key == key_name) {
                        let entry_end = entry.end.map_or(now, |end| end.min(now));

                        for &(range_start, range_end) in &ranges {
                            let (from, to) = (entry.start.max(range_start), entry_end.min(range_end));

                            if to <= from {
                                continue;
                            }

                            let (bar_start, bar_len) = bar_range(from, to);

                            let rect = if self.vertical {
                                Rect::from_xywh(lane_start, bar_start, bar_thickness, bar_len)
                            } else {
                                Rect::from_xywh(bar_start, lane_start, bar_len, bar_thickness)
                            };

                            if let Some(rect) = rect {
                                fill_rect(&mut content, &rect, params.highlight_color);
                            }
                        }
                    }
                }
            }
        }

        let content_radius = (params.border_radius - params.border_width).max(0.0);

        clip_to_rounded_rect(&mut content, content_radius);
        
        Some(content)
    }
}

//overlayVisualiser.js:1391-1411
fn overlap_ranges(log: &VecDeque<LogEntry>, now: Instant) -> Vec<(Instant, Instant)> {
    let mut events: Vec<(Instant, i32)> = Vec::new();

    for entry in log {
        let end = entry.end.map_or(now, |end| end.min(now)); //first running scroll pulse ends in the future

        if end <= entry.start {
            continue;
        }

        events.push((entry.start, 1));

        events.push((end, -1));
    }

    events.sort_by(|first, second| first.0.cmp(&second.0).then(first.1.cmp(&second.1)));

    let mut ranges = Vec::new();
    let mut active = 0;
    let mut overlap_start = None;

    for (time, delta) in events {
        let was_overlap = active >= 2;

        active += delta;

        let is_overlap = active >= 2;

        if !was_overlap && is_overlap {
            overlap_start = Some(time);
        } else if was_overlap && !is_overlap {
            if let Some(start) = overlap_start.take() {
                ranges.push((start, time));
            }
        }
    }

    ranges
}

fn perfect_linked_indices(log: &VecDeque<LogEntry>, margin: Duration) -> std::collections::HashSet<usize> {
    let mut indices = std::collections::HashSet::new();

    for (i, (a, b)) in log.iter().zip(log.iter().skip(1)).enumerate() {
        if a.key == b.key {
            continue;
        }
        
        let Some(a_end) = a.end else { continue };
        
        if b.start < a_end {
            continue; // overlapping, not a gap
        }
        
        if b.start.duration_since(a_end) <= margin {
            indices.insert(i);
            indices.insert(i + 1);
        }
    }

    indices
}

fn fill_rect(pixmap: &mut Pixmap, rect: &Rect, color: Color) {
    let mut paint = tiny_skia::Paint::default();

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
