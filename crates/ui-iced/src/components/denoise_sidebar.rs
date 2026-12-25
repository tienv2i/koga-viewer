//! Sidebar UI panel for the Denoise Extra Tool (`L6`), built via `ui-iced-kit`.

use iced::widget::{column, row, space, text};
use iced::{Alignment, Element, Length};
use photon_image_viewer_engine::{ButtonVariant, DenoiseMethodKind, IconId};
use photon_image_viewer_ui_iced_kit::kit::{segmented_group, toolbar_icon_button, widget_card};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{
    labeled_stepper_slider_row, sidebar_footer_strip, standard_action_button,
};
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;

use crate::snapshot::{DenoiseMsg, UiMessage, UiSnapshot};

pub fn denoise_body<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let dn = &snap.denoise;
    let action_strip = row![
        toolbar_icon_button(
            tokens,
            IconId::Undo,
            Some(snap.ui.tr("viewer.edit.undo")),
            false,
            enabled && snap.can_undo,
            UiMessage::Denoise(DenoiseMsg::Undo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Redo,
            Some(snap.ui.tr("viewer.edit.redo")),
            false,
            enabled && snap.can_redo,
            UiMessage::Denoise(DenoiseMsg::Redo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Eye,
            Some(snap.ui.tr("viewer.edit.compare")),
            snap.compare_original,
            enabled && dn.enabled && !dn.preview_baked,
            UiMessage::Denoise(DenoiseMsg::ToggleCompare),
        ),
        space::horizontal(),
        toolbar_icon_button(
            tokens,
            IconId::RotateReset,
            Some(snap.ui.tr("viewer.edit.reset_all.tip")),
            false,
            enabled,
            UiMessage::Denoise(DenoiseMsg::Reset),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let fast_lbl = snap.ui.tr("viewer.denoise.method.fast");
    let desp_lbl = snap.ui.tr("viewer.denoise.method.despeckle");
    let bal_lbl = snap.ui.tr("viewer.denoise.method.balanced");
    let opts = vec![fast_lbl.clone(), desp_lbl.clone(), bal_lbl.clone()];
    let selected = match dn.method {
        DenoiseMethodKind::Fast => fast_lbl.clone(),
        DenoiseMethodKind::Despeckle => desp_lbl.clone(),
        DenoiseMethodKind::Balanced => bal_lbl,
    };
    let fast_m = fast_lbl;
    let desp_m = desp_lbl;
    let method_seg = segmented_group(tokens, &opts, &selected, enabled, move |picked| {
        let m = if picked == fast_m {
            DenoiseMethodKind::Fast
        } else if picked == desp_m {
            DenoiseMethodKind::Despeckle
        } else {
            DenoiseMethodKind::Balanced
        };
        UiMessage::Denoise(DenoiseMsg::SetMethod(m))
    });

    let method_block = column![
        text(snap.ui.tr("viewer.denoise.method"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        method_seg,
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.denoise.auto"),
            ButtonVariant::Secondary,
            enabled,
            UiMessage::Denoise(DenoiseMsg::AutoEstimate),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    let sliders = column![
        labeled_stepper_slider_row(
            tokens,
            snap.ui.tr("viewer.denoise.luma"),
            format!("{}%", snap.denoise_draft_luma),
            f32::from(snap.denoise_draft_luma),
            0.0..=100.0,
            1.0,
            enabled,
            |v| UiMessage::Denoise(DenoiseMsg::LumaChanged(v.round().clamp(0.0, 100.0) as u8)),
            UiMessage::Denoise(DenoiseMsg::LumaRelease),
            UiMessage::Denoise(DenoiseMsg::LumaChanged(snap.denoise_draft_luma.saturating_sub(1))),
            UiMessage::Denoise(DenoiseMsg::LumaChanged(snap.denoise_draft_luma.saturating_add(1))),
        ),
        labeled_stepper_slider_row(
            tokens,
            snap.ui.tr("viewer.denoise.chroma"),
            format!("{}%", snap.denoise_draft_chroma),
            f32::from(snap.denoise_draft_chroma),
            0.0..=100.0,
            1.0,
            enabled,
            |v| UiMessage::Denoise(DenoiseMsg::ChromaChanged(v.round().clamp(0.0, 100.0) as u8)),
            UiMessage::Denoise(DenoiseMsg::ChromaRelease),
            UiMessage::Denoise(DenoiseMsg::ChromaChanged(snap.denoise_draft_chroma.saturating_sub(1))),
            UiMessage::Denoise(DenoiseMsg::ChromaChanged(snap.denoise_draft_chroma.saturating_add(1))),
        ),
        labeled_stepper_slider_row(
            tokens,
            snap.ui.tr("viewer.denoise.detail"),
            format!("{}%", snap.denoise_draft_detail),
            f32::from(snap.denoise_draft_detail),
            0.0..=100.0,
            1.0,
            enabled && dn.method != DenoiseMethodKind::Despeckle,
            |v| UiMessage::Denoise(DenoiseMsg::DetailChanged(v.round().clamp(0.0, 100.0) as u8)),
            UiMessage::Denoise(DenoiseMsg::DetailRelease),
            UiMessage::Denoise(DenoiseMsg::DetailChanged(snap.denoise_draft_detail.saturating_sub(1))),
            UiMessage::Denoise(DenoiseMsg::DetailChanged(snap.denoise_draft_detail.saturating_add(1))),
        ),
        labeled_stepper_slider_row(
            tokens,
            snap.ui.tr("viewer.denoise.strength"),
            format!("{}%", snap.denoise_draft_strength),
            f32::from(snap.denoise_draft_strength),
            0.0..=100.0,
            1.0,
            enabled,
            |v| UiMessage::Denoise(DenoiseMsg::StrengthChanged(v.round().clamp(0.0, 100.0) as u8)),
            UiMessage::Denoise(DenoiseMsg::StrengthRelease),
            UiMessage::Denoise(DenoiseMsg::StrengthChanged(snap.denoise_draft_strength.saturating_sub(1))),
            UiMessage::Denoise(DenoiseMsg::StrengthChanged(snap.denoise_draft_strength.saturating_add(1))),
        ),
    ]
    .spacing(10)
    .width(Length::Fill);

    column![
        action_strip,
        widget_card(tokens, snap.ui.tr("viewer.denoise.method"), method_block),
        widget_card(tokens, snap.ui.tr("viewer.denoise.strength"), sliders),
    ]
    .spacing(10)
    .width(Length::Fill)
    .into()
}

pub fn denoise_footer<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let summary_text = snap.viewer.image.as_ref().map_or_else(String::new, |img| {
        format!("{} • {} × {}", snap.ui.tr(snap.denoise.method.label_key()), img.width, img.height)
    });
    let summary = row![
        text(summary_text).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let can_save = enabled && snap.denoise.enabled && !snap.denoise.preview_baked;
    let buttons = row![
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save_copy"),
            ButtonVariant::Secondary,
            can_save,
            UiMessage::Denoise(DenoiseMsg::SaveCopy),
        ),
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save"),
            ButtonVariant::Primary,
            can_save,
            UiMessage::Denoise(DenoiseMsg::SaveOverwrite),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    sidebar_footer_strip(column![summary, buttons].spacing(6).width(Length::Fill))
}
