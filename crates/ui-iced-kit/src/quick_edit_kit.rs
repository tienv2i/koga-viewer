//! Reusable Quick Edit UI-Kit widgets (`L5`): shared Size/Dimensions form, 3x3 Anchor grid,
//! color swatches, compact action controls, and GPU Crop overlay.

use std::fmt;

use iced::advanced::layout::{self, Layout, Limits, Node};
use iced::advanced::renderer::{Quad, Renderer as CoreRenderer};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Shell, Widget};
use iced::widget::{button, center, column, container, pick_list, row, slider, space, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Padding, Point, Rectangle, Size, Theme, mouse};
use photon_image_viewer_engine_ui::{ButtonVariant, IconId};
use photon_image_viewer_ui_kit::{ButtonSize, SizeFormState, SizeLockField};

use crate::kit::toolbar_icon_button;
use crate::overlay_tooltip::overlay_safe_tooltip;
use crate::pill::vector_icon_widget;
use crate::theme::ThemeTokens;

/// Localized labels for [`size_dimensions_form`].
#[derive(Clone, Debug)]
pub struct SizeFormLabels {
    pub xy: String,
    pub width: String,
    pub height: String,
    pub ratio: String,
    pub presets: String,
    pub lock_tip: String,
    pub unlock_tip: String,
    pub swap_tip: String,
    pub unit_px: String,
    pub unit_pct: String,
}

/// Displayable preset item for the `Presets` dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizePresetOption {
    pub id: String,
    pub label: String,
}

impl fmt::Display for SizePresetOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// Events emitted by [`size_dimensions_form`].
#[derive(Clone, Debug)]
pub enum SizeFormEvent {
    XChanged(String),
    YChanged(String),
    XYSubmit,
    WidthChanged(String),
    WidthSubmit,
    HeightChanged(String),
    HeightSubmit,
    RatioChanged(String),
    RatioSubmit,
    ToggleWidthUnit,
    ToggleHeightUnit,
    ToggleLock(SizeLockField),
    SwapDimensions,
    SelectPreset(String),
}

const LABEL_COL_W: f32 = 54.0;

