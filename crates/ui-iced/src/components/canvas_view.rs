use iced::widget::{center, column, container, mouse_area, responsive, row, scrollable, space, stack, text};
use iced::{Alignment, Element, Length, Padding, Point, Rectangle, Size, mouse};
use photon_image_viewer_engine::{
    EDGE_NAV_ZONE_WIDTH, ExtraToolKind, IconId, LoadStatus, TILE_CONTENT_PX, ViewMode, choose_lod,
    compute_edge_nav_overlap,
};
use photon_image_viewer_ui_iced_kit::image_stage::{ImageStage, MultiPageStage, PageQuad, TileQuad};
use photon_image_viewer_ui_iced_kit::kit::{divider, edge_nav_pill, themed_toolbar, thumb_tile_button};
use photon_image_viewer_ui_iced_kit::quick_edit_kit::{CropOverlay, RegionBoxOverlay};
use photon_image_viewer_ui_iced_kit::scrollbar::overlay_scrollbar;
use photon_image_viewer_ui_iced_kit::shader_stage::{GeminiShaderParams, ShaderImageStage, uses_shader_stage};
use photon_image_viewer_ui_iced_kit::theme::ThemeTokens;
use photon_image_viewer_ui_kit::CropDragHandle;

use crate::snapshot::{UiMessage, UiSnapshot};

pub fn view<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, window_id: u64) -> Element<'a, UiMessage> {
    let canvas_area: Element<'a, UiMessage> = responsive(move |bounds| render_canvas(tokens, snap, window_id, bounds))
        .width(Length::Fill)
        .height(Length::Fill)
        .into();

    let locked = snap.is_ui_locked();
    let interactive: Element<'a, UiMessage> = if locked {
        canvas_area
    } else {
        let interaction = match snap.crop_hover_handle {
            Some(CropDragHandle::TopLeft | CropDragHandle::BottomRight) => mouse::Interaction::ResizingDiagonallyDown,
            Some(CropDragHandle::TopRight | CropDragHandle::BottomLeft) => mouse::Interaction::ResizingDiagonallyUp,
            Some(CropDragHandle::Left | CropDragHandle::Right) => mouse::Interaction::ResizingHorizontally,
            Some(CropDragHandle::Top | CropDragHandle::Bottom) => mouse::Interaction::ResizingVertically,
            Some(CropDragHandle::Move) => mouse::Interaction::Grab,
            None => {
                if snap.viewer.image.is_some() {
                    mouse::Interaction::Grab
                } else {
                    mouse::Interaction::Idle
                }
            }
        };
        mouse_area(canvas_area)
            .on_scroll(UiMessage::CanvasScroll)
            .on_press(UiMessage::CanvasDragStart)
            .on_right_press(UiMessage::OpenContextMenu)
            .on_move(UiMessage::CanvasPointerMove)
            .on_exit(UiMessage::CanvasPointerExit)
            .on_release(UiMessage::CanvasDragEnd)
            .interaction(interaction)
            .into()
    };

    if snap.viewer.filmstrip {
        let strip = filmstrip_bar(tokens, snap, window_id);
        column![interactive, divider(tokens), strip].height(Length::Fill).width(Length::Fill).into()
    } else {
        interactive
    }
}

fn render_canvas<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    window_id: u64,
    bounds: Size,
) -> Element<'a, UiMessage> {
    let base: Element<'a, UiMessage> = render_image_stage(tokens, snap, bounds);
    let mut layers = vec![base];

    if snap.viewer.load_status == LoadStatus::Loading && snap.viewer.image.is_some() {
        let badge = container(text(snap.ui.tr("viewer.canvas.decoding")).size(tokens.raw.font_size_sm))
            .padding([6, 12])
            .style(move |_| tokens.panel_style());
        layers.push(container(badge).padding(12).into());
    }

    if let Some(crop_overlay) = render_crop_overlay(tokens, snap, bounds) {
        layers.push(crop_overlay);
    }

    if let Some(gemini_overlay) = render_gemini_region_overlay(tokens, snap, bounds) {
        layers.push(gemini_overlay);
    }

    for wm_overlay in render_watermark_region_overlays(tokens, snap, bounds) {
        layers.push(wm_overlay);
    }

    if snap.viewer.view_mode != ViewMode::ManhwaScroll
        && let Some(nav_overlay) = render_edge_nav(tokens, snap, window_id, bounds)
    {
        layers.push(nav_overlay);
    }

    if let Some(scrollbar_overlay) = render_vertical_scrollbar(tokens, snap, bounds) {
        layers.push(scrollbar_overlay);
    }

    container(stack(layers).width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .clip(true)
        .into()
}

