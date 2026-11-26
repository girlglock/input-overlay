use std::time::{Duration, Instant};

use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};

use super::tiny_font;

const TEXT_SCALE: f32 = 2.0;
const LINE_GAP: f32 = 2.0;
const PADDING: f32 = 6.0;
const MARGIN: f32 = 8.0;

fn text_color() -> Color {
    Color::from_rgba8(90, 255, 130, 255)
}

fn bg_color() -> Color {
    Color::from_rgba8(0, 0, 0, 190)
}

pub struct Profiler {
    start: Instant,
    last: Instant,
    marks: Vec<(&'static str, Duration)>,
}

impl Profiler {
    pub fn start() -> Self {
        let now = Instant::now();

        Profiler {
            start: now,
            last: now,
            marks: Vec::new(),
        }
    }

    pub fn mark(&mut self, label: &'static str) {
        let now = Instant::now();

        self.marks.push((label, now.duration_since(self.last)));
        self.last = now;
    }

    pub fn record(&mut self, label: &'static str, duration: Duration) {
        self.marks.push((label, duration));
    }

    pub fn draw_overlay(&self, pixmap: &mut Pixmap) {
        let total = self.last.duration_since(self.start);

        let mut lines: Vec<String> = self
            .marks
            .iter()
            .map(|(label, duration)| format!("{label} {}", fmt_duration(*duration)))
            .collect();

        lines.push(format!("TOTAL {}", fmt_duration(total)));

        let line_height = (tiny_font::GLYPH_H as f32 + LINE_GAP) * TEXT_SCALE;

        let max_width = lines
            .iter()
            .map(|line| tiny_font::text_width(line, TEXT_SCALE))
            .fold(0.0f32, f32::max);

        let box_width = max_width + PADDING * 2.0;
        let box_height = line_height * lines.len() as f32 + PADDING * 2.0;
        let box_x = (pixmap.width() as f32 - box_width - MARGIN).max(0.0);
        let box_y = MARGIN;

        if let Some(background_rect) = Rect::from_xywh(box_x, box_y, box_width, box_height) {
            let mut paint = Paint::default();

            paint.set_color(bg_color());
            pixmap.fill_rect(background_rect, &paint, Transform::identity(), None);
        }

        for (i, line) in lines.iter().enumerate() {
            let text_y = box_y + PADDING + i as f32 * line_height;

            tiny_font::draw_text(pixmap, line, box_x + PADDING, text_y, TEXT_SCALE, text_color());
        }
    }
}

fn fmt_duration(duration: Duration) -> String {
    format!("{:.3}MS", duration.as_secs_f64() * 1000.0)
}
