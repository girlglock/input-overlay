use iced::widget::{column, container, image, progress_bar, row, scrollable, text, Column};
use iced::{window, Alignment, Element, Length};

use crate::app::App;
use crate::services::updater::UpdateInfo;
use crate::system::open_url;
use crate::ui::markdown::{self, Block};
use crate::ui;

const UPDATE_PNG: &[u8] = include_bytes!("../../ui/assets/update.png");

pub struct UpdateView {
    info: UpdateInfo,
    notes: Vec<Block>,
    picture: Option<image::Handle>,
    updating: bool,
    status: String,
    percent: u32,
    error: Option<String>,
}

#[derive(Clone)]
pub enum Msg {
    Update,
    Skip,
    Later,
    OpenRelease,
}

impl UpdateView {
    pub fn window() -> window::Settings {
        ui::window_settings(560.0, 600.0, (560.0, 600.0), false)
    }

    pub fn new(info: &UpdateInfo) -> Self {
        let notes = info.body.trim();

        let notes = if notes.is_empty() {
            "(no release notes)"
        } else {
            notes
        };

        Self {
            info: info.clone(),
            notes: markdown::blocks(notes),
            picture: ui::picture(UPDATE_PNG, 64),
            updating: false,
            status: String::new(),
            percent: 0,
            error: None,
        }
    }

    //false when window should go away
    pub fn update(&mut self, msg: Msg, app: &mut App) -> bool {
        match msg {
            Msg::Later => false,

            Msg::Skip => {
                app.dismiss_update(&self.info.version);
                false
            }

            Msg::OpenRelease => {
                open_url(&self.info.release_url);
                true
            }

            Msg::Update if self.info.download.is_none() => {
                open_url(&self.info.release_url);
                false
            }

            Msg::Update => {
                self.updating = true;
                self.error = None;
                self.progress(0, "starting...");
                app.apply_update(&self.info);
                true
            }
        }
    }

    // false when updating for obvious
    pub fn can_close(&self) -> bool {
        !self.updating
    }

    pub fn progress(&mut self, percent: u32, status: &str) {
        self.percent = percent;
        self.status = status.to_string();
    }

    pub fn failed(&mut self, err: &str) {
        self.updating = false;
        self.status.clear();
        self.error = Some(format!("update failed: {err}"));
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let mut header = row![].spacing(12).align_y(Alignment::Center);

        if let Some(picture) = &self.picture {
            header = header.push(image(picture.clone()));
        }

        let headline = match &self.error {
            Some(error) => text(error).style(text::danger),
            None => text(format!("v{} is now available", self.info.version)).size(22),
        };

        let notes = scrollable(notes(&self.notes).padding([0, 14]))
            .style(ui::style::scrollbar)
            .height(Length::Fill);

        let update_label = if self.info.download.is_none() {
            "Open Release Page"
        } else {
            "Update Now"
        };

        let enabled = |msg: Msg| (!self.updating).then_some(msg);

        let footer = row![
            ui::primary_button(update_label).on_press_maybe(enabled(Msg::Update)),
            ui::button("Skip Version").on_press_maybe(enabled(Msg::Skip)),
            ui::button("Later").on_press_maybe(enabled(Msg::Later)),
            ui::link("View Release", Msg::OpenRelease),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let content = column![
            header.push(headline),
            ui::group("What's New", container(notes).height(Length::Fill)),
            footer,
        ]
        .spacing(12)
        .padding(12);

        if !self.updating {
            return content.into();
        }

        let dialog = column![
            text("Updating...").size(18),
            text(&self.status),
            progress_bar(0.0..=100.0, self.percent as f32).style(ui::style::progress),
        ]
        .spacing(8)
        .width(300);

        ui::modal(content, dialog)
    }
}

fn notes(blocks: &[Block]) -> Column<'_, Msg> {
    let mut lines = column![].spacing(4);

    for block in blocks {
        lines = lines.push(match block {
            Block::Heading(heading) => Element::from(text(heading).size(16).color(ui::style::HEADER).font(ui::style::BOLD)),
            Block::Paragraph(paragraph) => text(paragraph).into(),
            Block::Quote(quote) => text(quote).style(text::secondary).into(),

            Block::Item { depth, marker, text: item } => row![text(marker), text(item)]
                .spacing(6)
                .padding(iced::Padding::default().left(*depth as f32 * 16.0))
                .into(),

            Block::Rule => iced::widget::rule::horizontal(1).into(),
        });
    }

    lines
}
