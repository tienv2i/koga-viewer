//! Sidebar UI panel for the Color Adjustments Extra Tool (`L6`), organized into collapsible
//! `WidgetCard` groups: Brightness & Contrast, Tone, HSV, White Balance, and Presets.

use iced::widget::{column, row, space, text};
use iced::{Alignment, Element, Length};
use photon_image_viewer_engine::{ButtonVariant, ColorAdjustPreset, IconId};
use photon_image_viewer_ui_iced_kit::kit::{toggle_control, toolbar_icon_button, widget_card_collapsible};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{
    labeled_stepper_slider_row, sidebar_footer_strip, standard_action_button,
};
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;

use crate::snapshot::{ColorAdjustField, ColorAdjustMsg, UiMessage, UiSnapshot};

fn format_signed(v: i16, suffix: &str) -> String {
    if v > 0 { format!("+{v}{suffix}") } else { format!("{v}{suffix}") }
}

fn color_slider<'a>(
    tokens: ThemeTokens,
    label: String,
    field: ColorAdjustField,
    value: i16,
    suffix: &str,
    enabled: bool,
) -> Element<'a, UiMessage> {
    let (min, max) = field.bounds();
    let min_f = f32::from(min);
    let max_f = f32::from(max);
    labeled_stepper_slider_row(
        tokens,
        label,
        format_signed(value, suffix),
        f32::from(value),
        min_f..=max_f,
        1.0,
        enabled,
        move |v| UiMessage::ColorAdjust(ColorAdjustMsg::FieldChanged(field, v.round().clamp(min_f, max_f) as i16)),
        UiMessage::ColorAdjust(ColorAdjustMsg::FieldRelease(field)),
    )
}

