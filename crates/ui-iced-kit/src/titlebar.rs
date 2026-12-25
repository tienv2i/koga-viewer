//! Shared client-side window titlebar and perimeter resize chrome (`L5`, `iced`).
//!
//! Activated automatically on GNOME Wayland sessions (where Mutter omits `xdg-decoration` SSD)
//! so `Photon Image Viewer` stays 100% native Wayland with crisp fractional
//! scaling, GNOME `button-layout` parity, and `DesignTokens`-aligned visuals.

use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use iced::widget::{button, center, column, container, image, mouse_area, row, space, stack, text};
use iced::{Alignment, Border, Color, Element, Length, Shadow, Task, Vector, mouse, window};
use photon_image_viewer_engine_ui::IconId;
use photon_image_viewer_ui_kit::{
    TitlebarDoubleClickAction, WindowChromeConfig, WindowChromeMetrics, WindowControlButton, WindowResizeEdge,
};

use crate::kit::divider;
use crate::pill::vector_icon_widget;
use crate::theme::ThemeTokens;

const DOUBLE_CLICK_MS: u64 = 350;

/// Window chrome interaction events emitted by [`window_titlebar`] and [`wrap_with_window_chrome`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowChromeEvent {
    DragTitlebar,
    DoubleClickTitlebar,
    Minimize,
    ToggleMaximize,
    Close,
    Resize(WindowResizeEdge),
}

/// Executes a [`WindowChromeEvent`] against `window_id`, including 350ms double-click detection
/// on titlebar drags (reliable even when Wayland `xdg_toplevel.move` grabs the first press).
pub fn handle_window_chrome_event<M: 'static>(
    event: WindowChromeEvent,
    config: &WindowChromeConfig,
    last_drag_click: &mut Option<Instant>,
    window_id: window::Id,
) -> Task<M> {
    match event {
        WindowChromeEvent::DragTitlebar => {
            let now = Instant::now();
            if let Some(prev) = *last_drag_click
                && now.duration_since(prev) <= Duration::from_millis(DOUBLE_CLICK_MS)
            {
                *last_drag_click = None;
                return run_double_click_action(config.double_click, window_id);
            }
            *last_drag_click = Some(now);
            window::drag(window_id)
        }
        WindowChromeEvent::DoubleClickTitlebar => {
            *last_drag_click = None;
            run_double_click_action(config.double_click, window_id)
        }
        WindowChromeEvent::Minimize => window::minimize(window_id, true),
        WindowChromeEvent::ToggleMaximize => window::toggle_maximize(window_id),
        WindowChromeEvent::Close => window::close(window_id),
        WindowChromeEvent::Resize(edge) => window::drag_resize(window_id, map_resize_direction(edge)),
    }
}

fn run_double_click_action<M: 'static>(action: TitlebarDoubleClickAction, window_id: window::Id) -> Task<M> {
    match action {
        TitlebarDoubleClickAction::ToggleMaximize => window::toggle_maximize(window_id),
        TitlebarDoubleClickAction::Minimize => window::minimize(window_id, true),
        TitlebarDoubleClickAction::None => Task::none(),
    }
}

const fn map_resize_direction(edge: WindowResizeEdge) -> window::Direction {
    match edge {
        WindowResizeEdge::North => window::Direction::North,
        WindowResizeEdge::South => window::Direction::South,
        WindowResizeEdge::East => window::Direction::East,
        WindowResizeEdge::West => window::Direction::West,
        WindowResizeEdge::NorthEast => window::Direction::NorthEast,
        WindowResizeEdge::SouthEast => window::Direction::SouthEast,
        WindowResizeEdge::NorthWest => window::Direction::NorthWest,
        WindowResizeEdge::SouthWest => window::Direction::SouthWest,
    }
}

/// Renders the shared GNOME-aware window titlebar (`height = 36px`) honoring GNOME `button-layout`.
pub fn window_titlebar<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    config: &WindowChromeConfig,
    app_icon: Option<Handle>,
    title: String,
    on_event: impl Fn(WindowChromeEvent) -> M + Clone + 'a,
) -> Element<'a, M> {
    let m = WindowChromeMetrics::standard();
    let side_count = config.buttons.left.len().max(config.buttons.right.len()).max(1);
    let side_width = (side_count as f32) * m.button_size + ((side_count.saturating_sub(1)) as f32) * m.button_spacing;

    let left_cluster = build_side_cluster(tokens, m, &config.buttons.left, app_icon.clone(), &on_event);
    let right_cluster = build_side_cluster(
        tokens,
        m,
        &config.buttons.right,
        if config.buttons.left.is_empty() { None } else { app_icon },
        &on_event,
    );

    let title_label = container(text(title).size(m.title_font_size).color(tokens.text).wrapping(text::Wrapping::None))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center)
        .clip(true)
        .padding([0, 8]);

    let drag_zone = mouse_area(title_label).on_press(on_event(WindowChromeEvent::DragTitlebar));

    let bar_row = row![
        container(left_cluster)
            .width(Length::Fixed(side_width))
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Left)
            .align_y(iced::alignment::Vertical::Center),
        drag_zone,
        container(right_cluster)
            .width(Length::Fixed(side_width))
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Center),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(m.titlebar_height))
    .padding([0, m.horizontal_padding as u16])
    .align_y(Alignment::Center);

    container(bar_row)
        .width(Length::Fill)
        .height(Length::Fixed(m.titlebar_height))
        .style(move |_| tokens.toolbar_style())
        .into()
}

