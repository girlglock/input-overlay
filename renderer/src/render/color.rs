use tiny_skia::Color;

//utils.js hexToRgba
pub fn parse_hex_color(hex: &str, fallback_alpha: u8) -> Color {
    let hex = hex.trim_start_matches('#');

    let byte = |range: std::ops::Range<usize>| -> u8 {
        hex.get(range)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .unwrap_or(0)
    };

    let red = byte(0..2);
    let green = byte(2..4);
    let blue = byte(4..6);

    let alpha = if hex.len() >= 8 {
        byte(6..8)
    } else {
        fallback_alpha
    };

    Color::from_rgba8(red, green, blue, alpha)
}