/// Renders the shared Size / Dimensions form used by both Crop (`show_xy = true`) and Resize (`show_xy = false`).
#[allow(clippy::too_many_arguments)]
pub fn size_dimensions_form<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    state: &'a SizeFormState,
    labels: SizeFormLabels,
    show_xy: bool,
    presets: Vec<SizePresetOption>,
    enabled: bool,
    on_event: impl Fn(SizeFormEvent) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let mut col = column![].spacing(6).width(Length::Fill);

    if show_xy {
        let on_x = on_event.clone();
        let on_x_sub = on_event.clone();
        let on_y = on_event.clone();
        let on_y_sub = on_event.clone();
        let x_in = compact_text_input(
            tokens,
            &state.x_text,
            enabled,
            move |v| on_x(SizeFormEvent::XChanged(v)),
            on_x_sub(SizeFormEvent::XYSubmit),
        );
        let y_in = compact_text_input(
            tokens,
            &state.y_text,
            enabled,
            move |v| on_y(SizeFormEvent::YChanged(v)),
            on_y_sub(SizeFormEvent::XYSubmit),
        );
        let xy_row = row![
            field_label(tokens, labels.xy),
            container(x_in).width(Length::FillPortion(1)),
            text("/").size(tokens.raw.font_size_sm).color(tokens.text_muted),
            container(y_in).width(Length::FillPortion(1)),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        col = col.push(xy_row);
    }

    // Width row: [label] [input] [px/%] [lock]
    let w_unit_lbl = match state.width_unit {
        photon_image_viewer_ui_kit::SizeUnit::Px => labels.unit_px.clone(),
        photon_image_viewer_ui_kit::SizeUnit::Percent => labels.unit_pct.clone(),
    };
    let on_w = on_event.clone();
    let on_ws = on_event.clone();
    let w_row = row![
        field_label(tokens, labels.width),
        compact_text_input(
            tokens,
            &state.width_text,
            enabled,
            move |v| on_w(SizeFormEvent::WidthChanged(v)),
            on_ws(SizeFormEvent::WidthSubmit),
        ),
        unit_toggle_button(tokens, w_unit_lbl, enabled, on_event(SizeFormEvent::ToggleWidthUnit)),
        lock_icon_button(
            tokens,
            state.locks.width,
            enabled,
            &labels.lock_tip,
            &labels.unlock_tip,
            on_event(SizeFormEvent::ToggleLock(SizeLockField::Width)),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    col = col.push(w_row);

    // Height row: [label] [input] [px/%] [lock]
    let h_unit_lbl = match state.height_unit {
        photon_image_viewer_ui_kit::SizeUnit::Px => labels.unit_px.clone(),
        photon_image_viewer_ui_kit::SizeUnit::Percent => labels.unit_pct.clone(),
    };
    let on_h = on_event.clone();
    let on_hs = on_event.clone();
    let h_row = row![
        field_label(tokens, labels.height),
        compact_text_input(
            tokens,
            &state.height_text,
            enabled,
            move |v| on_h(SizeFormEvent::HeightChanged(v)),
            on_hs(SizeFormEvent::HeightSubmit),
        ),
        unit_toggle_button(tokens, h_unit_lbl, enabled, on_event(SizeFormEvent::ToggleHeightUnit)),
        lock_icon_button(
            tokens,
            state.locks.height,
            enabled,
            &labels.lock_tip,
            &labels.unlock_tip,
            on_event(SizeFormEvent::ToggleLock(SizeLockField::Height)),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    col = col.push(h_row);

    // Ratio row: [label] [a.b | a/b] [swap] [lock]
    let on_r = on_event.clone();
    let on_rs = on_event.clone();
    let r_row = row![
        field_label(tokens, labels.ratio),
        compact_text_input(
            tokens,
            &state.ratio_text,
            enabled,
            move |v| on_r(SizeFormEvent::RatioChanged(v)),
            on_rs(SizeFormEvent::RatioSubmit),
        ),
        toolbar_icon_button(
            tokens,
            IconId::Swap,
            Some(labels.swap_tip),
            false,
            enabled,
            on_event(SizeFormEvent::SwapDimensions),
        ),
        lock_icon_button(
            tokens,
            state.locks.ratio,
            enabled,
            &labels.lock_tip,
            &labels.unlock_tip,
            on_event(SizeFormEvent::ToggleLock(SizeLockField::Ratio)),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    col = col.push(r_row);

    // Presets dropdown row
    let selected_preset = presets.iter().find(|p| p.id == state.preset_id).cloned();
    let on_p = on_event;
    let preset_widget: Element<'a, Message> = if enabled {
        pick_list(presets, selected_preset, move |choice| on_p(SizeFormEvent::SelectPreset(choice.id)))
            .width(Length::Fill)
            .text_size(tokens.raw.font_size_sm)
            .padding([4, 8])
            .style(move |_, st| tokens.pick_list_style(st))
            .menu_style(move |_| tokens.pick_menu_style())
            .into()
    } else {
        let lbl = selected_preset.map_or_else(String::new, |p| p.label);
        container(text(lbl).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None))
            .width(Length::Fill)
            .padding([4, 8])
            .style(move |_| tokens.panel_style())
            .into()
    };
    let preset_row = row![field_label(tokens, labels.presets), preset_widget]
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Length::Fill);
    col = col.push(preset_row);

    col.into()
}

fn field_label<'a, Message: 'a>(tokens: ThemeTokens, label: String) -> Element<'a, Message> {
    container(text(label).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None))
        .width(Length::Fixed(LABEL_COL_W))
        .clip(true)
        .into()
}

pub fn compact_text_input<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    value: &str,
    enabled: bool,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Message,
) -> Element<'a, Message> {
    compact_text_input_with_placeholder(tokens, "", value, enabled, on_input, on_submit)
}

pub fn compact_text_input_with_placeholder<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    placeholder: &str,
    value: &str,
    enabled: bool,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Message,
) -> Element<'a, Message> {
    let input = text_input(placeholder, value)
        .size(tokens.raw.font_size_sm)
        .padding([4, 6])
        .width(Length::Fill)
        .style(move |_, st| tokens.input_style(st));
    if enabled { input.on_input(on_input).on_submit(on_submit).into() } else { input.into() }
}