fn build_side_cluster<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    m: WindowChromeMetrics,
    buttons: &[WindowControlButton],
    app_icon: Option<Handle>,
    on_event: &(impl Fn(WindowChromeEvent) -> M + Clone + 'a),
) -> Element<'a, M> {
    let mut r = row![].spacing(m.button_spacing).align_y(Alignment::Center);
    if buttons.is_empty() {
        if let Some(handle) = app_icon {
            let badge =
                container(image(handle).width(Length::Fixed(m.app_icon_size)).height(Length::Fixed(m.app_icon_size)))
                    .padding([0, 4]);
            r = r.push(badge);
        }
        return r.into();
    }
    for &btn in buttons {
        r = r.push(window_control_button(tokens, m, btn, on_event));
    }
    r.into()
}

fn window_control_button<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    m: WindowChromeMetrics,
    kind: WindowControlButton,
    on_event: &(impl Fn(WindowChromeEvent) -> M + Clone + 'a),
) -> Element<'a, M> {
    let (icon, event, is_close) = match kind {
        WindowControlButton::Minimize => (IconId::Minimize, WindowChromeEvent::Minimize, false),
        WindowControlButton::Maximize => (IconId::Maximize, WindowChromeEvent::ToggleMaximize, false),
        WindowControlButton::Close => (IconId::Close, WindowChromeEvent::Close, true),
    };
    let radius = m.button_size * 0.5;
    let icon_fg = tokens.text;
    button(center(vector_icon_widget(icon, m.icon_size, icon_fg)))
        .width(Length::Fixed(m.button_size))
        .height(Length::Fixed(m.button_size))
        .padding(0)
        .style(move |_, status| {
            let (bg, txt) = match status {
                button::Status::Hovered => {
                    if is_close {
                        (Some(tokens.danger.into()), Color::WHITE)
                    } else {
                        (Some(tokens.surface_alt.into()), tokens.text)
                    }
                }
                button::Status::Pressed => {
                    if is_close {
                        (Some(tokens.danger.into()), Color::WHITE)
                    } else {
                        (Some(tokens.border.into()), tokens.text)
                    }
                }
                button::Status::Active | button::Status::Disabled => (None, tokens.text_muted),
            };
            button::Style {
                background: bg,
                text_color: txt,
                border: Border { color: Color::TRANSPARENT, width: 0.0, radius: radius.into() },
                ..button::Style::default()
            }
        })
        .on_press(on_event(event))
        .into()
}

/// Renders a compact cluster of client-side window control buttons (minimize/maximize/close)
/// suitable for embedding directly inside a unified MenuBar/titlebar row.
pub fn window_control_cluster<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    buttons: &[WindowControlButton],
    on_event: impl Fn(WindowChromeEvent) -> M + Clone + 'a,
) -> Element<'a, M> {
    let mut m = WindowChromeMetrics::standard();
    m.button_size = 24.0;
    m.icon_size = 11.0;
    m.button_spacing = 4.0;
    let mut r = row![].spacing(m.button_spacing).align_y(Alignment::Center);
    for &btn in buttons {
        r = r.push(window_control_button(tokens, m, btn, &on_event));
    }
    r.into()
}

/// Horizontal distance (px) from the window's right edge to the right edge of `right_actions`
/// inside [`unified_header_bar`], accounting for padding, separator, and right window controls.
#[must_use]
pub fn unified_header_right_inset(config: &WindowChromeConfig, fullscreen: bool) -> f32 {
    let m = WindowChromeMetrics::standard();
    if !config.custom_titlebar || fullscreen || config.buttons.right.is_empty() {
        return m.horizontal_padding;
    }
    let n = config.buttons.right.len() as f32;
    let cluster_w = n * 24.0 + (n - 1.0).max(0.0) * 4.0;
    m.horizontal_padding + cluster_w + 1.0 + 12.0
}

