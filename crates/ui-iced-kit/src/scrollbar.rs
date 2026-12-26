//! Reusable vertical overlay scrollbar widget (`L5`, domain-agnostic) with thumb drag and track seek.

use iced::advanced::layout::{Limits, Node};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Layout, Shell, Widget, mouse};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size};

use crate::theme::ThemeTokens;

const TRACK_WIDTH: f32 = 14.0;
const TRACK_PAD_Y: f32 = 6.0;
const MIN_THUMB_HEIGHT: f32 = 32.0;

#[derive(Clone, Copy, Debug, Default)]
struct ScrollbarState {
    hovered: bool,
    dragging: bool,
    grab_offset_y: f32,
}

/// Computes `(thumb_top_offset, thumb_height, max_travel)` within a track of height `track_h`.
pub fn compute_thumb_metrics(
    viewport_extent: f32,
    content_extent: f32,
    offset: f32,
    track_h: f32,
) -> Option<(f32, f32, f32)> {
    if content_extent <= viewport_extent + 1.0 || track_h <= MIN_THUMB_HEIGHT + 2.0 {
        return None;
    }
    let max_scroll = (content_extent - viewport_extent).max(1.0);
    let ratio = (offset / max_scroll).clamp(0.0, 1.0);
    let visible_frac = (viewport_extent / content_extent).clamp(0.02, 1.0);
    let thumb_h = (track_h * visible_frac).clamp(MIN_THUMB_HEIGHT, track_h);
    let max_travel = (track_h - thumb_h).max(1.0);
    let thumb_top = ratio * max_travel;
    Some((thumb_top, thumb_h, max_travel))
}

/// Maps a thumb top offset within `[0, max_travel]` to a normalized `[0.0..=1.0]` scroll ratio.
pub fn ratio_from_thumb_top(thumb_top: f32, max_travel: f32) -> f32 {
    if max_travel <= f32::EPSILON { 0.0 } else { (thumb_top / max_travel).clamp(0.0, 1.0) }
}

/// Domain-agnostic vertical overlay scrollbar supporting click-to-seek and smooth thumb drag.
pub struct OverlayScrollbar<Message> {
    viewport_extent: f32,
    content_extent: f32,
    offset: f32,
    tokens: ThemeTokens,
    on_seek: Box<dyn Fn(f32) -> Message>,
}

impl<Message> OverlayScrollbar<Message> {
    pub fn new(
        viewport_extent: f32,
        content_extent: f32,
        offset: f32,
        tokens: ThemeTokens,
        on_seek: impl Fn(f32) -> Message + 'static,
    ) -> Self {
        Self { viewport_extent, content_extent, offset, tokens, on_seek: Box::new(on_seek) }
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for OverlayScrollbar<Message>
where
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<ScrollbarState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(ScrollbarState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(TRACK_WIDTH), Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &Limits) -> Node {
        Node::new(Size::new(TRACK_WIDTH, limits.max().height))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let track_y = bounds.y + TRACK_PAD_Y;
        let track_h = (bounds.height - TRACK_PAD_Y * 2.0).max(0.0);
        let Some((thumb_top, thumb_h, max_travel)) =
            compute_thumb_metrics(self.viewport_extent, self.content_extent, self.offset, track_h)
        else {
            return;
        };

        let state = tree.state.downcast_mut::<ScrollbarState>();
        let over_track = cursor.is_over(bounds);
        state.hovered = over_track;

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    let local_y = pos.y - TRACK_PAD_Y;
                    if local_y >= thumb_top && local_y <= thumb_top + thumb_h {
                        state.dragging = true;
                        state.grab_offset_y = local_y - thumb_top;
                    } else {
                        state.dragging = true;
                        state.grab_offset_y = thumb_h * 0.5;
                        let target_top = (local_y - state.grab_offset_y).clamp(0.0, max_travel);
                        shell.publish((self.on_seek)(ratio_from_thumb_top(target_top, max_travel)));
                    }
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.dragging => {
                let local_y = position.y - track_y;
                let target_top = (local_y - state.grab_offset_y).clamp(0.0, max_travel);
                shell.publish((self.on_seek)(ratio_from_thumb_top(target_top, max_travel)));
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.dragging => {
                state.dragging = false;
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<ScrollbarState>();
        if state.dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let track_y = bounds.y + TRACK_PAD_Y;
        let track_h = (bounds.height - TRACK_PAD_Y * 2.0).max(0.0);
        let Some((thumb_top, thumb_h, _)) =
            compute_thumb_metrics(self.viewport_extent, self.content_extent, self.offset, track_h)
        else {
            return;
        };

        let state = tree.state.downcast_ref::<ScrollbarState>();
        let active = state.hovered || state.dragging;

        if active {
            let track_bg = Color { a: 0.35, ..self.tokens.surface };
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        iced::Point::new(bounds.x + 2.0, track_y),
                        Size::new(TRACK_WIDTH - 4.0, track_h),
                    ),
                    border: Border { radius: 5.0.into(), ..Border::default() },
                    ..Quad::default()
                },
                track_bg,
            );
        }

        let thumb_w = if active { 8.0 } else { 5.0 };
        let thumb_x = bounds.x + bounds.width - thumb_w - 3.0;
        let thumb_color = if state.dragging {
            self.tokens.accent
        } else if state.hovered {
            Color { a: 0.85, ..self.tokens.text_muted }
        } else {
            Color { a: 0.50, ..self.tokens.text_muted }
        };

        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(iced::Point::new(thumb_x, track_y + thumb_top), Size::new(thumb_w, thumb_h)),
                border: Border { radius: (thumb_w * 0.5).into(), ..Border::default() },
                ..Quad::default()
            },
            thumb_color,
        );
    }
}

impl<'a, Message: 'a, Theme: 'a, Renderer: renderer::Renderer + 'a> From<OverlayScrollbar<Message>>
    for Element<'a, Message, Theme, Renderer>
{
    fn from(bar: OverlayScrollbar<Message>) -> Self {
        Self::new(bar)
    }
}

/// Convenience helper for building a vertical [`OverlayScrollbar`].
pub fn overlay_scrollbar<'a, Message: 'a>(
    viewport_extent: f32,
    content_extent: f32,
    offset: f32,
    tokens: ThemeTokens,
    on_seek: impl Fn(f32) -> Message + 'static,
) -> Element<'a, Message> {
    OverlayScrollbar::new(viewport_extent, content_extent, offset, tokens, on_seek).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_metrics_hide_when_content_fits_and_clamp_ratio_when_scrollable() {
        assert!(compute_thumb_metrics(800.0, 800.0, 0.0, 780.0).is_none());
        let (top0, h0, travel0) = compute_thumb_metrics(500.0, 2500.0, 0.0, 480.0).unwrap_or((0.0, 0.0, 0.0));
        assert_eq!(top0, 0.0);
        assert!(h0 >= MIN_THUMB_HEIGHT);
        assert!(travel0 > 0.0);

        let (top_end, _, travel_end) = compute_thumb_metrics(500.0, 2500.0, 2000.0, 480.0).unwrap_or((0.0, 0.0, 0.0));
        assert!((top_end - travel_end).abs() < 0.01);
        assert!((ratio_from_thumb_top(top_end, travel_end) - 1.0).abs() < 0.001);
    }
}
