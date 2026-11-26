fn bezier_component(progress: f32, control_1: f32, control_2: f32) -> f32 {
    let inverse = 1.0 - progress;

    3.0 * inverse * inverse * progress * control_1
        + 3.0 * inverse * progress * progress * control_2
        + progress * progress * progress
}

fn bezier_derivative(progress: f32, control_1: f32, control_2: f32) -> f32 {
    let inverse = 1.0 - progress;

    3.0 * inverse * inverse * control_1
        + 6.0 * inverse * progress * (control_2 - control_1)
        + 3.0 * progress * progress * (1.0 - control_2)
}

fn cubic_bezier(x: f32, control_1: (f32, f32), control_2: (f32, f32)) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let mut progress = x;

    for _ in 0..6 {
        let x_error = bezier_component(progress, control_1.0, control_2.0) - x;
        let slope = bezier_derivative(progress, control_1.0, control_2.0);

        if slope.abs() < 1e-6 {
            break;
        }

        progress -= x_error / slope;
        progress = progress.clamp(0.0, 1.0);
    }

    bezier_component(progress, control_1.1, control_2.1)
}

pub fn ease_standard(x: f32) -> f32 {
    cubic_bezier(x, (0.4, 0.0), (0.2, 1.0))
}

pub fn ease_bounce(x: f32) -> f32 {
    cubic_bezier(x, (0.68, -0.55), (0.265, 1.55))
}
