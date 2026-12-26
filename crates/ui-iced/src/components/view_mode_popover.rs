//! Contextual View Mode popover (`Single` | `Dual (Manga)` | `Manhwa (Scroll)`) anchored below
//! the `top_toolbar` mode button (`L6`, built strictly via `ui-iced-kit`).

use iced::widget::{column, container, mouse_area, opaque, pin, row, space, stack, text};
use iced::{Alignment, Element, Length, Size};
use photon_image_viewer_engine::{ManhwaFitMode, ViewMode};
use photon_image_viewer_ui_iced_kit::kit::{divider, segmented_group, toggle_control};
use photon_image_viewer_ui_iced_kit::number_stepper;
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;

use crate::snapshot::{UiMessage, UiSnapshot, ViewModeMsg};

const POPOVER_WIDTH: f32 = 276.0;

pub fn overlay<'a>(
    tokens: ThemeTokens,
    base: Element<'a, UiMessage>,
    snap: &'a UiSnapshot,
    window_size: Size,
    right_inset: f32,
) -> Element<'a, UiMessage> {
    let v = &snap.viewer;
    let enabled = !snap.is_ui_locked();

    let single_lbl = snap.ui.tr(ViewMode::Single.label_key());
    let dual_lbl = snap.ui.tr(ViewMode::DualSpread.label_key());
    let manhwa_lbl = snap.ui.tr(ViewMode::ManhwaScroll.label_key());
    let mode_opts = vec![single_lbl.clone(), dual_lbl.clone(), manhwa_lbl.clone()];
    let selected_mode = match v.view_mode {
        ViewMode::Single => single_lbl.clone(),
        ViewMode::DualSpread => dual_lbl.clone(),
        ViewMode::ManhwaScroll => manhwa_lbl,
    };
    let s_match = single_lbl;
    let d_match = dual_lbl;
    let mode_seg = segmented_group(tokens, &mode_opts, &selected_mode, enabled, move |picked| {
        let mode = if picked == s_match {
            ViewMode::Single
        } else if picked == d_match {
            ViewMode::DualSpread
        } else {
            ViewMode::ManhwaScroll
        };
        UiMessage::ViewMode(ViewModeMsg::SetMode(mode))
    });

    let mut content = column![mode_seg].spacing(8).width(Length::Fill);

    match v.view_mode {
        ViewMode::DualSpread => {
            let rtl_row = row![
                text(snap.ui.tr("viewer.view_mode.rtl"))
                    .size(tokens.raw.font_size_sm)
                    .color(tokens.text_muted)
                    .wrapping(text::Wrapping::None),
                space::horizontal(),
                toggle_control(tokens, v.manga_rtl, "", enabled, |rtl| {
                    UiMessage::ViewMode(ViewModeMsg::SetRtl(rtl))
                }),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill);

            let cover_row = row![
                text(snap.ui.tr("viewer.view_mode.cover"))
                    .size(tokens.raw.font_size_sm)
                    .color(tokens.text_muted)
                    .wrapping(text::Wrapping::None),
                space::horizontal(),
                toggle_control(tokens, v.manga_cover_separate, "", enabled, |cover| {
                    UiMessage::ViewMode(ViewModeMsg::SetCoverSeparate(cover))
                }),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill);

            let gap_row = page_gap_row(tokens, snap, v.manga_page_gap, enabled);
            content = content.push(divider(tokens)).push(rtl_row).push(cover_row).push(gap_row);
        }
        ViewMode::ManhwaScroll => {
            let fit_opts: Vec<String> = ManhwaFitMode::ALL.iter().map(|m| snap.ui.tr(m.label_key())).collect();
            let sel_fit = snap.ui.tr(v.manhwa_fit_mode.label_key());
            let fit_pairs: Vec<(String, ManhwaFitMode)> =
                ManhwaFitMode::ALL.iter().map(|&m| (snap.ui.tr(m.label_key()), m)).collect();
            let fit_seg = segmented_group(tokens, &fit_opts, &sel_fit, enabled, move |picked| {
                let next = fit_pairs.iter().find(|(lbl, _)| *lbl == picked).map_or(ManhwaFitMode::Auto, |(_, m)| *m);
                UiMessage::ViewMode(ViewModeMsg::SetManhwaFit(next))
            });
            let fit_block = column![
                text(snap.ui.tr("viewer.view_mode.fit"))
                    .size(tokens.raw.font_size_sm)
                    .color(tokens.text_muted)
                    .wrapping(text::Wrapping::None),
                fit_seg,
            ]
            .spacing(4)
            .width(Length::Fill);

            let gap_row = page_gap_row(tokens, snap, v.manga_page_gap, enabled);
            content = content.push(divider(tokens)).push(fit_block).push(gap_row);
        }
        ViewMode::Single => {}
    }

    let pop_w = POPOVER_WIDTH.min((window_size.width - 16.0).max(200.0));
    let x = (window_size.width - right_inset - pop_w - 8.0).clamp(8.0, (window_size.width - pop_w - 8.0).max(8.0));
    let y = 40.0;

    let card = opaque(container(content).width(Length::Fixed(pop_w)).padding(10).style(move |_| tokens.popup_style()));
    let dismiss = mouse_area(container(space()).width(Length::Fill).height(Length::Fill))
        .on_press(UiMessage::ViewMode(ViewModeMsg::ClosePopover))
        .on_right_press(UiMessage::ViewMode(ViewModeMsg::ClosePopover));

    stack![base, dismiss, pin(card).x(x).y(y)].width(Length::Fill).height(Length::Fill).into()
}

fn page_gap_row<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, gap: u16, enabled: bool) -> Element<'a, UiMessage> {
    let stepper = number_stepper(
        tokens,
        f32::from(gap),
        format!("{gap} px"),
        0.0..=64.0,
        2.0,
        enabled,
        |val| UiMessage::ViewMode(ViewModeMsg::SetPageGap(val.round().clamp(0.0, 64.0) as u16)),
        None,
    );
    row![
        text(snap.ui.tr("viewer.view_mode.gap"))
            .size(tokens.raw.font_size_sm)
            .color(tokens.text_muted)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
        stepper,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}
