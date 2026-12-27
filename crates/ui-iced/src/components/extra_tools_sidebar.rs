use std::fmt;

use iced::widget::{column, row, space, text};
use iced::{Alignment, Element, Length};
use photon_image_viewer_engine::{
    ButtonVariant, EditAnchor9, EditFitMode, EditResampleFilter, ExtraToolKind, GeminiCornerKind, GeminiModeKind,
    GeminiSizeKind, IconId,
};
use photon_image_viewer_ui_iced_kit::kit::{
    divider, right_tool_sidebar, segmented_group, themed_panel, themed_pick_list, toggle_control, toolbar_icon_button,
    widget_card_collapsible,
};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{
    SizeFormLabels, SizePresetOption, anchor_grid_3x3, color_picker_panel, compact_icon_label_button,
    labeled_number_input, labeled_slider_row, section_header_with_reset, sidebar_footer_strip, size_dimensions_form,
    standard_action_button,
};
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;
use photon_image_viewer_ui_kit::{CROP_PRESETS, RESIZE_PRESETS, SizePresetSpec};

use crate::quick_edit_controller::QuickEditController;
use crate::snapshot::{GeminiMsg, QuickEditMsg, UiMessage, UiSnapshot};

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExtraToolChoice {
    kind: ExtraToolKind,
    label: String,
}

impl fmt::Display for ExtraToolChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FilterChoice {
    filter: EditResampleFilter,
    label: String,
}

impl fmt::Display for FilterChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GeminiPresetChoice {
    preset: GeminiSizeKind,
    label: String,
}

impl fmt::Display for GeminiPresetChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CornerChoice {
    corner: GeminiCornerKind,
    label: String,
}

impl fmt::Display for CornerChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

pub fn view<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, width: f32) -> Element<'a, UiMessage> {
    let title = snap.ui.tr("viewer.extra_tools.title");
    let options: Vec<ExtraToolChoice> =
        ExtraToolKind::ALL.iter().map(|&kind| ExtraToolChoice { kind, label: snap.ui.tr(kind.label_key()) }).collect();
    let selected = options.iter().find(|c| c.kind == snap.viewer.extra_tool).cloned();
    let enabled = !snap.is_ui_locked();

    let (body, footer) = match (snap.viewer.extra_tool, &snap.viewer.image) {
        (tool @ (ExtraToolKind::Transform | ExtraToolKind::Crop | ExtraToolKind::Resize), Some(img)) => (
            quick_edit_body(tokens, snap, tool, img.width, img.height, enabled),
            Some(quick_edit_footer(tokens, snap, img.width, img.height, enabled)),
        ),
        (ExtraToolKind::Denoise, Some(_)) => (
            crate::components::denoise_sidebar::denoise_body(tokens, snap, enabled),
            Some(crate::components::denoise_sidebar::denoise_footer(tokens, snap, enabled)),
        ),
        (ExtraToolKind::ColorAdjustments, Some(_)) => (
            crate::components::color_adjust_sidebar::color_adjust_body(tokens, snap, enabled),
            Some(crate::components::color_adjust_sidebar::color_adjust_footer(tokens, snap, enabled)),
        ),
        (ExtraToolKind::AiBackgroundRemover, Some(_)) => (
            crate::components::ai_tools_sidebar::bg_remove_body(tokens, snap, enabled),
            Some(crate::components::ai_tools_sidebar::bg_remove_footer(tokens, snap, enabled)),
        ),
        (ExtraToolKind::AiWatermarkRemover, Some(_)) => (
            crate::components::ai_tools_sidebar::watermark_body(tokens, snap, enabled),
            Some(crate::components::ai_tools_sidebar::watermark_footer(tokens, snap, enabled)),
        ),
        (ExtraToolKind::GeminiLogoRemover, Some(img)) => (
            gemini_dewatermark_body(tokens, snap, enabled),
            Some(gemini_dewatermark_footer(tokens, snap, img.width, img.height, enabled)),
        ),
        _ => {
            let active_label = selected.as_ref().map_or_else(String::new, |c| c.label.clone());
            let status_text = if snap.viewer.image.is_some() {
                snap.ui.tr("viewer.extra_tools.ready")
            } else {
                snap.ui.tr("viewer.extra_tools.no_image")
            };
            let placeholder = themed_panel(
                tokens,
                column![
                    text(active_label).size(tokens.raw.font_size_md).color(tokens.text),
                    text(status_text).size(tokens.raw.font_size_sm).color(tokens.text_muted),
                ]
                .spacing(6),
            );
            (placeholder, None)
        }
    };

    right_tool_sidebar(
        tokens,
        width,
        title,
        options,
        selected,
        body,
        footer,
        enabled,
        |choice| UiMessage::SelectExtraTool(choice.kind),
        UiMessage::ToggleExtraTools,
        UiMessage::SidebarResizeStart,
    )
}