fn unit_toggle_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: String,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let mut b = button(center(text(label).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None)))
        .width(Length::Fixed(30.0))
        .height(Length::Fixed(24.0))
        .padding(0)
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Secondary, false));
    if enabled {
        b = b.on_press(msg);
    }
    b.into()
}

fn lock_icon_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    locked: bool,
    enabled: bool,
    lock_tip: &str,
    unlock_tip: &str,
    msg: Message,
) -> Element<'a, Message> {
    let tip = if locked { unlock_tip.to_string() } else { lock_tip.to_string() };
    toolbar_icon_button(tokens, IconId::Lock, Some(tip), locked, enabled, msg)
}

/// Renders a compact section header with an optional right-aligned Reset icon button.
pub fn section_header_with_reset<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    title: String,
    reset_tip: String,
    show_reset: bool,
    enabled: bool,
    on_reset: Message,
) -> Element<'a, Message> {
    let mut r = row![
        text(title).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);
    if show_reset {
        r = r.push(toolbar_icon_button(tokens, IconId::RotateReset, Some(reset_tip), false, enabled, on_reset));
    }
    r.into()
}

/// Renders a compact icon + label button (used for Rotate / Flip controls inside Quick Edit).
pub fn compact_icon_label_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    icon: IconId,
    label: String,
    tooltip_text: Option<String>,
    active: bool,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let icon_color = if !enabled {
        tokens.text_muted
    } else if active {
        tokens.accent
    } else {
        tokens.text
    };
    let content = row![
        vector_icon_widget(icon, 13.0, icon_color),
        text(label).size(tokens.raw.font_size_sm).wrapping(text::Wrapping::None),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let mut b = button(center(content))
        .width(Length::FillPortion(1))
        .height(Length::Fixed(26.0))
        .padding([0, 6])
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Secondary, active));
    if enabled {
        b = b.on_press(msg);
    }
    if let Some(tip) = tooltip_text {
        let tip_box = container(text(tip).size(tokens.raw.font_size_sm).color(tokens.text))
            .padding(6)
            .style(move |_| tokens.panel_style());
        overlay_safe_tooltip(b, tip_box, iced::widget::tooltip::Position::Bottom, 6.0)
    } else {
        b.into()
    }
}

/// Renders a standard modal/footer action button (`ButtonSize::Standard`, Primary/Secondary/Danger).
pub fn standard_action_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: String,
    variant: ButtonVariant,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let size = ButtonSize::Standard;
    let mut b = button(center(text(label).size(size.font_size(&tokens.raw)).wrapping(text::Wrapping::None)))
        .width(Length::FillPortion(1))
        .height(Length::Fixed(size.min_height()))
        .padding([0, 8])
        .style(move |_, st| tokens.button_style(st, variant, false));
    if enabled {
        b = b.on_press(msg);
    }
    b.into()
}

/// Renders a compact 3x3 clickable placement anchor grid (`72x72 px`).
pub fn anchor_grid_3x3<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    selected_index: usize,
    enabled: bool,
    on_select: impl Fn(usize) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let mut rows = column![].spacing(2);
    for r in 0..3usize {
        let mut line = row![].spacing(2);
        for c in 0..3usize {
            let idx = r * 3 + c;
            let active = idx == selected_index;
            let dot_color = if active { tokens.accent } else { tokens.text_muted };
            let dot_size = if active { 6.0 } else { 4.0 };
            let dot = container(space()).width(dot_size).height(dot_size).style(move |_| container::Style {
                background: Some(dot_color.into()),
                border: Border { radius: (dot_size * 0.5).into(), ..Border::default() },
                ..container::Style::default()
            });
            let mut cell = button(center(dot))
                .width(Length::Fixed(22.0))
                .height(Length::Fixed(22.0))
                .padding(0)
                .style(move |_, st| tokens.button_style(st, ButtonVariant::Secondary, active));
            if enabled {
                cell = cell.on_press(on_select(idx));
            }
            line = line.push(cell);
        }
        rows = rows.push(line);
    }
    container(rows).padding(2).style(move |_| tokens.panel_style()).into()
}