pub fn color_adjust_body<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let ca = &snap.color_adjust;
    let d = &snap.color_adjust_draft;
    let controls_enabled = enabled && ca.enabled;

    let action_strip = row![
        toolbar_icon_button(
            tokens,
            IconId::Undo,
            Some(snap.ui.tr("viewer.edit.undo")),
            false,
            enabled && snap.can_undo,
            UiMessage::ColorAdjust(ColorAdjustMsg::Undo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Redo,
            Some(snap.ui.tr("viewer.edit.redo")),
            false,
            enabled && snap.can_redo,
            UiMessage::ColorAdjust(ColorAdjustMsg::Redo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Eye,
            Some(snap.ui.tr("viewer.edit.compare")),
            snap.compare_original,
            controls_enabled && !ca.preview_baked,
            UiMessage::ColorAdjust(ColorAdjustMsg::ToggleCompare),
        ),
        space::horizontal(),
        toolbar_icon_button(
            tokens,
            IconId::RotateReset,
            Some(snap.ui.tr("viewer.edit.reset_all.tip")),
            false,
            controls_enabled,
            UiMessage::ColorAdjust(ColorAdjustMsg::Reset),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let enable_row = toggle_control(tokens, ca.enabled, snap.ui.tr("viewer.color_adjust.enable"), enabled, |v| {
        UiMessage::ColorAdjust(ColorAdjustMsg::SetEnabled(v))
    });

    let light_group = column![
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.exposure"),
            ColorAdjustField::Exposure,
            d.exposure,
            "",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.brightness"),
            ColorAdjustField::Brightness,
            d.brightness,
            "",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.contrast"),
            ColorAdjustField::Contrast,
            d.contrast,
            "",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.gamma"),
            ColorAdjustField::Gamma,
            d.gamma,
            "",
            controls_enabled,
        ),
    ]
    .spacing(8)
    .width(Length::Fill);

    let tone_group = column![
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.highlights"),
            ColorAdjustField::Highlights,
            d.highlights,
            "",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.shadows"),
            ColorAdjustField::Shadows,
            d.shadows,
            "",
            controls_enabled,
        ),
    ]
    .spacing(8)
    .width(Length::Fill);

    let hsv_group = column![
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.hue"),
            ColorAdjustField::Hue,
            d.hue,
            "°",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.saturation"),
            ColorAdjustField::Saturation,
            d.saturation,
            "",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.value"),
            ColorAdjustField::Value,
            d.value,
            "",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.vibrance"),
            ColorAdjustField::Vibrance,
            d.vibrance,
            "",
            controls_enabled,
        ),
    ]
    .spacing(8)
    .width(Length::Fill);

    let wb_group = column![
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.temperature"),
            ColorAdjustField::Temperature,
            d.temperature,
            "",
            controls_enabled,
        ),
        color_slider(
            tokens,
            snap.ui.tr("viewer.color_adjust.tint"),
            ColorAdjustField::Tint,
            d.tint,
            "",
            controls_enabled,
        ),
    ]
    .spacing(8)
    .width(Length::Fill);

    let active_preset = ca.matching_preset();
    let preset_btn = |preset: ColorAdjustPreset| {
        let variant = if active_preset == Some(preset) { ButtonVariant::Primary } else { ButtonVariant::Secondary };
        standard_action_button(
            tokens,
            snap.ui.tr(preset.label_key()),
            variant,
            controls_enabled,
            UiMessage::ColorAdjust(ColorAdjustMsg::ApplyPreset(preset)),
        )
    };
    let presets = column![
        row![preset_btn(ColorAdjustPreset::Original), preset_btn(ColorAdjustPreset::Bright)]
            .spacing(6)
            .width(Length::Fill),
        row![preset_btn(ColorAdjustPreset::HighContrast), preset_btn(ColorAdjustPreset::Muted)]
            .spacing(6)
            .width(Length::Fill),
        row![preset_btn(ColorAdjustPreset::Vivid), preset_btn(ColorAdjustPreset::Warm)].spacing(6).width(Length::Fill),
        row![preset_btn(ColorAdjustPreset::Cool), preset_btn(ColorAdjustPreset::BlackAndWhite)]
            .spacing(6)
            .width(Length::Fill),
    ]
    .spacing(6)
    .width(Length::Fill);

    column![
        action_strip,
        enable_row,
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.color_adjust.light"),
            light_group,
            snap.collapsed_cards.contains("color_adjust.light"),
            UiMessage::ToggleWidgetCard("color_adjust.light".to_string()),
        ),
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.color_adjust.tone"),
            tone_group,
            snap.collapsed_cards.contains("color_adjust.tone"),
            UiMessage::ToggleWidgetCard("color_adjust.tone".to_string()),
        ),
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.color_adjust.hsv"),
            hsv_group,
            snap.collapsed_cards.contains("color_adjust.hsv"),
            UiMessage::ToggleWidgetCard("color_adjust.hsv".to_string()),
        ),
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.color_adjust.white_balance"),
            wb_group,
            snap.collapsed_cards.contains("color_adjust.wb"),
            UiMessage::ToggleWidgetCard("color_adjust.wb".to_string()),
        ),
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.color_adjust.presets"),
            presets,
            snap.collapsed_cards.contains("color_adjust.presets"),
            UiMessage::ToggleWidgetCard("color_adjust.presets".to_string()),
        ),
    ]
    .spacing(10)
    .width(Length::Fill)
    .into()
}

pub fn color_adjust_footer<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let summary_text = snap.viewer.image.as_ref().map_or_else(String::new, |img| {
        let preset_lbl = snap
            .color_adjust
            .matching_preset()
            .map_or_else(|| snap.ui.tr("viewer.edit.preset.custom"), |p| snap.ui.tr(p.label_key()));
        format!("{preset_lbl} • {} × {}", img.width, img.height)
    });
    let summary = row![
        text(summary_text).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let can_save = enabled && snap.color_adjust.enabled && !snap.color_adjust.preview_baked;
    let buttons = row![
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save_copy"),
            ButtonVariant::Secondary,
            can_save,
            UiMessage::ColorAdjust(ColorAdjustMsg::SaveCopy),
        ),
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save"),
            ButtonVariant::Primary,
            can_save,
            UiMessage::ColorAdjust(ColorAdjustMsg::SaveOverwrite),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    sidebar_footer_strip(column![summary, buttons].spacing(6).width(Length::Fill))
}