fn render_vertical_scrollbar<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    bounds: Size,
) -> Option<Element<'a, UiMessage>> {
    if snap.is_ui_locked() {
        return None;
    }
    let (content_h, offset_y) = match snap.viewer.view_mode {
        ViewMode::ManhwaScroll => {
            if snap.reading.total_height <= bounds.height + 1.0 {
                return None;
            }
            (snap.reading.total_height, snap.reading.scroll_y)
        }
        ViewMode::DualSpread => {
            let draw_h = snap.reading.quads.iter().map(|q| q.rect.height).fold(0.0_f32, f32::max);
            if draw_h <= bounds.height + 2.0 {
                return None;
            }
            let max_pan = (draw_h - bounds.height) * 0.5;
            (draw_h, (max_pan - snap.viewer.pan[1]).clamp(0.0, draw_h - bounds.height))
        }
        ViewMode::Single => {
            let img = snap.viewer.image.as_ref()?;
            let draw_h = img.height as f32 * snap.viewer.effective_zoom(bounds.width, bounds.height);
            if draw_h <= bounds.height + 2.0 {
                return None;
            }
            let max_pan = (draw_h - bounds.height) * 0.5;
            (draw_h, (max_pan - snap.viewer.pan[1]).clamp(0.0, draw_h - bounds.height))
        }
    };
    let bar = overlay_scrollbar(bounds.height, content_h, offset_y, tokens, UiMessage::ScrollbarSeek);
    Some(container(bar).width(Length::Fill).height(Length::Fill).align_x(Alignment::End).into())
}

fn stage_element<'a>(
    stage: ImageStage,
    color_adjust: Option<[f32; 12]>,
    gemini_preview: Option<GeminiShaderParams>,
) -> Element<'a, UiMessage> {
    if uses_shader_stage(stage.preview_filter, color_adjust, gemini_preview) {
        ShaderImageStage {
            overview: stage.overview,
            draw_w: stage.draw_w,
            draw_h: stage.draw_h,
            pan: stage.pan,
            rad: stage.rad,
            zoom: stage.zoom,
            tiles: stage.tiles,
            preview_filter: stage.preview_filter,
            color_adjust,
            gemini_preview,
        }
        .into_element()
    } else {
        stage.into()
    }
}

