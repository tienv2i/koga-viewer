//! Overlay-aware tooltip widget (`L5`) that never paints over open dropdowns, menus, or popovers.
//!
//! Suppresses its tooltip automatically whenever:
//! 1. The wrapped child widget has an active `iced` overlay (e.g., an opened `pick_list` dropdown), or
//! 2. The user clicks the wrapped control (stays hidden until the cursor leaves and re-enters).

use iced::advanced::layout::{Limits, Node};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, overlay, renderer};
use iced::widget::tooltip;
use iced::{Element, Event, Length, Point, Rectangle, Size, Theme, Vector, mouse};

/// Wraps a widget with a hover tooltip that yields cleanly to child dropdown/popup overlays.
pub fn overlay_safe_tooltip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tip: impl Into<Element<'a, Message>>,
    position: tooltip::Position,
    gap: f32,
) -> Element<'a, Message> {
    Element::new(OverlaySafeTooltip { content: content.into(), tip: tip.into(), position, gap })
}

struct OverlaySafeTooltip<'a, Message> {
    content: Element<'a, Message>,
    tip: Element<'a, Message>,
    position: tooltip::Position,
    gap: f32,
}

#[derive(Default)]
struct TooltipState {
    hovered: bool,
    suppressed_until_leave: bool,
}

/// Computes the clamped screen-space origin for a tooltip relative to `target` within `viewport`.
pub(crate) fn compute_tooltip_origin(
    target: Rectangle,
    tip_size: Size,
    position: tooltip::Position,
    gap: f32,
    viewport: Size,
) -> Point {
    let (raw_x, raw_y) = match position {
        tooltip::Position::Top => (target.center_x() - tip_size.width * 0.5, target.y - tip_size.height - gap),
        tooltip::Position::Bottom | tooltip::Position::FollowCursor => {
            (target.center_x() - tip_size.width * 0.5, target.y + target.height + gap)
        }
        tooltip::Position::Left => (target.x - tip_size.width - gap, target.center_y() - tip_size.height * 0.5),
        tooltip::Position::Right => (target.x + target.width + gap, target.center_y() - tip_size.height * 0.5),
    };
    let max_x = (viewport.width - tip_size.width - 4.0).max(4.0);
    let max_y = (viewport.height - tip_size.height - 4.0).max(4.0);
    Point::new(raw_x.clamp(4.0, max_x), raw_y.clamp(4.0, max_y))
}

impl<Message> Widget<Message, Theme, iced::Renderer> for OverlaySafeTooltip<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<TooltipState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(TooltipState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content), Tree::new(&self.tip)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content, &self.tip]);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &Limits) -> Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let st = tree.state.downcast_mut::<TooltipState>();
        let prev_hovered = st.hovered;
        let over = cursor.is_over(layout.bounds());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) if over => {
                st.hovered = false;
                st.suppressed_until_leave = true;
            }
            Event::Mouse(mouse::Event::WheelScrolled { .. }) if over => {
                st.hovered = false;
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                st.hovered = false;
                st.suppressed_until_leave = false;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if !over {
                    st.hovered = false;
                    st.suppressed_until_leave = false;
                } else if !st.suppressed_until_leave {
                    st.hovered = true;
                }
            }
            _ => {}
        }
        if st.hovered != prev_hovered {
            shell.request_redraw();
        }

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let (content_tree, tip_tree) = match tree.children.as_mut_slice() {
            [first, second, ..] => (first, second),
            _ => return None,
        };
        let child_ov = self.content.as_widget_mut().overlay(content_tree, layout, renderer, viewport, translation);
        let st = tree.state.downcast_mut::<TooltipState>();
        if child_ov.is_some() {
            st.hovered = false;
            st.suppressed_until_leave = true;
            return child_ov;
        }
        if !st.hovered || st.suppressed_until_leave {
            return None;
        }
        let target = layout.bounds() + translation;
        Some(overlay::Element::new(Box::new(TipOverlay {
            tip: &mut self.tip,
            tree: tip_tree,
            target,
            position: self.position,
            gap: self.gap,
        })))
    }
}

struct TipOverlay<'a, 'b, Message> {
    tip: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    target: Rectangle,
    position: tooltip::Position,
    gap: f32,
}

impl<Message> overlay::Overlay<Message, Theme, iced::Renderer> for TipOverlay<'_, '_, Message> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> Node {
        let max_size = Size::new((bounds.width - 8.0).max(1.0), (bounds.height - 8.0).max(1.0));
        let node = self.tip.as_widget_mut().layout(self.tree, renderer, &Limits::new(Size::ZERO, max_size));
        let origin = compute_tooltip_origin(self.target, node.size(), self.position, self.gap, bounds);
        node.move_to(origin)
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.tip.as_widget().draw(self.tree, renderer, theme, style, layout, cursor, &layout.bounds());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_origin_places_and_clamps_within_viewport() {
        let vp = Size::new(640.0, 420.0);
        let target = Rectangle::new(Point::new(100.0, 40.0), Size::new(80.0, 24.0));
        let tip = Size::new(120.0, 24.0);

        let below = compute_tooltip_origin(target, tip, tooltip::Position::Bottom, 4.0, vp);
        assert_eq!(below, Point::new(80.0, 68.0));

        let above = compute_tooltip_origin(target, tip, tooltip::Position::Top, 4.0, vp);
        assert_eq!(above, Point::new(80.0, 12.0));

        let left_edge = Rectangle::new(Point::new(2.0, 40.0), Size::new(24.0, 24.0));
        let clamped_left = compute_tooltip_origin(left_edge, tip, tooltip::Position::Bottom, 4.0, vp);
        assert_eq!(clamped_left.x, 4.0);

        let bottom_edge = Rectangle::new(Point::new(100.0, 400.0), Size::new(80.0, 24.0));
        let clamped_bottom = compute_tooltip_origin(bottom_edge, tip, tooltip::Position::Bottom, 4.0, vp);
        assert_eq!(clamped_bottom.y, 420.0 - 24.0 - 4.0);
    }
}
