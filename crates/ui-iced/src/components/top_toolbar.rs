use iced::widget::image::Handle;
use iced::{Element, window};
use photon_image_viewer_engine::IconId;
use photon_image_viewer_ui_iced_kit::kit::toolbar_icon_button;
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;
use photon_image_viewer_ui_iced_kit::{WindowChromeConfig, unified_header_bar};

use crate::snapshot::{UiMessage, UiSnapshot};

pub fn view<'a>(
    tokens: ThemeTokens,
    chrome: &'a WindowChromeConfig,
    maximized: bool,
    app_icon: Option<Handle>,
    native_id: window::Id,
    snap: &'a UiSnapshot,
) -> Element<'a, UiMessage> {
    let menu_tip = snap.ui.i18n.tr(snap.ui.locale, "viewer.ctrl.menu.tip");
    let right_actions = toolbar_icon_button(
        tokens,
        IconId::Menu,
        Some(menu_tip),
        snap.app_menu_open,
        !snap.is_ui_locked(),
        UiMessage::ToggleAppMenu,
    );

    unified_header_bar(
        tokens,
        chrome,
        snap.viewer.fullscreen,
        maximized,
        app_icon,
        snap.window_title(),
        None,
        right_actions,
        move |ev| UiMessage::WindowChrome(native_id, ev),
    )
}
