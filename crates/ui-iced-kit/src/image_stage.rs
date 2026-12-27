//! Hard-clipped, un-clamped `iced` viewport stage widget for overview + rotated LOD tiles.
//!
//! Draws overview and LOD tiles via `image::Renderer::draw_image` strictly clipped to the
//! canvas bounds (`renderer.with_layer` + `clip_bounds`), preventing zoomed images from ever
//! bleeding over toolbars or being shrunk by `Pin` layout limits while panning.

use iced::advanced::image::{self, Handle, Image as RenderImage, Renderer as ImageRenderer};
use iced::advanced::layout::{self, Layout, Limits, Node};
use iced::advanced::renderer::{self, Quad, Renderer as CoreRenderer};
use iced::advanced::widget::tree::Tree;
use iced::advanced::{Clipboard, Shell, Widget};
use iced::{Border, Color, Element, Length, Point, Radians, Rectangle, Size, Theme, mouse};
use photon_image_viewer_engine_ui::PreviewFilter;

/// One positioned page quad rendered by [`MultiPageStage`] for Dual (Manga) or Manhwa Scroll modes.
#[derive(Clone)]
pub struct PageQuad {
    pub rect: Rectangle,
    pub handle: Option<Handle>,
}

/// Hard-clipped multi-page GPU stage for Dual Spread and virtualized Manhwa Infinite Scroll.
pub struct MultiPageStage {
    pub pages: Vec<PageQuad>,
    pub placeholder_bg: Color,
    pub placeholder_border: Color,
    pub preview_filter: PreviewFilter,
    pub zoom: f32,
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for MultiPageStage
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
        let filter = filter_method(self.preview_filter, self.zoom);
        renderer.with_layer(clip, |r| {
            for page in &self.pages {
                let dst = Rectangle::new(Point::new(bounds.x + page.rect.x, bounds.y + page.rect.y), page.rect.size());
                if dst.x + dst.width < clip.x
                    || dst.x > clip.x + clip.width
                    || dst.y + dst.height < clip.y
                    || dst.y > clip.y + clip.height
                {
                    continue;
                }
                if let Some(handle) = &page.handle {
                    r.draw_image(
                        RenderImage {
                            handle: handle.clone(),
                            border_radius: Default::default(),
                            filter_method: filter,
                            rotation: Radians(0.0),
                            opacity: 1.0,
                            snap: true,
                        },
                        dst,
                        clip,
                    );
                } else {
                    r.fill_quad(
                        Quad {
                            bounds: dst,
                            border: Border { color: self.placeholder_border, width: 1.0, radius: 4.0.into() },
                            snap: true,
                            ..Quad::default()
                        },
                        self.placeholder_bg,
                    );
                }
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

impl<'a, Message: 'a> From<MultiPageStage> for Element<'a, Message> {
    fn from(stage: MultiPageStage) -> Self {
        Element::new(stage)
    }
}

#[derive(Clone)]
pub struct TileQuad {
    pub handle: Handle,
    pub rel_x: f32,
    pub rel_y: f32,
    pub width: f32,
    pub height: f32,
    pub uv_rect: [f32; 4],
}

pub struct ImageStage {
    pub overview: Handle,
    pub draw_w: f32,
    pub draw_h: f32,
    pub pan: [f32; 2],
    pub rad: f32,
    pub zoom: f32,
    pub tiles: Vec<TileQuad>,
    pub preview_filter: PreviewFilter,
}

/// Resolves GPU texture sampling filter from the user's [`PreviewFilter`] and active zoom.
pub fn filter_method(preview_filter: PreviewFilter, zoom: f32) -> image::FilterMethod {
    if preview_filter.use_linear(zoom) { image::FilterMethod::Linear } else { image::FilterMethod::Nearest }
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
        let filter = filter_method(self.preview_filter, self.zoom);
        let snap = self.rad == 0.0;
        renderer.draw_image(
            RenderImage {
                handle: self.overview.clone(),
                border_radius: Default::default(),
                filter_method: filter,
                rotation: Radians(self.rad),
                opacity: 1.0,
                snap,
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
                    snap,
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
    fn filter_method_maps_preview_filter_and_zoom() {
        assert_eq!(filter_method(PreviewFilter::Bilinear, 8.0), image::FilterMethod::Linear);
        assert_eq!(filter_method(PreviewFilter::Nearest, 0.5), image::FilterMethod::Nearest);
        assert_eq!(filter_method(PreviewFilter::Auto, 1.0), image::FilterMethod::Linear);
        assert_eq!(filter_method(PreviewFilter::Auto, 4.0), image::FilterMethod::Nearest);
    }
}
