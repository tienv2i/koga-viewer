//! Shared `iced` component kit backed 100% by `photon-image-viewer-ui-kit` tokens, button styles, and dialog specs.
//!
//! Domain-agnostic `iced` component kit for `Photon Image Viewer`.

use iced::advanced::layout::{self, Limits, Node};
use iced::advanced::renderer::{Quad, Renderer as CoreRenderer};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Layout, Shell, Widget};
use iced::widget::image::Handle;
use iced::widget::{
    button, center, column, container, image, mouse_area, opaque, pick_list, pin, row, scrollable, slider, space,
    stack, text, text_input, toggler, tooltip,
};
use iced::{Alignment, Border, Color, Element, Length, Padding, Point, Rectangle, Shadow, Size, Theme, mouse};
use photon_image_viewer_engine_ui::{ButtonVariant, DIALOG_TAB_FIELD_KEY, DialogFieldKind, DialogTabPlacement, IconId};
use photon_image_viewer_ui_kit::{
    ButtonModel, ButtonSize, ContextMenuEntry, ContextMenuMetrics, DialogFieldModel, DialogMetrics, DialogTabModel,
    DialogViewModel, ToggleSwitchMetrics, VERTICAL_TAB_COMPACT_BREAKPOINT, VERTICAL_TAB_RAIL_WIDTH, segment_edge,
};
use serde_json::{Value, json};

pub use crate::pill::{action_icon_button, floating_pill_bar, vector_icon_widget};
use crate::theme::ThemeTokens;
use crate::{ControlLookup, KitEvent};

/// Renders a themed toolbar/action button strictly bound to a registered `control_id`.
pub fn action_button<'a>(
    tokens: ThemeTokens,
    controls: &'a impl ControlLookup,
    window_id: u64,
    control_id: &'a str,
    active: bool,
) -> Element<'a, KitEvent> {
    let model = ButtonModel::from_control(controls.control(control_id), control_id, active);
    let pad = ButtonSize::Compact.padding();
    let mut btn = button(
        container(text(model.label).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(ButtonSize::Compact.min_height()))
    .padding([0, pad[0] as u16])
    .style(move |_, st| tokens.button_style(st, model.variant, model.active));
    if model.enabled && !controls.is_ui_locked() {
        btn = btn.on_press(KitEvent::TriggerControl { window_id, control_id: model.id });
    }
    let elem: Element<'a, KitEvent> = btn.into();
    if let Some(tip_text) = model.tooltip {
        crate::overlay_safe_tooltip(
            elem,
            container(text(tip_text).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
            tooltip::Position::Bottom,
            4.0,
        )
    } else {
        elem
    }
}

/// Renders a vector icon button enabled or locked based on `enabled`.
pub fn icon_button_enabled<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    icon: IconId,
    variant: ButtonVariant,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let fg = if enabled { tokens.text } else { tokens.text_muted };
    let icon_px = (tokens.raw.icon_size_sm - 1.0).max(11.0);
    let mut b = button(center(vector_icon_widget(icon, icon_px, fg)))
        .width(Length::Fixed(26.0))
        .height(Length::Fixed(26.0))
        .padding(0)
        .style(move |_, st| tokens.button_style(st, variant, false));
    if enabled {
        b = b.on_press(msg);
    }
    b.into()
}

/// Renders an enabled icon button (`Minimize`, `Maximize`, `Close`, ...) sized uniformly with `ui-egui`.
pub fn icon_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    icon: IconId,
    variant: ButtonVariant,
    msg: Message,
) -> Element<'a, Message> {
    icon_button_enabled(tokens, icon, variant, true, msg)
}

/// Renders a compact Ghost-variant toolbar icon button with optional active highlight and bottom tooltip.
pub fn toolbar_icon_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    icon: IconId,
    tooltip_text: Option<String>,
    active: bool,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let fg = if enabled { tokens.text } else { tokens.text_muted };
    let mut b = button(center(vector_icon_widget(icon, 15.0, fg)))
        .width(Length::Fixed(26.0))
        .height(Length::Fixed(26.0))
        .padding(0)
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, active));
    if enabled {
        b = b.on_press(msg);
    }
    let elem: Element<'a, Message> = b.into();
    if let Some(tip) = tooltip_text {
        crate::overlay_safe_tooltip(
            elem,
            container(text(tip).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
            tooltip::Position::Bottom,
            4.0,
        )
    } else {
        elem
    }
}

/// Renders a compact list/filmstrip item button using shared `ui-kit` styling.
pub fn list_item_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: &'a str,
    active: bool,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let variant = if active { ButtonVariant::Primary } else { ButtonVariant::Secondary };
    let pad = ButtonSize::Compact.padding();
    let mut b = button(
        container(text(label).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None))
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(ButtonSize::Compact.min_height()))
    .padding([0, pad[0] as u16])
    .style(move |_, st| tokens.button_style(st, variant, active));
    if enabled {
        b = b.on_press(msg);
    }
    b.into()
}

/// Renders a themed dialog footer button (`ButtonSize::Standard`).
pub fn dialog_button<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    button_id: impl Into<String>,
    label: impl Into<String>,
    variant: ButtonVariant,
) -> Element<'a, KitEvent> {
    let active = variant == ButtonVariant::Primary;
    let button_id = button_id.into();
    let label = label.into();
    let pad = ButtonSize::Standard.padding();
    let min_inner_w = (84.0 - pad[0] * 2.0).max(0.0);
    let content = column![
        space().width(Length::Fixed(min_inner_w)).height(Length::Fixed(0.0)),
        text(label).size(ButtonSize::Standard.font_size(&tokens.raw)).wrapping(text::Wrapping::None),
    ]
    .spacing(0)
    .align_x(Alignment::Center);
    button(container(content).height(Length::Fill).align_y(Alignment::Center))
        .height(Length::Fixed(ButtonSize::Standard.min_height()))
        .padding([0, pad[0] as u16])
        .style(move |_, st| tokens.button_style(st, variant, active))
        .on_press(KitEvent::DialogButtonPressed { window_id, dialog_id, button_id })
        .into()
}

