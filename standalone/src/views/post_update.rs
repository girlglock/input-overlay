use iced::widget::{column, image, row, space, text};
use iced::{window, Alignment, Element, Length};

use crate::ui;

const OK_PNG: &[u8] = include_bytes!("../../ui/assets/ok.png");

pub struct PostUpdateView {
    text: String,
    picture: Option<image::Handle>,
}

#[derive(Clone)]
pub enum Msg {
    Ok,
}

impl PostUpdateView {
    pub fn window() -> window::Settings {
        ui::window_settings(380.0, 140.0, (380.0, 140.0), false)
    }

    pub fn new(version: &str) -> Self {
        let text = if version.is_empty() {
            "Update complete!".to_string()
        } else {
            format!("Successfully updated to v{version}!")
        };

        Self {
            text,
            picture: ui::picture(OK_PNG, 48),
        }
    }

    // false when the window goes away
    pub fn update(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Ok => false,
        }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let mut header = row![].spacing(12).align_y(Alignment::Center);

        if let Some(picture) = &self.picture {
            header = header.push(image(picture.clone()));
        }

        column![
            header.push(text(&self.text)),
            space::vertical(),
            row![space::horizontal(), ui::primary_button("OK").on_press(Msg::Ok)],
        ]
        .padding(12)
        .height(Length::Fill)
        .into()
    }
}
