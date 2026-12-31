use std::f32::consts::PI;
use std::sync::OnceLock;

use iced::gradient::Linear;
use iced::overlay::menu;
use iced::theme::Palette;
use iced::widget::{
    button, checkbox, container, image, pick_list, progress_bar, scrollable, text_input,
};
use iced::{Background, Border, Color, Font, Shadow, Theme};

pub const HEADER: Color = Color::from_rgb8(126, 166, 75);
pub const TEXT: Color = Color::from_rgb8(209, 207, 205);
pub const TEXT_HOVER: Color = Color::from_rgb8(229, 226, 223);
pub const LABEL: Color = Color::from_rgb8(166, 164, 161);
pub const LABEL_DIM: Color = Color::from_rgb8(115, 111, 108);

const DIALOG: Color = Color::from_rgb8(56, 54, 53);
const ALMOST_BLACK: Color = Color::from_rgb8(23, 22, 20);
const PANEL: Color = Color::from_rgba8(23, 22, 20, 0.71);
const SHEET: Color = Color::from_rgb8(74, 72, 70);
const HIGHLIGHT: Color = Color::from_rgb8(77, 103, 140);
const BLUE: Color = Color::from_rgb8(89, 126, 179);
const BUTTON_FACE: Color = Color::from_rgb8(105, 102, 99);
const BUTTON_TOP: Color = Color::from_rgb8(92, 89, 86);
const BUTTON_BORDER: Color = Color::from_rgb8(112, 109, 105);
const BORDER_SUBTLE: Color = Color::from_rgb8(82, 79, 77);
const BORDER_FOCUS: Color = Color::from_rgb8(153, 147, 141);
const BORDER_FOCUS_SUBTLE: Color = Color::from_rgb8(128, 122, 117);
const BORDER_DISABLED: Color = Color::from_rgb8(77, 75, 72);

const RADIUS: f32 = 3.0;

#[cfg(windows)]
pub const FONT: Font = Font::with_name("Arial");

//should look the same as arial width wise
#[cfg(not(windows))]
pub const FONT: Font = Font::with_name("Liberation Sans");

pub const BOLD: Font = Font {
    weight: iced::font::Weight::Bold,
    ..FONT
};

pub fn theme() -> Theme {
    Theme::custom(
        "Input Overlay",
        Palette {
            background: DIALOG,
            text: TEXT,
            primary: BLUE,
            success: Color::from_rgb8(140, 179, 89),
            warning: Color::from_rgb8(207, 170, 60),
            danger: Color::from_rgb8(173, 69, 71),
        },
    )
}

fn edge(color: Color, radius: f32) -> Border {
    Border {
        color,
        width: 1.0,
        radius: radius.into(),
    }
}

fn vertical(stops: &[(f32, Color)]) -> Background {
    let gradient = stops
        .iter()
        .fold(Linear::new(PI), |gradient, (offset, color)| {
            gradient.add_stop(*offset, *color)
        });

    Background::Gradient(gradient.into())
}

pub const CARBON_WIDTH: u32 = 512;
pub const CARBON_HEIGHT: u32 = 175;

pub fn carbon() -> image::Handle {
    static CARBON: OnceLock<image::Handle> = OnceLock::new();

    CARBON
        .get_or_init(|| {
            //row, rgb, amp
            const KEYS: [(f32, [f32; 3], f32); 6] = [
                (0.0, [40.0, 38.0, 37.0], 5.0),
                (32.0, [35.0, 33.0, 32.0], 13.0),
                (64.0, [34.0, 33.0, 31.0], 13.0),
                (96.0, [33.0, 32.0, 31.0], 6.0),
                (125.0, [38.0, 37.0, 36.0], 0.0),
                (175.0, [56.0, 54.0, 53.0], 0.0),
            ];

            const WEAVE: [f32; 4] = [1.0, 0.0, -1.0, 0.0];

            let mut rgba = Vec::with_capacity((CARBON_WIDTH * CARBON_HEIGHT * 4) as usize);

            for y in 0..CARBON_HEIGHT {
                let row = y as f32;
                let next = KEYS
                    .iter()
                    .position(|key| key.0 >= row)
                    .unwrap_or(KEYS.len() - 1)
                    .max(1);
                let (start, end) = (KEYS[next - 1], KEYS[next]);
                let blend = ((row - start.0) / (end.0 - start.0)).clamp(0.0, 1.0);

                let mix = |from: f32, to: f32| from + (to - from) * blend;
                let strength = mix(start.2, end.2);

                for x in 0..CARBON_WIDTH {
                    let shift = WEAVE[((x + y) % 4) as usize] * strength;

                    for channel in 0..3 {
                        rgba.push(
                            (mix(start.1[channel], end.1[channel]) + shift).clamp(0.0, 255.0) as u8,
                        );
                    }

                    rgba.push(255);
                }
            }

            image::Handle::from_rgba(CARBON_WIDTH, CARBON_HEIGHT, rgba)
        })
        .clone()
}

pub fn window(_theme: &Theme) -> container::Style {
    container::Style::default().background(DIALOG)
}

pub fn frame_outline(_theme: &Theme) -> container::Style {
    container::Style::default().border(edge(BORDER_DISABLED, 2.0))
}

pub fn frame(_theme: &Theme) -> container::Style {
    container::Style::default()
        .background(vertical(&[(0.0, DIALOG), (1.0, ALMOST_BLACK)]))
        .border(edge(ALMOST_BLACK, 2.0))
}

