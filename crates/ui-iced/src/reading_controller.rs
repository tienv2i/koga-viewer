//! Local controller (`L6`) for Dual View (Manga) and Infinite Scroll (Manhwa) reading modes.
//!
//! Manages asynchronous header probing (`PageDecodeCoordinator`), bounded LRU page textures,
//! virtualized Manhwa strip layout, Dual spread geometry, and exact 2-way coordinate mapping
//! between canvas screen rects and natural page pixels (fixing historical Dual/Manhwa OCR crop bugs).

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced::widget::image::Handle;
use iced::{Rectangle, Size};
use photon_image_viewer_codecs::PageDecodeCoordinator;
use photon_image_viewer_engine::{ManhwaFitMode, PageSpread, ViewMode, compute_spreads, step_spread_index};

use crate::snapshot::UiSnapshot;

const MAX_CACHED_PAGES: usize = 12;

/// One page quad ready to be drawn onto the canvas in Dual or Manhwa reading modes.
#[derive(Clone)]
pub struct ReadingPageQuad {
    pub index: usize,
    pub path: PathBuf,
    pub rect: Rectangle,
    pub nat_width: u32,
    pub nat_height: u32,
    pub handle: Option<Handle>,
}

/// Snapshot of computed reading-mode layout & visible page quads.
#[derive(Clone, Default)]
pub struct ReadingViewData {
    pub quads: Vec<ReadingPageQuad>,
    pub total_height: f32,
    pub scroll_y: f32,
    pub width_zoom: f32,
    pub pan_x: f32,
}

pub struct ReadingController {
    coord: Arc<PageDecodeCoordinator>,
    last_epoch: u64,
    dims: HashMap<PathBuf, (u32, u32)>,
    handles: HashMap<PathBuf, (u32, u32, u32, Handle)>,
    lru: VecDeque<PathBuf>,
    pub scroll_y: f32,
    pub width_zoom: f32,
    pub pan_x: f32,
    last_mode: ViewMode,
    last_synced_index: Option<usize>,
}