fn render_image_stage<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, bounds: Size) -> Element<'a, UiMessage> {
    if snap.viewer.view_mode != ViewMode::Single && !snap.viewer.playlist.is_empty() {
        let pages: Vec<PageQuad> =
            snap.reading.quads.iter().map(|q| PageQuad { rect: q.rect, handle: q.handle.clone() }).collect();
        let zoom = if snap.viewer.view_mode == ViewMode::ManhwaScroll {
            snap.reading.width_zoom.max(0.4)
        } else {
            snap.viewer.zoom
        };
        let stage = MultiPageStage {
            pages,
            placeholder_bg: tokens.surface_alt,
            placeholder_border: tokens.border,
            preview_filter: snap.ui.preview_filter,
            zoom,
        };
        return container(stage)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| tokens.canvas_style())
            .into();
    }

    let Some(img) = &snap.viewer.image else {
        return render_placeholder(tokens, snap);
    };

    let Some(base_handle) = snap.image_handle.clone() else {
        return container(center(text(snap.ui.tr("viewer.canvas.decoding"))))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| tokens.canvas_style())
            .into();
    };

    let ai_tool_preview = if snap.viewer.extra_tools_open {
        match snap.viewer.extra_tool {
            ExtraToolKind::Denoise => snap.denoise_preview_handle.as_ref(),
            ExtraToolKind::GeminiLogoRemover if snap.gemini_shader_params.is_none() => {
                snap.gemini_preview_handle.as_ref()
            }
            ExtraToolKind::AiBackgroundRemover => snap.bg_preview_handle.as_ref(),
            ExtraToolKind::AiWatermarkRemover => snap.wm_preview_handle.as_ref(),
            ExtraToolKind::GeminiLogoRemover
            | ExtraToolKind::ColorAdjustments
            | ExtraToolKind::Transform
            | ExtraToolKind::Crop
            | ExtraToolKind::Resize => None,
        }
    } else {
        None
    };

    if let Some(ai_handle) = ai_tool_preview {
        let zoom = snap.viewer.effective_zoom(bounds.width, bounds.height);
        let draw_w = (img.width as f32) * zoom;
        let draw_h = (img.height as f32) * zoom;
        let stage = stage_element(
            ImageStage {
                overview: ai_handle.clone(),
                draw_w,
                draw_h,
                pan: snap.viewer.pan,
                rad: snap.viewer.rotation_deg.to_radians(),
                zoom,
                tiles: Vec::new(),
                preview_filter: snap.ui.preview_filter,
            },
            None,
            None,
        );
        return container(stage)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| tokens.canvas_style())
            .into();
    }

    if snap.viewer.extra_tools_open
        && snap.viewer.extra_tool.is_quick_edit()
        && let Some((pw, ph, preview_handle)) = &snap.edit_preview_handle
    {
        let zoom = if snap.viewer.fit_mode {
            let avail_w = (bounds.width - 24.0).max(16.0);
            let avail_h = (bounds.height - 24.0).max(16.0);
            (avail_w / (*pw).max(1) as f32).min(avail_h / (*ph).max(1) as f32).clamp(0.05, 32.0)
        } else {
            snap.viewer.zoom
        };
        let draw_w = (*pw).max(1) as f32 * zoom;
        let draw_h = (*ph).max(1) as f32 * zoom;
        let stage = stage_element(
            ImageStage {
                overview: preview_handle.clone(),
                draw_w,
                draw_h,
                pan: snap.viewer.pan,
                rad: snap.viewer.rotation_deg.to_radians(),
                zoom,
                tiles: Vec::new(),
                preview_filter: snap.ui.preview_filter,
            },
            None,
            None,
        );
        return container(stage)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| tokens.canvas_style())
            .into();
    }

    let handle = base_handle;

    let zoom = snap.viewer.effective_zoom(bounds.width, bounds.height);
    let draw_w = (img.width as f32) * zoom;
    let draw_h = (img.height as f32) * zoom;
    let rel_img_x = (bounds.width - draw_w) * 0.5 + snap.viewer.pan[0];
    let rel_img_y = (bounds.height - draw_h) * 0.5 + snap.viewer.pan[1];
    let rad = snap.viewer.rotation_deg.to_radians();

    let mut tiles = Vec::new();
    if let Some(pyramid) = &img.pyramid
        && pyramid.len() > 1
    {
        let active_lod = choose_lod(zoom, pyramid.len());
        let overview_lod = (pyramid.len() - 1) as u8;
        if active_lod < overview_lod
            && let Some(mip) = pyramid.get(usize::from(active_lod))
        {
            collect_visible_tiles(
                &mut tiles,
                snap,
                mip,
                img.generation,
                draw_w,
                draw_h,
                rel_img_x,
                rel_img_y,
                rad,
                bounds,
            );
        }
    }

    let stage = stage_element(
        ImageStage {
            overview: handle,
            draw_w,
            draw_h,
            pan: snap.viewer.pan,
            rad,
            zoom,
            tiles,
            preview_filter: snap.ui.preview_filter,
        },
        snap.color_adjust_shader_params,
        snap.gemini_shader_params,
    );

    container(stage).width(Length::Fill).height(Length::Fill).clip(true).style(move |_| tokens.canvas_style()).into()
}