/// Renders one typed field row inside a modal dialog from shared `ui-kit` [`DialogFieldModel`].
pub fn dialog_field_row<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    field: DialogFieldModel,
    metrics: DialogMetrics,
) -> Element<'a, KitEvent> {
    let fld = field.key;
    match field.kind {
        DialogFieldKind::Info => container(text(field.text_value).size(tokens.raw.font_size_sm))
            .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
            .width(Length::Fill)
            .style(move |_| tokens.panel_style())
            .into(),
        DialogFieldKind::Toggle => toggle_control(tokens, field.bool_value, "", !field.disabled, move |next| {
            KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(next) }
        }),
        DialogFieldKind::Select { options } => {
            if options.len() > 5 {
                let selected =
                    options.iter().find(|o| **o == field.text_value).cloned().or_else(|| options.first().cloned());
                let pl = pick_list(options, selected, move |chosen: String| KitEvent::DialogFieldChanged {
                    window_id,
                    dialog_id,
                    field: fld.clone(),
                    value: json!(chosen),
                })
                .width(Length::Fill)
                .text_size(tokens.raw.font_size_md)
                .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
                .style(move |_, st| tokens.pick_list_style(st))
                .menu_style(move |_| tokens.pick_menu_style());
                return pl.into();
            }
            segmented_group(tokens, &options, &field.text_value, !field.disabled, move |chosen| {
                KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(chosen) }
            })
        }
        DialogFieldKind::LocalizedSelect { options } => {
            let selected = options.iter().find(|option| option.value == field.text_value).cloned();
            if field.disabled {
                return text(selected.map_or_else(String::new, |option| option.label)).into();
            }
            let control = pick_list(options, selected, move |choice: photon_image_viewer_engine_ui::DialogChoice| {
                KitEvent::DialogFieldChanged { window_id, dialog_id, field: fld.clone(), value: json!(choice.value) }
            })
            .width(Length::Fill)
            .text_size(tokens.raw.font_size_md)
            .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
            .style(move |_, st| tokens.pick_list_style(st))
            .menu_style(move |_| tokens.pick_menu_style());
            control.into()
        }
        DialogFieldKind::Number { min, max, step } => {
            let val = field.number_value.clamp(min, max);
            let display = if !field.text_value.trim().is_empty() {
                field.text_value.clone()
            } else {
                crate::stepper::format_raw_number(val as f32, step as f32)
            };
            let fld_step = fld.clone();
            let stepper = crate::stepper::number_stepper(
                tokens,
                val as f32,
                display,
                (min as f32)..=(max as f32),
                step as f32,
                !field.disabled,
                move |next| {
                    let snapped = ((f64::from(next) - min) / step).round() * step + min;
                    let rounded = (snapped * 100.0).round() / 100.0;
                    KitEvent::DialogFieldChanged {
                        window_id,
                        dialog_id,
                        field: fld_step.clone(),
                        value: json!(rounded.clamp(min, max)),
                    }
                },
                None,
            );
            if (max - min) <= 400.0 && max > min {
                let sl = slider(min..=max, val, move |next| {
                    let rounded = ((next - min) / step).round() * step + min;
                    let snapped = (rounded * 100.0).round() / 100.0;
                    KitEvent::DialogFieldChanged {
                        window_id,
                        dialog_id,
                        field: fld.clone(),
                        value: json!(snapped.clamp(min, max)),
                    }
                })
                .step(step)
                .width(Length::Fill);
                return row![sl, stepper].spacing(8).align_y(Alignment::Center).into();
            }
            stepper.width(120.0).into()
        }
        DialogFieldKind::SavePath | DialogFieldKind::OpenPath => {
            let is_open = matches!(field.kind, DialogFieldKind::OpenPath);
            let placeholder = if field.label.trim().is_empty() { fld.clone() } else { field.label.clone() };
            let current_path = field.text_value.clone();
            let mut ti = text_input(&placeholder, &field.text_value)
                .width(Length::Fill)
                .size(tokens.raw.font_size_md)
                .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
                .style(move |_, st| tokens.input_style(st));
            if !field.disabled {
                let fld_txt = fld.clone();
                ti = ti.on_input(move |next| KitEvent::DialogFieldChanged {
                    window_id,
                    dialog_id,
                    field: fld_txt.clone(),
                    value: Value::String(next),
                });
            }
            let browse_event = if is_open {
                KitEvent::DialogBrowseOpenPath { window_id, dialog_id, field: fld, current_path }
            } else {
                KitEvent::DialogBrowseSavePath { window_id, dialog_id, field: fld, current_path }
            };
            let browse_btn = icon_button_enabled(
                tokens,
                IconId::FolderOpen,
                ButtonVariant::Secondary,
                !field.disabled,
                browse_event,
            );
            row![ti, browse_btn].spacing(6).align_y(Alignment::Center).into()
        }
        DialogFieldKind::Text => {
            let placeholder = if field.label.trim().is_empty() { fld.clone() } else { field.label.clone() };
            let mut ti = text_input(&placeholder, &field.text_value)
                .width(Length::Fill)
                .size(tokens.raw.font_size_md)
                .padding([metrics.input_padding[1] as u16, metrics.input_padding[0] as u16])
                .style(move |_, st| tokens.input_style(st));
            if !field.disabled {
                ti = ti.on_input(move |next| KitEvent::DialogFieldChanged {
                    window_id,
                    dialog_id,
                    field: fld.clone(),
                    value: Value::String(next),
                });
            }
            ti.into()
        }
    }
}

/// Renders a filmstrip thumbnail button (showing decoded RGBA8 preview or loading placeholder).
pub fn thumb_tile_button<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    label: &'a str,
    handle: Option<Handle>,
    active: bool,
    enabled: bool,
    msg: Message,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = if let Some(h) = handle {
        center(image(h).width(Length::Fill).height(Length::Fill)).into()
    } else {
        center(text("...").size(tokens.raw.font_size_sm).color(tokens.text_muted)).into()
    };
    let mut btn = button(body)
        .width(Length::Fixed(72.0))
        .height(Length::Fixed(54.0))
        .padding(3)
        .style(move |_, st| tokens.thumb_button_style(st, active, enabled));
    if enabled {
        btn = btn.on_press(msg);
    }
    tooltip(
        btn,
        container(text(label).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
        tooltip::Position::Top,
    )
    .into()
}

