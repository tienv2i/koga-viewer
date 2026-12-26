//! Windows Photo Viewer-inspired bottom pill control bar & shared SSAA vector icons for `iced`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use iced::widget::image::Handle;
use iced::widget::{button, center, container, image, row, space, text, tooltip};
use iced::{Alignment, Border, Color, Element, Length, Padding, Shadow, Vector};
use photon_image_viewer_engine_ui::{ButtonVariant, IconId, Rgba8};
use photon_image_viewer_ui_kit::{
    ButtonInteractState, ButtonModel, PillActionItem, PillBarMetrics, PillBarSpec, rasterize_icon_rgba,
    resolve_button_style,
};

use crate::theme::{ThemeTokens, to_iced_color};
use crate::{ControlLookup, KitEvent};

type IconCacheMap = Mutex<HashMap<(u64, u32, u32), Handle>>;
static ICON_HANDLE_CACHE: OnceLock<IconCacheMap> = OnceLock::new();

/// Returns a cached 4x4 supersampled vector [`IconId`] bitmap handle for direct custom-widget rendering.
pub(crate) fn cached_icon_handle(icon: IconId, display_px: f32, color: Color) -> Handle {
    let size_px = (display_px * 2.0).round().clamp(16.0, 96.0) as u32;
    let rgba = to_rgba8(color);
    let key = (icon_tag(icon), size_px, pack_rgba(rgba));
    let cache = ICON_HANDLE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = cache.lock() {
        map.entry(key)
            .or_insert_with(|| Handle::from_rgba(size_px, size_px, rasterize_icon_rgba(icon, size_px, rgba)))
            .clone()
    } else {
        Handle::from_rgba(size_px, size_px, rasterize_icon_rgba(icon, size_px, rgba))
    }
}

/// Renders a cached 4x4 supersampled vector [`IconId`] bitmap as a crisp `iced` image widget.
pub fn vector_icon_widget<'a, Message: 'a>(icon: IconId, display_px: f32, color: Color) -> Element<'a, Message> {
    let handle = cached_icon_handle(icon, display_px, color);
    image(handle).width(Length::Fixed(display_px)).height(Length::Fixed(display_px)).into()
}

/// Renders a compact vector-icon action button strictly bound to a registered `control_id`.
pub fn action_icon_button<'a>(
    tokens: ThemeTokens,
    controls: &'a impl ControlLookup,
    window_id: u64,
    control_id: &'a str,
    active: bool,
) -> Element<'a, KitEvent> {
    let model = ButtonModel::from_control(controls.control(control_id), control_id, active);
    let enabled = model.enabled && !controls.is_ui_locked();
    let icon_color = icon_fg(tokens, model.variant, model.active, enabled);
    let inner: Element<'a, KitEvent> = match model.icon {
        Some(ic) => center(vector_icon_widget(ic, 15.0, icon_color)).into(),
        None => center(text("?").size(tokens.raw.font_size_sm).color(icon_color)).into(),
    };
    let mut b = button(inner)
        .width(Length::Fixed(26.0))
        .height(Length::Fixed(26.0))
        .padding(0)
        .style(move |_, st| tokens.button_style(st, model.variant, model.active));
    if enabled {
        b = b.on_press(KitEvent::TriggerControl { window_id, control_id: model.id });
    }
    wrap_tooltip(tokens, b.into(), model.tooltip, tooltip::Position::Bottom)
}