#[allow(clippy::too_many_arguments)]
fn collect_visible_tiles(
    out: &mut Vec<TileQuad>,
    snap: &UiSnapshot,
    mip: &photon_image_viewer_engine::MipLevel,
    generation: u64,
    draw_w: f32,
    draw_h: f32,
    img_x: f32,
    img_y: f32,
    rad: f32,
    bounds: Size,
) {
    let lvl_w = mip.width.max(1) as f32;
    let lvl_h = mip.height.max(1) as f32;
    let (sin, cos) = rad.sin_cos();
    let img_cx = img_x + draw_w * 0.5;
    let img_cy = img_y + draw_h * 0.5;

    for (&(gen_k, lod_k, tx, ty), (cw, ch, handle)) in &snap.tile_handles {
        if gen_k != generation || lod_k != mip.level {
            continue;
        }
        let u0 = (tx * TILE_CONTENT_PX) as f32 / lvl_w;
        let v0 = (ty * TILE_CONTENT_PX) as f32 / lvl_h;
        let uw = (*cw as f32) / lvl_w;
        let vh = (*ch as f32) / lvl_h;

        let tw = draw_w * uw;
        let th = draw_h * vh;
        let local_cx = -draw_w * 0.5 + (u0 + uw * 0.5) * draw_w;
        let local_cy = -draw_h * 0.5 + (v0 + vh * 0.5) * draw_h;
        let rot_cx = img_cx + local_cx * cos - local_cy * sin;
        let rot_cy = img_cy + local_cx * sin + local_cy * cos;
        let tile_x = rot_cx - tw * 0.5;
        let tile_y = rot_cy - th * 0.5;

        if tile_x > bounds.width + 64.0 || tile_y > bounds.height + 64.0 || tile_x + tw < -64.0 || tile_y + th < -64.0 {
            continue;
        }
        out.push(TileQuad {
            handle: handle.clone(),
            rel_x: tile_x,
            rel_y: tile_y,
            width: tw,
            height: th,
            uv_rect: [u0, v0, uw, vh],
        });
    }
}

fn render_placeholder<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot) -> Element<'a, UiMessage> {
    let inner: Element<'a, UiMessage> = match snap.viewer.load_status {
        LoadStatus::Loading => text(snap.ui.tr("viewer.canvas.decoding")).size(tokens.raw.font_size_lg).into(),
        LoadStatus::Error => {
            let err = snap.viewer.load_error.as_deref().unwrap_or("");
            column![
                text(snap.ui.tr("viewer.canvas.error_title")).size(tokens.raw.font_size_lg).color(tokens.danger),
                text(err).size(tokens.raw.font_size_sm).color(tokens.text_muted),
            ]
            .spacing(6)
            .align_x(Alignment::Center)
            .into()
        }
        LoadStatus::Idle | LoadStatus::Ready => column![
            text(snap.ui.tr("viewer.canvas.empty_title")).size(tokens.raw.font_size_lg),
            text(snap.ui.tr("viewer.canvas.empty_hint")).size(tokens.raw.font_size_sm).color(tokens.text_muted),
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .into(),
    };
    container(center(inner)).width(Length::Fill).height(Length::Fill).style(move |_| tokens.canvas_style()).into()
}

fn render_crop_overlay<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, bounds: Size) -> Option<Element<'a, UiMessage>> {
    if !snap.viewer.extra_tools_open || snap.viewer.extra_tool != ExtraToolKind::Crop || snap.compare_original {
        return None;
    }
    let img = snap.viewer.image.as_ref()?;
    let (rw, rh) = snap.quick_edit.rotated_dimensions(img.width, img.height);
    let zoom = if snap.viewer.fit_mode {
        let avail_w = (bounds.width - 24.0).max(16.0);
        let avail_h = (bounds.height - 24.0).max(16.0);
        (avail_w / rw.max(1) as f32).min(avail_h / rh.max(1) as f32).clamp(0.05, 32.0)
    } else {
        snap.viewer.zoom
    };
    let draw_w = rw.max(1) as f32 * zoom;
    let draw_h = rh.max(1) as f32 * zoom;
    let img_x = (bounds.width - draw_w) * 0.5 + snap.viewer.pan[0];
    let img_y = (bounds.height - draw_h) * 0.5 + snap.viewer.pan[1];
    let image_rect = Rectangle::new(Point::new(img_x, img_y), Size::new(draw_w, draw_h));

    let cx = snap.crop_form.x as f32 * zoom;
    let cy = snap.crop_form.y as f32 * zoom;
    let cw = (snap.crop_form.width_px as f32 * zoom).max(2.0);
    let ch = (snap.crop_form.height_px as f32 * zoom).max(2.0);
    let crop_rect = Rectangle::new(Point::new(img_x + cx, img_y + cy), Size::new(cw, ch));

    Some(CropOverlay { image_rect, crop_rect, accent: tokens.accent }.into())
}