/// Renders a bottom-right corner resize grip inside a dialog footer strip.
pub fn dialog_resize_grip<'a>(tokens: ThemeTokens, size_px: f32) -> Element<'a, KitEvent> {
    let grip: Element<'a, KitEvent> = Element::new(ResizeGrip { color: tokens.text_muted, size_px });
    mouse_area(grip)
        .on_press(KitEvent::DialogResizeStart)
        .interaction(mouse::Interaction::ResizingDiagonallyDown)
        .into()
}

struct ResizeGrip {
    color: Color,
    size_px: f32,
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for ResizeGrip
where
    Renderer: CoreRenderer,
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size_px), Length::Fixed(self.size_px))
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        layout::atomic(limits, Length::Fixed(self.size_px), Length::Fixed(self.size_px))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        for i in 0..8 {
            let t = i as f32;
            let px = b.x + b.width - 3.0 - t;
            let py = b.y + b.height - 10.0 + t;
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(px, py), Size::new(1.5, 1.5)),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: true,
                },
                self.color,
            );
        }
        for i in 0..5 {
            let t = i as f32;
            let px = b.x + b.width - 3.0 - t;
            let py = b.y + b.height - 7.0 + t;
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(px, py), Size::new(1.5, 1.5)),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: true,
                },
                self.color,
            );
        }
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

/// Renders a unified `[on/off]` pill toggle switch styled identically to `ui-egui::kit::toggle_control`.
pub fn toggle_control<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    checked: bool,
    label: impl Into<String>,
    enabled: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    let tm = ToggleSwitchMetrics::default();
    let raw_label = label.into();
    let mut tg = toggler(checked)
        .size(tm.track_height)
        .spacing(tm.gap)
        .text_size(tokens.raw.font_size_sm)
        .style(move |_, st| tokens.toggler_style(st));
    if !raw_label.is_empty() {
        tg = tg.label(raw_label);
    }
    if enabled {
        tg = tg.on_toggle(on_toggle);
    }
    tg.into()
}

/// Renders a seamless multi-option horizontal segmented toggle `[opt | opt | opt]` spanning full width.
pub fn segmented_group<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    options: &[String],
    selected: &str,
    enabled: bool,
    on_select: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let count = options.len();
    let mut r = row![].spacing(0).width(Length::Fill).height(Length::Fixed(ButtonSize::Compact.min_height()));
    for (idx, opt) in options.iter().enumerate() {
        if idx > 0 {
            r = r.push(
                container(space::vertical())
                    .width(Length::Fixed(1.0))
                    .height(Length::Fill)
                    .style(move |_| tokens.divider_style()),
            );
        }
        let active = selected == opt;
        let edge = segment_edge(idx, count);
        let opt_val = opt.clone();
        let cb = on_select.clone();
        let mut b = button(center(
            text(opt.clone()).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None),
        ))
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .padding([0, 4])
        .style(move |_, st| tokens.segment_button_style(st, active, edge));
        if enabled {
            b = b.on_press(cb(opt_val));
        }
        r = r.push(b);
    }
    container(r).width(Length::Fill).padding(1).clip(true).style(move |_| tokens.segmented_frame_style()).into()
}

/// Renders a shared token-styled picker for L6 panels.
pub fn themed_pick_list<'a, T, Message>(
    tokens: ThemeTokens,
    options: Vec<T>,
    selected: Option<T>,
    enabled: bool,
    on_select: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message>
where
    T: Clone + PartialEq + std::fmt::Display + 'a,
    Message: Clone + 'a,
{
    if enabled {
        pick_list(options, selected, on_select)
            .width(Length::Fill)
            .text_size(tokens.raw.font_size_sm)
            .padding([5, 8])
            .style(move |_, state| tokens.pick_list_style(state))
            .menu_style(move |_| tokens.pick_menu_style())
            .into()
    } else {
        let label = selected.map_or_else(String::new, |value| value.to_string());
        text(label).size(tokens.raw.font_size_sm).color(tokens.text_muted).wrapping(text::Wrapping::None).into()
    }
}

pub fn divider<'a, Message: 'a>(tokens: ThemeTokens) -> Element<'a, Message> {
    container(space::horizontal())
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| tokens.divider_style())
        .into()
}

/// Wraps a toolbar strip in the shared theme toolbar frame.
pub fn themed_toolbar<'a, Message: 'a>(
    tokens: ThemeTokens,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .padding([tokens.raw.toolbar_padding[1], tokens.raw.toolbar_padding[0]])
        .width(Length::Fill)
        .style(move |_| tokens.toolbar_style())
        .into()
}

/// Wraps a bottom status/footer strip in the shared theme toolbar frame with optional rounded lower corners.
pub fn themed_footer_bar<'a, Message: 'a>(
    tokens: ThemeTokens,
    content: impl Into<Element<'a, Message>>,
    bottom_radius: f32,
) -> Element<'a, Message> {
    container(content)
        .padding([tokens.raw.toolbar_padding[1], tokens.raw.toolbar_padding[0]])
        .width(Length::Fill)
        .style(move |_| tokens.footer_bar_style(bottom_radius))
        .into()
}

/// Wraps a panel body in the shared themed panel frame.
pub fn themed_panel<'a, Message: 'a>(
    tokens: ThemeTokens,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content).padding(10).width(Length::Fill).style(move |_| tokens.panel_style()).into()
}

/// WidgetCard frame for grouped sidebar settings. The title stays inside the
/// continuous outline and the body is separated by one token hairline.
pub fn widget_card<'a, Message: 'a>(
    tokens: ThemeTokens,
    title: String,
    body: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let header = container(text(title).size(tokens.raw.font_size_sm).color(tokens.text).wrapping(text::Wrapping::None))
        .padding([8, 10])
        .width(Length::Fill);
    let divider = divider::<Message>(tokens);
    let content = container(body).padding([10, 10]).width(Length::Fill);
    container(column![header, divider, content].width(Length::Fill))
        .width(Length::Fill)
        .style(move |_| tokens.panel_style())
        .into()
}

pub fn widget_card_collapsible<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    title: String,
    body: impl Into<Element<'a, Message>>,
    collapsed: bool,
    on_toggle: Message,
) -> Element<'a, Message> {
    let header = row![
        text(title).size(tokens.raw.font_size_sm).color(tokens.text).wrapping(text::Wrapping::None),
        space::horizontal(),
        toolbar_icon_button(
            tokens,
            if collapsed { IconId::ChevronUp } else { IconId::ChevronRight },
            None,
            false,
            true,
            on_toggle
        ),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let header = container(header).padding([8, 10]).width(Length::Fill);
    let content: Element<'a, Message> =
        if collapsed { column![].into() } else { container(body).padding([10, 10]).width(Length::Fill).into() };
    container(column![header, divider::<Message>(tokens), content].width(Length::Fill))
        .width(Length::Fill)
        .style(move |_| tokens.panel_style())
        .into()
}