/// Renders a full-width centered single-row bottom control bar with a larger central play button.
pub fn floating_pill_bar<'a>(
    tokens: ThemeTokens,
    controls: &'a impl ControlLookup,
    window_id: u64,
    spec: &PillBarSpec<'_>,
    bottom_radius: f32,
) -> Element<'a, KitEvent> {
    let m = PillBarMetrics::default();
    let locked = controls.is_ui_locked();
    let has_div = spec.divider_before_last_right && spec.right_items.len() >= 2;
    let v_div = || {
        container(space::vertical())
            .width(Length::Fixed(1.0))
            .height(Length::Fixed(m.divider_height))
            .style(move |_| tokens.divider_style())
    };

    let mut capsule_row = row![].spacing(0).align_y(Alignment::Center);
    for (idx, item) in spec.left_items.iter().enumerate() {
        if idx > 0 {
            capsule_row = capsule_row.push(space::horizontal().width(Length::Fixed(m.item_spacing)));
        }
        capsule_row = capsule_row.push(pill_icon_btn(
            tokens,
            controls,
            window_id,
            item.control_id,
            item.active,
            item.is_danger,
            locked,
            m,
        ));
    }
    if !spec.left_items.is_empty() {
        capsule_row = capsule_row
            .push(space::horizontal().width(Length::Fixed(m.div_gap)))
            .push(v_div())
            .push(space::horizontal().width(Length::Fixed(m.div_gap)));
    }

    let playback_pill = container(
        row![
            nav_circle_btn(tokens, controls, window_id, spec.prev_id, locked, m),
            space::horizontal().width(Length::Fixed(4.0)),
            center_orb_btn(tokens, controls, window_id, spec.orb_id, spec.orb_active, locked, m),
            space::horizontal().width(Length::Fixed(4.0)),
            nav_circle_btn(tokens, controls, window_id, spec.next_id, locked, m),
        ]
        .spacing(0)
        .align_y(Alignment::Center),
    )
    .padding(Padding { top: 2.0, bottom: 2.0, left: 4.0, right: 4.0 })
    .align_y(Alignment::Center)
    .style(move |_| container::Style {
        background: Some(tokens.surface_alt.into()),
        text_color: Some(tokens.text),
        border: Border { color: Color::TRANSPARENT, width: 0.0, radius: 22.0.into() },
        ..container::Style::default()
    });

    capsule_row = capsule_row.push(playback_pill);

    if !spec.right_items.is_empty() {
        capsule_row = capsule_row
            .push(space::horizontal().width(Length::Fixed(m.div_gap)))
            .push(v_div())
            .push(space::horizontal().width(Length::Fixed(m.div_gap)));
    }
    let last_idx = spec.right_items.len().saturating_sub(1);
    for (idx, item) in spec.right_items.iter().enumerate() {
        if idx > 0 {
            if has_div && idx == last_idx {
                capsule_row = capsule_row
                    .push(space::horizontal().width(Length::Fixed(m.div_gap)))
                    .push(v_div())
                    .push(space::horizontal().width(Length::Fixed(m.div_gap)));
            } else {
                capsule_row = capsule_row.push(space::horizontal().width(Length::Fixed(m.item_spacing)));
            }
        }
        capsule_row = capsule_row.push(pill_icon_btn(
            tokens,
            controls,
            window_id,
            item.control_id,
            item.active,
            item.is_danger,
            locked,
            m,
        ));
    }

    let edge_count = spec.left_edge.len().max(spec.right_edge.len()).max(1);
    let side_w = (edge_count as f32) * m.icon_btn_size + (edge_count.saturating_sub(1) as f32) * m.item_spacing;
    let build_edge = |items: &[PillActionItem<'_>]| -> Element<'a, KitEvent> {
        let mut r = row![].spacing(m.item_spacing).align_y(Alignment::Center);
        for item in items {
            r = r.push(pill_icon_btn(
                tokens,
                controls,
                window_id,
                item.control_id,
                item.active,
                item.is_danger,
                locked,
                m,
            ));
        }
        r.into()
    };
    let left_slot = container(build_edge(spec.left_edge))
        .width(Length::Fixed(side_w))
        .align_x(iced::alignment::Horizontal::Left)
        .align_y(Alignment::Center);
    let right_slot = container(build_edge(spec.right_edge))
        .width(Length::Fixed(side_w))
        .align_x(iced::alignment::Horizontal::Right)
        .align_y(Alignment::Center);

    let full_row = row![left_slot, space::horizontal(), capsule_row, space::horizontal(), right_slot]
        .width(Length::Fill)
        .align_y(Alignment::Center);

    container(full_row)
        .width(Length::Fill)
        .height(Length::Fixed(m.strip_height))
        .padding(Padding { top: m.pad_y, bottom: m.pad_y, left: 12.0, right: 12.0 })
        .align_y(Alignment::Center)
        .style(move |_| tokens.footer_bar_style(bottom_radius))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn pill_icon_btn<'a>(
    tokens: ThemeTokens,
    controls: &'a impl ControlLookup,
    window_id: u64,
    control_id: &str,
    active: bool,
    is_danger: bool,
    locked: bool,
    m: PillBarMetrics,
) -> Element<'a, KitEvent> {
    let model = ButtonModel::from_control(controls.control(control_id), control_id, active);
    let enabled = model.enabled && !locked;
    let variant = if is_danger {
        ButtonVariant::Danger
    } else if active {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Ghost
    };
    let fg = if is_danger {
        if enabled { tokens.text_muted } else { Color { a: 0.45, ..tokens.text_muted } }
    } else {
        icon_fg(tokens, variant, active, enabled)
    };
    let body: Element<'a, KitEvent> = match model.icon {
        Some(ic) => center(vector_icon_widget(ic, m.icon_draw_px, fg)).into(),
        None => center(text("?").size(tokens.raw.font_size_sm).color(fg)).into(),
    };
    let mut b = button(body)
        .width(Length::Fixed(m.icon_btn_size))
        .height(Length::Fixed(m.icon_btn_size))
        .padding(0)
        .style(move |_, st| pill_btn_style(tokens, st, variant, active, is_danger, tokens.raw.radius_md));
    if enabled {
        b = b.on_press(KitEvent::TriggerControl { window_id, control_id: model.id });
    }
    wrap_tooltip(tokens, b.into(), model.tooltip, tooltip::Position::Top)
}