impl ReadingController {
    pub fn new(wake_fn: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            coord: Arc::new(PageDecodeCoordinator::new(wake_fn)),
            last_epoch: 0,
            dims: HashMap::new(),
            handles: HashMap::new(),
            lru: VecDeque::new(),
            scroll_y: 0.0,
            width_zoom: 1.0,
            pan_x: 0.0,
            last_mode: ViewMode::Single,
            last_synced_index: None,
        }
    }

    pub fn sync_into_snapshot(&mut self, snap: &mut UiSnapshot, canvas_bounds: Size) {
        let epoch = snap.viewer.playlist_epoch;
        if epoch != self.last_epoch {
            self.last_epoch = epoch;
            self.coord.reset_epoch(epoch);
            self.dims.clear();
            self.handles.clear();
            self.lru.clear();
            self.scroll_y = 0.0;
            self.pan_x = 0.0;
            self.last_synced_index = None;
        }

        if let Some(img) = &snap.viewer.image {
            self.dims.insert(img.path.clone(), (img.width, img.height));
            // Cache the active single-page handle so switching spreads never flickers a gray placeholder.
            if snap.viewer.view_mode != ViewMode::Single
                && let Some(handle) = &snap.image_handle
            {
                let loaded_edge = if img.overview_width >= img.width && img.overview_height >= img.height {
                    4096
                } else {
                    img.overview_width.max(img.overview_height)
                };
                if self.handles.get(&img.path).is_none_or(|(_, _, te, _)| *te < loaded_edge) {
                    self.insert_handle(img.path.clone(), img.width, img.height, loaded_edge, handle.clone());
                }
            }
        }

        if snap.viewer.view_mode == ViewMode::Single {
            if self.last_mode != ViewMode::Single {
                self.last_mode = ViewMode::Single;
                self.handles.clear();
                self.lru.clear();
            }
            snap.reading = ReadingViewData::default();
            return;
        }

        let entering_mode = self.last_mode != snap.viewer.view_mode;
        self.last_mode = snap.viewer.view_mode;

        for ev in self.coord.poll_dimensions() {
            if ev.epoch == epoch {
                self.dims.insert(ev.path, (ev.width, ev.height));
            }
        }
        for ev in self.coord.poll_pages() {
            if ev.epoch == epoch {
                self.dims.insert(ev.path.clone(), (ev.orig_width, ev.orig_height));
                let effective_edge =
                    if ev.width >= ev.orig_width && ev.height >= ev.orig_height { 4096 } else { ev.target_edge };
                if self.handles.get(&ev.path).is_none_or(|(_, _, te, _)| *te < effective_edge) {
                    let handle = Handle::from_rgba(ev.width, ev.height, ev.rgba8.as_ref().clone());
                    self.insert_handle(ev.path, ev.orig_width, ev.orig_height, effective_edge, handle);
                }
            }
        }

        // Request header-only dimension probes for any unprobed playlist items (bounded window around current).
        let playlist = &snap.viewer.playlist;
        if !playlist.is_empty() {
            let cur = snap.viewer.current_index.unwrap_or(0).min(playlist.len() - 1);
            let start = cur.saturating_sub(40);
            let end = (cur + 80).min(playlist.len());
            let missing_dims: Vec<PathBuf> = playlist[start..end]
                .iter()
                .filter(|e| !self.dims.contains_key(&e.path))
                .map(|e| e.path.clone())
                .collect();
            if !missing_dims.is_empty() {
                self.coord.request_dimensions(epoch, &missing_dims);
            }
        }

        match snap.viewer.view_mode {
            ViewMode::DualSpread => {
                snap.reading = self.build_dual_view(snap, canvas_bounds, epoch);
            }
            ViewMode::ManhwaScroll => {
                if entering_mode {
                    self.width_zoom = 1.0;
                    self.pan_x = 0.0;
                    self.scroll_to_index(snap, canvas_bounds, snap.viewer.current_index.unwrap_or(0));
                } else if let Some(cur) = snap.viewer.current_index
                    && self.last_synced_index != Some(cur)
                {
                    self.scroll_to_index(snap, canvas_bounds, cur);
                }
                snap.reading = self.build_manhwa_view(snap, canvas_bounds, epoch);
            }
            ViewMode::Single => {}
        }
    }

    /// Returns the target playlist index when stepping forward (`+1`) or backward (`-1`) in Dual mode.
    pub fn step_dual_index(&self, snap: &UiSnapshot, delta: isize) -> Option<usize> {
        let spreads = self.spreads_for(snap);
        let cur = snap.viewer.current_index.unwrap_or(0);
        step_spread_index(&spreads, cur, delta)
    }

    pub fn scroll_manhwa(&mut self, delta_y: f32, snap: &UiSnapshot, bounds: Size) -> Option<usize> {
        let total = self.manhwa_total_height(snap, bounds);
        let max_scroll = (total - bounds.height).max(0.0);
        self.scroll_y = (self.scroll_y + delta_y).clamp(0.0, max_scroll);
        self.center_page_index(snap, bounds)
    }

    pub fn set_manhwa_scroll_ratio(&mut self, ratio: f32, snap: &UiSnapshot, bounds: Size) -> Option<usize> {
        let total = self.manhwa_total_height(snap, bounds);
        let max_scroll = (total - bounds.height).max(0.0);
        self.scroll_y = (ratio.clamp(0.0, 1.0) * max_scroll).clamp(0.0, max_scroll);
        self.center_page_index(snap, bounds)
    }

    pub fn scroll_manhwa_to_top(&mut self, snap: &UiSnapshot, _bounds: Size) -> Option<usize> {
        self.scroll_y = 0.0;
        if snap.viewer.playlist.is_empty() {
            return None;
        }
        self.last_synced_index = Some(0);
        Some(0)
    }

    pub fn scroll_manhwa_to_bottom(&mut self, snap: &UiSnapshot, bounds: Size) -> Option<usize> {
        let total = self.manhwa_total_height(snap, bounds);
        self.scroll_y = (total - bounds.height).max(0.0);
        let last = snap.viewer.playlist.len().checked_sub(1)?;
        self.last_synced_index = Some(last);
        Some(last)
    }

    pub fn zoom_manhwa(&mut self, factor: f32, snap: &UiSnapshot, bounds: Size) {
        let old_zoom = self.width_zoom;
        let next_zoom = (old_zoom * factor).clamp(0.4, 3.0);
        if (next_zoom - old_zoom).abs() < 0.005 {
            return;
        }
        let ratio = next_zoom / old_zoom;
        let center_y = self.scroll_y + bounds.height * 0.5;
        self.width_zoom = next_zoom;
        let total = self.manhwa_total_height(snap, bounds);
        let max_scroll = (total - bounds.height).max(0.0);
        self.scroll_y = (center_y * ratio - bounds.height * 0.5).clamp(0.0, max_scroll);
        let col_w = self.manhwa_column_width(snap, bounds);
        let max_pan = ((col_w - bounds.width) * 0.5 + 12.0).max(0.0);
        self.pan_x = self.pan_x.clamp(-max_pan, max_pan);
    }

    pub fn pan_manhwa_x(&mut self, dx: f32, snap: &UiSnapshot, bounds: Size) {
        let col_w = self.manhwa_column_width(snap, bounds);
        let max_pan = ((col_w - bounds.width) * 0.5 + 12.0).max(0.0);
        self.pan_x = (self.pan_x + dx).clamp(-max_pan, max_pan);
    }

    pub fn scroll_to_index(&mut self, snap: &UiSnapshot, bounds: Size, target_index: usize) {
        let gap = f32::from(snap.viewer.manga_page_gap);
        let col_w = self.manhwa_column_width(snap, bounds);
        let mut y = gap;
        for (idx, entry) in snap.viewer.playlist.iter().enumerate() {
            if idx == target_index {
                self.scroll_y = y.max(0.0);
                self.last_synced_index = Some(target_index);
                return;
            }
            let h = self.manhwa_page_height(&entry.path, snap.viewer.manhwa_fit_mode, col_w, bounds.height);
            y += h + gap;
        }
    }

    /// Maps a canvas-space selection rectangle into `(page_path, [x, y, w, h])` in natural document
    /// pixels for Single, Dual (hit-testing left vs right page), and Manhwa (hit-testing scrolled slot).
    pub fn map_canvas_rect_to_page(
        &self,
        snap: &UiSnapshot,
        bounds: Size,
        sel: Rectangle,
    ) -> Option<(PathBuf, [u32; 4])> {
        if sel.width < 4.0 || sel.height < 4.0 {
            return None;
        }
        let cx = sel.x + sel.width * 0.5;
        let cy = sel.y + sel.height * 0.5;

        if snap.viewer.view_mode == ViewMode::Single {
            let img = snap.viewer.image.as_ref()?;
            let zoom = snap.viewer.effective_zoom(bounds.width, bounds.height);
            let draw_w = img.width as f32 * zoom;
            let draw_h = img.height as f32 * zoom;
            let rect = Rectangle::new(
                iced::Point::new(
                    (bounds.width - draw_w) * 0.5 + snap.viewer.pan[0],
                    (bounds.height - draw_h) * 0.5 + snap.viewer.pan[1],
                ),
                Size::new(draw_w, draw_h),
            );
            return clamp_rect_to_natural(rect, img.width, img.height, sel).map(|r| (img.path.clone(), r));
        }

        let quad = snap.reading.quads.iter().find(|q| {
            cx >= q.rect.x && cx <= q.rect.x + q.rect.width && cy >= q.rect.y && cy <= q.rect.y + q.rect.height
        })?;
        clamp_rect_to_natural(quad.rect, quad.nat_width, quad.nat_height, sel).map(|r| (quad.path.clone(), r))
    }

    /// Maps a natural-pixel rectangle `[x, y, w, h]` on `page_path` into canvas screen coordinates.
    pub fn map_page_rect_to_canvas(
        &self,
        snap: &UiSnapshot,
        bounds: Size,
        page_path: &Path,
        nat_rect: [u32; 4],
    ) -> Option<Rectangle> {
        if snap.viewer.view_mode == ViewMode::Single {
            let img = snap.viewer.image.as_ref()?;
            if img.path != page_path {
                return None;
            }
            let zoom = snap.viewer.effective_zoom(bounds.width, bounds.height);
            let draw_w = img.width as f32 * zoom;
            let draw_h = img.height as f32 * zoom;
            let ox = (bounds.width - draw_w) * 0.5 + snap.viewer.pan[0];
            let oy = (bounds.height - draw_h) * 0.5 + snap.viewer.pan[1];
            return Some(Rectangle::new(
                iced::Point::new(ox + nat_rect[0] as f32 * zoom, oy + nat_rect[1] as f32 * zoom),
                Size::new((nat_rect[2] as f32 * zoom).max(24.0), (nat_rect[3] as f32 * zoom).max(16.0)),
            ));
        }

        let quad = snap.reading.quads.iter().find(|q| q.path == page_path)?;
        let sx = quad.rect.width / quad.nat_width.max(1) as f32;
        let sy = quad.rect.height / quad.nat_height.max(1) as f32;
        Some(Rectangle::new(
            iced::Point::new(quad.rect.x + nat_rect[0] as f32 * sx, quad.rect.y + nat_rect[1] as f32 * sy),
            Size::new((nat_rect[2] as f32 * sx).max(24.0), (nat_rect[3] as f32 * sy).max(16.0)),
        ))
    }

    fn spreads_for(&self, snap: &UiSnapshot) -> Vec<PageSpread> {
        let dims: Vec<Option<(u32, u32)>> =
            snap.viewer.playlist.iter().map(|e| self.dims.get(&e.path).copied()).collect();
        compute_spreads(&dims, snap.viewer.manga_cover_separate)
    }

    fn build_dual_view(&mut self, snap: &UiSnapshot, bounds: Size, epoch: u64) -> ReadingViewData {
        let playlist = &snap.viewer.playlist;
        if playlist.is_empty() {
            return ReadingViewData::default();
        }
        let spreads = self.spreads_for(snap);
        let cur = snap.viewer.current_index.unwrap_or(0).min(playlist.len() - 1);
        let spread = spreads.iter().copied().find(|s| s.contains(cur)).unwrap_or(PageSpread::Solo(cur));
        let (left_idx, right_opt) = spread.visual_slots(snap.viewer.manga_rtl);

        let target_edge = quantize_target_edge(bounds.width.max(bounds.height) * 1.5);
        let mut wanted = vec![playlist[left_idx].path.clone()];
        if let Some(ridx) = right_opt {
            wanted.push(playlist[ridx].path.clone());
        }
        // Prefetch both pages of the next and previous spreads for instant zero-flicker page turns.
        for delta in [1isize, -1isize] {
            if let Some(adj_idx) = step_spread_index(&spreads, cur, delta)
                && let Some(adj_spread) = spreads.iter().copied().find(|s| s.contains(adj_idx))
            {
                let (al, ar) = adj_spread.visual_slots(snap.viewer.manga_rtl);
                if let Some(e) = playlist.get(al) {
                    wanted.push(e.path.clone());
                }
                if let Some(ri) = ar
                    && let Some(e) = playlist.get(ri)
                {
                    wanted.push(e.path.clone());
                }
            }
        }
        let need_decode: Vec<PathBuf> = wanted
            .into_iter()
            .filter(|p| self.handles.get(p).is_none_or(|(ow, oh, te, _)| *te < target_edge && (*ow).max(*oh) > *te))
            .collect();
        if !need_decode.is_empty() {
            self.coord.request_pages(epoch, target_edge, &need_decode);
        }

        let (lw, lh) = self.page_dims_or_fallback(&playlist[left_idx].path);
        let (rw, rh) = right_opt.map_or((0, 0), |ri| self.page_dims_or_fallback(&playlist[ri].path));
        let gap = f32::from(snap.viewer.manga_page_gap);
        let target_h = if right_opt.is_some() { lh.max(rh).max(1) as f32 } else { lh.max(1) as f32 };
        let left_norm_w = (lw as f32) * (target_h / lh.max(1) as f32);
        let right_norm_w = if right_opt.is_some() { (rw as f32) * (target_h / rh.max(1) as f32) } else { 0.0 };
        let content_w = if right_opt.is_some() { left_norm_w + gap + right_norm_w } else { left_norm_w };

        let zoom = if snap.viewer.fit_mode {
            let aw = (bounds.width - 24.0).max(16.0);
            let ah = (bounds.height - 24.0).max(16.0);
            (aw / content_w.max(1.0)).min(ah / target_h.max(1.0)).clamp(0.05, 32.0)
        } else {
            snap.viewer.zoom
        };
        let draw_total_w = content_w * zoom;
        let draw_h = target_h * zoom;
        let ox = (bounds.width - draw_total_w) * 0.5 + snap.viewer.pan[0];
        let oy = (bounds.height - draw_h) * 0.5 + snap.viewer.pan[1];

        let mut quads = Vec::with_capacity(2);
        let left_path = playlist[left_idx].path.clone();
        quads.push(ReadingPageQuad {
            index: left_idx,
            path: left_path.clone(),
            rect: Rectangle::new(iced::Point::new(ox, oy), Size::new(left_norm_w * zoom, draw_h)),
            nat_width: lw,
            nat_height: lh,
            handle: self.resolve_handle(snap, &left_path),
        });
        if let Some(ridx) = right_opt {
            let right_path = playlist[ridx].path.clone();
            let rx = ox + (left_norm_w + gap) * zoom;
            quads.push(ReadingPageQuad {
                index: ridx,
                path: right_path.clone(),
                rect: Rectangle::new(iced::Point::new(rx, oy), Size::new(right_norm_w * zoom, draw_h)),
                nat_width: rw,
                nat_height: rh,
                handle: self.resolve_handle(snap, &right_path),
            });
        }
        ReadingViewData { quads, total_height: draw_h, scroll_y: 0.0, width_zoom: 1.0, pan_x: 0.0 }
    }

    fn build_manhwa_view(&mut self, snap: &UiSnapshot, bounds: Size, epoch: u64) -> ReadingViewData {
        let playlist = &snap.viewer.playlist;
        if playlist.is_empty() {
            return ReadingViewData::default();
        }
        let gap = f32::from(snap.viewer.manga_page_gap);
        let col_w = self.manhwa_column_width(snap, bounds);
        let target_edge = quantize_target_edge(col_w * 1.5);
        let total_height = self.manhwa_total_height(snap, bounds);
        let max_scroll = (total_height - bounds.height).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);

        let vis_top = self.scroll_y - 240.0;
        let vis_bottom = self.scroll_y + bounds.height + 240.0;
        let prefetch_top = self.scroll_y - bounds.height;
        let prefetch_bottom = self.scroll_y + bounds.height * 2.0;

        let mut quads = Vec::new();
        let mut to_decode = Vec::new();
        let mut y = gap;
        for (idx, entry) in playlist.iter().enumerate() {
            let (nw, nh) = self.page_dims_or_fallback(&entry.path);
            let h = self.manhwa_page_height(&entry.path, snap.viewer.manhwa_fit_mode, col_w, bounds.height);
            let w = if snap.viewer.manhwa_fit_mode == ManhwaFitMode::Height {
                (h * (nw as f32 / nh.max(1) as f32)).min(col_w)
            } else {
                col_w
            };
            let page_bottom = y + h;
            if page_bottom >= prefetch_top
                && y <= prefetch_bottom
                && self.handles.get(&entry.path).is_none_or(|(ow, oh, te, _)| *te < target_edge && (*ow).max(*oh) > *te)
            {
                to_decode.push(entry.path.clone());
            }
            if page_bottom >= vis_top && y <= vis_bottom {
                let x = (bounds.width - w) * 0.5 + self.pan_x;
                let screen_y = y - self.scroll_y;
                quads.push(ReadingPageQuad {
                    index: idx,
                    path: entry.path.clone(),
                    rect: Rectangle::new(iced::Point::new(x, screen_y), Size::new(w, h)),
                    nat_width: nw,
                    nat_height: nh,
                    handle: self.resolve_handle(snap, &entry.path),
                });
            }
            y = page_bottom + gap;
        }
        if !to_decode.is_empty() {
            self.coord.request_pages(epoch, target_edge, &to_decode);
        }
        ReadingViewData { quads, total_height, scroll_y: self.scroll_y, width_zoom: self.width_zoom, pan_x: self.pan_x }
    }

    fn center_page_index(&mut self, snap: &UiSnapshot, bounds: Size) -> Option<usize> {
        let gap = f32::from(snap.viewer.manga_page_gap);
        let col_w = self.manhwa_column_width(snap, bounds);
        let mid_y = self.scroll_y + bounds.height * 0.5;
        let mut y = gap;
        for (idx, entry) in snap.viewer.playlist.iter().enumerate() {
            let h = self.manhwa_page_height(&entry.path, snap.viewer.manhwa_fit_mode, col_w, bounds.height);
            if mid_y <= y + h + gap * 0.5 {
                if self.last_synced_index != Some(idx) {
                    self.last_synced_index = Some(idx);
                    return Some(idx);
                }
                return None;
            }
            y += h + gap;
        }
        None
    }

    fn median_natural_width(&self, snap: &UiSnapshot) -> f32 {
        let mut widths: Vec<u32> = snap
            .viewer
            .playlist
            .iter()
            .take(20)
            .filter_map(|e| self.dims.get(&e.path).map(|(w, _)| *w))
            .filter(|&w| w > 0)
            .collect();
        if widths.is_empty() {
            return 0.0;
        }
        widths.sort_unstable();
        widths[widths.len() / 2] as f32
    }

    fn manhwa_column_width(&self, snap: &UiSnapshot, bounds: Size) -> f32 {
        let avail = (bounds.width - 24.0).max(320.0);
        let nat = self.median_natural_width(snap);
        let base = match snap.viewer.manhwa_fit_mode {
            ManhwaFitMode::Width => avail,
            ManhwaFitMode::Original => {
                if nat > 0.0 {
                    nat
                } else {
                    avail
                }
            }
            ManhwaFitMode::Auto | ManhwaFitMode::Height => {
                if nat > 0.0 {
                    avail.min(nat.max(360.0))
                } else {
                    avail
                }
            }
        };
        (base * self.width_zoom).max(240.0)
    }

    fn manhwa_page_height(&self, path: &Path, fit: ManhwaFitMode, col_w: f32, viewport_h: f32) -> f32 {
        let (nw, nh) = self.page_dims_or_fallback(path);
        let ratio = (nh as f32 / nw.max(1) as f32).clamp(0.2, 12.0);
        if fit == ManhwaFitMode::Height { (viewport_h - 16.0).max(160.0) } else { (col_w * ratio).max(80.0) }
    }

    fn manhwa_total_height(&self, snap: &UiSnapshot, bounds: Size) -> f32 {
        let gap = f32::from(snap.viewer.manga_page_gap);
        let col_w = self.manhwa_column_width(snap, bounds);
        let mut total = gap;
        for entry in &snap.viewer.playlist {
            total += self.manhwa_page_height(&entry.path, snap.viewer.manhwa_fit_mode, col_w, bounds.height) + gap;
        }
        total
    }

    fn page_dims_or_fallback(&self, path: &Path) -> (u32, u32) {
        self.dims.get(path).copied().filter(|&(w, h)| w > 0 && h > 0).unwrap_or((800, 1120))
    }

    fn resolve_handle(&self, snap: &UiSnapshot, path: &Path) -> Option<Handle> {
        if let Some((_, _, _, h)) = self.handles.get(path) {
            return Some(h.clone());
        }
        if let Some(img) = &snap.viewer.image
            && img.path == path
        {
            return snap.image_handle.clone();
        }
        None
    }

    fn insert_handle(&mut self, path: PathBuf, ow: u32, oh: u32, target_edge: u32, handle: Handle) {
        self.handles.insert(path.clone(), (ow, oh, target_edge, handle));
        self.lru.retain(|p| p != &path);
        self.lru.push_back(path);
        while self.lru.len() > MAX_CACHED_PAGES {
            if let Some(oldest) = self.lru.pop_front() {
                self.handles.remove(&oldest);
            }
        }
    }
}