/// Renders a resizable right-hand docked sidebar with a draggable left resize border,
/// title header + hide button, top dropdown tool selector, scrollable body, and optional sticky footer.
#[allow(clippy::too_many_arguments)]
pub fn right_tool_sidebar<'a, T, Message>(
    tokens: ThemeTokens,
    width: f32,
    title: String,
    options: Vec<T>,
    selected: Option<T>,
    body: Element<'a, Message>,
    footer: Option<Element<'a, Message>>,
    enabled: bool,
    on_select: impl Fn(T) -> Message + 'a,
    on_close: Message,
    on_resize_start: Message,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    Message: Clone + 'a,
{
    let resize_visual = row![
        container(space::vertical())
            .width(Length::Fixed(1.0))
            .height(Length::Fill)
            .style(move |_| tokens.divider_style()),
        space::horizontal().width(Length::Fixed(4.0)),
    ]
    .width(Length::Fixed(5.0))
    .height(Length::Fill);
    let resize_handle: Element<'a, Message> = if enabled {
        mouse_area(resize_visual).on_press(on_resize_start).interaction(mouse::Interaction::ResizingHorizontally).into()
    } else {
        resize_visual.into()
    };

    let header = container(
        row![
            container(text(title).size(tokens.raw.font_size_md).color(tokens.text).wrapping(text::Wrapping::None))
                .width(Length::Fill)
                .clip(true),
            icon_button_enabled(tokens, IconId::Close, ButtonVariant::Ghost, enabled, on_close),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(38.0))
    .padding(Padding { top: 0.0, right: 8.0, bottom: 0.0, left: 6.0 })
    .align_y(Alignment::Center);

    let selector: Element<'a, Message> = if enabled {
        pick_list(options, selected, on_select)
            .width(Length::Fill)
            .text_size(tokens.raw.font_size_md)
            .padding([6, 8])
            .style(move |_, st| tokens.pick_list_style(st))
            .menu_style(move |_| tokens.pick_menu_style())
            .into()
    } else {
        let label = selected.map_or_else(String::new, |s| s.to_string());
        container(text(label).size(tokens.raw.font_size_md).color(tokens.text_muted).wrapping(text::Wrapping::None))
            .width(Length::Fill)
            .padding([6, 8])
            .style(move |_| tokens.panel_style())
            .into()
    };

    let selector_row =
        container(selector).width(Length::Fill).padding(Padding { top: 10.0, right: 10.0, bottom: 8.0, left: 6.0 });

    let scroll_body = scrollable(container(body).width(Length::Fill).padding(Padding {
        top: 4.0,
        right: 10.0,
        bottom: 10.0,
        left: 6.0,
    }))
    .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(4).margin(0).scroller_width(4)))
    .width(Length::Fill)
    .height(Length::Fill);

    let mut panel_col =
        column![header, divider(tokens), selector_row, scroll_body].width(Length::Fill).height(Length::Fill);
    if let Some(footer_el) = footer {
        panel_col = panel_col.push(divider(tokens)).push(footer_el);
    }

    container(row![resize_handle, panel_col].width(Length::Fill).height(Length::Fill))
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .style(move |_| tokens.toolbar_style())
        .into()
}

/// Top-level shared theme wrapper around every window's view tree.
pub fn themed_shell<'a, Message: 'a>(
    tokens: ThemeTokens,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content).width(Length::Fill).height(Length::Fill).style(move |_| tokens.shell_style()).into()
}

/// Wraps a dialog header strip with a draggable titlebar zone.
pub fn dialog_header_strip<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    title: String,
    close_msg: KitEvent,
) -> Element<'a, KitEvent> {
    let pad_x = metrics.header_padding[0];
    let pad_y = metrics.header_padding[1];
    let drag_label =
        container(text(title).font(tokens.font()).size(metrics.title_font_size).wrapping(text::Wrapping::None))
            .width(Length::Fill)
            .padding(Padding { top: pad_y + 2.0, right: 8.0, bottom: pad_y + 2.0, left: pad_x })
            .align_y(iced::alignment::Vertical::Center);
    let drag_zone = mouse_area(drag_label).on_press(KitEvent::DialogDragStart).interaction(mouse::Interaction::Grab);
    let close_btn = container(icon_button(tokens, IconId::Close, ButtonVariant::Ghost, close_msg))
        .padding(Padding { top: 0.0, right: pad_x, bottom: 0.0, left: 0.0 })
        .align_y(iced::alignment::Vertical::Center);
    let content = row![drag_zone, close_btn].spacing(0).align_y(Alignment::Center);
    container(content).width(Length::Fill).style(move |_| tokens.dialog_header_style()).into()
}

/// Renders a seamless horizontal tab switcher strip directly below a modal dialog's titlebar.
pub fn dialog_tab_strip<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    window_id: u64,
    dialog_id: u64,
    tabs: &[DialogTabModel],
) -> Element<'a, KitEvent> {
    let count = tabs.len();
    let mut r = row![].spacing(0).width(Length::Fill).height(Length::Fixed(ButtonSize::Compact.min_height()));
    for (idx, tab) in tabs.iter().enumerate() {
        if idx > 0 {
            r = r.push(
                container(space::vertical())
                    .width(Length::Fixed(1.0))
                    .height(Length::Fill)
                    .style(move |_| tokens.divider_style()),
            );
        }
        let active = tab.active;
        let edge = segment_edge(idx, count);
        let tab_id = tab.id.clone();
        let b = button(center(
            text(tab.label.clone()).size(ButtonSize::Compact.font_size(&tokens.raw)).wrapping(text::Wrapping::None),
        ))
        .width(Length::FillPortion(1))
        .height(Length::Fill)
        .padding([0, 6])
        .style(move |_, st| tokens.segment_button_style(st, active, edge))
        .on_press(KitEvent::DialogFieldChanged {
            window_id,
            dialog_id,
            field: DIALOG_TAB_FIELD_KEY.to_string(),
            value: Value::String(tab_id),
        });
        r = r.push(b);
    }
    let bar = container(r).width(Length::Fill).padding(1).clip(true).style(move |_| tokens.segmented_frame_style());
    container(bar)
        .width(Length::Fill)
        .padding([6, metrics.header_padding[0] as u16])
        .style(move |_| tokens.toolbar_style())
        .into()
}