pub fn divider(_theme: &Theme) -> container::Style {
    container::Style::default().background(ALMOST_BLACK)
}

pub fn panel(_theme: &Theme) -> container::Style {
    container::Style::default().background(PANEL)
}

pub fn dialog(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(vertical(&[(0.0, DIALOG), (1.0, SHEET)])),
        border: edge(BORDER_SUBTLE, RADIUS),
        ..container::Style::default()
    }
}

pub fn tooltip(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(vertical(&[(0.0, BORDER_SUBTLE), (1.0, DIALOG)])),
        border: edge(BORDER_SUBTLE, 1.5),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

pub fn footer(_theme: &Theme) -> container::Style {
    container::Style::default().background(DIALOG).color(LABEL)
}

pub fn swatch(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        container::Style::default()
            .background(color)
            .border(edge(BUTTON_BORDER, RADIUS))
    }
}

pub fn regular(_theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Pressed => vertical(&[(0.0, SHEET), (1.0, BUTTON_TOP)]),
        _ => vertical(&[(0.0, BUTTON_TOP), (1.0, SHEET)]),
    };

    let (text_color, border) = match status {
        button::Status::Hovered | button::Status::Pressed => (TEXT_HOVER, BORDER_FOCUS),
        button::Status::Disabled => (LABEL_DIM, BORDER_DISABLED),
        button::Status::Active => (TEXT, BUTTON_BORDER),
    };

    button::Style {
        background: Some(background),
        text_color,
        border: edge(border, RADIUS),
        ..button::Style::default()
    }
}

pub fn primary(_theme: &Theme, status: button::Status) -> button::Style {
    let (text_color, border) = match status {
        button::Status::Hovered | button::Status::Pressed => (Color::WHITE, BORDER_FOCUS_SUBTLE),
        button::Status::Disabled => (LABEL_DIM, BORDER_DISABLED),
        button::Status::Active => (TEXT_HOVER, BORDER_SUBTLE),
    };

    button::Style {
        background: Some(vertical(&[(0.0, BUTTON_TOP), (1.0, ALMOST_BLACK)])),
        text_color,
        border: edge(border, RADIUS),
        ..button::Style::default()
    }
}

pub fn nav(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        text_color: if status == button::Status::Hovered {
            Color::WHITE
        } else {
            TEXT
        },
        ..button::Style::default()
    }
}

pub fn link(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        text_color: if status == button::Status::Hovered {
            Color::WHITE
        } else {
            TEXT
        },
        ..button::Style::default()
    }
}

pub fn tick_box(_theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let border = match status {
        checkbox::Status::Hovered { .. } => BORDER_FOCUS,
        checkbox::Status::Disabled { .. } => BORDER_DISABLED,
        checkbox::Status::Active { .. } => BUTTON_FACE,
    };

    let text_color = match status {
        checkbox::Status::Disabled { .. } => LABEL_DIM,
        _ => TEXT,
    };

    checkbox::Style {
        background: Background::Color(Color::TRANSPARENT),
        icon_color: Color::from_rgb8(242, 242, 242),
        border: edge(border, 2.0),
        text_color: Some(text_color),
    }
}

pub fn field(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border = match status {
        text_input::Status::Focused { .. } | text_input::Status::Hovered => BORDER_FOCUS,
        _ => BUTTON_BORDER,
    };

    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: edge(border, 0.0),
        icon: LABEL,
        placeholder: LABEL_DIM,
        value: if status == text_input::Status::Disabled {
            LABEL_DIM
        } else {
            TEXT
        },
        selection: HIGHLIGHT,
    }
}

//impostor as a button
pub fn dropdown(_theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let border = match status {
        pick_list::Status::Active => BUTTON_BORDER,
        _ => BORDER_FOCUS,
    };

    pick_list::Style {
        text_color: TEXT,
        placeholder_color: LABEL_DIM,
        handle_color: LABEL,
        background: vertical(&[(0.0, BUTTON_TOP), (1.0, SHEET)]),
        border: edge(border, RADIUS),
    }
}

pub fn dropdown_menu(_theme: &Theme) -> menu::Style {
    menu::Style {
        background: vertical(&[(0.0, BORDER_SUBTLE), (1.0, DIALOG)]),
        border: edge(BORDER_SUBTLE, 1.5),
        text_color: TEXT,
        selected_text_color: Color::WHITE,
        selected_background: Background::Color(HIGHLIGHT),
        shadow: Shadow::default(),
    }
}

pub fn scrollbar(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let lit = matches!(
        status,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        } | scrollable::Status::Dragged {
            is_vertical_scrollbar_dragged: true,
            ..
        }
    );

    let rail = scrollable::Rail {
        background: Some(vertical(&[
            (0.0, BORDER_DISABLED),
            (0.4, Color::TRANSPARENT),
        ])),
        border: edge(Color::TRANSPARENT, 3.5),

        scroller: scrollable::Scroller {
            background: Background::Color(if lit { BUTTON_FACE } else { BUTTON_TOP }),
            border: edge(Color::TRANSPARENT, 3.5),
        },
    };

    scrollable::Style {
        vertical_rail: rail,
        horizontal_rail: rail,
        ..scrollable::default(theme, status)
    }
}

pub fn progress(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(Color::TRANSPARENT),
        bar: Background::Color(LABEL),
        border: edge(LABEL, 0.0),
    }
}