fn render_gemini_region_overlay<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    bounds: Size,
) -> Option<Element<'a, UiMessage>> {
    if !snap.viewer.extra_tools_open
        || snap.viewer.extra_tool != ExtraToolKind::GeminiLogoRemover
        || !snap.gemini.show_region
        || snap.compare_original
    {
        return None;
    }
    let img = snap.viewer.image.as_ref()?;
    let zoom = snap.viewer.effective_zoom(bounds.width, bounds.height);
    let draw_w = img.width as f32 * zoom;
    let draw_h = img.height as f32 * zoom;
    let img_x = (bounds.width - draw_w) * 0.5 + snap.viewer.pan[0];
    let img_y = (bounds.height - draw_h) * 0.5 + snap.viewer.pan[1];

    let mut live_params = snap.gemini.to_params();
    live_params.offset_x = snap.gemini_draft_offset_x;
    live_params.offset_y = snap.gemini_draft_offset_y;
    live_params.size_px = snap.gemini_draft_size;
    live_params.margin_x = snap.gemini_draft_mx;
    live_params.margin_y = snap.gemini_draft_my;
    let roi = snap.gemini_draft_rect.unwrap_or_else(|| {
        snap.gemini_report
            .filter(|r| snap.gemini.enabled && !snap.gemini.preview_baked && (r.applied || r.detected))
            .map_or_else(
                || photon_image_viewer_engine::compute_gemini_roi(img.width, img.height, &live_params),
                |r| {
                    if snap.gemini.auto_region && (snap.gemini_draft_offset_x != 0 || snap.gemini_draft_offset_y != 0) {
                        let max_x = img.width.saturating_sub(r.rect.width) as i32;
                        let max_y = img.height.saturating_sub(r.rect.height) as i32;
                        photon_image_viewer_engine::clamp_crop_rect(
                            photon_image_viewer_engine::EditCropRect {
                                x: (r.rect.x as i32 + snap.gemini_draft_offset_x).clamp(0, max_x) as u32,
                                y: (r.rect.y as i32 + snap.gemini_draft_offset_y).clamp(0, max_y) as u32,
                                width: r.rect.width,
                                height: r.rect.height,
                            },
                            img.width,
                            img.height,
                        )
                    } else {
                        r.rect
                    }
                },
            )
    });

    let rect = Rectangle::new(
        Point::new(img_x + roi.x as f32 * zoom, img_y + roi.y as f32 * zoom),
        Size::new((roi.width as f32 * zoom).max(4.0), (roi.height as f32 * zoom).max(4.0)),
    );
    Some(RegionBoxOverlay { rect, accent: tokens.accent, show_handles: true }.into())
}

fn render_watermark_region_overlays<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    bounds: Size,
) -> Vec<Element<'a, UiMessage>> {
    if !snap.viewer.extra_tools_open
        || snap.viewer.extra_tool != ExtraToolKind::AiWatermarkRemover
        || !snap.watermark.show_boxes
        || snap.compare_original
    {
        return Vec::new();
    }
    let Some(img) = snap.viewer.image.as_ref() else {
        return Vec::new();
    };
    let zoom = snap.viewer.effective_zoom(bounds.width, bounds.height);
    let draw_w = img.width as f32 * zoom;
    let draw_h = img.height as f32 * zoom;
    let img_x = (bounds.width - draw_w) * 0.5 + snap.viewer.pan[0];
    let img_y = (bounds.height - draw_h) * 0.5 + snap.viewer.pan[1];

    let mut out = Vec::with_capacity(snap.wm_draft_regions.len());
    for (idx, reg) in snap.wm_draft_regions.iter().enumerate() {
        let rect = Rectangle::new(
            Point::new(img_x + reg.x as f32 * zoom, img_y + reg.y as f32 * zoom),
            Size::new((reg.width as f32 * zoom).max(4.0), (reg.height as f32 * zoom).max(4.0)),
        );
        let selected = snap.watermark.selected_index == Some(idx);
        let color = if selected { tokens.accent } else { tokens.text_muted };
        out.push(RegionBoxOverlay { rect, accent: color, show_handles: selected }.into());
    }
    out
}