/// Wraps a dialog footer strip cleanly at the bottom edge of a modal card.
pub fn dialog_footer_strip<'a, Message: 'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding([metrics.footer_padding[1] as u16, metrics.footer_padding[0] as u16])
        .style(move |_| tokens.dialog_footer_style())
        .into()
}

/// Wraps a dialog footer strip with a bottom-right corner resize grip overlay.
pub fn dialog_footer_strip_resizable<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    content: impl Into<Element<'a, KitEvent>>,
) -> Element<'a, KitEvent> {
    let footer_bar = dialog_footer_strip(tokens, metrics, content);
    let grip_overlay = container(dialog_resize_grip(tokens, metrics.resize_grip_size))
        .width(Length::Fill)
        .height(Length::Shrink)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(Padding { top: 0.0, right: 3.0, bottom: 3.0, left: 0.0 });
    stack![footer_bar, column![space::vertical(), grip_overlay].width(Length::Fill).height(Length::Fill)]
        .width(Length::Fill)
        .height(Length::Shrink)
        .into()
}

/// Renders a top-left anchored (optical-center initial, draggable & resizable) modal dialog card
/// over an input-blocking dimmed backdrop layer.
pub fn modal_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    window_size: Size,
) -> Element<'a, Message> {
    modal_overlay_with_preferred_width(tokens, base, dialog_card, dialog_pos, dialog_size, None, window_size)
}

pub fn modal_overlay_with_preferred_width<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    dialog_card: Element<'a, Message>,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    preferred_width: Option<f32>,
    window_size: Size,
) -> Element<'a, Message> {
    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let avail = [window_size.width.max(200.0), window_size.height.max(160.0)];
    let [_, cap_h] = metrics.max_viewport_size(avail);
    let max_avail_w = (avail[0] - 24.0).max(160.0);
    let max_avail_h = (avail[1] - 24.0).max(120.0);

    let default_w = metrics.effective_card_width(avail, preferred_width);
    let card_w = dialog_size.map_or(default_w, |s| s[0].min(max_avail_w));
    let ref_h = dialog_size.map_or(cap_h.min(440.0), |s| s[1].min(max_avail_h));
    let clamp_h = dialog_size.map_or(metrics.min_height.min(cap_h), |s| s[1].min(max_avail_h));
    let [pos_x, pos_y] = match dialog_pos {
        Some(pos) => metrics.clamp_top_left(avail, [card_w, clamp_h], pos),
        None => metrics.initial_top_left(avail, [card_w, ref_h]),
    };

    let avail_h_from_y = (avail[1] - pos_y - 12.0).max(120.0);
    let mut card_box = container(dialog_card).width(Length::Fixed(card_w));
    if let Some([_, h]) = dialog_size {
        card_box = card_box.height(Length::Fixed(h.min(max_avail_h).min(avail_h_from_y)));
    } else {
        card_box = card_box.max_height(cap_h.min(avail_h_from_y));
    }
    let card = opaque(card_box);
    let backdrop = opaque(
        container(pin(card).x(pos_x).y(pos_y))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| tokens.backdrop_style()),
    );
    stack![base, backdrop].width(Length::Fill).height(Length::Fill).into()
}

/// Renders a clamped floating right-click context menu over the current view.
pub fn context_menu_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    anchor: Point,
    window_size: Size,
    entries: &[ContextMenuEntry],
    window_id: u64,
    map_event: fn(KitEvent) -> Message,
) -> Element<'a, Message> {
    let m = ContextMenuMetrics::default();
    let label_size = tokens.raw.font_size_md;
    let shortcut_size = (label_size - 1.5).max(11.0);
    let menu_w = photon_image_viewer_ui_kit::compute_context_entries_width(entries, label_size, window_size.width);
    let est_h = entries.iter().fold(m.pad_y * 2.0, |acc, e| match e {
        ContextMenuEntry::Item { .. } => acc + m.item_height,
        ContextMenuEntry::Separator => acc + 7.0,
    });
    let max_h = (window_size.height - 8.0).max(80.0);
    let clamped_h = est_h.min(max_h);
    let pos_x = anchor.x.clamp(4.0, (window_size.width - menu_w - 4.0).max(4.0));
    let pos_y = anchor.y.clamp(4.0, (window_size.height - clamped_h - 4.0).max(4.0));

    let mut items_col = column![].spacing(0).width(Length::Fill);
    for entry in entries {
        match entry {
            ContextMenuEntry::Separator => {
                items_col = items_col.push(container(divider(tokens)).padding([3, 6]).width(Length::Fill));
            }
            ContextMenuEntry::Item { id, label, shortcut, command_id, enabled } => {
                let mut r = row![
                    container(text(label.clone()).size(label_size).wrapping(text::Wrapping::None))
                        .width(Length::Fill)
                        .clip(true),
                ]
                .spacing(6)
                .height(Length::Fill)
                .align_y(Alignment::Center);
                if !shortcut.is_empty() {
                    let sc_color = tokens.text_muted;
                    r = r.push(text(*shortcut).size(shortcut_size).color(sc_color).wrapping(text::Wrapping::None));
                }
                let enabled_val = *enabled;
                let mut b = button(r)
                    .width(Length::Fill)
                    .height(Length::Fixed(m.item_height))
                    .padding([0, m.pad_x as u16])
                    .style(move |_, st| tokens.menu_item_style(st, enabled_val));
                if enabled_val {
                    b = b.on_press(KitEvent::RunCommand {
                        window_id,
                        control_id: id.clone(),
                        command_id: (*command_id).to_string(),
                    });
                }
                items_col = items_col.push(b);
            }
        }
    }

    let inner_max_h = (max_h - m.pad_y * 2.0).max(48.0);
    let scrolled_items = container(
        scrollable(items_col)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(4).margin(0).scroller_width(4),
            ))
            .width(Length::Fill)
            .height(Length::Shrink),
    )
    .width(Length::Fill)
    .max_height(inner_max_h);

    let menu_card: Element<'a, KitEvent> = opaque(
        container(scrolled_items)
            .padding([m.pad_y as u16, 4])
            .width(Length::Fixed(menu_w))
            .style(move |_| tokens.popup_style()),
    );
    let dismiss_layer: Element<'a, KitEvent> = mouse_area(container(space()).width(Length::Fill).height(Length::Fill))
        .on_press(KitEvent::CloseContextMenu)
        .on_right_press(KitEvent::CloseContextMenu)
        .into();
    let positioned: Element<'a, KitEvent> = pin(menu_card).x(pos_x).y(pos_y).into();

    stack![base, dismiss_layer.map(map_event), positioned.map(map_event)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Renders an active notice banner as a seamless borderless toolbar strip with a dismiss action.
pub fn notice_banner<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    message: &'a str,
    enabled: bool,
    dismiss_msg: Message,
) -> Element<'a, Message> {
    let text_color = if enabled { tokens.text } else { tokens.text_muted };
    let content = row![
        text(message).size(tokens.raw.font_size_sm).color(text_color),
        space::horizontal(),
        icon_button_enabled(tokens, IconId::Close, ButtonVariant::Ghost, enabled, dismiss_msg),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    themed_toolbar(tokens, content)
}

