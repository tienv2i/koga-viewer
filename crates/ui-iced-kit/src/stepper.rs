//! Standardized `< [ number ] >` numeric stepper widget (`L5`) with inline keyboard editing,
//! chevron decrement/increment buttons, clamping, step snapping, and commit-on-blur/Enter.

use std::ops::RangeInclusive;

use iced::advanced::image::{FilterMethod, Image as RenderImage, Renderer as ImageRenderer};
use iced::advanced::layout::{self, Layout, Limits, Node};
use iced::advanced::renderer::{Quad, Renderer as CoreRenderer};
use iced::advanced::text::{self, Paragraph, Renderer as TextRenderer, Text};
use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::alignment::Vertical;
use iced::keyboard::{self, Key, key::Named};
use iced::{Border, Color, Element, Event, Length, Point, Radians, Rectangle, Size, Theme, mouse};
use photon_image_viewer_engine_ui::IconId;

use crate::pill::cached_icon_handle;
use crate::theme::{ThemeTokens, to_iced_color};

const STEPPER_HEIGHT: f32 = 24.0;
const STEPPER_DEFAULT_WIDTH: f32 = 96.0;
const STEP_BTN_WIDTH: f32 = 20.0;
const CHEVRON_ICON_PX: f32 = 11.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepperPart {
    Dec,
    Input,
    Inc,
}

#[derive(Debug, Default)]
struct StepperState {
    editing: bool,
    edit_text: String,
    cursor: usize,
    anchor: Option<usize>,
    last_external: f32,
    pressed: Option<StepperPart>,
}

impl StepperState {
    fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        if a == self.cursor { None } else { Some((a.min(self.cursor), a.max(self.cursor))) }
    }

    fn delete_selection(&mut self) -> bool {
        let Some((lo, hi)) = self.selection_range() else {
            return false;
        };
        self.edit_text.replace_range(lo..hi, "");
        self.cursor = lo;
        self.anchor = None;
        true
    }

    fn insert_str(&mut self, s: &str) {
        self.delete_selection();
        let pos = self.cursor.min(self.edit_text.len());
        self.edit_text.insert_str(pos, s);
        self.cursor = pos + s.len();
        self.anchor = None;
    }

    fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.edit_text.len();
    }

    fn move_cursor(&mut self, next: usize, extend: bool) {
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = next.min(self.edit_text.len());
    }
}

/// Snaps `raw` to `min + k * step` and clamps into `[min, max]`.
pub fn snap_and_clamp(raw: f32, min: f32, max: f32, step: f32) -> f32 {
    if !raw.is_finite() {
        return min;
    }
    let clamped = raw.clamp(min, max);
    if step <= 0.0 || !step.is_finite() {
        return clamped;
    }
    let snapped = ((clamped - min) / step).round() * step + min;
    let rounded = (snapped * 10_000.0).round() / 10_000.0;
    rounded.clamp(min, max)
}

/// Steps `current` by `delta_steps * step` within `[min, max]`.
pub fn step_value(current: f32, delta_steps: i32, min: f32, max: f32, step: f32) -> f32 {
    let eff_step = if step > 0.0 && step.is_finite() { step } else { 1.0 };
    snap_and_clamp(current + (delta_steps as f32) * eff_step, min, max, eff_step)
}

/// Parses user-typed numeric text (tolerating whitespace, leading `+`, trailing `%`/`px`),
/// then snaps and clamps into `[min, max]`.
pub fn parse_numeric_input(text: &str, min: f32, max: f32, step: f32) -> Option<f32> {
    let trimmed = text.trim().trim_end_matches("px").trim_end_matches('%').trim();
    if trimmed.is_empty() {
        return None;
    }
    let raw = trimmed.parse::<f32>().ok()?;
    if !raw.is_finite() {
        return None;
    }
    Some(snap_and_clamp(raw, min, max, step))
}

