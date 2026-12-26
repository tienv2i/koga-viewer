//! Sidebar UI panels for Background Remover (`rembg`) and Multi-Region Watermark Remover (`L6`).

use std::fmt;

use iced::widget::{column, row, space, text};
use iced::{Alignment, Element, Length};
use photon_image_viewer_engine::{
    BgEngineKind, BgOutputKind, BgPreviewKind, ButtonVariant, IconId, LAMA_APPROX_SIZE_MB, RembgModelKind,
    WatermarkMethodKind, WatermarkShapeKind,
};
use photon_image_viewer_ui_iced_kit::kit::{
    divider, segmented_group, themed_pick_list, toggle_control, toolbar_icon_button, widget_card_collapsible,
};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{
    color_picker_panel, compact_icon_label_button, labeled_slider_row, sidebar_footer_strip, standard_action_button,
};
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;

use crate::snapshot::{BgRemoveMsg, UiMessage, UiSnapshot, WatermarkMsg};

#[derive(Clone, Debug, PartialEq, Eq)]
struct RembgModelChoice {
    model: RembgModelKind,
    label: String,
}

impl fmt::Display for RembgModelChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WatermarkMethodChoice {
    method: WatermarkMethodKind,
    label: String,
}

impl fmt::Display for WatermarkMethodChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