/// Renders an edge Back/Next pill button along the left/right canvas zone.
pub fn edge_nav_pill<'a>(
    tokens: ThemeTokens,
    icon: IconId,
    tip_text: String,
    window_id: u64,
    control_id: &'a str,
    enabled: bool,
) -> Element<'a, KitEvent> {
    let fg = if enabled { tokens.text } else { tokens.text_muted };
    let mut btn = button(center(vector_icon_widget(icon, 18.0, fg)))
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(56.0))
        .style(move |_, st| tokens.button_style(st, ButtonVariant::Secondary, false));
    if enabled {
        btn = btn.on_press(KitEvent::TriggerControl { window_id, control_id: control_id.to_string() });
    }
    tooltip(
        btn,
        container(text(tip_text).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
        tooltip::Position::Top,
    )
    .into()
}

/// Renders an engine-driven [`DialogViewModel`] card for embedding inside [`modal_overlay`].
pub fn dialog_model_card_view<'a, Message: 'a>(
    tokens: ThemeTokens,
    model: DialogViewModel,
    window_id: u64,
    resizable_height: bool,
    max_card_height: Option<f32>,
    map_event: fn(KitEvent) -> Message,
) -> Element<'a, Message> {
    let card_w = model.preferred_width.unwrap_or(DialogMetrics::from_tokens(&tokens.raw).card_width);
    dialog_model_card(tokens, model, window_id, resizable_height, true, Some(card_w), max_card_height, None, &[])
        .map(map_event)
}

/// Renders an engine-driven [`DialogViewModel`] (e.g., Settings/Preferences) over a locking modal backdrop.
#[allow(clippy::too_many_arguments)]
pub fn dialog_model_overlay<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    model: DialogViewModel,
    window_id: u64,
    dialog_pos: Option<[f32; 2]>,
    dialog_size: Option<[f32; 2]>,
    window_size: Size,
    map_event: fn(KitEvent) -> Message,
) -> Element<'a, Message> {
    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let avail = [window_size.width.max(200.0), window_size.height.max(160.0)];
    let [_, cap_h] = metrics.max_viewport_size(avail);
    let max_avail_w = (avail[0] - 24.0).max(160.0);
    let preferred_width = model.preferred_width;
    let card_w = dialog_size.map_or(metrics.effective_card_width(avail, preferred_width), |s| s[0].min(max_avail_w));
    let max_card_h = dialog_pos.map_or(cap_h, |pos| cap_h.min((avail[1] - pos[1] - 12.0).max(120.0)));
    let card = dialog_model_card(
        tokens,
        model,
        window_id,
        dialog_size.is_some(),
        true,
        Some(card_w),
        Some(max_card_h),
        None,
        &[],
    )
    .map(map_event);
    modal_overlay_with_preferred_width(tokens, base, card, dialog_pos, dialog_size, preferred_width, window_size)
}

/// Positions an engine dialog at the right edge while leaving the uncovered canvas interactive.
#[allow(clippy::too_many_arguments)]
pub fn dialog_model_panel<'a, Message: 'a>(
    tokens: ThemeTokens,
    base: Element<'a, Message>,
    model: DialogViewModel,
    window_id: u64,
    window_size: Size,
    map_event: fn(KitEvent) -> Message,
    preview: Option<Handle>,
    tools: &[(&str, IconId)],
) -> Element<'a, Message> {
    let panel_w = 352.0_f32.min((window_size.width - 32.0).max(220.0));
    let max_card_h = (window_size.height - 32.0).max(160.0);
    let card =
        dialog_model_card(tokens, model, window_id, false, false, Some(panel_w), Some(max_card_h), preview, tools)
            .map(map_event);
    stack![
        base,
        container(opaque(container(card).width(Length::Fixed(panel_w))))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Center)
            .padding(16)
    ]
    .into()
}