fn quick_edit_body<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    tool: ExtraToolKind,
    src_w: u32,
    src_h: u32,
    enabled: bool,
) -> Element<'a, UiMessage> {
    let dirty = snap.quick_edit.is_dirty(src_w, src_h);

    let action_strip = row![
        toolbar_icon_button(
            tokens,
            IconId::Undo,
            Some(snap.ui.tr("viewer.edit.undo")),
            false,
            enabled && snap.can_undo,
            UiMessage::QuickEdit(QuickEditMsg::Undo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Redo,
            Some(snap.ui.tr("viewer.edit.redo")),
            false,
            enabled && snap.can_redo,
            UiMessage::QuickEdit(QuickEditMsg::Redo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Eye,
            Some(snap.ui.tr("viewer.edit.compare")),
            snap.compare_original,
            enabled && dirty,
            UiMessage::QuickEdit(QuickEditMsg::ToggleCompare),
        ),
        space::horizontal(),
        toolbar_icon_button(
            tokens,
            IconId::RotateReset,
            Some(snap.ui.tr("viewer.edit.reset_all.tip")),
            false,
            enabled && dirty,
            UiMessage::QuickEdit(QuickEditMsg::ResetAll),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let tool_body = match tool {
        ExtraToolKind::Crop => crop_tab_view(tokens, snap, src_w, src_h, enabled),
        ExtraToolKind::Resize => resize_tab_view(tokens, snap, src_w, src_h, enabled),
        _ => transform_tab_view(tokens, snap, enabled),
    };

    column![action_strip, tool_body].spacing(8).width(Length::Fill).into()
}

fn transform_tab_view<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let rotate_header = section_header_with_reset(
        tokens,
        snap.ui.tr("viewer.edit.rotate"),
        snap.ui.tr("viewer.edit.reset_section.tip"),
        snap.quick_edit.is_transform_dirty(),
        enabled,
        UiMessage::QuickEdit(QuickEditMsg::ResetSection("transform")),
    );
    let rotate_row = row![
        compact_icon_label_button(
            tokens,
            IconId::RotateLeft,
            "-90°".to_string(),
            Some(snap.ui.tr("viewer.edit.rotate_ccw")),
            false,
            enabled,
            UiMessage::QuickEdit(QuickEditMsg::Rotate(-1)),
        ),
        compact_icon_label_button(
            tokens,
            IconId::RotateRight,
            "+90°".to_string(),
            Some(snap.ui.tr("viewer.edit.rotate_cw")),
            false,
            enabled,
            UiMessage::QuickEdit(QuickEditMsg::Rotate(1)),
        ),
        compact_icon_label_button(
            tokens,
            IconId::RotateReset,
            "180°".to_string(),
            Some(snap.ui.tr("viewer.edit.rotate_180")),
            false,
            enabled,
            UiMessage::QuickEdit(QuickEditMsg::Rotate(2)),
        ),
    ]
    .spacing(4)
    .width(Length::Fill);

    let flip_header = text(snap.ui.tr("viewer.edit.flip"))
        .size(tokens.raw.font_size_sm)
        .color(tokens.text_muted)
        .wrapping(text::Wrapping::None);
    let flip_row = row![
        compact_icon_label_button(
            tokens,
            IconId::MirrorHorizontal,
            snap.ui.tr("viewer.edit.flip_h"),
            Some(snap.ui.tr("viewer.edit.flip_h")),
            snap.quick_edit.flip_h,
            enabled,
            UiMessage::QuickEdit(QuickEditMsg::Flip("h")),
        ),
        compact_icon_label_button(
            tokens,
            IconId::FlipV,
            snap.ui.tr("viewer.edit.flip_v"),
            Some(snap.ui.tr("viewer.edit.flip_v")),
            snap.quick_edit.flip_v,
            enabled,
            UiMessage::QuickEdit(QuickEditMsg::Flip("v")),
        ),
    ]
    .spacing(4)
    .width(Length::Fill);

    column![
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.edit.rotate"),
            column![rotate_header, rotate_row].spacing(8),
            snap.collapsed_cards.contains("edit.rotate"),
            UiMessage::ToggleWidgetCard("edit.rotate".to_string())
        ),
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.edit.flip"),
            column![flip_header, flip_row].spacing(8),
            snap.collapsed_cards.contains("edit.flip"),
            UiMessage::ToggleWidgetCard("edit.flip".to_string())
        ),
    ]
    .spacing(8)
    .width(Length::Fill)
    .into()
}