fn nav_circle_btn<'a>(
    tokens: ThemeTokens,
    controls: &'a impl ControlLookup,
    window_id: u64,
    control_id: &str,
    locked: bool,
    m: PillBarMetrics,
) -> Element<'a, KitEvent> {
    let model = ButtonModel::from_control(controls.control(control_id), control_id, false);
    let enabled = model.enabled && !locked;
    let fg = icon_fg(tokens, ButtonVariant::Ghost, false, enabled);
    let body: Element<'a, KitEvent> = match model.icon {
        Some(ic) => center(vector_icon_widget(ic, m.icon_draw_px + 1.0, fg)).into(),
        None => center(text("?").size(tokens.raw.font_size_sm).color(fg)).into(),
    };
    let mut b = button(body)
        .width(Length::Fixed(m.nav_wing_width))
        .height(Length::Fixed(m.nav_wing_height))
        .padding(0)
        .style(move |_, st| pill_btn_style(tokens, st, ButtonVariant::Ghost, false, false, m.nav_wing_radius));
    if enabled {
        b = b.on_press(KitEvent::TriggerControl { window_id, control_id: model.id });
    }
    wrap_tooltip(tokens, b.into(), model.tooltip, tooltip::Position::Top)
}

fn center_orb_btn<'a>(
    tokens: ThemeTokens,
    controls: &'a impl ControlLookup,
    window_id: u64,
    orb_id: &str,
    orb_active: bool,
    locked: bool,
    m: PillBarMetrics,
) -> Element<'a, KitEvent> {
    let model = ButtonModel::from_control(controls.control(orb_id), orb_id, orb_active);
    let enabled = model.enabled && !locked;
    let fg = icon_fg(tokens, ButtonVariant::Primary, true, enabled);
    let body: Element<'a, KitEvent> = match model.icon {
        Some(ic) => center(vector_icon_widget(ic, m.orb_icon_px, fg)).into(),
        None => center(text("?").size(tokens.raw.font_size_md).color(fg)).into(),
    };
    let mut b = button(body).width(Length::Fixed(m.orb_size)).height(Length::Fixed(m.orb_size)).padding(0).style(
        move |_, st| {
            let mut style = tokens.button_style(st, ButtonVariant::Primary, true);
            style.border = Border { color: Color::TRANSPARENT, width: 0.0, radius: (m.orb_size * 0.5).into() };
            style.shadow = Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 6.0,
            };
            style
        },
    );
    if enabled {
        b = b.on_press(KitEvent::TriggerControl { window_id, control_id: model.id });
    }
    wrap_tooltip(tokens, b.into(), model.tooltip, tooltip::Position::Top)
}

fn wrap_tooltip<'a, Message: 'a>(
    tokens: ThemeTokens,
    elem: Element<'a, Message>,
    tip: Option<String>,
    pos: tooltip::Position,
) -> Element<'a, Message> {
    if let Some(t) = tip {
        crate::overlay_safe_tooltip(
            elem,
            container(text(t).size(tokens.raw.font_size_sm)).padding(6).style(move |_| tokens.panel_style()),
            pos,
            4.0,
        )
    } else {
        elem
    }
}

fn pill_btn_style(
    tokens: ThemeTokens,
    status: button::Status,
    variant: ButtonVariant,
    active: bool,
    is_danger: bool,
    radius: f32,
) -> button::Style {
    let interact = match status {
        button::Status::Active => ButtonInteractState::Normal,
        button::Status::Hovered => ButtonInteractState::Hovered,
        button::Status::Pressed => ButtonInteractState::Pressed,
        button::Status::Disabled => ButtonInteractState::Disabled,
    };
    if is_danger && matches!(interact, ButtonInteractState::Normal | ButtonInteractState::Disabled) {
        return button::Style {
            background: None,
            text_color: tokens.text_muted,
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius.into() },
            shadow: Shadow::default(),
            snap: true,
        };
    }
    let resolved = resolve_button_style(&tokens.raw, variant, active, interact);
    let bg = if resolved.background.a > 0 { Some(to_iced_color(resolved.background).into()) } else { None };
    button::Style {
        background: bg,
        text_color: to_iced_color(resolved.text_color),
        border: Border {
            color: to_iced_color(resolved.border_color),
            width: resolved.border_width,
            radius: radius.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

fn icon_fg(tokens: ThemeTokens, variant: ButtonVariant, active: bool, enabled: bool) -> Color {
    let state = if enabled { ButtonInteractState::Normal } else { ButtonInteractState::Disabled };
    to_iced_color(resolve_button_style(&tokens.raw, variant, active, state).text_color)
}

fn to_rgba8(c: Color) -> Rgba8 {
    Rgba8::rgba(
        (c.r * 255.0).round().clamp(0.0, 255.0) as u8,
        (c.g * 255.0).round().clamp(0.0, 255.0) as u8,
        (c.b * 255.0).round().clamp(0.0, 255.0) as u8,
        (c.a * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn pack_rgba(c: Rgba8) -> u32 {
    u32::from_be_bytes([c.r, c.g, c.b, c.a])
}

const fn icon_tag(icon: IconId) -> u64 {
    icon.stable_key()
}