/// Renders a compact row of solid color swatches (`White`, `Black`, `Mid Gray`, `Dark Slate`).
pub fn color_swatch_row<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    selected: [u8; 4],
    enabled: bool,
    on_pick: impl Fn([u8; 4]) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    const SWATCHES: &[[u8; 4]] =
        &[[255, 255, 255, 255], [0, 0, 0, 255], [128, 128, 128, 255], [24, 28, 36, 255], [242, 238, 230, 255]];
    let mut r = row![].spacing(6).align_y(Alignment::Center);
    for &rgba in SWATCHES {
        let active = selected == rgba;
        let fill = Color::from_rgba8(rgba[0], rgba[1], rgba[2], f32::from(rgba[3]) / 255.0);
        let border_color = if active { tokens.accent } else { tokens.border };
        let border_w = if active { 2.0 } else { 1.0 };
        let swatch = container(space()).width(Length::Fixed(20.0)).height(Length::Fixed(20.0)).style(move |_| {
            container::Style {
                background: Some(fill.into()),
                border: Border { color: border_color, width: border_w, radius: tokens.raw.radius_sm.into() },
                ..container::Style::default()
            }
        });
        let mut b = button(swatch).padding(0).style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, false));
        if enabled {
            b = b.on_press(on_pick(rgba));
        }
        r = r.push(b);
    }
    r.into()
}

/// Renders a compact labeled numeric field row (used for padding margin inputs).
pub fn labeled_number_input<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: String,
    value: &str,
    enabled: bool,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Message,
) -> Element<'a, Message> {
    row![field_label(tokens, label), compact_text_input(tokens, value, enabled, on_input, on_submit),]
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
}

/// Non-interactive GPU overlay drawing a dimmed crop mask, crisp accent border, rule-of-thirds grid,
/// and 8 corner/edge handles over an active [`crate::ImageStage`].
pub struct CropOverlay {
    pub image_rect: Rectangle,
    pub crop_rect: Rectangle,
    pub accent: Color,
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for CropOverlay
where
    Renderer: CoreRenderer,
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let img = Rectangle::new(
            Point::new(bounds.x + self.image_rect.x, bounds.y + self.image_rect.y),
            self.image_rect.size(),
        );
        let crop =
            Rectangle::new(Point::new(bounds.x + self.crop_rect.x, bounds.y + self.crop_rect.y), self.crop_rect.size());
        let mask_color = Color::from_rgba8(0, 0, 0, 0.55);
        let grid_color = Color::from_rgba8(255, 255, 255, 0.40);

        renderer.with_layer(clip, |r| {
            // 4 dimmed mask slabs around crop rect inside image rect
            let top_h = (crop.y - img.y).max(0.0);
            if top_h > 0.5 {
                fill_rect(r, Rectangle::new(Point::new(img.x, img.y), Size::new(img.width, top_h)), mask_color);
            }
            let bot_y = crop.y + crop.height;
            let bot_h = (img.y + img.height - bot_y).max(0.0);
            if bot_h > 0.5 {
                fill_rect(r, Rectangle::new(Point::new(img.x, bot_y), Size::new(img.width, bot_h)), mask_color);
            }
            let left_w = (crop.x - img.x).max(0.0);
            if left_w > 0.5 {
                fill_rect(r, Rectangle::new(Point::new(img.x, crop.y), Size::new(left_w, crop.height)), mask_color);
            }
            let right_x = crop.x + crop.width;
            let right_w = (img.x + img.width - right_x).max(0.0);
            if right_w > 0.5 {
                fill_rect(r, Rectangle::new(Point::new(right_x, crop.y), Size::new(right_w, crop.height)), mask_color);
            }

            // Rule of thirds grid
            for i in [1.0f32, 2.0f32] {
                let gx = crop.x + crop.width * (i / 3.0);
                let gy = crop.y + crop.height * (i / 3.0);
                fill_rect(r, Rectangle::new(Point::new(gx, crop.y), Size::new(1.0, crop.height)), grid_color);
                fill_rect(r, Rectangle::new(Point::new(crop.x, gy), Size::new(crop.width, 1.0)), grid_color);
            }

            // Crisp outer border
            r.fill_quad(
                Quad {
                    bounds: crop,
                    border: Border { color: self.accent, width: 1.5, radius: 0.0.into() },
                    snap: true,
                    ..Quad::default()
                },
                Color::TRANSPARENT,
            );

            // 8 handle squares
            let hs = 8.0f32;
            let half = hs * 0.5;
            let pts = [
                (crop.x, crop.y),
                (crop.x + crop.width * 0.5, crop.y),
                (crop.x + crop.width, crop.y),
                (crop.x, crop.y + crop.height * 0.5),
                (crop.x + crop.width, crop.y + crop.height * 0.5),
                (crop.x, crop.y + crop.height),
                (crop.x + crop.width * 0.5, crop.y + crop.height),
                (crop.x + crop.width, crop.y + crop.height),
            ];
            for (hx, hy) in pts {
                r.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(hx - half, hy - half), Size::new(hs, hs)),
                        border: Border { color: self.accent, width: 1.0, radius: 1.0.into() },
                        snap: true,
                        ..Quad::default()
                    },
                    Color::WHITE,
                );
            }
        });
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        _event: &iced::Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
    }
}