fn render_edge_nav<'a>(
    tokens: ThemeTokens,
    snap: &'a UiSnapshot,
    window_id: u64,
    bounds: Size,
) -> Option<Element<'a, UiMessage>> {
    if snap.is_ui_locked()
        || !snap.ui.show_viewer_controls
        || (snap.viewer.extra_tools_open && snap.viewer.extra_tool.is_quick_edit())
        || snap.viewer.playlist.len() <= 1
        || bounds.width < EDGE_NAV_ZONE_WIDTH * 2.5
    {
        return None;
    }
    let canvas_bounds = [0.0, 0.0, bounds.width, bounds.height];
    let (left_overlaps, right_overlaps) = snap
        .viewer
        .rendered_image_bounds(canvas_bounds)
        .map_or((false, false), |img_b| compute_edge_nav_overlap(canvas_bounds, img_b, EDGE_NAV_ZONE_WIDTH));

    let left_hovered = snap.canvas_pointer.is_some_and(|p| p.x <= EDGE_NAV_ZONE_WIDTH);
    let right_hovered = snap.canvas_pointer.is_some_and(|p| p.x >= bounds.width - EDGE_NAV_ZONE_WIDTH);

    let left_visible = !left_overlaps || left_hovered;
    let right_visible = !right_overlaps || right_hovered;
    if !left_visible && !right_visible {
        return None;
    }

    let left_slot: Element<'a, UiMessage> = if left_visible {
        container(center(
            edge_nav_pill(
                tokens,
                IconId::ChevronLeft,
                snap.ui.tr("viewer.nav.prev_edge"),
                window_id,
                "viewer.nav.prev",
                !snap.is_ui_locked(),
            )
            .map(UiMessage::Kit),
        ))
        .width(Length::Fixed(EDGE_NAV_ZONE_WIDTH))
        .height(Length::Fill)
        .into()
    } else {
        space::horizontal().width(EDGE_NAV_ZONE_WIDTH).into()
    };

    let right_slot: Element<'a, UiMessage> = if right_visible {
        container(center(
            edge_nav_pill(
                tokens,
                IconId::ChevronRight,
                snap.ui.tr("viewer.nav.next_edge"),
                window_id,
                "viewer.nav.next",
                !snap.is_ui_locked(),
            )
            .map(UiMessage::Kit),
        ))
        .width(Length::Fixed(EDGE_NAV_ZONE_WIDTH))
        .height(Length::Fill)
        .into()
    } else {
        space::horizontal().width(EDGE_NAV_ZONE_WIDTH).into()
    };

    Some(
        row![left_slot, space::horizontal(), right_slot]
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .into(),
    )
}

/// Stable widget ID for programmatic horizontal scrolling of the filmstrip via mouse wheel.
pub const FILMSTRIP_SCROLL_ID: &str = "photon-image-viewer-filmstrip-scroll";

fn filmstrip_bar<'a>(tokens: ThemeTokens, snap: &'a UiSnapshot, window_id: u64) -> Element<'a, UiMessage> {
    if snap.viewer.playlist.is_empty() {
        return themed_toolbar(
            tokens,
            container(
                text(snap.ui.tr("viewer.filmstrip.empty")).size(tokens.raw.font_size_sm).color(tokens.text_muted),
            )
            .padding([4, 2]),
        );
    }

    let mut items = row![].spacing(6).align_y(Alignment::Center);
    let enabled = !snap.is_ui_locked();
    for (idx, entry) in snap.viewer.playlist.iter().enumerate() {
        let active = snap.viewer.current_index == Some(idx);
        let handle = snap.thumb_handles.get(&entry.path).map(|(_, h)| h.clone());
        items = items.push(thumb_tile_button(
            tokens,
            &entry.name,
            handle,
            active,
            enabled,
            UiMessage::SelectPlaylist { window_id, index: idx },
        ));
    }

    let strip_content = container(items).padding(Padding { top: 2.0, right: 2.0, bottom: 12.0, left: 2.0 });
    let strip_scroll = scrollable(strip_content)
        .id(iced::widget::Id::new(FILMSTRIP_SCROLL_ID))
        .width(Length::Fill)
        .height(Length::Fixed(68.0))
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(6).margin(2).scroller_width(6),
        ));

    themed_toolbar(tokens, mouse_area(strip_scroll).on_scroll(UiMessage::FilmstripScroll))
}
