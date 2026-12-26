use iced::widget::image::Handle;
use iced::widget::row;
use iced::{Alignment, Element, window};
use photon_image_viewer_engine::{IconId, ViewMode};
use photon_image_viewer_ui_iced_kit::kit::toolbar_icon_button;
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;
use photon_image_viewer_ui_iced_kit::{WindowChromeConfig, unified_header_bar};

use crate::snapshot::{UiMessage, UiSnapshot, ViewModeMsg};

pub fn view<'a>(
    tokens: ThemeTokens,
    chrome: &'a WindowChromeConfig,
    maximized: bool,
    app_icon: Option<Handle>,
    native_id: window::Id,
    snap: &'a UiSnapshot,
) -> Element<'a, UiMessage> {
    let enabled = !snap.is_ui_locked();
    let mut actions = row![].spacing(4).align_y(Alignment::Center);

    if snap.ui.ocr_translate_enabled {
        actions = actions.push(toolbar_icon_button(
            tokens,
            IconId::Translate,
            Some(snap.ui.tr("viewer.translate.tip")),
            snap.translate_overlay_open,
            enabled && snap.viewer.image.is_some(),
            UiMessage::ToggleTranslateOverlay,
        ));
    }

    let mode_icon = match snap.viewer.view_mode {
        ViewMode::Single => IconId::ViewSingle,
        ViewMode::DualSpread => IconId::ViewDual,
        ViewMode::ManhwaScroll => IconId::ViewManhwa,
    };
    let mode_active = snap.view_mode_popover_open || snap.viewer.view_mode != ViewMode::Single;
    actions = actions.push(toolbar_icon_button(
        tokens,
        mode_icon,
        Some(snap.ui.tr("viewer.view_mode.tip")),
        mode_active,
        enabled,
        UiMessage::ViewMode(ViewModeMsg::TogglePopover),
    ));

    let menu_tip = snap.ui.i18n.tr(snap.ui.locale, "viewer.ctrl.menu.tip");
    actions = actions.push(toolbar_icon_button(
        tokens,
        IconId::Menu,
        Some(menu_tip),
        snap.app_menu_open,
        enabled,
        UiMessage::ToggleAppMenu,
    ));

    unified_header_bar(
        tokens,
        chrome,
        snap.viewer.fullscreen,
        maximized,
        app_icon,
        snap.window_title(),
        None,
        actions.into(),
        move |ev| UiMessage::WindowChrome(native_id, ev),
    )
}
