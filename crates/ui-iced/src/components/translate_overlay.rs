//! OCR & Translate right sidebar and canvas bubble overlay (`L6`, built strictly via `ui-iced-kit`).
//!
//! Follows `photon-desktop-ui`:
//! - Controls live in a docked, resizable right sidebar (`right_tool_sidebar` + collapsible `WidgetCard`s + footer).
//! - Canvas layer renders only the region-drag surface and per-page translation bubbles with zero floating chrome.

use std::fmt;

use iced::widget::{column, container, mouse_area, pin, row, space, stack, text};
use iced::{Alignment, Border, Color, Element, Length, Point};
use photon_image_viewer_codecs::OcrEngine;
use photon_image_viewer_engine::ButtonVariant;
use photon_image_viewer_ui_iced_kit::kit::{
    right_tool_sidebar, segmented_group, themed_panel, themed_pick_list, toggle_control, widget_card_collapsible,
};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{RegionBoxOverlay, sidebar_footer_strip, standard_action_button};
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;

use crate::snapshot::{TranslateMsg, UiMessage, UiSnapshot};

#[derive(Clone, Debug, PartialEq, Eq)]
struct EngineChoice {
    engine: OcrEngine,
    label: String,
}

impl fmt::Display for EngineChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LangChoice {
    code: String,
    label: String,
}

impl fmt::Display for LangChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// Pure canvas interaction layer: region-drag selection + per-page translation bubbles.
pub fn canvas_overlay<'a>(
    tokens: ThemeTokens,
    base: Element<'a, UiMessage>,
    snap: &'a UiSnapshot,
) -> Element<'a, UiMessage> {
    let tr = &snap.translate;

    let drag_surface = mouse_area(container(space()).width(Length::Fill).height(Length::Fill))
        .on_press(UiMessage::Translate(TranslateMsg::DragStart(snap.canvas_pointer.unwrap_or(Point::ORIGIN))))
        .on_move(|pt| UiMessage::Translate(TranslateMsg::DragMove(pt)))
        .on_release(UiMessage::Translate(TranslateMsg::DragEnd));

    let mut layers: Vec<Element<'a, UiMessage>> = vec![base, drag_surface.into()];

    for (rect, block) in &tr.bubbles {
        let display = if tr.ocr_only || block.translated.trim().is_empty() {
            block.original.as_str()
        } else {
            block.translated.as_str()
        };
        let bg = if tr.translucent { Color { a: 0.78, ..tokens.surface } } else { tokens.surface };
        let bubble = container(text(display).size(tokens.raw.font_size_sm).color(tokens.text))
            .width(Length::Fixed(rect.width.max(72.0)))
            .padding([4, 6])
            .style(move |_| container::Style {
                background: Some(bg.into()),
                border: Border { color: tokens.accent, width: 1.0, radius: tokens.raw.radius_sm.into() },
                ..container::Style::default()
            });
        layers.push(pin(bubble).x(rect.x).y(rect.y).into());
    }

    if let Some(drag_rect) = tr.drag_rect {
        layers.push(RegionBoxOverlay { rect: drag_rect, accent: tokens.accent, show_handles: false }.into());
    }

    stack(layers).width(Length::Fill).height(Length::Fill).into()
}

/// Docked right sidebar for OCR & Translate built on shared `right_tool_sidebar` and collapsible `WidgetCard`s.
pub fn sidebar_view<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, width: f32) -> Element<'a, UiMessage> {
    let tr = &snap.translate;
    let enabled = !snap.is_ui_locked() && !tr.busy && !tr.downloading;
    let title = snap.ui.tr("viewer.translate.title");

    let engine_opts = vec![
        EngineChoice { engine: OcrEngine::Tesseract, label: snap.ui.tr("ui.settings.ocr.engine.tesseract") },
        EngineChoice { engine: OcrEngine::MangaOcr, label: snap.ui.tr("ui.settings.ocr.engine.manga_ocr") },
        EngineChoice { engine: OcrEngine::RapidOcr, label: snap.ui.tr("ui.settings.ocr.engine.rapidocr") },
    ];
    let sel_engine = engine_opts.iter().find(|c| c.engine == tr.engine).cloned();

    let body = build_body(tokens, snap, enabled);
    let footer = build_footer(tokens, snap, enabled);

    right_tool_sidebar(
        tokens,
        width,
        title,
        engine_opts,
        sel_engine,
        body,
        Some(footer),
        enabled,
        |c| UiMessage::Translate(TranslateMsg::SetEngine(c.engine)),
        UiMessage::ToggleTranslateOverlay,
        UiMessage::SidebarResizeStart,
    )
}