pub fn bg_remove_body<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let bg = &snap.bg_remove;
    let action_strip = row![
        toolbar_icon_button(
            tokens,
            IconId::Undo,
            Some(snap.ui.tr("viewer.edit.undo")),
            false,
            enabled && snap.can_undo,
            UiMessage::BgRemove(BgRemoveMsg::Undo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Redo,
            Some(snap.ui.tr("viewer.edit.redo")),
            false,
            enabled && snap.can_redo,
            UiMessage::BgRemove(BgRemoveMsg::Redo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Eye,
            Some(snap.ui.tr("viewer.edit.compare")),
            snap.compare_original,
            enabled && bg.enabled && !bg.preview_baked && (bg.engine != BgEngineKind::Onnx || snap.bg_model_downloaded),
            UiMessage::BgRemove(BgRemoveMsg::ToggleCompare),
        ),
        space::horizontal(),
        toolbar_icon_button(
            tokens,
            IconId::RotateReset,
            Some(snap.ui.tr("viewer.edit.reset_all.tip")),
            false,
            enabled && bg.has_custom_params(),
            UiMessage::BgRemove(BgRemoveMsg::Reset),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let enable_row = row![
        text(snap.ui.tr("viewer.bg.enable"))
            .size(tokens.raw.font_size_md)
            .color(tokens.text)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, bg.enabled, "", enabled, |on| UiMessage::BgRemove(BgRemoveMsg::SetEnabled(on))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    // Engine selector: Smart Auto | Color Key | AI (ONNX)
    let smart_lbl = snap.ui.tr("viewer.bg.engine.smart");
    let chroma_lbl = snap.ui.tr("viewer.bg.engine.chroma");
    let onnx_lbl = snap.ui.tr("viewer.bg.engine.onnx");
    let eng_opts = vec![smart_lbl.clone(), chroma_lbl.clone(), onnx_lbl.clone()];
    let sel_eng = match bg.engine {
        BgEngineKind::SmartAuto => smart_lbl.clone(),
        BgEngineKind::ColorKey => chroma_lbl.clone(),
        BgEngineKind::Onnx => onnx_lbl,
    };
    let s_m = smart_lbl;
    let c_m = chroma_lbl;
    let engine_seg = segmented_group(tokens, &eng_opts, &sel_eng, enabled, move |picked| {
        let e = if picked == s_m {
            BgEngineKind::SmartAuto
        } else if picked == c_m {
            BgEngineKind::ColorKey
        } else {
            BgEngineKind::Onnx
        };
        UiMessage::BgRemove(BgRemoveMsg::SetEngine(e))
    });

    let engine_section = column![
        text(snap.ui.tr("viewer.bg.engine"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        engine_seg,
    ]
    .spacing(4)
    .width(Length::Fill);

    let mut col = column![
        action_strip,
        divider(tokens),
        enable_row,
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.bg.engine"),
            engine_section,
            snap.collapsed_cards.contains("bg.engine"),
            UiMessage::ToggleWidgetCard("bg.engine".to_string())
        )
    ]
    .spacing(8)
    .width(Length::Fill);

    if bg.engine == BgEngineKind::Onnx {
        let model_opts: Vec<RembgModelChoice> =
            RembgModelKind::ALL.iter().map(|&m| RembgModelChoice { model: m, label: m.as_str().to_string() }).collect();
        let sel_m = model_opts.iter().find(|m| m.model == bg.rembg_model).cloned();
        let picker = themed_pick_list(tokens, model_opts, sel_m, enabled && !snap.bg_model_downloading, |c| {
            UiMessage::BgRemove(BgRemoveMsg::SetRembgModel(c.model))
        });
        let size_mb = bg.rembg_model.approx_size_mb();
        let model_header = row![
            text(snap.ui.tr("viewer.bg.model"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            space::horizontal(),
            text(format!("{size_mb} MB"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let status_text = if snap.bg_model_downloading {
            snap.ui.tr("viewer.bg.model_downloading").replace("{model}", bg.rembg_model.as_str())
        } else if snap.bg_model_downloaded {
            snap.ui.tr("viewer.bg.model_ready")
        } else {
            snap.ui.tr("viewer.bg.model_missing")
        };
        let status_color =
            if snap.bg_model_downloading || snap.bg_model_downloaded { tokens.accent } else { tokens.text_muted };
        let mut status_row = row![
            text(status_text).size(tokens.raw.font_size_sm).color(status_color).wrapping(text::Wrapping::None),
            space::horizontal(),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        if snap.bg_model_downloaded && !snap.bg_model_downloading {
            status_row = status_row.push(toolbar_icon_button(
                tokens,
                IconId::Trash,
                Some(snap.ui.tr("viewer.bg.model_delete")),
                false,
                enabled,
                UiMessage::BgRemove(BgRemoveMsg::DeleteModel),
            ));
        }

        let mut model_card = column![
            column![model_header, picker].spacing(4).width(Length::Fill),
            status_row,
            text(snap.bg_models_dir.as_str())
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(6)
        .width(Length::Fill);

        if !snap.bg_model_downloaded {
            let dl_label = snap.ui.tr("viewer.bg.model_download").replace("{size}", &size_mb.to_string());
            model_card = model_card.push(standard_action_button(
                tokens,
                dl_label,
                ButtonVariant::Secondary,
                enabled && !snap.bg_model_downloading,
                UiMessage::BgRemove(BgRemoveMsg::DownloadModel),
            ));
        }
        if let Some(err) = &snap.bg_error {
            model_card = model_card.push(text(err.as_str()).size(tokens.raw.font_size_sm).color(tokens.danger));
        }
        col = col.push(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.bg.model"),
            model_card,
            snap.collapsed_cards.contains("bg.model"),
            UiMessage::ToggleWidgetCard("bg.model".to_string()),
        ));
    } else {
        let mut matte_group = column![labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.bg.tolerance"),
            format!("{}%", snap.bg_draft_tolerance),
            f32::from(snap.bg_draft_tolerance),
            1.0..=100.0,
            1.0,
            enabled,
            |v| UiMessage::BgRemove(BgRemoveMsg::ToleranceChanged(v.round().clamp(1.0, 100.0) as u8)),
            UiMessage::BgRemove(BgRemoveMsg::ToleranceRelease),
        )]
        .spacing(8)
        .width(Length::Fill);
        if bg.engine == BgEngineKind::ColorKey {
            matte_group = matte_group.push(
                column![
                    text(snap.ui.tr("viewer.bg.key_color"))
                        .size(tokens.raw.font_size_sm)
                        .color(tokens.text_muted)
                        .wrapping(text::Wrapping::None),
                    color_picker_panel(
                        tokens,
                        snap.bg_draft_key_color,
                        &snap.bg_key_hex,
                        snap.ui.tr("viewer.edit.color_hex"),
                        [
                            snap.ui.tr("viewer.edit.color_r"),
                            snap.ui.tr("viewer.edit.color_g"),
                            snap.ui.tr("viewer.edit.color_b"),
                        ],
                        enabled,
                        |ev| UiMessage::BgRemove(BgRemoveMsg::KeyColorPicker(ev)),
                    ),
                ]
                .spacing(4)
                .width(Length::Fill),
            );
        }
        matte_group = matte_group.push(
            row![
                text(snap.ui.tr("viewer.bg.contiguous"))
                    .size(tokens.raw.font_size_sm)
                    .color(tokens.text_muted)
                    .wrapping(text::Wrapping::None),
                space::horizontal(),
                toggle_control(tokens, bg.contiguous, "", enabled, |v| {
                    UiMessage::BgRemove(BgRemoveMsg::SetContiguous(v))
                }),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
        );
        col = col.push(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.bg.matte"),
            matte_group,
            snap.collapsed_cards.contains("bg.matte"),
            UiMessage::ToggleWidgetCard("bg.matte".to_string()),
        ));
    }

    // Refinement: Edge Feather, Edge Shrink/Expand, Invert Mask
    let refine_group = column![
        labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.bg.feather"),
            format!("{} px", snap.bg_draft_feather),
            f32::from(snap.bg_draft_feather),
            0.0..=20.0,
            1.0,
            enabled,
            |v| UiMessage::BgRemove(BgRemoveMsg::FeatherChanged(v.round().clamp(0.0, 20.0) as u8)),
            UiMessage::BgRemove(BgRemoveMsg::FeatherRelease),
        ),
        labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.bg.edge_shift"),
            format!("{:+} px", snap.bg_draft_edge_shift),
            f32::from(snap.bg_draft_edge_shift),
            -10.0..=10.0,
            1.0,
            enabled,
            |v| UiMessage::BgRemove(BgRemoveMsg::EdgeShiftChanged(v.round().clamp(-10.0, 10.0) as i8)),
            UiMessage::BgRemove(BgRemoveMsg::EdgeShiftRelease),
        ),
        row![
            text(snap.ui.tr("viewer.bg.invert"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            space::horizontal(),
            toggle_control(tokens, bg.invert_mask, "", enabled, |v| {
                UiMessage::BgRemove(BgRemoveMsg::SetInvertMask(v))
            }),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);
    col = col.push(widget_card_collapsible(
        tokens,
        snap.ui.tr("viewer.bg.refine"),
        refine_group,
        snap.collapsed_cards.contains("bg.refine"),
        UiMessage::ToggleWidgetCard("bg.refine".to_string()),
    ));

    // Output Background: Transparent | Color | Blur
    let tr_lbl = snap.ui.tr("viewer.bg.output.transparent");
    let sol_lbl = snap.ui.tr("viewer.bg.output.solid");
    let blur_lbl = snap.ui.tr("viewer.bg.output.blur");
    let out_opts = vec![tr_lbl.clone(), sol_lbl.clone(), blur_lbl.clone()];
    let sel_out = match bg.output_mode {
        BgOutputKind::Transparent => tr_lbl.clone(),
        BgOutputKind::SolidColor => sol_lbl.clone(),
        BgOutputKind::BlurBackground => blur_lbl,
    };
    let t_m = tr_lbl;
    let s2_m = sol_lbl;
    let out_seg = segmented_group(tokens, &out_opts, &sel_out, enabled, move |picked| {
        let m = if picked == t_m {
            BgOutputKind::Transparent
        } else if picked == s2_m {
            BgOutputKind::SolidColor
        } else {
            BgOutputKind::BlurBackground
        };
        UiMessage::BgRemove(BgRemoveMsg::SetOutputMode(m))
    });

    let mut out_group = column![
        text(snap.ui.tr("viewer.bg.output"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        out_seg,
    ]
    .spacing(4)
    .width(Length::Fill);

    if bg.output_mode == BgOutputKind::SolidColor {
        out_group = out_group.push(color_picker_panel(
            tokens,
            snap.bg_draft_replace_color,
            &snap.bg_replace_hex,
            snap.ui.tr("viewer.edit.color_hex"),
            [snap.ui.tr("viewer.edit.color_r"), snap.ui.tr("viewer.edit.color_g"), snap.ui.tr("viewer.edit.color_b")],
            enabled,
            |ev| UiMessage::BgRemove(BgRemoveMsg::ReplaceColorPicker(ev)),
        ));
    } else if bg.output_mode == BgOutputKind::BlurBackground {
        out_group = out_group.push(labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.bg.blur_radius"),
            format!("{} px", snap.bg_draft_blur),
            f32::from(snap.bg_draft_blur),
            1.0..=30.0,
            1.0,
            enabled,
            |v| UiMessage::BgRemove(BgRemoveMsg::BlurRadiusChanged(v.round().clamp(1.0, 30.0) as u8)),
            UiMessage::BgRemove(BgRemoveMsg::BlurRadiusRelease),
        ));
    }

    // Preview Mode: Result | Alpha Mask
    let comp_lbl = snap.ui.tr("viewer.bg.preview.composite");
    let mask_lbl = snap.ui.tr("viewer.bg.preview.mask");
    let prev_opts = vec![comp_lbl.clone(), mask_lbl.clone()];
    let sel_prev = match bg.preview_mode {
        BgPreviewKind::Composite => comp_lbl.clone(),
        BgPreviewKind::AlphaMask => mask_lbl,
    };
    let cm = comp_lbl;
    let prev_seg = segmented_group(tokens, &prev_opts, &sel_prev, enabled, move |picked| {
        let m = if picked == cm { BgPreviewKind::Composite } else { BgPreviewKind::AlphaMask };
        UiMessage::BgRemove(BgRemoveMsg::SetPreviewMode(m))
    });
    let prev_group = column![
        text(snap.ui.tr("viewer.bg.preview"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        prev_seg,
    ]
    .spacing(4)
    .width(Length::Fill);

    col = col
        .push(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.bg.output"),
            out_group,
            snap.collapsed_cards.contains("bg.output"),
            UiMessage::ToggleWidgetCard("bg.output".to_string()),
        ))
        .push(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.bg.preview"),
            prev_group,
            snap.collapsed_cards.contains("bg.preview"),
            UiMessage::ToggleWidgetCard("bg.preview".to_string()),
        ));

    col.into()
}

pub fn bg_remove_footer<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let eng_text = match snap.bg_remove.engine {
        BgEngineKind::SmartAuto => snap.ui.tr("viewer.bg.engine.smart"),
        BgEngineKind::ColorKey => snap.ui.tr("viewer.bg.engine.chroma"),
        BgEngineKind::Onnx => format!("ONNX • {}", snap.bg_remove.rembg_model.as_str()),
    };
    let summary = row![
        text(eng_text).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let onnx_ready = snap.bg_remove.engine != BgEngineKind::Onnx || snap.bg_model_downloaded;
    let can_save = enabled && snap.bg_remove.enabled && onnx_ready && !snap.bg_remove.preview_baked;
    let buttons = row![
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save_copy"),
            ButtonVariant::Secondary,
            can_save,
            UiMessage::BgRemove(BgRemoveMsg::SaveCopy),
        ),
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save"),
            ButtonVariant::Primary,
            can_save,
            UiMessage::BgRemove(BgRemoveMsg::SaveOverwrite),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    sidebar_footer_strip(column![summary, buttons].spacing(6).width(Length::Fill))
}

pub fn watermark_body<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let wm = &snap.watermark;
    let action_strip = row![
        toolbar_icon_button(
            tokens,
            IconId::Undo,
            Some(snap.ui.tr("viewer.edit.undo")),
            false,
            enabled && snap.can_undo,
            UiMessage::Watermark(WatermarkMsg::Undo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Redo,
            Some(snap.ui.tr("viewer.edit.redo")),
            false,
            enabled && snap.can_redo,
            UiMessage::Watermark(WatermarkMsg::Redo),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Eye,
            Some(snap.ui.tr("viewer.edit.compare")),
            snap.compare_original,
            enabled && wm.enabled && !wm.preview_baked && !wm.regions.is_empty(),
            UiMessage::Watermark(WatermarkMsg::ToggleCompare),
        ),
        space::horizontal(),
        toolbar_icon_button(
            tokens,
            IconId::RotateReset,
            Some(snap.ui.tr("viewer.edit.reset_all.tip")),
            false,
            enabled && wm.has_custom_params(),
            UiMessage::Watermark(WatermarkMsg::Reset),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let enable_row = row![
        text(snap.ui.tr("viewer.wm.enable"))
            .size(tokens.raw.font_size_md)
            .color(tokens.text)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        toggle_control(tokens, wm.enabled, "", enabled, |on| UiMessage::Watermark(WatermarkMsg::SetEnabled(on))),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    // Multi-Region controls
    let reg_btns = row![
        compact_icon_label_button(
            tokens,
            IconId::Plus,
            snap.ui.tr("viewer.wm.add_region"),
            None,
            false,
            enabled,
            UiMessage::Watermark(WatermarkMsg::AddRegion),
        ),
        compact_icon_label_button(
            tokens,
            IconId::Trash,
            snap.ui.tr("viewer.wm.clear_all"),
            None,
            false,
            enabled && !wm.regions.is_empty(),
            UiMessage::Watermark(WatermarkMsg::ClearRegions),
        ),
    ]
    .spacing(4)
    .width(Length::Fill);

    let mut reg_list = column![].spacing(4).width(Length::Fill);
    if snap.wm_draft_regions.is_empty() {
        reg_list = reg_list
            .push(text(snap.ui.tr("viewer.wm.no_regions")).size(tokens.raw.font_size_sm).color(tokens.text_muted));
    } else {
        for (idx, reg) in snap.wm_draft_regions.iter().enumerate() {
            let selected = wm.selected_index == Some(idx);
            let lbl = format!(
                "{} ({}×{})",
                snap.ui.tr("viewer.wm.region_item").replace("{n}", &(idx + 1).to_string()),
                reg.width,
                reg.height
            );
            let item = row![
                compact_icon_label_button(
                    tokens,
                    IconId::Crop,
                    lbl,
                    None,
                    selected,
                    enabled,
                    UiMessage::Watermark(WatermarkMsg::SelectRegion(idx)),
                ),
                toolbar_icon_button(
                    tokens,
                    IconId::Close,
                    None,
                    false,
                    enabled,
                    UiMessage::Watermark(WatermarkMsg::RemoveRegion(idx)),
                ),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .width(Length::Fill);
            reg_list = reg_list.push(item);
        }
    }

    let mut reg_card = column![reg_btns, reg_list].spacing(6).width(Length::Fill);

    if let Some(sel_idx) = wm.selected_index
        && let Some(reg) = snap.wm_draft_regions.get(sel_idx)
    {
        let rect_lbl = snap.ui.tr("viewer.wm.shape.rect");
        let ell_lbl = snap.ui.tr("viewer.wm.shape.ellipse");
        let shape_opts = vec![rect_lbl.clone(), ell_lbl.clone()];
        let sel_shape = match reg.shape {
            WatermarkShapeKind::Rectangle => rect_lbl.clone(),
            WatermarkShapeKind::Ellipse => ell_lbl,
        };
        let rm = rect_lbl;
        let shape_seg = segmented_group(tokens, &shape_opts, &sel_shape, enabled, move |picked| {
            let s = if picked == rm { WatermarkShapeKind::Rectangle } else { WatermarkShapeKind::Ellipse };
            UiMessage::Watermark(WatermarkMsg::SetRegionShape(s))
        });
        reg_card = reg_card.push(
            column![
                text(snap.ui.tr("viewer.wm.shape"))
                    .size(tokens.raw.font_size_sm)
                    .color(tokens.text_muted)
                    .wrapping(text::Wrapping::None),
                shape_seg,
            ]
            .spacing(4)
            .width(Length::Fill),
        );
    }

    let mut col = column![
        action_strip,
        divider(tokens),
        enable_row,
        widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.wm.regions"),
            reg_card,
            snap.collapsed_cards.contains("wm.regions"),
            UiMessage::ToggleWidgetCard("wm.regions".to_string())
        ),
    ]
    .spacing(8)
    .width(Length::Fill);

    // Method selector: Smart Inpaint | Auto Detect | Clone Patch | AI Inpaint (LaMa)
    let method_opts: Vec<WatermarkMethodChoice> = WatermarkMethodKind::ALL
        .iter()
        .map(|&m| WatermarkMethodChoice { method: m, label: snap.ui.tr(m.label_key()) })
        .collect();
    let sel_method = method_opts.iter().find(|c| c.method == wm.method).cloned();
    let method_picker = themed_pick_list(tokens, method_opts, sel_method, enabled && !snap.wm_lama_downloading, |c| {
        UiMessage::Watermark(WatermarkMsg::SetMethod(c.method))
    });

    let mut method_group = column![
        column![
            text(snap.ui.tr("viewer.wm.method"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            method_picker,
        ]
        .spacing(4)
        .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);

    let mut lama_model_card: Option<Element<'a, UiMessage>> = None;
    if wm.method == WatermarkMethodKind::AiInpaint {
        let lama_header = row![
            text(snap.ui.tr("viewer.wm.lama_title"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            space::horizontal(),
            text(format!("{LAMA_APPROX_SIZE_MB} MB"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);
        let status_text = if snap.wm_lama_downloading {
            snap.ui.tr("viewer.bg.model_downloading").replace("{model}", "LaMa")
        } else if snap.wm_lama_downloaded {
            snap.ui.tr("viewer.bg.model_ready")
        } else {
            snap.ui.tr("viewer.bg.model_missing")
        };
        let status_color =
            if snap.wm_lama_downloading || snap.wm_lama_downloaded { tokens.accent } else { tokens.text_muted };
        let mut status_row = row![
            text(status_text).size(tokens.raw.font_size_sm).color(status_color).wrapping(text::Wrapping::None),
            space::horizontal(),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        if snap.wm_lama_downloaded && !snap.wm_lama_downloading {
            status_row = status_row.push(toolbar_icon_button(
                tokens,
                IconId::Trash,
                Some(snap.ui.tr("viewer.bg.model_delete")),
                false,
                enabled,
                UiMessage::Watermark(WatermarkMsg::DeleteLama),
            ));
        }
        let mut lama_card = column![
            lama_header,
            status_row,
            text(snap.bg_models_dir.as_str())
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(6)
        .width(Length::Fill);
        if !snap.wm_lama_downloaded {
            let dl_label = snap.ui.tr("viewer.bg.model_download").replace("{size}", &LAMA_APPROX_SIZE_MB.to_string());
            lama_card = lama_card.push(standard_action_button(
                tokens,
                dl_label,
                ButtonVariant::Secondary,
                enabled && !snap.wm_lama_downloading,
                UiMessage::Watermark(WatermarkMsg::DownloadLama),
            ));
        }
        if let Some(err) = &snap.wm_error {
            lama_card = lama_card.push(text(err.as_str()).size(tokens.raw.font_size_sm).color(tokens.danger));
        }
        lama_model_card = Some(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.wm.model"),
            lama_card,
            snap.collapsed_cards.contains("wm.model"),
            UiMessage::ToggleWidgetCard("wm.model".to_string()),
        ));
    }

    method_group = method_group
        .push(labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.wm.strength"),
            format!("{}%", snap.wm_draft_strength),
            f32::from(snap.wm_draft_strength),
            0.0..=100.0,
            1.0,
            enabled,
            |v| UiMessage::Watermark(WatermarkMsg::StrengthChanged(v.round().clamp(0.0, 100.0) as u8)),
            UiMessage::Watermark(WatermarkMsg::StrengthRelease),
        ))
        .push(labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.wm.feather"),
            format!("{} px", snap.wm_draft_feather),
            f32::from(snap.wm_draft_feather),
            0.0..=24.0,
            1.0,
            enabled,
            |v| UiMessage::Watermark(WatermarkMsg::FeatherChanged(v.round().clamp(0.0, 24.0) as u8)),
            UiMessage::Watermark(WatermarkMsg::FeatherRelease),
        ));

    if wm.method == WatermarkMethodKind::AutoDetect {
        method_group = method_group.push(labeled_slider_row(
            tokens,
            snap.ui.tr("viewer.wm.sensitivity"),
            format!("{}%", snap.wm_draft_sensitivity),
            f32::from(snap.wm_draft_sensitivity),
            1.0..=100.0,
            1.0,
            enabled,
            |v| UiMessage::Watermark(WatermarkMsg::SensitivityChanged(v.round().clamp(1.0, 100.0) as u8)),
            UiMessage::Watermark(WatermarkMsg::SensitivityRelease),
        ));
    }

    method_group = method_group.push(
        row![
            text(snap.ui.tr("viewer.wm.show_boxes"))
                .size(tokens.raw.font_size_sm)
                .color(tokens.text_muted)
                .wrapping(text::Wrapping::None),
            space::horizontal(),
            toggle_control(tokens, wm.show_boxes, "", enabled, |v| {
                UiMessage::Watermark(WatermarkMsg::SetShowBoxes(v))
            }),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill),
    );

    col = col.push(widget_card_collapsible(
        tokens,
        snap.ui.tr("viewer.wm.method"),
        method_group,
        snap.collapsed_cards.contains("wm.method"),
        UiMessage::ToggleWidgetCard("wm.method".to_string()),
    ));
    if let Some(card) = lama_model_card {
        col = col.push(card);
    }

    col.into()
}

pub fn watermark_footer<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let n = snap.wm_draft_regions.len();
    let count_lbl = snap.ui.tr("viewer.wm.footer_count").replace("{n}", &n.to_string());
    let summary = row![
        text(count_lbl).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let lama_ready = snap.watermark.method != WatermarkMethodKind::AiInpaint || snap.wm_lama_downloaded;
    let can_save = enabled && snap.watermark.enabled && n > 0 && lama_ready;
    let buttons = row![
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save_copy"),
            ButtonVariant::Secondary,
            can_save,
            UiMessage::Watermark(WatermarkMsg::SaveCopy),
        ),
        standard_action_button(
            tokens,
            snap.ui.tr("viewer.edit.save"),
            ButtonVariant::Primary,
            can_save,
            UiMessage::Watermark(WatermarkMsg::SaveOverwrite),
        ),
    ]
    .spacing(6)
    .width(Length::Fill);

    sidebar_footer_strip(column![summary, buttons].spacing(6).width(Length::Fill))
}