fn clamp_rect_to_natural(page_rect: Rectangle, nat_w: u32, nat_h: u32, sel: Rectangle) -> Option<[u32; 4]> {
    if page_rect.width <= 0.0 || page_rect.height <= 0.0 || nat_w == 0 || nat_h == 0 {
        return None;
    }
    let x1 = sel.x.max(page_rect.x) - page_rect.x;
    let y1 = sel.y.max(page_rect.y) - page_rect.y;
    let x2 = (sel.x + sel.width).min(page_rect.x + page_rect.width) - page_rect.x;
    let y2 = (sel.y + sel.height).min(page_rect.y + page_rect.height) - page_rect.y;
    let bw = x2 - x1;
    let bh = y2 - y1;
    if bw < 4.0 || bh < 4.0 {
        return None;
    }
    let sx = nat_w as f32 / page_rect.width;
    let sy = nat_h as f32 / page_rect.height;
    let rx = (x1 * sx).round().clamp(0.0, (nat_w - 1) as f32) as u32;
    let ry = (y1 * sy).round().clamp(0.0, (nat_h - 1) as f32) as u32;
    let rw = ((bw * sx).round() as u32).max(4).min(nat_w.saturating_sub(rx));
    let rh = ((bh * sy).round() as u32).max(4).min(nat_h.saturating_sub(ry));
    Some([rx, ry, rw, rh])
}