/// Formats `value` as clean editable numeric text (no unit suffix).
pub fn format_raw_number(value: f32, step: f32) -> String {
    if step >= 1.0 && (step - step.round()).abs() < 1e-4 {
        let n = value.round() as i64;
        format!("{n}")
    } else {
        let s = format!("{value:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn filter_numeric_chars(input: &str, allow_negative: bool, allow_decimal: bool) -> String {
    input
        .chars()
        .filter(|&c| c.is_ascii_digit() || (allow_negative && c == '-') || c == '+' || (allow_decimal && c == '.'))
        .collect()
}

/// Interactive `< [ number ] >` numeric stepper widget.
pub struct NumberStepper<'a, Message> {
    tokens: ThemeTokens,
    value: f32,
    display_text: String,
    min: f32,
    max: f32,
    step: f32,
    width: f32,
    enabled: bool,
    on_change: Box<dyn Fn(f32) -> Message + 'a>,
    on_commit: Option<Message>,
}

/// Creates a standardized `< [ number ] >` numeric stepper widget.
#[allow(clippy::too_many_arguments)]
pub fn number_stepper<'a, Message: Clone + 'a>(
    tokens: ThemeTokens,
    value: f32,
    display_text: String,
    range: RangeInclusive<f32>,
    step: f32,
    enabled: bool,
    on_change: impl Fn(f32) -> Message + 'a,
    on_commit: Option<Message>,
) -> NumberStepper<'a, Message> {
    NumberStepper {
        tokens,
        value,
        display_text,
        min: *range.start(),
        max: *range.end(),
        step: if step > 0.0 { step } else { 1.0 },
        width: STEPPER_DEFAULT_WIDTH,
        enabled,
        on_change: Box::new(on_change),
        on_commit,
    }
}

impl<Message> NumberStepper<'_, Message> {
    /// Overrides the total stepper width (default `96 px`).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(STEP_BTN_WIDTH * 2.0 + 28.0);
        self
    }

    fn rects(&self, bounds: Rectangle) -> (Rectangle, Rectangle, Rectangle) {
        let dec = Rectangle::new(bounds.position(), Size::new(STEP_BTN_WIDTH, bounds.height));
        let inc = Rectangle::new(
            Point::new(bounds.x + bounds.width - STEP_BTN_WIDTH, bounds.y),
            Size::new(STEP_BTN_WIDTH, bounds.height),
        );
        let mid = Rectangle::new(
            Point::new(bounds.x + STEP_BTN_WIDTH, bounds.y),
            Size::new((bounds.width - STEP_BTN_WIDTH * 2.0).max(0.0), bounds.height),
        );
        (dec, mid, inc)
    }

    fn can_dec(&self) -> bool {
        self.enabled && self.value > self.min + 1e-4
    }

    fn can_inc(&self) -> bool {
        self.enabled && self.value < self.max - 1e-4
    }

    fn allow_decimal(&self) -> bool {
        (self.step - self.step.round()).abs() > 1e-4
    }

    fn publish_value(&self, next: f32, shell: &mut Shell<'_, Message>)
    where
        Message: Clone,
    {
        shell.publish((self.on_change)(next));
        if let Some(commit) = &self.on_commit {
            shell.publish(commit.clone());
        }
    }

    fn commit_edit(&self, state: &mut StepperState, shell: &mut Shell<'_, Message>)
    where
        Message: Clone,
    {
        state.editing = false;
        state.anchor = None;
        if let Some(parsed) = parse_numeric_input(&state.edit_text, self.min, self.max, self.step) {
            state.last_external = parsed;
            if (parsed - self.value).abs() > 1e-4 {
                self.publish_value(parsed, shell);
            }
        }
    }

    fn apply_step(&self, state: &mut StepperState, delta: i32, keep_editing: bool, shell: &mut Shell<'_, Message>)
    where
        Message: Clone,
    {
        let base = if state.editing {
            parse_numeric_input(&state.edit_text, self.min, self.max, self.step).unwrap_or(self.value)
        } else {
            self.value
        };
        let next = step_value(base, delta, self.min, self.max, self.step);
        state.last_external = next;
        if keep_editing {
            state.edit_text = format_raw_number(next, self.step);
            state.select_all();
        } else {
            state.editing = false;
            state.anchor = None;
        }
        if (next - self.value).abs() > 1e-4 {
            self.publish_value(next, shell);
        }
    }
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for NumberStepper<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<StepperState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(StepperState { last_external: self.value, ..StepperState::default() })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(STEPPER_HEIGHT))
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &Limits) -> Node {
        layout::atomic(limits, Length::Fixed(self.width), Length::Fixed(STEPPER_HEIGHT))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<StepperState>();
        if (self.value - state.last_external).abs() > 1e-4 {
            state.last_external = self.value;
            if state.editing {
                state.editing = false;
                state.anchor = None;
            }
        }
        if !self.enabled {
            state.editing = false;
            state.pressed = None;
            return;
        }

        let bounds = layout.bounds();
        let (dec_rect, mid_rect, inc_rect) = self.rects(bounds);

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if cursor.is_over(dec_rect) {
                    if self.can_dec() || state.editing {
                        state.pressed = Some(StepperPart::Dec);
                        self.apply_step(state, -1, false, shell);
                    }
                    shell.capture_event();
                } else if cursor.is_over(inc_rect) {
                    if self.can_inc() || state.editing {
                        state.pressed = Some(StepperPart::Inc);
                        self.apply_step(state, 1, false, shell);
                    }
                    shell.capture_event();
                } else if cursor.is_over(mid_rect) {
                    state.pressed = Some(StepperPart::Input);
                    if !state.editing {
                        state.editing = true;
                        state.edit_text = format_raw_number(self.value, self.step);
                        state.select_all();
                    } else {
                        state.anchor = None;
                        state.cursor = state.edit_text.len();
                    }
                    shell.capture_event();
                } else if state.editing {
                    self.commit_edit(state, shell);
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.pressed = None;
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, text, .. }) if state.editing => {
                handle_edit_key(self, state, key, *modifiers, text.as_deref(), clipboard, shell);
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !self.enabled {
            return mouse::Interaction::default();
        }
        let (dec_rect, mid_rect, inc_rect) = self.rects(layout.bounds());
        if (cursor.is_over(dec_rect) && self.can_dec()) || (cursor.is_over(inc_rect) && self.can_inc()) {
            mouse::Interaction::Pointer
        } else if cursor.is_over(mid_rect) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<StepperState>();
        let (dec_rect, mid_rect, inc_rect) = self.rects(bounds);
        let t = self.tokens;

        let border_color = if state.editing { t.accent } else { t.border };
        let outer_bg = if self.enabled { t.surface_alt } else { t.surface };
        renderer.fill_quad(
            Quad {
                bounds,
                border: Border { color: border_color, width: 1.0, radius: t.raw.radius_sm.into() },
                snap: true,
                ..Quad::default()
            },
            outer_bg,
        );

        draw_step_btn(
            renderer,
            t,
            dec_rect,
            IconId::ChevronLeft,
            self.can_dec(),
            cursor.is_over(dec_rect),
            state.pressed == Some(StepperPart::Dec),
            clip,
        );
        draw_step_btn(
            renderer,
            t,
            inc_rect,
            IconId::ChevronRight,
            self.can_inc(),
            cursor.is_over(inc_rect),
            state.pressed == Some(StepperPart::Inc),
            clip,
        );

        // Vertical hairline dividers separating `< | number | >`.
        let div_color = Color { a: 0.45, ..t.border };
        let div_h = (bounds.height - 2.0).max(0.0);
        for x in [dec_rect.x + dec_rect.width, inc_rect.x - 1.0] {
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(Point::new(x, bounds.y + 1.0), Size::new(1.0, div_h)),
                    snap: true,
                    ..Quad::default()
                },
                div_color,
            );
        }

        draw_number_box(renderer, t, mid_rect, state, &self.display_text, self.enabled, clip);
    }
}