fn form_row<'a>(tokens: ThemeTokens, label: String, control: Element<'a, UiMessage>) -> Element<'a, UiMessage> {
    row![
        container(text(label).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None))
            .width(Length::FillPortion(5))
            .align_x(Alignment::End),
        container(control).width(Length::FillPortion(6)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn build_body<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let tr = &snap.translate;

    // Card 1: Language & Mode
    let tr_lbl = snap.ui.tr("viewer.translate.mode.translate");
    let ocr_lbl = snap.ui.tr("viewer.translate.mode.ocr");
    let mode_opts = vec![tr_lbl.clone(), ocr_lbl.clone()];
    let sel_mode = if tr.ocr_only { ocr_lbl.clone() } else { tr_lbl };
    let ocr_match = ocr_lbl;
    let mode_seg = segmented_group(tokens, &mode_opts, &sel_mode, enabled, move |picked| {
        UiMessage::Translate(TranslateMsg::SetOcrOnly(picked == ocr_match))
    });

    let src_opts: Vec<LangChoice> = ["eng", "jpn", "jpn_vert", "vie", "chi_sim", "kor"]
        .iter()
        .map(|&code| LangChoice { code: code.to_string(), label: snap.ui.tr(&format!("ui.settings.ocr.lang.{code}")) })
        .collect();
    let sel_src = src_opts.iter().find(|c| c.code == tr.source_lang).cloned();
    let src_picker = themed_pick_list(tokens, src_opts, sel_src, enabled, |c| {
        UiMessage::Translate(TranslateMsg::SetSourceLang(c.code))
    });

    let tgt_opts: Vec<LangChoice> = ["vi", "en", "ja", "zh-CN", "ko"]
        .iter()
        .map(|&code| LangChoice {
            code: code.to_string(),
            label: snap.ui.tr(&format!("ui.settings.ocr.target.{code}")),
        })
        .collect();
    let sel_tgt = tgt_opts.iter().find(|c| c.code == tr.target_lang).cloned();
    let tgt_picker = themed_pick_list(tokens, tgt_opts, sel_tgt, enabled && !tr.ocr_only, |c| {
        UiMessage::Translate(TranslateMsg::SetTargetLang(c.code))
    });

    let translucent_toggle =
        toggle_control(tokens, tr.translucent, snap.ui.tr("viewer.translate.translucent"), enabled, |_| {
            UiMessage::Translate(TranslateMsg::ToggleTranslucent)
        });

    let lang_body = column![
        form_row(tokens, snap.ui.tr("viewer.translate.mode_label"), mode_seg),
        form_row(tokens, snap.ui.tr("ui.settings.ocr.source_lang"), src_picker),
        form_row(tokens, snap.ui.tr("ui.settings.ocr.target_lang"), tgt_picker),
        translucent_toggle,
    ]
    .spacing(8)
    .width(Length::Fill);

    let lang_card = widget_card_collapsible(
        tokens,
        snap.ui.tr("viewer.translate.card.language"),
        lang_body,
        snap.collapsed_cards.contains("translate.lang"),
        UiMessage::ToggleWidgetCard("translate.lang".to_string()),
    );

    let mut cards = column![lang_card].spacing(10).width(Length::Fill);

    // Card 2: AI Model Runtime (for ONNX engines)
    if tr.engine != OcrEngine::Tesseract {
        let status_str = if tr.downloading {
            snap.ui.tr("viewer.translate.download_model")
        } else if !tr.model_downloaded {
            snap.ui.tr("viewer.translate.model_missing")
        } else if tr.warming {
            snap.ui.tr("viewer.translate.warming")
        } else if tr.warmed {
            snap.ui.tr("viewer.translate.ready")
        } else {
            snap.ui.tr("viewer.translate.model_cold")
        };
        let status_color = if tr.warmed {
            tokens.accent
        } else if !tr.model_downloaded {
            tokens.danger
        } else {
            tokens.text_muted
        };

        let mut model_col =
            column![text(status_str).size(tokens.raw.font_size_sm).color(status_color)].spacing(8).width(Length::Fill);

        if !tr.model_downloaded {
            model_col = model_col.push(
                container(standard_action_button(
                    tokens,
                    snap.ui.tr("viewer.translate.download_model"),
                    ButtonVariant::Secondary,
                    enabled,
                    UiMessage::Translate(TranslateMsg::DownloadModel),
                ))
                .width(Length::Fill),
            );
        } else if !tr.warmed {
            model_col = model_col.push(
                container(standard_action_button(
                    tokens,
                    if tr.warming {
                        snap.ui.tr("viewer.translate.warming")
                    } else {
                        snap.ui.tr("viewer.translate.warm_up")
                    },
                    ButtonVariant::Secondary,
                    enabled && !tr.warming,
                    UiMessage::Translate(TranslateMsg::WarmUp),
                ))
                .width(Length::Fill),
            );
        }

        cards = cards.push(widget_card_collapsible(
            tokens,
            snap.ui.tr("viewer.translate.card.model"),
            model_col,
            snap.collapsed_cards.contains("translate.model"),
            UiMessage::ToggleWidgetCard("translate.model".to_string()),
        ));
    }

    // Card 3: Detected Text / Results
    let mut res_col = column![].spacing(6).width(Length::Fill);
    if let Some(err) = &tr.error {
        res_col = res_col.push(text(err.as_str()).size(tokens.raw.font_size_sm).color(tokens.danger));
    }
    if tr.bubbles.is_empty() {
        res_col = res_col
            .push(text(snap.ui.tr("viewer.translate.hint")).size(tokens.raw.font_size_sm).color(tokens.text_muted));
    } else {
        for (_, block) in &tr.bubbles {
            let primary = if tr.ocr_only || block.translated.trim().is_empty() {
                block.original.as_str()
            } else {
                block.translated.as_str()
            };
            let mut item = column![text(primary).size(tokens.raw.font_size_sm).color(tokens.text)].spacing(2);
            if !tr.ocr_only && !block.translated.trim().is_empty() && !block.original.trim().is_empty() {
                item = item
                    .push(text(block.original.as_str()).size(tokens.raw.font_size_sm - 1.0).color(tokens.text_muted));
            }
            res_col = res_col.push(themed_panel(tokens, item));
        }
    }

    cards = cards.push(widget_card_collapsible(
        tokens,
        snap.ui.tr("viewer.translate.card.results"),
        res_col,
        snap.collapsed_cards.contains("translate.results"),
        UiMessage::ToggleWidgetCard("translate.results".to_string()),
    ));

    cards.into()
}