/// Renders a unified header bar merging optional left actions, a draggable window title zone,
/// right-side actions (e.g., burger menu button), and GNOME-aware client-side window
/// controls (`minimize`/`maximize`/`close`) into a single compact strip.
#[allow(clippy::too_many_arguments)]
pub fn unified_header_bar<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    config: &WindowChromeConfig,
    fullscreen: bool,
    maximized: bool,
    app_icon: Option<Handle>,
    title: String,
    left_actions: Option<Element<'a, M>>,
    right_actions: Element<'a, M>,
    on_chrome: impl Fn(WindowChromeEvent) -> M + Clone + 'a,
) -> Element<'a, M> {
    let m = WindowChromeMetrics::standard();
    let show_csd = config.custom_titlebar && !fullscreen;
    let top_radius = if show_csd && !maximized { m.corner_radius } else { 0.0 };
    let v_sep = || {
        container(space::vertical())
            .width(Length::Fixed(1.0))
            .height(Length::Fixed(16.0))
            .style(move |_| tokens.divider_style())
    };

    let mut bar_row = row![]
        .spacing(6)
        .width(Length::Fill)
        .height(Length::Fixed(m.titlebar_height))
        .padding([0, m.horizontal_padding as u16])
        .align_y(Alignment::Center);

    if show_csd && !config.buttons.left.is_empty() {
        bar_row = bar_row.push(window_control_cluster(tokens, &config.buttons.left, on_chrome.clone()));
        if left_actions.is_some() {
            bar_row = bar_row.push(v_sep());
        }
    } else if show_csd && let Some(handle) = app_icon {
        bar_row = bar_row.push(
            container(image(handle).width(Length::Fixed(m.app_icon_size)).height(Length::Fixed(m.app_icon_size)))
                .padding([0, 2]),
        );
    }

    if let Some(left) = left_actions {
        bar_row = bar_row.push(left);
    }

    if show_csd {
        let title_label =
            container(text(title).size(tokens.raw.font_size_md).color(tokens.text).wrapping(text::Wrapping::None))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Center)
                .clip(true)
                .padding([0, 8]);
        bar_row = bar_row.push(mouse_area(title_label).on_press(on_chrome(WindowChromeEvent::DragTitlebar)));
    } else {
        bar_row = bar_row.push(space::horizontal());
    }

    bar_row = bar_row.push(right_actions);

    if show_csd && !config.buttons.right.is_empty() {
        bar_row = bar_row.push(v_sep()).push(window_control_cluster(tokens, &config.buttons.right, on_chrome));
    }

    container(bar_row)
        .width(Length::Fill)
        .height(Length::Fixed(m.titlebar_height))
        .style(move |_| tokens.header_bar_style(top_radius))
        .into()
}

/// Wraps `content` in the shared rounded `1px` perimeter frame, soft window drop shadow,
/// and 8-direction Wayland resize grab strips without adding a separate top titlebar.
pub fn wrap_with_window_frame<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    config: &WindowChromeConfig,
    fullscreen: bool,
    maximized: bool,
    content: Element<'a, M>,
    on_event: impl Fn(WindowChromeEvent) -> M + Clone + 'a,
) -> Element<'a, M> {
    if !config.custom_titlebar || fullscreen {
        return content;
    }
    let m = WindowChromeMetrics::standard();
    let rounded = !maximized;
    let corner_radius = if rounded { m.corner_radius } else { 0.0 };
    let shadow_margin = if rounded { m.shadow_margin } else { 0.0 };
    let shadow = if rounded {
        Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.36), offset: Vector::new(0.0, 4.0), blur_radius: 14.0 }
    } else {
        Shadow::default()
    };

    let framed =
        container(content).width(Length::Fill).height(Length::Fill).clip(true).style(move |_| container::Style {
            background: Some(tokens.background.into()),
            text_color: Some(tokens.text),
            border: Border { color: Color::TRANSPARENT, width: 0.0, radius: corner_radius.into() },
            shadow,
            snap: true,
        });
    let frame_inner: Element<'a, M> = if rounded {
        let border_ring =
            container(space()).width(Length::Fill).height(Length::Fill).style(move |_| container::Style {
                background: None,
                border: Border { color: tokens.border, width: 1.0, radius: corner_radius.into() },
                snap: true,
                ..container::Style::default()
            });
        stack![framed, border_ring].width(Length::Fill).height(Length::Fill).into()
    } else {
        framed.into()
    };
    let outer = container(frame_inner)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(shadow_margin as u16)
        .style(|_| container::Style { background: Some(Color::TRANSPARENT.into()), ..container::Style::default() });

    let edge = shadow_margin + m.resize_border;
    let top_h = if rounded { shadow_margin + 3.0 } else { (m.resize_border - 1.0).max(3.0) };
    let resize_layer = resize_perimeter_overlay(edge, top_h, &on_event);
    stack![outer, resize_layer].width(Length::Fill).height(Length::Fill).into()
}