#[allow(clippy::too_many_arguments)]
fn dialog_model_card<'a>(
    tokens: ThemeTokens,
    model: DialogViewModel,
    window_id: u64,
    resizable_height: bool,
    show_resize_grip: bool,
    card_width: Option<f32>,
    max_card_height: Option<f32>,
    preview: Option<Handle>,
    tools: &[(&str, IconId)],
) -> Element<'a, KitEvent> {
    let metrics = DialogMetrics::from_tokens(&tokens.raw);
    let header = dialog_header_strip(
        tokens,
        metrics,
        model.title,
        KitEvent::DialogButtonPressed { window_id, dialog_id: model.id, button_id: "cancel".to_string() },
    );

    let mut body = column![].spacing(metrics.section_spacing);
    if let Some(preview) = preview {
        body = body.push(image(preview).width(Length::Fill).height(104.0));
    }
    for field in model.fields {
        if field.key == "tool"
            && !tools.is_empty()
            && let DialogFieldKind::LocalizedSelect { options } = &field.kind
        {
            body = body.push(dialog_tools(tokens, options, tools, &field.text_value, [window_id, model.id]));
            continue;
        }
        let label = field.label.clone();
        let inline = field.is_inline_row();
        let is_toggle = matches!(field.kind, DialogFieldKind::Toggle);
        let control = dialog_field_row(tokens, window_id, model.id, field, metrics);
        if inline {
            let mut r = row![
                container(text(label).size(metrics.label_font_size).color(tokens.text_muted))
                    .width(Length::Fixed(metrics.inline_label_width)),
            ]
            .spacing(10)
            .width(Length::Fill)
            .align_y(Alignment::Center);
            if is_toggle {
                r = r.push(space::horizontal());
            }
            body = body.push(r.push(control));
        } else if label.trim().is_empty() {
            body = body.push(control);
        } else {
            body = body.push(
                column![text(label).size(metrics.label_font_size).color(tokens.text_muted), control]
                    .spacing(metrics.field_spacing),
            );
        }
    }
    if let Some((pct, label)) = model.progress {
        let filled = u16::from(pct.clamp(1, 100));
        let empty = 100u16.saturating_sub(filled);
        let mut track =
            row![container(space::horizontal()).width(Length::FillPortion(filled)).height(Length::Fixed(4.0)).style(
                move |_| container::Style {
                    background: Some(tokens.accent.into()),
                    border: Border { radius: tokens.raw.radius_sm.into(), ..Border::default() },
                    ..container::Style::default()
                },
            ),]
            .width(Length::Fill);
        if empty > 0 {
            track =
                track.push(container(space::horizontal()).width(Length::FillPortion(empty)).height(Length::Fixed(4.0)));
        }
        let bar = container(track).width(Length::Fill).height(Length::Fixed(4.0)).style(move |_| container::Style {
            background: Some(tokens.surface_alt.into()),
            border: Border { radius: tokens.raw.radius_sm.into(), ..Border::default() },
            ..container::Style::default()
        });
        body = body.push(
            column![
                row![
                    text(label).size(metrics.label_font_size).color(tokens.text_muted),
                    space::horizontal(),
                    text(format!("{pct}%")).size(metrics.label_font_size).color(tokens.text_muted),
                ]
                .align_y(Alignment::Center),
                bar,
            ]
            .spacing(4),
        );
    }
    if let Some(err) = model.error {
        body = body.push(text(err).size(metrics.label_font_size).color(tokens.danger));
    }

    let use_left_rail = model.tab_placement == DialogTabPlacement::Left
        && !model.tabs.is_empty()
        && card_width.unwrap_or(metrics.card_width) >= VERTICAL_TAB_COMPACT_BREAKPOINT;
    let body_height = if resizable_height { Length::Fill } else { Length::Shrink };
    let mut body_scroll =
        container(scrollable(container(body).padding(metrics.body_padding as u16).width(Length::Fill)))
            .width(Length::Fill)
            .height(body_height);
    if !resizable_height {
        let cap_h = max_card_height.unwrap_or(metrics.max_height);
        body_scroll = body_scroll.max_height(metrics.body_max_height(cap_h, !model.tabs.is_empty() && !use_left_rail));
    }

    let mut footer_row = row![].spacing(metrics.footer_spacing).align_y(Alignment::Center);
    for btn in model.left_buttons {
        footer_row = footer_row.push(dialog_button(tokens, window_id, model.id, btn.id, btn.label, btn.variant));
    }
    if model.show_live_preview {
        let did = model.id;
        footer_row = footer_row.push(toggle_control(
            tokens,
            model.live_preview,
            model.live_preview_label,
            true,
            move |enabled| KitEvent::DialogLivePreviewToggled { window_id, dialog_id: did, enabled },
        ));
    }
    footer_row = footer_row.push(space::horizontal());
    for btn in model.right_buttons {
        footer_row = footer_row.push(dialog_button(tokens, window_id, model.id, btn.id, btn.label, btn.variant));
    }
    let footer = if show_resize_grip {
        dialog_footer_strip_resizable(tokens, metrics, footer_row)
    } else {
        dialog_footer_strip(tokens, metrics, footer_row)
    };

    let mut card_col = column![header, divider(tokens)];
    let main_region: Element<'a, KitEvent> = if use_left_rail {
        let rail = dialog_vertical_tab_rail(tokens, metrics, window_id, model.id, &model.tabs);
        let v_div = container(space::vertical())
            .width(Length::Fixed(1.0))
            .height(Length::Fill)
            .style(move |_| tokens.divider_style());
        row![rail, v_div, body_scroll].width(Length::Fill).height(body_height).into()
    } else {
        if !model.tabs.is_empty() {
            let nav: Element<'a, KitEvent> = if model.tab_placement == DialogTabPlacement::Left {
                dialog_compact_tab_picker(tokens, window_id, model.id, &model.tabs)
            } else {
                dialog_tab_strip(tokens, metrics, window_id, model.id, &model.tabs)
            };
            card_col = card_col.push(nav).push(divider(tokens));
        }
        body_scroll.into()
    };
    let card_col =
        card_col.push(main_region).push(divider(tokens)).push(footer).width(Length::Fill).height(body_height);

    let card_body = container(card_col).width(Length::Fill).height(body_height).clip(true).style(move |_| {
        let mut st = tokens.dialog_style();
        st.border.width = 0.0;
        st.border.color = Color::TRANSPARENT;
        st
    });
    let card_border = container(space()).width(Length::Fill).height(Length::Fill).style(move |_| container::Style {
        background: None,
        border: Border { color: tokens.border, width: metrics.border_width, radius: metrics.radius.into() },
        snap: true,
        ..container::Style::default()
    });
    stack![card_body, card_border].width(Length::Fill).height(body_height).into()
}

