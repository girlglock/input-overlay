use tiny_skia::{
    Color, FillRule, GradientStop, Paint, PathBuilder, Pixmap, Point, RadialGradient, Rect,
    SpreadMode, Stroke, Transform,
};

use super::key_element::{lerp, lerp_color, KeyStyle};
use crate::overlay_link::{LayoutElementDef, OverlaySettings};

pub struct JoystickElement {
    pub stick: usize,
    invert_x: bool,
    invert_y: bool,
    deadzone: f32,
    pub shown: (f32, f32),
}

impl JoystickElement {
    pub fn new(stick: usize, def: &LayoutElementDef, settings: &OverlaySettings) -> Self {
        let global_deadzone = Some((settings.gamepad_deadzone / 100.0) as f32)
            .filter(|deadzone| *deadzone > 0.0)
            .unwrap_or(0.03);

        JoystickElement {
            stick,
            invert_x: def.invert_x.unwrap_or(settings.gamepad_invert_x),
            invert_y: def.invert_y.unwrap_or(settings.gamepad_invert_y),
            deadzone: def.deadzone.map_or(global_deadzone, |percent| (percent / 100.0) as f32),
            shown: (0.0, 0.0),
        }
    }

    pub fn update(&mut self, raw: (f32, f32)) -> bool {
        let axis = |value: f32, invert: bool| {
            let value = if value.abs() < self.deadzone { 0.0 } else { value };

            if invert {
                -value
            } else {
                value
            }
        };

        let shown = (axis(raw.0, self.invert_x), axis(raw.1, self.invert_y));
        let moved = shown != self.shown;

        self.shown = shown;

        moved
    }
}

//overlayVisualiser.js _drawJoystick
pub fn draw_joystick(pixmap: &mut Pixmap, rect: &Rect, style: &KeyStyle, x: f32, y: f32) {
    let (width, height) = (rect.width(), rect.height());

    if width <= 0.0 || height <= 0.0 {
        return;
    }

    let pos_x = (x.clamp(-1.0, 1.0) + 1.0) / 2.0;
    let pos_y = (y.clamp(-1.0, 1.0) + 1.0) / 2.0;
    let deflection = (((pos_x - 0.5).powi(2) + (pos_y - 0.5).powi(2)).sqrt() * 8.0).min(1.0);

    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };

    if let Some(background) = PathBuilder::from_oval(*rect) {
        paint.set_color(style.background);
        pixmap.fill_path(&background, &paint, FillRule::Winding, Transform::identity(), None);
    }

    let ring_width = lerp(
        style.outline_width_unpressed,
        style.outline_width_pressed,
        deflection * 0.8,
    );
    
    if ring_width > 0.0 {
        let ring_color = if deflection > 0.05 {
            lerp_color(style.outline, style.glow, deflection * 0.8)
        } else {
            style.outline
        };
        
        let half = ring_width / 2.0;
        let ring_rect = Rect::from_xywh(rect.x() + half, rect.y() + half, width - ring_width, height - ring_width);
        
        if let Some(ring) = ring_rect.and_then(PathBuilder::from_oval) {
            paint.set_color(ring_color);

            let stroke = Stroke {
                width: ring_width,
                ..Default::default()
            };

            pixmap.stroke_path(&ring, &paint, &stroke, Transform::identity(), None);
        }
    }

    let dot_radius = width.min(height) * 0.15;
    let dot_x = rect.x() + dot_radius + pos_x * (width - dot_radius * 2.0);
    let dot_y = rect.y() + dot_radius + pos_y * (height - dot_radius * 2.0);
    let dot_color = lerp_color(style.inactive_font_color, style.glow, deflection);

    if deflection > 0.02 {
        let glow_r = width.min(height) * 0.45;
        let mut inner = dot_color;

        inner.set_alpha(0.55 * deflection);

        let mut outer = dot_color;

        outer.set_alpha(0.0);

        let center = Point::from_xy(dot_x, dot_y);
        
        let shader = RadialGradient::new(
            center,
            center,
            glow_r,
            vec![GradientStop::new(0.0, inner), GradientStop::new(1.0, outer)],
            SpreadMode::Pad,
            Transform::identity(),
        );
        
        if let (Some(shader), Some(glow)) = (shader, PathBuilder::from_circle(dot_x, dot_y, glow_r))
        {
            let glow_paint = Paint {
                shader,
                anti_alias: true,
                ..Default::default()
            };

            pixmap.fill_path(
                &glow,
                &glow_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    if let Some(dot) = PathBuilder::from_circle(dot_x, dot_y, dot_radius) {
        let mut color: Color = dot_color;

        color.set_alpha(0.95);
        paint.set_color(color);
        pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
    }
}