fn crop_tab_view<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    src_w: u32,
    src_h: u32,
    enabled: bool,
) -> Element<'a, UiMessage> {
    let header = section_header_with_reset(
        tokens,
        snap.ui.tr("viewer.edit.tab.crop"),
        snap.ui.tr("viewer.edit.reset_section.tip"),
        snap.quick_edit.is_crop_dirty(src_w, src_h),
        enabled,
        UiMessage::QuickEdit(QuickEditMsg::ResetSection("crop")),
    );
    let form = size_dimensions_form(
        tokens,
        &snap.crop_form,
        size_form_labels(snap),
        true,
        localize_presets(snap, CROP_PRESETS),
        enabled,
        |ev| UiMessage::QuickEdit(QuickEditMsg::CropForm(ev)),
    );
    widget_card_collapsible(
        tokens,
        snap.ui.tr("viewer.edit.tab.crop"),
        column![header, form].spacing(8),
        snap.collapsed_cards.contains("edit.crop"),
        UiMessage::ToggleWidgetCard("edit.crop".to_string()),
    )
}

fn resize_tab_view<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    src_w: u32,
    src_h: u32,
    enabled: bool,
) -> Element<'a, UiMessage> {
    let header = section_header_with_reset(
        tokens,
        snap.ui.tr("viewer.edit.tab.resize"),
        snap.ui.tr("viewer.edit.reset_section.tip"),
        snap.quick_edit.is_resize_dirty(src_w, src_h),
        enabled,
        UiMessage::QuickEdit(QuickEditMsg::ResetSection("resize")),
    );
    let form = size_dimensions_form(
        tokens,
        &snap.resize_form,
        size_form_labels(snap),
        false,
        localize_presets(snap, RESIZE_PRESETS),
        enabled,
        |ev| UiMessage::QuickEdit(QuickEditMsg::ResizeForm(ev)),
    );

    let scale_lbl = snap.ui.tr("viewer.edit.mode.scale");
    let fit_pad_lbl = snap.ui.tr("viewer.edit.mode.fit_pad");
    let add_pad_lbl = snap.ui.tr("viewer.edit.mode.add_pad");
    let mode_opts = vec![scale_lbl.clone(), fit_pad_lbl.clone(), add_pad_lbl.clone()];
    let selected_mode = match snap.quick_edit.fit_mode {
        EditFitMode::Scale => scale_lbl.clone(),
        EditFitMode::FitPad => fit_pad_lbl.clone(),
        EditFitMode::AddPad => add_pad_lbl.clone(),
    };
    let s_match = scale_lbl;
    let f_match = fit_pad_lbl;
    let mode_seg = segmented_group(tokens, &mode_opts, &selected_mode, enabled, move |picked| {
        let mode = if picked == s_match {
            EditFitMode::Scale
        } else if picked == f_match {
            EditFitMode::FitPad
        } else {
            EditFitMode::AddPad
        };
        UiMessage::QuickEdit(QuickEditMsg::SetFitMode(mode))
    });

    let mut col = column![
        header,
        form,
        divider(tokens),
        text(snap.ui.tr("viewer.edit.fit_mode"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        mode_seg,
    ]
    .spacing(8)
    .width(Length::Fill);

    if snap.quick_edit.fit_mode != EditFitMode::Scale {
        col = col.push(divider(tokens)).push(padding_options_view(tokens, snap, enabled));
    }

    let filter_opts = vec![
        FilterChoice { filter: EditResampleFilter::Lanczos3, label: snap.ui.tr("viewer.edit.filter.lanczos3") },
        FilterChoice { filter: EditResampleFilter::Triangle, label: snap.ui.tr("viewer.edit.filter.triangle") },
        FilterChoice { filter: EditResampleFilter::Nearest, label: snap.ui.tr("viewer.edit.filter.nearest") },
    ];
    let selected_filter = filter_opts.iter().find(|f| f.filter == snap.quick_edit.filter).cloned();
    let filter_picker = themed_pick_list(tokens, filter_opts, selected_filter, enabled, |c| {
        UiMessage::QuickEdit(QuickEditMsg::SetFilter(c.filter))
    });
    col = col.push(divider(tokens)).push(
        row![
            text(snap.ui.tr("viewer.edit.filter"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            filter_picker,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    );

    widget_card_collapsible(
        tokens,
        snap.ui.tr("viewer.edit.tab.resize"),
        col,
        snap.collapsed_cards.contains("edit.resize"),
        UiMessage::ToggleWidgetCard("edit.resize".to_string()),
    )
}

fn padding_options_view<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let mut col = column![
        text(snap.ui.tr("viewer.edit.padding"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(6)
    .width(Length::Fill);

    if snap.quick_edit.fit_mode == EditFitMode::AddPad {
        let uniform_row = row![
            text(snap.ui.tr("viewer.edit.pad_uniform"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            space::horizontal(),
            toggle_control(tokens, snap.quick_edit.pad_uniform, "", enabled, |u| {
                UiMessage::QuickEdit(QuickEditMsg::SetPadUniform(u))
            }),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);
        col = col.push(uniform_row);

        if snap.quick_edit.pad_uniform {
            col = col.push(labeled_number_input(
                tokens,
                snap.ui.tr("viewer.edit.pad_all"),
                &snap.pad_texts[0],
                enabled,
                |v| UiMessage::QuickEdit(QuickEditMsg::PadTextChanged(0, v)),
                UiMessage::QuickEdit(QuickEditMsg::PadTextSubmit(0)),
            ));
        } else {
            let top = labeled_number_input(
                tokens,
                snap.ui.tr("viewer.edit.pad_top"),
                &snap.pad_texts[0],
                enabled,
                |v| UiMessage::QuickEdit(QuickEditMsg::PadTextChanged(0, v)),
                UiMessage::QuickEdit(QuickEditMsg::PadTextSubmit(0)),
            );
            let right = labeled_number_input(
                tokens,
                snap.ui.tr("viewer.edit.pad_right"),
                &snap.pad_texts[1],
                enabled,
                |v| UiMessage::QuickEdit(QuickEditMsg::PadTextChanged(1, v)),
                UiMessage::QuickEdit(QuickEditMsg::PadTextSubmit(1)),
            );
            let bottom = labeled_number_input(
                tokens,
                snap.ui.tr("viewer.edit.pad_bottom"),
                &snap.pad_texts[2],
                enabled,
                |v| UiMessage::QuickEdit(QuickEditMsg::PadTextChanged(2, v)),
                UiMessage::QuickEdit(QuickEditMsg::PadTextSubmit(2)),
            );
            let left = labeled_number_input(
                tokens,
                snap.ui.tr("viewer.edit.pad_left"),
                &snap.pad_texts[3],
                enabled,
                |v| UiMessage::QuickEdit(QuickEditMsg::PadTextChanged(3, v)),
                UiMessage::QuickEdit(QuickEditMsg::PadTextSubmit(3)),
            );
            col = col.push(top).push(right).push(bottom).push(left);
        }
    } else if snap.quick_edit.fit_mode == EditFitMode::FitPad {
        let anchor_idx = QuickEditController::anchor_index(snap.quick_edit.anchor);
        let anchor_row = row![
            text(snap.ui.tr("viewer.edit.anchor"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            space::horizontal(),
            anchor_grid_3x3(tokens, anchor_idx, enabled, |idx| {
                let anchor = EditAnchor9::ALL.get(idx).copied().unwrap_or(EditAnchor9::Center);
                UiMessage::QuickEdit(QuickEditMsg::SetAnchor(anchor))
            }),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);
        col = col.push(anchor_row);
    }

    let tr_lbl = snap.ui.tr("viewer.edit.fill.transparent");
    let color_lbl = snap.ui.tr("viewer.edit.fill.color");
    let fill_opts = vec![tr_lbl.clone(), color_lbl.clone()];
    let selected_fill = if snap.quick_edit.pad_fill_transparent { tr_lbl.clone() } else { color_lbl };
    let tr_match = tr_lbl;
    let fill_seg = segmented_group(tokens, &fill_opts, &selected_fill, enabled, move |picked| {
        UiMessage::QuickEdit(QuickEditMsg::SetPadTransparent(picked == tr_match))
    });
    col = col.push(fill_seg);

    if !snap.quick_edit.pad_fill_transparent {
        col = col.push(color_picker_panel(
            tokens,
            snap.pad_draft_color,
            &snap.pad_hex_text,
            snap.ui.tr("viewer.edit.color_hex"),
            [snap.ui.tr("viewer.edit.color_r"), snap.ui.tr("viewer.edit.color_g"), snap.ui.tr("viewer.edit.color_b")],
            enabled,
            |ev| UiMessage::QuickEdit(QuickEditMsg::ColorPicker(ev)),
        ));
    }

    widget_card_collapsible(
        tokens,
        snap.ui.tr("viewer.edit.padding"),
        col,
        snap.collapsed_cards.contains("edit.padding"),
        UiMessage::ToggleWidgetCard("edit.padding".to_string()),
    )
}

fn quick_edit_footer<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    src_w: u32,
    src_h: u32,
    enabled: bool,
) -> Element<'a, UiMessage> {
    let (out_w, out_h) = snap.quick_edit.output_dimensions(src_w, src_h);
    let dirty = snap.quick_edit.is_dirty(src_w, src_h);
    let summary_text = format!("{}: {out_w} × {out_h} px", snap.ui.tr("viewer.edit.output"));
    let mut summary_row = row![
        text(summary_text).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);
    if dirty {
        summary_row = summary_row.push(
            text(snap.ui.tr("viewer.edit.edited"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.accent)
                .wrapping(text::Wrapping::None),
        );
    }

    let buttons = row![
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save_copy"),
            ButtonVariant::Secondary,
            enabled && dirty,
            UiMessage::QuickEdit(QuickEditMsg::SaveCopy),
        ),
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save"),
            ButtonVariant::Primary,
            enabled && dirty,
            UiMessage::QuickEdit(QuickEditMsg::SaveOverwrite),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    sidebar_footer_strip(column![summary_row, buttons].spacing(6).width(Length::Fill))
}

fn size_form_labels(snap: &UiSnapshot) -> SizeFormLabels {
    SizeFormLabels {
        xy: snap.ui.tr("viewer.edit.xy"),
        width: snap.ui.tr("viewer.edit.width"),
        height: snap.ui.tr("viewer.edit.height"),
        ratio: snap.ui.tr("viewer.edit.ratio"),
        presets: snap.ui.tr("viewer.edit.presets"),
        lock_tip: snap.ui.tr("viewer.edit.lock"),
        unlock_tip: snap.ui.tr("viewer.edit.unlock"),
        swap_tip: snap.ui.tr("viewer.edit.swap_ratio"),
        unit_px: snap.ui.tr("viewer.edit.unit_px"),
        unit_pct: snap.ui.tr("viewer.edit.unit_pct"),
    }
}

fn localize_presets(snap: &UiSnapshot, specs: &[SizePresetSpec]) -> Vec<SizePresetOption> {
    specs
        .iter()
        .map(|s| SizePresetOption {
            id: s.id.to_string(),
            label: s.label_key.map_or_else(|| s.label.to_string(), |k| snap.ui.tr(k)),
        })
        .collect()
}

fn gemini_dewatermark_body<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let gm = &snap.gemini;
    let action_strip = row![
        toolbar_icon_button(
            tokens,
            IconId::Undo,
            Some(snap.ui.tr("viewer.edit.undo")),
            false,
            enabled && snap.can_undo,
            UiMessage::Gemini(GeminiMsg::Undo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Redo,
            Some(snap.ui.tr("viewer.edit.redo")),
            false,
            enabled && snap.can_redo,
            UiMessage::Gemini(GeminiMsg::Redo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Eye,
            Some(snap.ui.tr("viewer.edit.compare")),
            snap.compare_original,
            enabled && gm.enabled && !gm.preview_baked,
            UiMessage::Gemini(GeminiMsg::ToggleCompare),
        ),
        space::horizontal(),
        toolbar_icon_button(
            tokens,
            IconId::RotateReset,
            Some(snap.ui.tr("viewer.edit.reset_all.tip")),
            false,
            enabled && gm.has_custom_params(),
            UiMessage::Gemini(GeminiMsg::Reset),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let enable_row = row![
        text(snap.ui.tr("viewer.gemini.enable"))
            .size(tokens.raw.font_size_md)
            .color(tokens.text)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, gm.enabled, "", enabled, |on| UiMessage::Gemini(GeminiMsg::SetEnabled(on))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let gpu_preview_row = row![
        text(snap.ui.tr("viewer.gemini.gpu_preview"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, gm.gpu_preview, "", enabled, |on| UiMessage::Gemini(GeminiMsg::SetGpuPreview(on))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let auto_lbl = snap.ui.tr("viewer.gemini.mode.auto");
    let inpaint_lbl = snap.ui.tr("viewer.gemini.mode.inpaint");
    let mode_opts = vec![auto_lbl.clone(), inpaint_lbl.clone()];
    let selected_mode = match gm.mode {
        GeminiModeKind::Auto => auto_lbl.clone(),
        GeminiModeKind::Inpaint => inpaint_lbl,
    };
    let auto_match = auto_lbl;
    let mode_seg = segmented_group(tokens, &mode_opts, &selected_mode, enabled, move |picked| {
        let mode = if picked == auto_match { GeminiModeKind::Auto } else { GeminiModeKind::Inpaint };
        UiMessage::Gemini(GeminiMsg::SetMode(mode))
    });

    let mode_section = column![
        text(snap.ui.tr("viewer.gemini.mode"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        mode_seg,
    ]
    .spacing(4)
    .width(Length::Fill);
    let mut col = column![
        action_strip,
        divider(tokens),
        enable_row,
        gpu_preview_row,
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.gemini.mode"),
            mode_section,
            snap.collapsed_cards.contains("gemini.mode"),
            UiMessage::ToggleWidgetCard("gemini.mode".to_string())
        ),
    ]
    .spacing(8)
    .width(Length::Fill);

    if gm.mode == GeminiModeKind::Auto {
        col = col.push(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.gemini.preset"),
            gemini_auto_options_section(tokens, snap, enabled),
            snap.collapsed_cards.contains("gemini.preset"),
            UiMessage::ToggleWidgetCard("gemini.preset".to_string()),
        ));
    }

    col = col
        .push(labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.gemini.strength"),
            format!("{}%", snap.gemini_draft_strength),
            f32::from(snap.gemini_draft_strength),
            0.0..=200.0,
            1.0,
            enabled,
            |v| UiMessage::Gemini(GeminiMsg::StrengthChanged(v.round().clamp(0.0, 200.0) as u8)),
            UiMessage::Gemini(GeminiMsg::StrengthRelease),
        ))
        .push(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.gemini.corner"),
            gemini_region_section(tokens, snap, enabled),
            snap.collapsed_cards.contains("gemini.region"),
            UiMessage::ToggleWidgetCard("gemini.region".to_string()),
        ));

    col.into()
}

fn gemini_auto_options_section<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let gm = &snap.gemini;
    let preset_opts: Vec<GeminiPresetChoice> = GeminiSizeKind::ALL
        .iter()
        .map(|&preset| GeminiPresetChoice { preset, label: snap.ui.tr(preset.label_key()) })
        .collect();
    let sel_preset = preset_opts.iter().find(|c| c.preset == gm.size_preset).cloned();
    let preset_picker = themed_pick_list(tokens, preset_opts, sel_preset, enabled, |c| {
        UiMessage::Gemini(GeminiMsg::SetSizePreset(c.preset))
    });

    let auto_detect_row = row![
        text(snap.ui.tr("viewer.gemini.auto_detect"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, gm.auto_detect, "", enabled, |v| UiMessage::Gemini(GeminiMsg::SetAutoDetect(v))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let force_row = row![
        text(snap.ui.tr("viewer.gemini.force"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, gm.force, "", enabled, |v| UiMessage::Gemini(GeminiMsg::SetForce(v))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let logo_slider = labeled_slider_row(
        tokens,
        snap.ui.tr("viewer.gemini.logo_value"),
        snap.gemini_draft_logo_value.to_string(),
        f32::from(snap.gemini_draft_logo_value),
        128.0..=255.0,
        1.0,
        enabled,
        |v| UiMessage::Gemini(GeminiMsg::LogoValueChanged(v.round().clamp(128.0, 255.0) as u8)),
        UiMessage::Gemini(GeminiMsg::LogoValueRelease),
    );

    let alpha_slider = labeled_slider_row(
        tokens,
        snap.ui.tr("viewer.gemini.alpha_scale"),
        format!("{}%", snap.gemini_draft_alpha_scale),
        f32::from(snap.gemini_draft_alpha_scale),
        25.0..=250.0,
        1.0,
        enabled,
        |v| UiMessage::Gemini(GeminiMsg::AlphaScaleChanged(v.round().clamp(25.0, 250.0) as u16)),
        UiMessage::Gemini(GeminiMsg::AlphaScaleRelease),
    );

    let pass_opts = vec!["1".to_string(), "2".to_string(), "3".to_string()];
    let sel_pass = gm.passes.clamp(1, 3).to_string();
    let pass_seg = segmented_group(tokens, &pass_opts, &sel_pass, enabled, |picked| {
        let p = picked.parse::<u8>().unwrap_or(1).clamp(1, 3);
        UiMessage::Gemini(GeminiMsg::SetPasses(p))
    });
    let passes_row = row![
        text(snap.ui.tr("viewer.gemini.passes"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        pass_seg,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let mut sec = column![].spacing(8).width(Length::Fill);
    if gm.auto_region {
        sec = sec.push(
            column![
                text(snap.ui.tr("viewer.gemini.preset"))
                    .size(tokens.raw.font_size_sm)
                    .color(tokens.text_muted)
                    .wrapping(text::Wrapping::None),
                preset_picker,
            ]
            .spacing(4)
            .width(Length::Fill),
        );
    }
    sec.push(auto_detect_row).push(force_row).push(logo_slider).push(alpha_slider).push(passes_row).into()
}

fn gemini_region_section<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let gm = &snap.gemini;
    let corner_opts = vec![
        CornerChoice { corner: GeminiCornerKind::BottomRight, label: snap.ui.tr("viewer.gemini.corner.br") },
        CornerChoice { corner: GeminiCornerKind::BottomLeft, label: snap.ui.tr("viewer.gemini.corner.bl") },
        CornerChoice { corner: GeminiCornerKind::TopRight, label: snap.ui.tr("viewer.gemini.corner.tr") },
        CornerChoice { corner: GeminiCornerKind::TopLeft, label: snap.ui.tr("viewer.gemini.corner.tl") },
    ];
    let selected_corner = corner_opts.iter().find(|c| c.corner == gm.corner).cloned();
    let corner_picker = themed_pick_list(tokens, corner_opts, selected_corner, enabled, |c| {
        UiMessage::Gemini(GeminiMsg::SetCorner(c.corner))
    });
    let corner_row = row![
        text(snap.ui.tr("viewer.gemini.corner"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        corner_picker,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let ox_slider = labeled_slider_row(
        tokens,
        snap.ui.tr("viewer.gemini.offset_x"),
        format!("{:+} px", snap.gemini_draft_offset_x),
        snap.gemini_draft_offset_x as f32,
        -256.0..=256.0,
        1.0,
        enabled,
        |v| UiMessage::Gemini(GeminiMsg::OffsetXChanged(v.round().clamp(-256.0, 256.0) as i32)),
        UiMessage::Gemini(GeminiMsg::OffsetXRelease),
    );
    let oy_slider = labeled_slider_row(
        tokens,
        snap.ui.tr("viewer.gemini.offset_y"),
        format!("{:+} px", snap.gemini_draft_offset_y),
        snap.gemini_draft_offset_y as f32,
        -256.0..=256.0,
        1.0,
        enabled,
        |v| UiMessage::Gemini(GeminiMsg::OffsetYChanged(v.round().clamp(-256.0, 256.0) as i32)),
        UiMessage::Gemini(GeminiMsg::OffsetYRelease),
    );

    let auto_region_row = row![
        text(snap.ui.tr("viewer.gemini.auto_region"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, gm.auto_region, "", enabled, |v| UiMessage::Gemini(GeminiMsg::SetAutoRegion(v))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let show_box_row = row![
        text(snap.ui.tr("viewer.gemini.show_region"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, gm.show_region, "", enabled, |v| UiMessage::Gemini(GeminiMsg::SetShowRegion(v))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let mut sec = column![auto_region_row, show_box_row].spacing(8).width(Length::Fill);

    if gm.auto_region {
        sec = sec.push(divider(tokens)).push(corner_row).push(ox_slider).push(oy_slider);
    } else {
        let (img_w, img_h) = snap.viewer.image.as_ref().map_or((1024, 1024), |i| (i.width.max(8), i.height.max(8)));
        let mut live_params = gm.to_params();
        live_params.offset_x = snap.gemini_draft_offset_x;
        live_params.offset_y = snap.gemini_draft_offset_y;
        live_params.size_px = snap.gemini_draft_size;
        live_params.margin_x = snap.gemini_draft_mx;
        live_params.margin_y = snap.gemini_draft_my;
        let roi = snap
            .gemini_draft_rect
            .unwrap_or_else(|| photon_image_viewer_engine::compute_gemini_roi(img_w, img_h, &live_params));

        let max_x = img_w.saturating_sub(roi.width).max(1);
        let max_y = img_h.saturating_sub(roi.height).max(1);
        let max_w = img_w.clamp(16, 1024);
        let max_h = img_h.clamp(16, 1024);

        let rx_s = labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.gemini.rect_x"),
            format!("{} px", roi.x),
            roi.x.min(max_x) as f32,
            0.0..=max_x as f32,
            1.0,
            enabled,
            move |v| UiMessage::Gemini(GeminiMsg::RectXChanged(v.round().clamp(0.0, max_x as f32) as u32)),
            UiMessage::Gemini(GeminiMsg::RectRelease),
        );
        let ry_s = labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.gemini.rect_y"),
            format!("{} px", roi.y),
            roi.y.min(max_y) as f32,
            0.0..=max_y as f32,
            1.0,
            enabled,
            move |v| UiMessage::Gemini(GeminiMsg::RectYChanged(v.round().clamp(0.0, max_y as f32) as u32)),
            UiMessage::Gemini(GeminiMsg::RectRelease),
        );
        let rw_s = labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.gemini.rect_w"),
            format!("{} px", roi.width),
            roi.width.clamp(8, max_w) as f32,
            8.0..=max_w as f32,
            1.0,
            enabled,
            move |v| UiMessage::Gemini(GeminiMsg::RectWidthChanged(v.round().clamp(8.0, max_w as f32) as u32)),
            UiMessage::Gemini(GeminiMsg::RectRelease),
        );
        let rh_s = labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.gemini.rect_h"),
            format!("{} px", roi.height),
            roi.height.clamp(8, max_h) as f32,
            8.0..=max_h as f32,
            1.0,
            enabled,
            move |v| UiMessage::Gemini(GeminiMsg::RectHeightChanged(v.round().clamp(8.0, max_h as f32) as u32)),
            UiMessage::Gemini(GeminiMsg::RectRelease),
        );
        sec = sec.push(divider(tokens)).push(rx_s).push(ry_s).push(rw_s).push(rh_s);
    }

    sec.into()
}

fn gemini_dewatermark_footer<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    src_w: u32,
    src_h: u32,
    enabled: bool,
) -> Element<'a, UiMessage> {
    let mut live_params = snap.gemini.to_params();
    live_params.offset_x = snap.gemini_draft_offset_x;
    live_params.offset_y = snap.gemini_draft_offset_y;
    live_params.size_px = snap.gemini_draft_size;
    live_params.margin_x = snap.gemini_draft_mx;
    live_params.margin_y = snap.gemini_draft_my;
    let roi = snap.gemini_draft_rect.unwrap_or_else(|| {
        snap.gemini_report
            .filter(|r| snap.gemini.enabled && !snap.gemini.preview_baked && (r.applied || r.detected))
            .map_or_else(|| photon_image_viewer_engine::compute_gemini_roi(src_w, src_h, &live_params), |r| r.rect)
    });

    let summary =
        format!("{}: {}×{} @ ({}, {})", snap.ui.tr("viewer.gemini.roi_info"), roi.width, roi.height, roi.x, roi.y);
    let mut summary_row = row![
        text(summary).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    if snap.gemini.enabled
        && !snap.gemini.preview_baked
        && let Some(rep) = snap.gemini_report
    {
        let (status_txt, status_col) = if rep.applied {
            (format!("{} ({})", snap.ui.tr("viewer.gemini.status.applied"), rep.resolved_size.id()), tokens.accent)
        } else if rep.detected {
            (format!("{} ({:.0})", snap.ui.tr("viewer.gemini.status.detected"), rep.score), tokens.accent)
        } else {
            (snap.ui.tr("viewer.gemini.status.not_detected"), tokens.text_muted)
        };
        summary_row = summary_row
            .push(text(status_txt).size(tokens.raw.font_size_sm).color(status_col).wrapping(text::Wrapping::None));
    }

    let can_save = enabled && snap.gemini.enabled && !snap.gemini.preview_baked;
    let buttons = row![
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save_copy"),
            ButtonVariant::Secondary,
            can_save,
            UiMessage::Gemini(GeminiMsg::SaveCopy),
        ),
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save"),
            ButtonVariant::Primary,
            can_save,
            UiMessage::Gemini(GeminiMsg::SaveOverwrite),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    sidebar_footer_strip(column![summary_row, buttons].spacing(6).width(Length::Fill))
}
