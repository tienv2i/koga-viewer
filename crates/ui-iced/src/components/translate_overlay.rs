//! Interactive OCR & Translate overlay (`L6`, built strictly via `ui-iced-kit`).
//!
//! Renders per-page translation bubbles across Single, Dual (Manga), and Manhwa (Infinite Scroll)
//! modes, plus a compact floating toolbar for engine/language/warm-up/scan controls.

use std::fmt;

use iced::widget::{column, container, mouse_area, opaque, pin, row, space, stack, text};
use iced::{Alignment, Border, Color, Element, Length, Point};
use photon_image_viewer_codecs::OcrEngine;
use photon_image_viewer_engine::{ButtonVariant, IconId};
use photon_image_viewer_ui_iced_kit::kit::{segmented_group, themed_pick_list, toolbar_icon_button};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{RegionBoxOverlay, standard_action_button};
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

pub fn overlay<'a>(tokens: ThemeTokens, base: Element<'a, UiMessage>, snap: &'a UiSnapshot) -> Element<'a, UiMessage> {
    let tr = &snap.translate;
    let enabled = !snap.is_ui_locked() && !tr.busy && !tr.downloading;

    // Interactive region-drag layer over the canvas (beneath floating toolbar).
    let drag_surface = mouse_area(container(space()).width(Length::Fill).height(Length::Fill))
        .on_press(UiMessage::Translate(TranslateMsg::DragStart(snap.canvas_pointer.unwrap_or(Point::ORIGIN))))
        .on_move(|pt| UiMessage::Translate(TranslateMsg::DragMove(pt)))
        .on_release(UiMessage::Translate(TranslateMsg::DragEnd));

    let mut layers: Vec<Element<'a, UiMessage>> = vec![base, drag_surface.into()];

    // Per-page translation bubbles mapped to current canvas coordinates.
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

    // Active drag selection preview box.
    if let Some(drag_rect) = tr.drag_rect {
        layers.push(RegionBoxOverlay { rect: drag_rect, accent: tokens.accent }.into());
    }

    // Floating top control bar.
    let engine_opts = vec![
        EngineChoice { engine: OcrEngine::Tesseract, label: snap.ui.tr("ui.settings.ocr.engine.tesseract") },
        EngineChoice { engine: OcrEngine::MangaOcr, label: snap.ui.tr("ui.settings.ocr.engine.manga_ocr") },
        EngineChoice { engine: OcrEngine::RapidOcr, label: snap.ui.tr("ui.settings.ocr.engine.rapidocr") },
    ];
    let sel_engine = engine_opts.iter().find(|c| c.engine == tr.engine).cloned();
    let engine_picker = themed_pick_list(tokens, engine_opts, sel_engine, enabled, |c| {
        UiMessage::Translate(TranslateMsg::SetEngine(c.engine))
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

    let tr_lbl = snap.ui.tr("viewer.translate.mode.translate");
    let ocr_lbl = snap.ui.tr("viewer.translate.mode.ocr");
    let mode_opts = vec![tr_lbl.clone(), ocr_lbl.clone()];
    let sel_mode = if tr.ocr_only { ocr_lbl.clone() } else { tr_lbl.clone() };
    let ocr_match = ocr_lbl;
    let mode_seg = segmented_group(tokens, &mode_opts, &sel_mode, enabled, move |picked| {
        UiMessage::Translate(TranslateMsg::SetOcrOnly(picked == ocr_match))
    });

    let mut top_row = row![
        container(engine_picker).width(Length::Fixed(156.0)),
        container(src_picker).width(Length::Fixed(132.0)),
        container(tgt_picker).width(Length::Fixed(112.0)),
        container(mode_seg).width(Length::Fixed(124.0)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if tr.engine != OcrEngine::Tesseract && !tr.model_downloaded {
        top_row = top_row.push(standard_action_button(
            tokens,
            snap.ui.tr("viewer.translate.download_model"),
            ButtonVariant::Secondary,
            enabled,
            UiMessage::Translate(TranslateMsg::DownloadModel),
        ));
    } else if tr.engine != OcrEngine::Tesseract && !tr.warmed {
        top_row = top_row.push(standard_action_button(
            tokens,
            if tr.warming { snap.ui.tr("viewer.translate.warming") } else { snap.ui.tr("viewer.translate.warm_up") },
            ButtonVariant::Secondary,
            enabled && !tr.warming,
            UiMessage::Translate(TranslateMsg::WarmUp),
        ));
    }

    let scan_lbl =
        if tr.busy { snap.ui.tr("viewer.translate.working") } else { snap.ui.tr("viewer.translate.scan_page") };
    top_row = top_row
        .push(standard_action_button(
            tokens,
            scan_lbl,
            ButtonVariant::Primary,
            enabled && tr.model_downloaded,
            UiMessage::Translate(TranslateMsg::ScanActivePage),
        ))
        .push(toolbar_icon_button(
            tokens,
            IconId::Eye,
            Some(snap.ui.tr("viewer.translate.translucent")),
            tr.translucent,
            enabled,
            UiMessage::Translate(TranslateMsg::ToggleTranslucent),
        ))
        .push(toolbar_icon_button(
            tokens,
            IconId::Save,
            Some(snap.ui.tr("viewer.translate.save")),
            false,
            enabled && !tr.bubbles.is_empty(),
            UiMessage::Translate(TranslateMsg::SaveSidecar),
        ))
        .push(toolbar_icon_button(
            tokens,
            IconId::Trash,
            Some(snap.ui.tr("viewer.translate.clear")),
            false,
            enabled && !tr.bubbles.is_empty(),
            UiMessage::Translate(TranslateMsg::ClearPage),
        ))
        .push(toolbar_icon_button(
            tokens,
            IconId::Close,
            Some(snap.ui.tr("ui.button.close")),
            false,
            true,
            UiMessage::ToggleTranslateOverlay,
        ));

    let mut bar_col = column![top_row].spacing(4);
    if let Some(err) = &tr.error {
        bar_col = bar_col.push(text(err.as_str()).size(tokens.raw.font_size_sm).color(tokens.danger));
    } else if tr.bubbles.is_empty() {
        let hint = if tr.engine != OcrEngine::Tesseract && tr.warmed {
            format!("{} • {}", snap.ui.tr("viewer.translate.ready"), snap.ui.tr("viewer.translate.hint"))
        } else {
            snap.ui.tr("viewer.translate.hint")
        };
        bar_col = bar_col
            .push(text(hint).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None));
    }

    let bar_card = opaque(container(bar_col).padding([6, 10]).style(move |_| tokens.popup_style()));
    layers.push(container(bar_card).width(Length::Fill).padding(10).align_x(Alignment::Center).into());

    stack(layers).width(Length::Fill).height(Length::Fill).into()
}