fn build_footer<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, enabled: bool) -> Element<'a, UiMessage> {
    let tr = &snap.translate;
    let scan_lbl =
        if tr.busy { snap.ui.tr("viewer.translate.working") } else { snap.ui.tr("viewer.translate.scan_page") };
    let scan_btn = container(standard_action_button(
        tokens,
        scan_lbl,
        ButtonVariant::Primary,
        enabled && tr.model_downloaded && snap.viewer.image.is_some(),
        UiMessage::Translate(TranslateMsg::ScanActivePage),
    ))
    .width(Length::Fill);

    let save_btn = container(standard_action_button(
        tokens,
        snap.ui.tr("viewer.translate.save"),
        ButtonVariant::Secondary,
        enabled && !tr.bubbles.is_empty(),
        UiMessage::Translate(TranslateMsg::SaveSidecar),
    ))
    .width(Length::Fill);

    let clear_btn = container(standard_action_button(
        tokens,
        snap.ui.tr("viewer.translate.clear"),
        ButtonVariant::Danger,
        enabled && !tr.bubbles.is_empty(),
        UiMessage::Translate(TranslateMsg::ClearPage),
    ))
    .width(Length::Fill);

    sidebar_footer_strip(
        column![scan_btn, row![save_btn, clear_btn].spacing(6).width(Length::Fill)].spacing(6).width(Length::Fill),
    )
}