fn fill_rect<Renderer: CoreRenderer>(renderer: &mut Renderer, bounds: Rectangle, color: Color) {
    renderer.fill_quad(Quad { bounds, snap: true, ..Quad::default() }, color);
}

impl<'a, Message: 'a> From<CropOverlay> for Element<'a, Message> {
    fn from(overlay: CropOverlay) -> Self {
        Element::new(overlay)
    }
}

/// Events emitted by [`color_picker_panel`].
#[derive(Clone, Debug)]
pub enum ColorPickerEvent {
    HexChanged(String),
    HexSubmit,
    ChannelChanged(usize, u8),
    ChannelRelease,
    PickSwatch([u8; 4]),
}

/// Renders an interactive Color Picker (live swatch + `#RRGGBB` hex input + RGB sliders + quick swatches).
#[allow(clippy::too_many_arguments)]
pub fn color_picker_panel<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    rgba: [u8; 4],
    hex_text: &str,
    hex_label: String,
    channel_labels: [String; 3],
    enabled: bool,
    on_event: impl Fn(ColorPickerEvent) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let preview_color = Color::from_rgba8(rgba[0], rgba[1], rgba[2], f32::from(rgba[3]) / 255.0);
    let preview_swatch =
        container(space()).width(Length::Fixed(24.0)).height(Length::Fixed(24.0)).style(move |_| container::Style {
            background: Some(preview_color.into()),
            border: Border { color: tokens.border, width: 1.0, radius: tokens.raw.radius_sm.into() },
            ..container::Style::default()
        });

    let on_hex = on_event.clone();
    let on_hex_sub = on_event.clone();
    let hex_row = row![
        preview_swatch,
        text(hex_label).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        compact_text_input(
            tokens,
            hex_text,
            enabled,
            move |v| on_hex(ColorPickerEvent::HexChanged(v)),
            on_hex_sub(ColorPickerEvent::HexSubmit),
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let on_sw = on_event.clone();
    let swatches = color_swatch_row(tokens, rgba, enabled, move |c| on_sw(ColorPickerEvent::PickSwatch(c)));

    let mut sliders = column![].spacing(4).width(Length::Fill);
    for (idx, lbl) in channel_labels.into_iter().enumerate() {
        let on_ch = on_event.clone();
        let on_rel = on_event.clone();
        let val = rgba[idx];
        let minus = on_ch.clone();
        let plus = on_ch.clone();
        let value = text(val.to_string()).size(tokens.raw.font_size_sm).color(tokens.text).width(Length::Fixed(34.0));
        let stepper = row![
            toolbar_icon_button(tokens, IconId::Minus, None, false, enabled && val > 0, minus_step(minus, idx, val)),
            value,
            toolbar_icon_button(tokens, IconId::Plus, None, false, enabled && val < 255, plus_step(plus, idx, val)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        let slider_row = labeled_slider_row(
            tokens,
            lbl,
            String::new(),
            f32::from(val),
            0.0..=255.0,
            1.0,
            enabled,
            move |v| on_ch(ColorPickerEvent::ChannelChanged(idx, v.round().clamp(0.0, 255.0) as u8)),
            on_rel(ColorPickerEvent::ChannelRelease),
        );
        let s_row = column![row![slider_row, stepper].spacing(8).align_y(Alignment::Center)].width(Length::Fill);
        sliders = sliders.push(s_row);
    }

    column![hex_row, swatches, sliders].spacing(6).width(Length::Fill).into()
}

fn minus_step<Message: Clone>(on_event: impl Fn(ColorPickerEvent) -> Message, idx: usize, val: u8) -> Message {
    on_event(ColorPickerEvent::ChannelChanged(idx, val.saturating_sub(1)))
}

fn plus_step<Message: Clone>(on_event: impl Fn(ColorPickerEvent) -> Message, idx: usize, val: u8) -> Message {
    on_event(ColorPickerEvent::ChannelChanged(idx, val.saturating_add(1)))
}

/// Renders a compact labeled slider row with right-aligned numeric readout and `on_release` commit hook.
#[allow(clippy::too_many_arguments)]
pub fn labeled_slider_row<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: String,
    value_label: String,
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    enabled: bool,
    on_change: impl Fn(f32) -> Message + 'a,
    on_release: Message,
) -> Element<'a, Message> {
    let header = row![
        text(label).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
        text(value_label).size(tokens.raw.font_size_sm).color(tokens.text).wrapping(text::Wrapping::None),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let bar: Element<'a, Message> = if enabled {
        slider(range, value, on_change).step(step).on_release(on_release).width(Length::Fill).into()
    } else {
        slider(range, value, on_change).step(step).width(Length::Fill).into()
    };

    column![header, bar].spacing(2).width(Length::Fill).into()
}

/// Non-interactive GPU overlay highlighting a target ROI rectangle (e.g. Gemini watermark corner box).
pub struct RegionBoxOverlay {
    pub rect: Rectangle,
    pub accent: Color,
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for RegionBoxOverlay
where
    Renderer: CoreRenderer,
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let box_rect = Rectangle::new(Point::new(bounds.x + self.rect.x, bounds.y + self.rect.y), self.rect.size());
        let tint = Color { a: 0.14, ..self.accent };
        renderer.with_layer(clip, |r| {
            r.fill_quad(
                Quad {
                    bounds: box_rect,
                    border: Border { color: self.accent, width: 1.5, radius: 2.0.into() },
                    snap: true,
                    ..Quad::default()
                },
                tint,
            );
        });
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        _event: &iced::Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
    }
}

