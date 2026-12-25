use iced::Element;
use photon_image_viewer_ui_iced_kit::kit::floating_pill_bar;
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;
use photon_image_viewer_ui_kit::{PillActionItem, PillBarSpec};

use crate::snapshot::{UiMessage, UiSnapshot};

pub fn view<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    window_id: u64,
    bottom_radius: f32,
) -> Element<'a, UiMessage> {
    let v = &snap.viewer;
    let actual_active = !v.fit_mode && (v.zoom - 1.0).abs() < 0.01;
    let left_items = [
        PillActionItem::new("viewer.zoom.out", false),
        PillActionItem::new("viewer.zoom.in", false),
        PillActionItem::new("viewer.zoom.fit", v.fit_mode),
        PillActionItem::new("viewer.zoom.actual", actual_active),
    ];
    let right_items = [
        PillActionItem::new("viewer.rotate.left", false),
        PillActionItem::new("viewer.rotate.right", false),
        PillActionItem::danger("viewer.trash"),
    ];
    let left_edge = [PillActionItem::new("viewer.filmstrip.toggle", v.filmstrip)];
    let right_edge = [PillActionItem::new("viewer.extra_tools.toggle", v.extra_tools_open)];
    let spec = PillBarSpec {
        left_edge: &left_edge,
        left_items: &left_items,
        prev_id: "viewer.nav.prev",
        orb_id: "viewer.slideshow.toggle",
        orb_active: true,
        next_id: "viewer.nav.next",
        right_items: &right_items,
        right_edge: &right_edge,
        divider_before_last_right: true,
    };
    floating_pill_bar(tokens, snap, window_id, &spec, bottom_radius).map(UiMessage::Kit)
}