fn handle_edit_key<Message: Clone>(
    widget: &NumberStepper<'_, Message>,
    state: &mut StepperState,
    key: &Key,
    modifiers: keyboard::Modifiers,
    text: Option<&str>,
    clipboard: &mut dyn Clipboard,
    shell: &mut Shell<'_, Message>,
) {
    match key.as_ref() {
        Key::Named(Named::Enter) => widget.commit_edit(state, shell),
        Key::Named(Named::Escape) => {
            state.editing = false;
            state.anchor = None;
        }
        Key::Named(Named::ArrowUp) => widget.apply_step(state, 1, true, shell),
        Key::Named(Named::ArrowDown) => widget.apply_step(state, -1, true, shell),
        Key::Named(Named::Backspace) => {
            if !state.delete_selection() && state.cursor > 0 {
                let prev = prev_char_boundary(&state.edit_text, state.cursor);
                state.edit_text.replace_range(prev..state.cursor, "");
                state.cursor = prev;
            }
        }
        Key::Named(Named::Delete) => {
            if !state.delete_selection() && state.cursor < state.edit_text.len() {
                let next = next_char_boundary(&state.edit_text, state.cursor);
                state.edit_text.replace_range(state.cursor..next, "");
            }
        }
        Key::Named(Named::ArrowLeft) => {
            let next = prev_char_boundary(&state.edit_text, state.cursor);
            state.move_cursor(next, modifiers.shift());
        }
        Key::Named(Named::ArrowRight) => {
            let next = next_char_boundary(&state.edit_text, state.cursor);
            state.move_cursor(next, modifiers.shift());
        }
        Key::Named(Named::Home) => state.move_cursor(0, modifiers.shift()),
        Key::Named(Named::End) => state.move_cursor(state.edit_text.len(), modifiers.shift()),
        Key::Character("a") | Key::Character("A") if modifiers.command() => state.select_all(),
        Key::Character("c") | Key::Character("C") if modifiers.command() => {
            let slice = state.selection_range().map_or(state.edit_text.as_str(), |(lo, hi)| &state.edit_text[lo..hi]);
            clipboard.write(iced::advanced::clipboard::Kind::Standard, slice.to_string());
        }
        Key::Character("x") | Key::Character("X") if modifiers.command() => {
            let slice = state
                .selection_range()
                .map_or(state.edit_text.as_str(), |(lo, hi)| &state.edit_text[lo..hi])
                .to_string();
            clipboard.write(iced::advanced::clipboard::Kind::Standard, slice);
            if !state.delete_selection() {
                state.edit_text.clear();
                state.cursor = 0;
            }
        }
        Key::Character("v") | Key::Character("V") if modifiers.command() => {
            if let Some(pasted) = clipboard.read(iced::advanced::clipboard::Kind::Standard) {
                let filtered = filter_numeric_chars(&pasted, widget.min < 0.0, widget.allow_decimal());
                if !filtered.is_empty() {
                    state.insert_str(&filtered);
                }
            }
        }
        _ if !modifiers.command() => {
            if let Some(raw) = text {
                let filtered = filter_numeric_chars(raw, widget.min < 0.0, widget.allow_decimal());
                if !filtered.is_empty() {
                    state.insert_str(&filtered);
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_step_btn(
    renderer: &mut iced::Renderer,
    tokens: ThemeTokens,
    rect: Rectangle,
    icon: IconId,
    enabled: bool,
    hovered: bool,
    pressed: bool,
    clip: Rectangle,
) {
    let inset = Rectangle::new(
        Point::new(rect.x + 1.0, rect.y + 1.0),
        Size::new((rect.width - 2.0).max(0.0), (rect.height - 2.0).max(0.0)),
    );
    if enabled && (pressed || hovered) {
        let fill = to_iced_color(if pressed { tokens.raw.surface_selected } else { tokens.raw.surface_hover });
        renderer.fill_quad(
            Quad {
                bounds: inset,
                border: Border { radius: (tokens.raw.radius_sm - 1.0).max(0.0).into(), ..Border::default() },
                snap: true,
                ..Quad::default()
            },
            fill,
        );
    }
    let icon_color = if !enabled {
        Color { a: 0.42, ..tokens.text_muted }
    } else if hovered || pressed {
        tokens.text
    } else {
        tokens.text_muted
    };
    let handle = cached_icon_handle(icon, CHEVRON_ICON_PX, icon_color);
    let icon_rect = Rectangle::new(
        Point::new(rect.x + (rect.width - CHEVRON_ICON_PX) * 0.5, rect.y + (rect.height - CHEVRON_ICON_PX) * 0.5),
        Size::new(CHEVRON_ICON_PX, CHEVRON_ICON_PX),
    );
    renderer.draw_image(
        RenderImage {
            handle,
            border_radius: Default::default(),
            filter_method: FilterMethod::Linear,
            rotation: Radians(0.0),
            opacity: 1.0,
            snap: true,
        },
        icon_rect,
        clip,
    );
}

fn draw_number_box(
    renderer: &mut iced::Renderer,
    tokens: ThemeTokens,
    mid_rect: Rectangle,
    state: &StepperState,
    display_text: &str,
    enabled: bool,
    clip: Rectangle,
) {
    let inner = Rectangle::new(
        Point::new(mid_rect.x + 1.0, mid_rect.y + 1.0),
        Size::new((mid_rect.width - 2.0).max(0.0), (mid_rect.height - 2.0).max(0.0)),
    );
    let Some(mid_clip) = inner.intersection(&clip) else {
        return;
    };
    if state.editing {
        renderer.fill_quad(Quad { bounds: inner, snap: true, ..Quad::default() }, tokens.surface);
    }

    let font = renderer.default_font();
    let size = iced::Pixels(tokens.raw.font_size_sm);
    let content = if state.editing { state.edit_text.as_str() } else { display_text };
    let text_color = if enabled { tokens.text } else { tokens.text_muted };

    if state.editing {
        let total_w = measure_text_width(content, size, font);
        let text_x = inner.x + ((inner.width - total_w) * 0.5).max(3.0);
        if let Some((lo, hi)) = state.selection_range() {
            let x0 = text_x + measure_text_width(&state.edit_text[..lo], size, font);
            let x1 = text_x + measure_text_width(&state.edit_text[..hi], size, font);
            let sel_rect =
                Rectangle::new(Point::new(x0, inner.y + 3.0), Size::new((x1 - x0).max(1.0), inner.height - 6.0));
            renderer.with_layer(mid_clip, |r| {
                r.fill_quad(
                    Quad { bounds: sel_rect, snap: true, ..Quad::default() },
                    Color { a: 0.28, ..tokens.accent },
                );
            });
        }
        renderer.fill_text(
            Text {
                content: content.to_string(),
                bounds: Size::new(inner.width.max(total_w + 4.0), inner.height),
                size,
                line_height: text::LineHeight::default(),
                font,
                align_x: text::Alignment::Left,
                align_y: Vertical::Center,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            },
            Point::new(text_x, inner.center_y()),
            text_color,
            mid_clip,
        );
        let caret_x =
            text_x + measure_text_width(&state.edit_text[..state.cursor.min(state.edit_text.len())], size, font);
        let caret_rect =
            Rectangle::new(Point::new(caret_x, inner.y + 4.0), Size::new(1.5, (inner.height - 8.0).max(4.0)));
        renderer.with_layer(mid_clip, |r| {
            r.fill_quad(Quad { bounds: caret_rect, snap: true, ..Quad::default() }, tokens.accent);
        });
    } else {
        renderer.fill_text(
            Text {
                content: content.to_string(),
                bounds: inner.size(),
                size,
                line_height: text::LineHeight::default(),
                font,
                align_x: text::Alignment::Center,
                align_y: Vertical::Center,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            },
            Point::new(inner.center_x(), inner.center_y()),
            text_color,
            mid_clip,
        );
    }
}

fn measure_text_width(s: &str, size: iced::Pixels, font: iced::Font) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    let p = <iced::Renderer as TextRenderer>::Paragraph::with_text(Text {
        content: s,
        bounds: Size::INFINITE,
        size,
        line_height: text::LineHeight::default(),
        font,
        align_x: text::Alignment::Left,
        align_y: Vertical::Top,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    });
    p.min_width()
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 {
        i -= 1;
        if s.is_char_boundary(i) {
            return i;
        }
    }
    0
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i < s.len() {
        i += 1;
        if s.is_char_boundary(i) {
            return i;
        }
    }
    s.len()
}

impl<'a, Message: Clone + 'a> From<NumberStepper<'a, Message>> for Element<'a, Message> {
    fn from(w: NumberStepper<'a, Message>) -> Self {
        Element::new(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_and_clamp_respects_bounds_and_step() {
        assert_eq!(snap_and_clamp(17.3, 16.0, 256.0, 2.0), 18.0);
        assert_eq!(snap_and_clamp(-200.0, -100.0, 100.0, 1.0), -100.0);
        assert_eq!(snap_and_clamp(999.0, 0.0, 100.0, 1.0), 100.0);
        assert_eq!(snap_and_clamp(f32::NAN, 10.0, 50.0, 1.0), 10.0);
    }

    #[test]
    fn step_value_increments_and_clamps() {
        assert_eq!(step_value(0.0, -1, 0.0, 100.0, 1.0), 0.0);
        assert_eq!(step_value(99.0, 1, 0.0, 100.0, 1.0), 100.0);
        assert_eq!(step_value(16.0, 1, 16.0, 256.0, 2.0), 18.0);
        assert_eq!(step_value(-5.0, -1, -10.0, 10.0, 1.0), -6.0);
    }

    #[test]
    fn parse_numeric_input_handles_units_and_signs() {
        assert_eq!(parse_numeric_input(" 50% ", 0.0, 100.0, 1.0), Some(50.0));
        assert_eq!(parse_numeric_input("+12 px", -64.0, 64.0, 1.0), Some(12.0));
        assert_eq!(parse_numeric_input("-40", -100.0, 100.0, 1.0), Some(-40.0));
        assert_eq!(parse_numeric_input("300", 16.0, 256.0, 2.0), Some(256.0));
        assert_eq!(parse_numeric_input("", 0.0, 100.0, 1.0), None);
        assert_eq!(parse_numeric_input("abc", 0.0, 100.0, 1.0), None);
    }

    #[test]
    fn format_raw_number_omits_trailing_zeros() {
        assert_eq!(format_raw_number(42.0, 1.0), "42");
        assert_eq!(format_raw_number(-15.0, 1.0), "-15");
        assert_eq!(format_raw_number(1.5, 0.5), "1.5");
        assert_eq!(format_raw_number(2.0, 0.5), "2");
    }
}