/// Buckets decode target edges to discrete tiers so tiny window resizes never re-decode pages.
fn quantize_target_edge(raw: f32) -> u32 {
    if raw <= 1024.0 {
        1024
    } else if raw <= 1536.0 {
        1536
    } else if raw <= 2048.0 {
        2048
    } else if raw <= 3072.0 {
        3072
    } else {
        4096
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_dual_left_and_right_pages_independently() {
        let mut snap = UiSnapshot::default();
        snap.viewer.view_mode = ViewMode::DualSpread;
        snap.reading.quads = vec![
            ReadingPageQuad {
                index: 0,
                path: PathBuf::from("/book/p1.jp2"),
                rect: Rectangle::new(iced::Point::new(100.0, 50.0), Size::new(400.0, 600.0)),
                nat_width: 800,
                nat_height: 1200,
                handle: None,
            },
            ReadingPageQuad {
                index: 1,
                path: PathBuf::from("/book/p2.jp2"),
                rect: Rectangle::new(iced::Point::new(508.0, 50.0), Size::new(400.0, 600.0)),
                nat_width: 800,
                nat_height: 1200,
                handle: None,
            },
        ];
        let ctrl = ReadingController::new(Arc::new(|| {}));
        let bounds = Size::new(1000.0, 700.0);

        // Selection on left page
        let left_hit = ctrl.map_canvas_rect_to_page(
            &snap,
            bounds,
            Rectangle::new(iced::Point::new(150.0, 100.0), Size::new(100.0, 50.0)),
        );
        assert_eq!(left_hit, Some((PathBuf::from("/book/p1.jp2"), [100, 100, 200, 100])));

        // Selection on right page
        let right_hit = ctrl.map_canvas_rect_to_page(
            &snap,
            bounds,
            Rectangle::new(iced::Point::new(608.0, 200.0), Size::new(50.0, 100.0)),
        );
        assert_eq!(right_hit, Some((PathBuf::from("/book/p2.jp2"), [200, 300, 100, 200])));
    }
}
