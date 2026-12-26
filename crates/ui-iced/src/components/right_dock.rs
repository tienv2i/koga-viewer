//! Combined vertical right dock rail (`L6`) exposing every sidebar tool plus a bottom collapse toggle.

use iced::Element;
use photon_image_viewer_engine::{ExtraToolKind, IconId, ViewMode};
use photon_image_viewer_ui_iced_kit::kit::{DockRailItem, right_dock_rail};
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;

use crate::snapshot::{UiMessage, UiSnapshot};

pub fn view<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot) -> Element<'a, UiMessage> {
    let locked = snap.is_ui_locked();
    let single_mode = snap.viewer.view_mode == ViewMode::Single;
    let has_image = snap.viewer.image.is_some();
    let collapsed = snap.sidebar_collapsed;

    let primary_items: Vec<DockRailItem<UiMessage>> = ExtraToolKind::ALL
        .iter()
        .map(|&kind| {
            let active = !collapsed
                && !snap.translate_overlay_open
                && snap.viewer.extra_tools_open
                && snap.viewer.extra_tool == kind;
            DockRailItem {
                icon: tool_icon(kind),
                tooltip: snap.ui.tr(kind.label_key()),
                active,
                enabled: !locked && single_mode && has_image,
                on_press: UiMessage::DockSelectExtraTool(kind),
            }
        })
        .collect();

    let mut secondary_items = Vec::new();
    if snap.ui.ocr_translate_enabled {
        secondary_items.push(DockRailItem {
            icon: IconId::Translate,
            tooltip: snap.ui.tr("viewer.translate.title"),
            active: !collapsed && snap.translate_overlay_open,
            enabled: !locked && has_image,
            on_press: UiMessage::DockSelectTranslate,
        });
    }

    let collapse_tip =
        if collapsed { snap.ui.tr("viewer.sidebar.expand") } else { snap.ui.tr("viewer.sidebar.collapse") };

    right_dock_rail(
        tokens,
        primary_items,
        secondary_items,
        collapsed,
        collapse_tip,
        !locked,
        UiMessage::ToggleSidebarCollapse,
    )
}

const fn tool_icon(kind: ExtraToolKind) -> IconId {
    match kind {
        ExtraToolKind::Transform => IconId::TransformRotate,
        ExtraToolKind::Crop => IconId::Crop,
        ExtraToolKind::Resize => IconId::TransformScale,
        ExtraToolKind::Denoise => IconId::Blur,
        ExtraToolKind::ColorAdjustments => IconId::Adjustments,
        ExtraToolKind::AiBackgroundRemover => IconId::Wand,
        ExtraToolKind::AiWatermarkRemover => IconId::Healing,
        ExtraToolKind::GeminiLogoRemover => IconId::Effects,
    }
}
