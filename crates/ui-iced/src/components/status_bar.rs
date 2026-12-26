use iced::widget::{row, space, text};
use iced::{Alignment, Element};
use photon_image_viewer_ui_iced_kit::kit::themed_footer_bar;
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;

use crate::snapshot::{UiMessage, UiSnapshot};

pub fn view<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, bottom_radius: f32) -> Element<'a, UiMessage> {
    let (left, right) = snap.viewer.status_bar_summary(&snap.ui.tr("viewer.status.bar_idle"));
    let bar = row![
        text(left).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
        text(right).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    themed_footer_bar(tokens, bar, bottom_radius)
}
