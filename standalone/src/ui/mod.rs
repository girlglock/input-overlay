pub mod markdown;
pub mod style;

use iced::widget::{center, column, container, image, mouse_area, opaque, responsive, stack, text, tooltip, Button, Checkbox, Row};
use iced::{window, Color, Element, Length, Padding, Rectangle, Size};

pub const APP_ICON_PNG: &[u8] = include_bytes!("../../ui/assets/icon.png");

const WINDOW_ICON_SIZE: u32 = 64;

//rgba for the tray
pub fn app_icon() -> Option<(Vec<u8>, u32, u32)> {
    let img = ::image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();

    Some((img.into_raw(), width, height))
}

//scale with lanczos
pub fn picture(png: &[u8], size: u32) -> Option<iced::widget::image::Handle> {
    let (rgba, width, height) = scaled_rgba(png, size)?;
    Some(iced::widget::image::Handle::from_rgba(width, height, rgba))
}

pub fn window_settings(width: f32, height: f32, min_size: (f32, f32), resizable: bool) -> window::Settings {
    let icon = scaled_rgba(APP_ICON_PNG, WINDOW_ICON_SIZE)
        .and_then(|(rgba, width, height)| window::icon::from_rgba(rgba, width, height).ok());

    window::Settings {
        size: Size::new(width, height),
        min_size: Some(Size::new(min_size.0, min_size.1)),
        resizable,
        icon,
        exit_on_close_request: false,

        #[cfg(target_os = "linux")]
        platform_specific: window::settings::PlatformSpecific {
            application_id: "input-overlay-ws".to_string(),
            ..Default::default()
        },

        ..Default::default()
    }
}

fn scaled_rgba(png: &[u8], size: u32) -> Option<(Vec<u8>, u32, u32)> {
    let img = ::image::load_from_memory(png)
        .ok()?
        .resize(size, size, ::image::imageops::FilterType::Lanczos3)
        .to_rgba8();

    let (width, height) = img.dimensions();

    Some((img.into_raw(), width, height))
}

pub fn group<'a, Message: 'a>(title: &'a str, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let title = text(title.to_uppercase()).size(14).color(style::HEADER).font(style::BOLD);

    container(column![title, content.into()].spacing(6))
        .padding(10)
        .width(Length::Fill)
        .style(style::panel)
        .into()
}

pub fn button<'a, Message: 'a>(label: impl AsRef<str>) -> Button<'a, Message> {
    let label = text(label.as_ref().to_uppercase()).size(11);
    iced::widget::button(label).padding([5, 8]).style(style::regular)
}

pub fn primary_button<'a, Message: 'a>(label: impl AsRef<str>) -> Button<'a, Message> {
    button(label).style(style::primary)
}

pub fn checkbox<'a, Message: 'a>(checked: bool) -> Checkbox<'a, Message> {
    iced::widget::checkbox(checked).size(15).style(style::tick_box)
}

pub fn glow<'a, Message: 'a>(label: String, size: f32) -> Element<'a, Message> {
    const RADIUS: f32 = 6.0;
    const DIRECTIONS: usize = 12;

    let center = container(text(label.clone()).size(size)).padding(RADIUS);
    let mut glowing = stack![center];

    for ring in 1..=RADIUS as usize {
        let alpha = 0.045 - ring as f32 * 0.006;

        for direction in 0..DIRECTIONS {
            let angle = direction as f32 / DIRECTIONS as f32 * std::f32::consts::TAU;
            let offset_x = angle.cos() * ring as f32;
            let offset_y = angle.sin() * ring as f32;

            let copy = text(label.clone()).size(size).color(Color { a: alpha, ..Color::WHITE });
            let padding = Padding { top: RADIUS + offset_y, left: RADIUS + offset_x, right: 0.0, bottom: 0.0 };

            glowing = glowing.push_under(container(copy).padding(padding));
        }
    }

    glowing.into()
}

//do ts on the fly so its crispy 
pub fn carbon_backdrop<'a, Message: 'a>() -> Element<'a, Message> {
    responsive(|size| {
        let tile = style::carbon();
        let tile_width = style::CARBON_WIDTH as f32;
        let height = style::CARBON_HEIGHT as f32;
        let mut tiles = Row::new();
        let mut left = size.width.floor();

        //the last tile is cropped instead of squeezed
        while left > 0.0 {
            let width = left.min(tile_width);
            let region = Rectangle { x: 0, y: 0, width: width as u32, height: style::CARBON_HEIGHT };

            tiles = tiles.push(image(tile.clone()).crop(region).width(width).height(height));
            left -= width;
        }

        container(tiles).height(height).into()
    })
    .into()
}

//bimbows tooltips are painfully slow so these wicked styled ones should be instant
pub fn hint<'a, Message: 'a>(content: impl Into<Element<'a, Message>>, explanation: &'a str) -> Element<'a, Message> {
    let bubble = container(text(explanation).size(13))
        .padding(6)
        .max_width(300)
        .style(style::tooltip);

    tooltip(content, bubble, tooltip::Position::Bottom).into()
}

pub fn link<'a, Message: Clone + 'a>(label: impl text::IntoFragment<'a>, on_press: Message) -> Element<'a, Message> {
    iced::widget::button(text(label))
        .padding(0)
        .style(style::link)
        .on_press(on_press)
        .into()
}

pub fn modal<'a, Message: Clone + 'a>(base: impl Into<Element<'a, Message>>, dialog: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let dialog = container(dialog).padding(16).max_width(360).style(style::dialog);

    stack![
        base.into(),

        opaque(
            mouse_area(center(opaque(dialog)).style(|_theme| container::Style {
                background: Some(Color { a: 0.6, ..Color::BLACK }.into()),
                ..container::Style::default()
            }))
        ),
    ]
    .into()
}