impl<'a, Message: 'a> From<RegionBoxOverlay> for Element<'a, Message> {
    fn from(overlay: RegionBoxOverlay) -> Self {
        Element::new(overlay)
    }
}

/// Wraps a sidebar sticky footer strip with consistent padding.
pub fn sidebar_footer_strip<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).width(Length::Fill).padding(Padding { top: 8.0, right: 10.0, bottom: 10.0, left: 6.0 }).into()
}

/// Slider row with compact decrement/value/increment controls.
#[allow(clippy::too_many_arguments)]
pub fn labeled_stepper_slider_row<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: String,
    value_label: String,
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    enabled: bool,
    on_change: impl Fn(f32) -> Message + 'a,
    on_release: Message,
    decrement: Message,
    increment: Message,
) -> Element<'a, Message> {
    let min = *range.start();
    let max = *range.end();
    let stepper = row![
        toolbar_icon_button(tokens, IconId::Minus, None, false, enabled && value > min, decrement),
        text(value_label).size(tokens.raw.font_size_sm).color(tokens.text).width(Length::Fixed(42.0)),
        toolbar_icon_button(tokens, IconId::Plus, None, false, enabled && value < max, increment)
    ]
    .spacing(2)
    .align_y(Alignment::Center);
    let header = row![
        text(label).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None),
        space::horizontal(),
        stepper
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let bar: Element<'a, Message> = if enabled {
        slider(range, value, on_change).step(step).on_release(on_release).width(Length::Fill).into()
    } else {
        slider(range, value, on_change).step(step).width(Length::Fill).into()
    };
    column![header, bar].spacing(2).width(Length::Fill).into()
}