/// Wraps `content` in the shared custom window titlebar, `1px` perimeter frame, and 8-direction
/// Wayland resize grab strips when `config.custom_titlebar && !fullscreen`.
pub fn wrap_with_window_chrome<'a, M: Clone + 'a>(
    tokens: ThemeTokens,
    config: &WindowChromeConfig,
    app_icon: Option<Handle>,
    title: String,
    fullscreen: bool,
    content: Element<'a, M>,
    on_event: impl Fn(WindowChromeEvent) -> M + Clone + 'a,
) -> Element<'a, M> {
    if !config.custom_titlebar || fullscreen {
        return content;
    }
    let titlebar = window_titlebar(tokens, config, app_icon, title, on_event.clone());
    let body = column![titlebar, divider(tokens), content].width(Length::Fill).height(Length::Fill);
    wrap_with_window_frame(tokens, config, fullscreen, false, body.into(), on_event)
}

fn resize_perimeter_overlay<'a, M: Clone + 'a>(
    border: f32,
    top_h: f32,
    on_event: &(impl Fn(WindowChromeEvent) -> M + Clone + 'a),
) -> Element<'a, M> {
    let corner = |edge: WindowResizeEdge, w: f32, h: f32, cursor: mouse::Interaction| -> Element<'a, M> {
        mouse_area(space().width(Length::Fixed(w)).height(Length::Fixed(h)))
            .on_press(on_event(WindowChromeEvent::Resize(edge)))
            .interaction(cursor)
            .into()
    };
    let h_edge = |edge: WindowResizeEdge, h: f32| -> Element<'a, M> {
        mouse_area(space().width(Length::Fill).height(Length::Fixed(h)))
            .on_press(on_event(WindowChromeEvent::Resize(edge)))
            .interaction(mouse::Interaction::ResizingVertically)
            .into()
    };
    let v_edge = |edge: WindowResizeEdge, w: f32| -> Element<'a, M> {
        mouse_area(space().width(Length::Fixed(w)).height(Length::Fill))
            .on_press(on_event(WindowChromeEvent::Resize(edge)))
            .interaction(mouse::Interaction::ResizingHorizontally)
            .into()
    };

    let top_row = row![
        corner(WindowResizeEdge::NorthWest, border + 3.0, top_h, mouse::Interaction::ResizingDiagonallyDown),
        h_edge(WindowResizeEdge::North, top_h),
        corner(WindowResizeEdge::NorthEast, border + 3.0, top_h, mouse::Interaction::ResizingDiagonallyUp),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(top_h));

    let mid_row = row![
        v_edge(WindowResizeEdge::West, border),
        space().width(Length::Fill).height(Length::Fill),
        v_edge(WindowResizeEdge::East, border),
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    let bot_row = row![
        corner(WindowResizeEdge::SouthWest, border + 3.0, border, mouse::Interaction::ResizingDiagonallyUp),
        h_edge(WindowResizeEdge::South, border),
        corner(WindowResizeEdge::SouthEast, border + 3.0, border, mouse::Interaction::ResizingDiagonallyDown),
    ]
    .width(Length::Fill)
    .height(Length::Fixed(border));

    column![top_row, mid_row, bot_row].width(Length::Fill).height(Length::Fill).into()
}

#[cfg(test)]
mod tests {
    use photon_image_viewer_ui_kit::WindowButtonLayout;

    use super::*;

    #[test]
    fn unified_header_right_inset_accounts_for_csd_buttons() {
        let ssd = WindowChromeConfig { custom_titlebar: false, ..WindowChromeConfig::default() };
        assert_eq!(unified_header_right_inset(&ssd, false), 8.0);

        let csd_right = WindowChromeConfig { custom_titlebar: true, ..WindowChromeConfig::default() };
        assert!(unified_header_right_inset(&csd_right, false) > 90.0);
        assert_eq!(unified_header_right_inset(&csd_right, true), 8.0);

        let csd_left = WindowChromeConfig {
            custom_titlebar: true,
            buttons: WindowButtonLayout {
                left: vec![WindowControlButton::Close, WindowControlButton::Minimize],
                right: vec![],
            },
            ..WindowChromeConfig::default()
        };
        assert_eq!(unified_header_right_inset(&csd_left, false), 8.0);
    }
}