fn dialog_vertical_tab_rail<'a>(
    tokens: ThemeTokens,
    metrics: DialogMetrics,
    window_id: u64,
    dialog_id: u64,
    tabs: &[DialogTabModel],
) -> Element<'a, KitEvent> {
    let mut rail = column![].spacing(4).width(Length::Fill);
    for tab in tabs {
        let active = tab.active;
        let tab_id = tab.id.clone();
        let indicator_color = if active { tokens.accent } else { Color::TRANSPARENT };
        let indicator =
            container(space()).width(Length::Fixed(3.0)).height(Length::Fixed(16.0)).style(move |_| container::Style {
                background: Some(indicator_color.into()),
                border: Border { radius: 2.0.into(), ..Border::default() },
                ..container::Style::default()
            });
        let label = text(tab.label.clone())
            .size(metrics.label_font_size)
            .color(if active { tokens.text } else { tokens.text_muted })
            .wrapping(text::Wrapping::None);
        let btn = button(row![indicator, label].spacing(8).align_y(Alignment::Center).width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fixed(30.0))
            .padding([4, 8])
            .style(move |_, st| tokens.button_style(st, ButtonVariant::Ghost, active))
            .on_press(KitEvent::DialogFieldChanged {
                window_id,
                dialog_id,
                field: DIALOG_TAB_FIELD_KEY.to_string(),
                value: json!(tab_id),
            });
        rail = rail.push(btn);
    }
    container(rail)
        .width(Length::Fixed(VERTICAL_TAB_RAIL_WIDTH))
        .height(Length::Fill)
        .padding([10, 8])
        .style(move |_| container::Style { background: Some(tokens.surface_alt.into()), ..container::Style::default() })
        .into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CompactTabChoice {
    id: String,
    label: String,
}

impl std::fmt::Display for CompactTabChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn dialog_compact_tab_picker<'a>(
    tokens: ThemeTokens,
    window_id: u64,
    dialog_id: u64,
    tabs: &[DialogTabModel],
) -> Element<'a, KitEvent> {
    let choices: Vec<CompactTabChoice> =
        tabs.iter().map(|t| CompactTabChoice { id: t.id.clone(), label: t.label.clone() }).collect();
    let selected = tabs
        .iter()
        .find(|t| t.active)
        .or_else(|| tabs.first())
        .map(|t| CompactTabChoice { id: t.id.clone(), label: t.label.clone() });
    let picker = themed_pick_list(tokens, choices, selected, true, move |choice| KitEvent::DialogFieldChanged {
        window_id,
        dialog_id,
        field: DIALOG_TAB_FIELD_KEY.to_string(),
        value: json!(choice.id),
    });
    container(picker).width(Length::Fill).padding([8, 12]).into()
}

fn dialog_tools<'a>(
    tokens: ThemeTokens,
    options: &[photon_image_viewer_engine_ui::DialogChoice],
    tools: &[(&str, IconId)],
    selected: &str,
    [window_id, dialog_id]: [u64; 2],
) -> Element<'a, KitEvent> {
    let mut buttons = row![].spacing(4);
    for &(value, icon) in tools {
        let Some(choice) = options.iter().find(|choice| choice.value == value) else { continue };
        let active = selected == value;
        let control = button(center(vector_icon_widget(icon, 14.0, tokens.text)))
            .width(28.0)
            .height(28.0)
            .padding(0)
            .style(move |_, status| tokens.button_style(status, ButtonVariant::Ghost, active))
            .on_press(KitEvent::DialogFieldChanged {
                window_id,
                dialog_id,
                field: "tool".to_string(),
                value: json!(choice.value),
            });
        buttons = buttons.push(tooltip(
            control,
            container(text(choice.label.clone()).size(tokens.raw.font_size_sm).color(tokens.text))
                .padding(6)
                .style(move |_| tokens.panel_style()),
            tooltip::Position::Bottom,
        ));
    }
    buttons.into()
}

/// Fixed width of the vertical right dock rail paired with collapsible tool sidebars.
pub const RIGHT_DOCK_RAIL_WIDTH: f32 = 36.0;

/// One icon slot inside [`right_dock_rail`].
pub struct DockRailItem<Message> {
    pub icon: IconId,
    pub tooltip: String,
    pub active: bool,
    pub enabled: bool,
    pub on_press: Message,
}

/// Shared vertical right dock rail (`L5`) with `28×28` Ghost tool buttons and a bottom collapse/expand toggle.
#[allow(clippy::too_many_arguments)]
pub fn right_dock_rail<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    primary_items: Vec<DockRailItem<Message>>,
    secondary_items: Vec<DockRailItem<Message>>,
    collapsed: bool,
    collapse_tooltip: String,
    collapse_enabled: bool,
    on_toggle_collapse: Message,
) -> Element<'a, Message> {
    let mut rail = column![].spacing(4).align_x(Alignment::Center).width(Length::Fill);

    for item in primary_items {
        rail = rail.push(dock_rail_button(tokens, item));
    }

    if !secondary_items.is_empty() {
        rail = rail.push(container(divider(tokens)).padding([4, 4]).width(Length::Fill));
        for item in secondary_items {
            rail = rail.push(dock_rail_button(tokens, item));
        }
    }

    let collapse_item = DockRailItem {
        icon: if collapsed { IconId::ChevronLeft } else { IconId::ChevronRight },
        tooltip: collapse_tooltip,
        active: false,
        enabled: collapse_enabled,
        on_press: on_toggle_collapse,
    };

    let rail_col = column![rail, space::vertical(), dock_rail_button(tokens, collapse_item)]
        .width(Length::Fixed(RIGHT_DOCK_RAIL_WIDTH - 1.0))
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .padding([6, 0]);

    let rail_bg = container(rail_col)
        .width(Length::Fixed(RIGHT_DOCK_RAIL_WIDTH - 1.0))
        .height(Length::Fill)
        .style(move |_| tokens.toolbar_style());

    let v_div =
        container(space()).width(Length::Fixed(1.0)).height(Length::Fill).style(move |_| tokens.divider_style());

    row![v_div, rail_bg].width(Length::Fixed(RIGHT_DOCK_RAIL_WIDTH)).height(Length::Fill).into()
}

fn dock_rail_button<'a, Message: Clone + 'a>(tokens: ThemeTokens, item: DockRailItem<Message>) -> Element<'a, Message> {
    let icon_color = if !item.enabled {
        tokens.text_muted
    } else if item.active {
        tokens.accent
    } else {
        tokens.text
    };
    let mut btn = button(center(vector_icon_widget(item.icon, 15.0, icon_color)))
        .width(Length::Fixed(28.0))
        .height(Length::Fixed(28.0))
        .padding(0)
        .style(move |_, status| tokens.button_style(status, ButtonVariant::Ghost, item.active));
    if item.enabled {
        btn = btn.on_press(item.on_press);
    }
    crate::overlay_safe_tooltip(
        btn,
        container(text(item.tooltip).size(tokens.raw.font_size_sm).color(tokens.text).wrapping(text::Wrapping::None))
            .padding([4, 8])
            .style(move |_| tokens.popup_style()),
        tooltip::Position::Left,
        6.0,
    )
}
