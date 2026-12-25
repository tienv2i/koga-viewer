use iced::{Element, Size};
use photon_image_viewer_ui_iced_kit::kit::dialog_model_card_view;
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;
use photon_image_viewer_ui_kit::{DialogMetrics, DialogViewModel};

use crate::snapshot::{UiMessage, UiSnapshot};

pub fn view<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    window_id: u64,
    content_window_size: Size,
) -> Option<Element<'a, UiMessage>> {
    let model = DialogViewModel::from_active(&snap.ui)?;
    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let avail = [content_window_size.width.max(200.0), content_window_size.height.max(160.0)];
    let [_, cap_h] = metrics.max_viewport_size(avail);
    let max_card_h = snap.dialog_pos.map_or(cap_h, |pos| cap_h.min((avail[1] - pos[1] - 12.0).max(120.0)));
    Some(dialog_model_card_view(tokens, model, window_id, snap.dialog_size.is_some(), Some(max_card_h), UiMessage::Kit))
}
