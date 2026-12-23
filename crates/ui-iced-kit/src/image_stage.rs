//! Hard-clipped, un-clamped `iced` viewport stage widget for overview + rotated LOD tiles.
//!
//! Draws overview and LOD tiles via `image::Renderer::draw_image` strictly clipped to the
//! canvas bounds (`renderer.with_layer` + `clip_bounds`), preventing zoomed images from ever
//! bleeding over toolbars or being shrunk by `Pin` layout limits while panning.

use iced::advanced::image::{self, Handle, Image as RenderImage, Renderer as ImageRenderer};
use iced::advanced::layout::{self, Layout, Limits, Node};
use iced::advanced::renderer::{self, Renderer as CoreRenderer};
use iced::advanced::widget::tree::Tree;
use iced::advanced::{Clipboard, Shell, Widget};
use iced::{Element, Length, Point, Radians, Rectangle, Size, Theme, mouse};

#[derive(Clone)]
pub struct TileQuad {
    pub handle: Handle,
    pub rel_x: f32,
    pub rel_y: f32,
    pub width: f32,
    pub height: f32,
}

pub struct ImageStage {
    pub overview: Handle,
    pub draw_w: f32,
    pub draw_h: f32,
    pub pan: [f32; 2],
    pub rad: f32,
    pub tiles: Vec<TileQuad>,
    pub anti_aliasing: bool,
}

/// Resolves GPU texture sampling filter from the user's anti-aliasing preference.
pub const fn filter_method(anti_aliasing: bool) -> image::FilterMethod {
    if anti_aliasing { image::FilterMethod::Linear } else { image::FilterMethod::Nearest }
}

impl ImageStage {
    fn draw_tiles_and_overview<Renderer>(
        &self,
        renderer: &mut Renderer,
        bounds: Rectangle,
        ov_bounds: Rectangle,
        clip: Rectangle,
    ) where
        Renderer: ImageRenderer<Handle = Handle> + CoreRenderer,
    {
        let filter = filter_method(self.anti_aliasing);
        renderer.draw_image(
            RenderImage {
                handle: self.overview.clone(),
                border_radius: Default::default(),
                filter_method: filter,
                rotation: Radians(self.rad),
                opacity: 1.0,
                snap: true,
            },
            ov_bounds,
            clip,
        );
        for tile in &self.tiles {
            let tb = Rectangle::new(
                Point::new(bounds.x + tile.rel_x, bounds.y + tile.rel_y),
                Size::new(tile.width, tile.height),
            );
            if tb.x + tb.width < clip.x - 64.0
                || tb.y + tb.height < clip.y - 64.0
                || tb.x > clip.x + clip.width + 64.0
                || tb.y > clip.y + clip.height + 64.0
            {
                continue;
            }
            renderer.draw_image(
                RenderImage {
                    handle: tile.handle.clone(),
                    border_radius: Default::default(),
                    filter_method: filter,
                    rotation: Radians(self.rad),
                    opacity: 1.0,
                    snap: true,
                },
                tb,
                clip,
            );
        }
    }
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for ImageStage
where
    Renderer: ImageRenderer<Handle = Handle> + CoreRenderer,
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
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let img_x = bounds.x + (bounds.width - self.draw_w) * 0.5 + self.pan[0];
        let img_y = bounds.y + (bounds.height - self.draw_h) * 0.5 + self.pan[1];
        let ov_bounds = Rectangle::new(Point::new(img_x, img_y), Size::new(self.draw_w, self.draw_h));
        renderer.with_layer(clip, |renderer| {
            self.draw_tiles_and_overview(renderer, bounds, ov_bounds, clip);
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

impl<'a, Message: 'a> From<ImageStage> for Element<'a, Message> {
    fn from(stage: ImageStage) -> Self {
        Element::new(stage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_method_maps_anti_aliasing_flag() {
        assert_eq!(filter_method(true), image::FilterMethod::Linear);
        assert_eq!(filter_method(false), image::FilterMethod::Nearest);
    }
}
