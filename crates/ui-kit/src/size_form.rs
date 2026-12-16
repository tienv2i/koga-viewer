//! Shared pure Size / Dimensions form model (`L4`, zero GUI) used by both Crop and Resize.
//!
//! Layout contract:
//! - `X / Y`: `[x] / [y]` (Crop only, px)
//! - `Width`: `[val] [px/%] [lock]`
//! - `Height`: `[val] [px/%] [lock]`
//! - `Ratio`: `[a.b | a/b] [swap] [lock]`
//! - `Presets`: `[dropdown]`

/// Display unit for width or height inputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeUnit {
    #[default]
    Px,
    Percent,
}

impl SizeUnit {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Px => Self::Percent,
            Self::Percent => Self::Px,
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Px => "viewer.edit.unit_px",
            Self::Percent => "viewer.edit.unit_pct",
        }
    }
}

/// Which field in [`SizeFormState`] is locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeLockField {
    Width,
    Height,
    Ratio,
}

/// Independent Width / Height / Ratio locks with a max-2-locks guard so constraints never deadlock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeLocks {
    pub width: bool,
    pub height: bool,
    pub ratio: bool,
    order: [Option<SizeLockField>; 2],
}

impl Default for SizeLocks {
    fn default() -> Self {
        Self::with_ratio_locked()
    }
}

impl SizeLocks {
    pub const fn none() -> Self {
        Self { width: false, height: false, ratio: false, order: [None, None] }
    }

    pub const fn with_ratio_locked() -> Self {
        Self { width: false, height: false, ratio: true, order: [Some(SizeLockField::Ratio), None] }
    }

    pub const fn is_locked(self, field: SizeLockField) -> bool {
        match field {
            SizeLockField::Width => self.width,
            SizeLockField::Height => self.height,
            SizeLockField::Ratio => self.ratio,
        }
    }

    /// Toggles `field`; if locking a 3rd field while 2 are locked, unlocks the oldest lock automatically.
    pub fn toggle(&mut self, field: SizeLockField) {
        if self.is_locked(field) {
            self.set_flag(field, false);
            if self.order[0] == Some(field) {
                self.order[0] = self.order[1];
                self.order[1] = None;
            } else if self.order[1] == Some(field) {
                self.order[1] = None;
            }
            return;
        }
        if self.order[0].is_some()
            && self.order[1].is_some()
            && let Some(oldest) = self.order[0]
        {
            self.set_flag(oldest, false);
            self.order[0] = self.order[1];
            self.order[1] = None;
        }
        self.set_flag(field, true);
        if self.order[0].is_none() {
            self.order[0] = Some(field);
        } else {
            self.order[1] = Some(field);
        }
    }

    pub fn set_locked(&mut self, field: SizeLockField, locked: bool) {
        if self.is_locked(field) != locked {
            self.toggle(field);
        }
    }

    const fn set_flag(&mut self, field: SizeLockField, v: bool) {
        match field {
            SizeLockField::Width => self.width = v,
            SizeLockField::Height => self.height = v,
            SizeLockField::Ratio => self.ratio = v,
        }
    }
}

/// Static preset descriptor for Crop or Resize dropdowns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizePresetSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub label_key: Option<&'static str>,
}

pub const CROP_PRESETS: &[SizePresetSpec] = &[
    SizePresetSpec { id: "custom", label: "Custom", label_key: Some("viewer.edit.preset.custom") },
    SizePresetSpec { id: "original", label: "Original", label_key: Some("viewer.edit.preset.original") },
    SizePresetSpec { id: "1:1", label: "1:1", label_key: None },
    SizePresetSpec { id: "4:3", label: "4:3", label_key: None },
    SizePresetSpec { id: "3:2", label: "3:2", label_key: None },
    SizePresetSpec { id: "16:9", label: "16:9", label_key: None },
    SizePresetSpec { id: "9:16", label: "9:16", label_key: None },
    SizePresetSpec { id: "4:5", label: "4:5", label_key: None },
    SizePresetSpec { id: "21:9", label: "21:9", label_key: None },
];

pub const RESIZE_PRESETS: &[SizePresetSpec] = &[
    SizePresetSpec { id: "custom", label: "Custom", label_key: Some("viewer.edit.preset.custom") },
    SizePresetSpec { id: "original", label: "Original", label_key: Some("viewer.edit.preset.original") },
    SizePresetSpec { id: "75%", label: "75%", label_key: None },
    SizePresetSpec { id: "50%", label: "50%", label_key: None },
    SizePresetSpec { id: "25%", label: "25%", label_key: None },
    SizePresetSpec { id: "1280x720", label: "HD (1280×720)", label_key: None },
    SizePresetSpec { id: "1920x1080", label: "Full HD (1920×1080)", label_key: None },
    SizePresetSpec { id: "3840x2160", label: "4K (3840×2160)", label_key: None },
    SizePresetSpec { id: "1080x1080", label: "1080×1080", label_key: None },
    SizePresetSpec { id: "512x512", label: "512×512", label_key: None },
];

/// Parses a ratio string in `a/b`, `a:b`, or decimal `a.b` format into `(value, optional_fraction)`.
pub fn parse_ratio(raw: &str) -> Option<(f64, Option<(u32, u32)>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((a_str, b_str)) = trimmed.split_once('/').or_else(|| trimmed.split_once(':')) {
        let a: f64 = a_str.trim().parse().ok()?;
        let b: f64 = b_str.trim().parse().ok()?;
        if !a.is_finite() || !b.is_finite() || a <= 0.0 || b <= 0.0 {
            return None;
        }
        let frac = if a.fract().abs() < 1e-6 && b.fract().abs() < 1e-6 && a <= 9999.0 && b <= 9999.0 {
            let (ra, rb) = reduce_ratio(a.round() as u32, b.round() as u32);
            Some((ra, rb))
        } else {
            None
        };
        return Some((a / b, frac));
    }
    let val: f64 = trimmed.parse().ok()?;
    if !val.is_finite() || val <= 0.0 {
        return None;
    }
    Some((val, None))
}

/// Formats a ratio cleanly as `a/b` (when explicit or small reduced integers) or `a.bb`.
pub fn format_ratio(width: u32, height: u32, explicit_frac: Option<(u32, u32)>) -> String {
    if let Some((a, b)) = explicit_frac
        && a > 0
        && b > 0
    {
        return format!("{a}/{b}");
    }
    let w = width.max(1);
    let h = height.max(1);
    let (rw, rh) = reduce_ratio(w, h);
    if rw <= 32 && rh <= 32 { format!("{rw}/{rh}") } else { format!("{:.2}", f64::from(w) / f64::from(h)) }
}

pub fn reduce_ratio(a: u32, b: u32) -> (u32, u32) {
    let g = gcd(a.max(1), b.max(1));
    (a.max(1) / g, b.max(1) / g)
}

const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    if a == 0 { 1 } else { a }
}

/// Shared UI form state for Crop and Resize dimensions.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeFormState {
    pub x: u32,
    pub y: u32,
    pub width_px: u32,
    pub height_px: u32,
    pub width_unit: SizeUnit,
    pub height_unit: SizeUnit,
    pub locks: SizeLocks,
    pub ratio_value: f64,
    pub ratio_fraction: Option<(u32, u32)>,
    pub preset_id: String,
    pub x_text: String,
    pub y_text: String,
    pub width_text: String,
    pub height_text: String,
    pub ratio_text: String,
}

impl SizeFormState {
    pub fn new(w: u32, h: u32, default_ratio_locked: bool) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        let ratio_value = f64::from(w) / f64::from(h);
        let locks = if default_ratio_locked { SizeLocks::with_ratio_locked() } else { SizeLocks::none() };
        Self {
            x: 0,
            y: 0,
            width_px: w,
            height_px: h,
            width_unit: SizeUnit::Px,
            height_unit: SizeUnit::Px,
            locks,
            ratio_value,
            ratio_fraction: None,
            preset_id: "original".to_string(),
            x_text: "0".to_string(),
            y_text: "0".to_string(),
            width_text: w.to_string(),
            height_text: h.to_string(),
            ratio_text: format_ratio(w, h, None),
        }
    }

    /// Synchronizes numeric & display text fields from external canonical values (e.g. Undo/Redo or canvas drag).
    pub fn sync_from_canonical(&mut self, x: u32, y: u32, w: u32, h: u32, ref_w: u32, ref_h: u32) {
        self.x = x;
        self.y = y;
        self.width_px = w.max(1);
        self.height_px = h.max(1);
        if !self.locks.ratio {
            self.ratio_value = f64::from(self.width_px) / f64::from(self.height_px);
            self.ratio_fraction = None;
        }
        self.refresh_texts(ref_w, ref_h);
    }

    pub fn refresh_texts(&mut self, ref_w: u32, ref_h: u32) {
        self.x_text = self.x.to_string();
        self.y_text = self.y.to_string();
        self.width_text = format_dim(self.width_px, self.width_unit, ref_w);
        self.height_text = format_dim(self.height_px, self.height_unit, ref_h);
        self.ratio_text = format_ratio(self.width_px, self.height_px, self.ratio_fraction);
    }

    pub fn toggle_width_unit(&mut self, ref_w: u32) {
        self.width_unit = self.width_unit.toggle();
        self.width_text = format_dim(self.width_px, self.width_unit, ref_w);
    }

    pub fn toggle_height_unit(&mut self, ref_h: u32) {
        self.height_unit = self.height_unit.toggle();
        self.height_text = format_dim(self.height_px, self.height_unit, ref_h);
    }

    /// Commits `width_text`, solving `height_px` if `ratio` is locked. Returns `true` if valid.
    pub fn commit_width(&mut self, ref_w: u32, ref_h: u32, clamp_to_ref: bool) -> bool {
        let Some(mut next_w) = parse_dim(&self.width_text, self.width_unit, ref_w) else {
            self.width_text = format_dim(self.width_px, self.width_unit, ref_w);
            return false;
        };
        if clamp_to_ref {
            next_w = next_w.min(ref_w.max(1));
        }
        self.width_px = next_w.clamp(1, 32768);
        if self.locks.ratio && !self.locks.height {
            let mut next_h = (f64::from(self.width_px) / self.ratio_value.max(1e-6)).round() as u32;
            if clamp_to_ref {
                next_h = next_h.min(ref_h.max(1));
            }
            self.height_px = next_h.clamp(1, 32768);
        } else {
            self.ratio_value = f64::from(self.width_px) / f64::from(self.height_px);
            self.ratio_fraction = None;
        }
        if clamp_to_ref {
            self.clamp_xy(ref_w, ref_h);
        }
        self.preset_id = "custom".to_string();
        self.refresh_texts(ref_w, ref_h);
        true
    }

    /// Commits `height_text`, solving `width_px` if `ratio` is locked. Returns `true` if valid.
    pub fn commit_height(&mut self, ref_w: u32, ref_h: u32, clamp_to_ref: bool) -> bool {
        let Some(mut next_h) = parse_dim(&self.height_text, self.height_unit, ref_h) else {
            self.height_text = format_dim(self.height_px, self.height_unit, ref_h);
            return false;
        };
        if clamp_to_ref {
            next_h = next_h.min(ref_h.max(1));
        }
        self.height_px = next_h.clamp(1, 32768);
        if self.locks.ratio && !self.locks.width {
            let mut next_w = (f64::from(self.height_px) * self.ratio_value.max(1e-6)).round() as u32;
            if clamp_to_ref {
                next_w = next_w.min(ref_w.max(1));
            }
            self.width_px = next_w.clamp(1, 32768);
        } else {
            self.ratio_value = f64::from(self.width_px) / f64::from(self.height_px);
            self.ratio_fraction = None;
        }
        if clamp_to_ref {
            self.clamp_xy(ref_w, ref_h);
        }
        self.preset_id = "custom".to_string();
        self.refresh_texts(ref_w, ref_h);
        true
    }

    /// Commits `ratio_text` (`a.b` or `a/b`), adjusting unlocked axis. Returns `true` if valid.
    pub fn commit_ratio(&mut self, ref_w: u32, ref_h: u32, clamp_to_ref: bool) -> bool {
        let Some((val, frac)) = parse_ratio(&self.ratio_text) else {
            self.ratio_text = format_ratio(self.width_px, self.height_px, self.ratio_fraction);
            return false;
        };
        self.ratio_value = val;
        self.ratio_fraction = frac;
        self.apply_ratio_to_dims(ref_w, ref_h, clamp_to_ref);
        self.preset_id = "custom".to_string();
        self.refresh_texts(ref_w, ref_h);
        true
    }

    /// Commits `x_text` and `y_text` clamped inside `(ref_w, ref_h)`.
    pub fn commit_xy(&mut self, ref_w: u32, ref_h: u32) -> bool {
        let ok_x = self.x_text.trim().parse::<u32>().ok();
        let ok_y = self.y_text.trim().parse::<u32>().ok();
        if let Some(x) = ok_x {
            self.x = x;
        }
        if let Some(y) = ok_y {
            self.y = y;
        }
        self.clamp_xy(ref_w, ref_h);
        self.x_text = self.x.to_string();
        self.y_text = self.y.to_string();
        ok_x.is_some() || ok_y.is_some()
    }

    /// Swaps `width_px` and `height_px` and inverts `ratio`.
    pub fn swap_dimensions(&mut self, ref_w: u32, ref_h: u32, clamp_to_ref: bool) {
        std::mem::swap(&mut self.width_px, &mut self.height_px);
        self.ratio_value = 1.0 / self.ratio_value.max(1e-6);
        self.ratio_fraction = self.ratio_fraction.map(|(a, b)| (b, a));
        if clamp_to_ref {
            self.width_px = self.width_px.min(ref_w.max(1));
            self.height_px = self.height_px.min(ref_h.max(1));
            self.clamp_xy(ref_w, ref_h);
        }
        self.preset_id = "custom".to_string();
        self.refresh_texts(ref_w, ref_h);
    }

    /// Applies a Crop preset ID (`custom`, `original`, `1:1`, `16:9`, ...).
    pub fn apply_crop_preset(&mut self, preset_id: &str, ref_w: u32, ref_h: u32) {
        self.preset_id = preset_id.to_string();
        match preset_id {
            "custom" => {
                self.locks.set_locked(SizeLockField::Ratio, false);
            }
            "original" => {
                self.x = 0;
                self.y = 0;
                self.width_px = ref_w.max(1);
                self.height_px = ref_h.max(1);
                self.ratio_value = f64::from(self.width_px) / f64::from(self.height_px);
                self.ratio_fraction = None;
                self.locks.set_locked(SizeLockField::Ratio, true);
            }
            other => {
                if let Some((val, frac)) = parse_ratio(other) {
                    self.ratio_value = val;
                    self.ratio_fraction = frac;
                    self.locks.set_locked(SizeLockField::Ratio, true);
                    fit_largest_crop_for_ratio(self, ref_w, ref_h);
                }
            }
        }
        self.refresh_texts(ref_w, ref_h);
    }

    /// Applies a Resize preset ID (`original`, `75%`, `50%`, `1920x1080`, ...).
    pub fn apply_resize_preset(&mut self, preset_id: &str, ref_w: u32, ref_h: u32) {
        self.preset_id = preset_id.to_string();
        match preset_id {
            "custom" => {}
            "original" => {
                self.width_px = ref_w.max(1);
                self.height_px = ref_h.max(1);
                self.ratio_value = f64::from(self.width_px) / f64::from(self.height_px);
                self.ratio_fraction = None;
            }
            pct if pct.ends_with('%') => {
                if let Ok(p) = pct.trim_end_matches('%').parse::<f64>() {
                    let scale = (p / 100.0).clamp(0.01, 10.0);
                    self.width_px = ((f64::from(ref_w.max(1)) * scale).round() as u32).max(1);
                    self.height_px = ((f64::from(ref_h.max(1)) * scale).round() as u32).max(1);
                    self.ratio_value = f64::from(self.width_px) / f64::from(self.height_px);
                    self.ratio_fraction = None;
                }
            }
            dims => {
                if let Some((ws, hs)) = dims.split_once('x')
                    && let (Ok(w), Ok(h)) = (ws.parse::<u32>(), hs.parse::<u32>())
                {
                    self.width_px = w.clamp(1, 32768);
                    self.height_px = h.clamp(1, 32768);
                    self.ratio_value = f64::from(self.width_px) / f64::from(self.height_px);
                    let (rw, rh) = reduce_ratio(self.width_px, self.height_px);
                    self.ratio_fraction = if rw <= 32 && rh <= 32 { Some((rw, rh)) } else { None };
                }
            }
        }
        self.refresh_texts(ref_w, ref_h);
    }

    fn apply_ratio_to_dims(&mut self, ref_w: u32, ref_h: u32, clamp_to_ref: bool) {
        if self.locks.width && self.locks.height {
            return;
        }
        if self.locks.height && !self.locks.width {
            let mut next_w = (f64::from(self.height_px) * self.ratio_value).round() as u32;
            if clamp_to_ref {
                next_w = next_w.min(ref_w.max(1));
            }
            self.width_px = next_w.clamp(1, 32768);
        } else {
            let mut next_h = (f64::from(self.width_px) / self.ratio_value.max(1e-6)).round() as u32;
            if clamp_to_ref {
                next_h = next_h.min(ref_h.max(1));
            }
            self.height_px = next_h.clamp(1, 32768);
        }
        if clamp_to_ref {
            self.clamp_xy(ref_w, ref_h);
        }
    }

    fn clamp_xy(&mut self, ref_w: u32, ref_h: u32) {
        let max_x = ref_w.saturating_sub(self.width_px);
        let max_y = ref_h.saturating_sub(self.height_px);
        self.x = self.x.min(max_x);
        self.y = self.y.min(max_y);
    }
}

fn fit_largest_crop_for_ratio(state: &mut SizeFormState, ref_w: u32, ref_h: u32) {
    let rw = f64::from(ref_w.max(1));
    let rh = f64::from(ref_h.max(1));
    let target = state.ratio_value.max(1e-6);
    let (cw, ch) = if state.locks.width && !state.locks.height {
        let w = state.width_px.min(ref_w.max(1));
        let h = ((f64::from(w) / target).round() as u32).clamp(1, ref_h.max(1));
        (w, h)
    } else if state.locks.height && !state.locks.width {
        let h = state.height_px.min(ref_h.max(1));
        let w = ((f64::from(h) * target).round() as u32).clamp(1, ref_w.max(1));
        (w, h)
    } else if rw / rh > target {
        let h = ref_h.max(1);
        let w = ((rh * target).round() as u32).clamp(1, ref_w.max(1));
        (w, h)
    } else {
        let w = ref_w.max(1);
        let h = ((rw / target).round() as u32).clamp(1, ref_h.max(1));
        (w, h)
    };
    state.width_px = cw;
    state.height_px = ch;
    state.x = ref_w.saturating_sub(cw) / 2;
    state.y = ref_h.saturating_sub(ch) / 2;
}

fn format_dim(px: u32, unit: SizeUnit, reference: u32) -> String {
    match unit {
        SizeUnit::Px => px.to_string(),
        SizeUnit::Percent => {
            let pct = (f64::from(px) * 100.0) / f64::from(reference.max(1));
            if (pct - pct.round()).abs() < 0.05 { format!("{:.0}", pct.round()) } else { format!("{pct:.1}") }
        }
    }
}

fn parse_dim(raw: &str, unit: SizeUnit, reference: u32) -> Option<u32> {
    let val: f64 = raw.trim().parse().ok()?;
    if !val.is_finite() || val <= 0.0 {
        return None;
    }
    let px = match unit {
        SizeUnit::Px => val.round(),
        SizeUnit::Percent => (f64::from(reference.max(1)) * val / 100.0).round(),
    };
    if px < 1.0 { Some(1) } else { Some(px as u32) }
}

/// Interactive handle on the canvas crop rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropDragHandle {
    Move,
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// Hit-tests a canvas-local pointer `[x, y]` against a crop rectangle `[x, y, w, h]`.
pub fn hit_test_crop_handle(cursor: [f32; 2], rect: [f32; 4], hit_radius: f32) -> Option<CropDragHandle> {
    let [px, py] = cursor;
    let [rx, ry, rw, rh] = rect;
    let x1 = rx + rw;
    let y1 = ry + rh;
    let r = hit_radius.max(6.0);

    let near = |ax: f32, ay: f32| (px - ax).abs() <= r && (py - ay).abs() <= r;
    if near(rx, ry) {
        return Some(CropDragHandle::TopLeft);
    }
    if near(x1, ry) {
        return Some(CropDragHandle::TopRight);
    }
    if near(x1, y1) {
        return Some(CropDragHandle::BottomRight);
    }
    if near(rx, y1) {
        return Some(CropDragHandle::BottomLeft);
    }
    if (py - ry).abs() <= r && px >= rx - r && px <= x1 + r {
        return Some(CropDragHandle::Top);
    }
    if (py - y1).abs() <= r && px >= rx - r && px <= x1 + r {
        return Some(CropDragHandle::Bottom);
    }
    if (px - rx).abs() <= r && py >= ry - r && py <= y1 + r {
        return Some(CropDragHandle::Left);
    }
    if (px - x1).abs() <= r && py >= ry - r && py <= y1 + r {
        return Some(CropDragHandle::Right);
    }
    if px >= rx && px <= x1 && py >= ry && py <= y1 {
        return Some(CropDragHandle::Move);
    }
    None
}

/// Solves updated `[x, y, w, h]` crop pixels for a drag delta in image pixels, respecting [`SizeLocks`].
pub fn apply_crop_drag(
    initial: [u32; 4],
    handle: CropDragHandle,
    delta_px: [f32; 2],
    bounds: [u32; 2],
    locks: SizeLocks,
    ratio: f64,
) -> [u32; 4] {
    let bw = bounds[0].max(1) as f64;
    let bh = bounds[1].max(1) as f64;
    let [ix, iy, iw, ih] = initial;
    let dx = f64::from(delta_px[0]);
    let dy = f64::from(delta_px[1]);

    let fixed_box = (locks.width && locks.height) || (locks.width && locks.ratio) || (locks.height && locks.ratio);
    if handle == CropDragHandle::Move || fixed_box {
        let w = iw.clamp(1, bounds[0].max(1));
        let h = ih.clamp(1, bounds[1].max(1));
        let max_x = bounds[0].saturating_sub(w) as f64;
        let max_y = bounds[1].saturating_sub(h) as f64;
        let nx = (f64::from(ix) + dx).clamp(0.0, max_x).round() as u32;
        let ny = (f64::from(iy) + dy).clamp(0.0, max_y).round() as u32;
        return [nx, ny, w, h];
    }

    let mut left = f64::from(ix);
    let mut top = f64::from(iy);
    let mut right = f64::from(ix + iw);
    let mut bottom = f64::from(iy + ih);
    let min_side = 8.0f64.min(bw).min(bh).max(1.0);

    let moves_left = matches!(handle, CropDragHandle::Left | CropDragHandle::TopLeft | CropDragHandle::BottomLeft);
    let moves_right = matches!(handle, CropDragHandle::Right | CropDragHandle::TopRight | CropDragHandle::BottomRight);
    let moves_top = matches!(handle, CropDragHandle::Top | CropDragHandle::TopLeft | CropDragHandle::TopRight);
    let moves_bottom =
        matches!(handle, CropDragHandle::Bottom | CropDragHandle::BottomLeft | CropDragHandle::BottomRight);

    if moves_left && !locks.width {
        left = (left + dx).clamp(0.0, right - min_side);
    }
    if moves_right && !locks.width {
        right = (right + dx).clamp(left + min_side, bw);
    }
    if moves_top && !locks.height {
        top = (top + dy).clamp(0.0, bottom - min_side);
    }
    if moves_bottom && !locks.height {
        bottom = (bottom + dy).clamp(top + min_side, bh);
    }

    if locks.ratio && ratio.is_finite() && ratio > 1e-6 {
        let mut w = (right - left).max(min_side);
        let mut h = (bottom - top).max(min_side);
        let vertical_only = matches!(handle, CropDragHandle::Top | CropDragHandle::Bottom);
        if vertical_only {
            w = (h * ratio).clamp(min_side, bw);
            let cx = (left + right) * 0.5;
            left = (cx - w * 0.5).clamp(0.0, bw - w);
            right = left + w;
            h = (w / ratio).clamp(min_side, bh);
            if moves_top {
                top = (bottom - h).clamp(0.0, bottom - min_side);
            } else {
                bottom = (top + h).clamp(top + min_side, bh);
            }
        } else {
            h = (w / ratio).clamp(min_side, bh);
            if moves_top && !moves_bottom {
                if bottom - h < 0.0 {
                    h = bottom;
                    w = (h * ratio).clamp(min_side, bw);
                }
                top = bottom - h;
            } else {
                if top + h > bh {
                    h = bh - top;
                    w = (h * ratio).clamp(min_side, bw);
                }
                bottom = top + h;
            }
            if moves_left && !moves_right {
                left = (right - w).clamp(0.0, right - min_side);
            } else {
                right = (left + w).clamp(left + min_side, bw);
            }
        }
    }

    let x = left.round().clamp(0.0, bw - 1.0) as u32;
    let y = top.round().clamp(0.0, bh - 1.0) as u32;
    let w = (right - left).round().clamp(1.0, bw - f64::from(x)) as u32;
    let h = (bottom - top).round().clamp(1.0, bh - f64::from(y)) as u32;
    [x, y, w, h]
}

/// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` (with or without leading `#`) into RGBA8.
pub fn parse_hex_rgba(raw: &str) -> Option<[u8; 4]> {
    let hex = raw.trim().trim_start_matches('#');
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            Some([r * 17, g * 17, b * 17, 255])
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

/// Formats an RGBA8 color as uppercase `#RRGGBB`.
pub fn format_hex_rgb(rgba: [u8; 4]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fraction_colon_and_decimal_ratios() {
        let (v1, f1) = parse_ratio("16/9").unwrap_or((0.0, None));
        assert!((v1 - 16.0 / 9.0).abs() < 1e-6);
        assert_eq!(f1, Some((16, 9)));

        let (v2, f2) = parse_ratio("4 : 3").unwrap_or((0.0, None));
        assert!((v2 - 4.0 / 3.0).abs() < 1e-6);
        assert_eq!(f2, Some((4, 3)));

        let (v3, f3) = parse_ratio("1.5").unwrap_or((0.0, None));
        assert!((v3 - 1.5).abs() < 1e-6);
        assert_eq!(f3, None);

        assert!(parse_ratio("0").is_none());
        assert!(parse_ratio("-2/3").is_none());
        assert!(parse_ratio("abc").is_none());
    }

    #[test]
    fn max_two_locks_guard_unlocks_oldest() {
        let mut locks = SizeLocks::none();
        locks.toggle(SizeLockField::Width);
        locks.toggle(SizeLockField::Ratio);
        assert!(locks.width && locks.ratio && !locks.height);

        // Locking Height while Width + Ratio are locked must unlock oldest (Width)
        locks.toggle(SizeLockField::Height);
        assert!(!locks.width && locks.ratio && locks.height);
    }

    #[test]
    fn percent_unit_and_ratio_lock_solve_height() {
        let mut form = SizeFormState::new(1000, 500, true);
        form.toggle_width_unit(1000);
        assert_eq!(form.width_text, "100");
        form.width_text = "50".to_string();
        assert!(form.commit_width(1000, 500, false));
        assert_eq!(form.width_px, 500);
        assert_eq!(form.height_px, 250);
    }

    #[test]
    fn crop_preset_centers_largest_rect() {
        let mut form = SizeFormState::new(1920, 1080, false);
        form.apply_crop_preset("1:1", 1920, 1080);
        assert_eq!((form.width_px, form.height_px), (1080, 1080));
        assert_eq!((form.x, form.y), (420, 0));
        assert!(form.locks.ratio);
        assert_eq!(form.ratio_text, "1/1");
    }

    #[test]
    fn crop_drag_respects_handles_and_ratio_lock() {
        let rect = [100.0, 100.0, 200.0, 100.0];
        assert_eq!(hit_test_crop_handle([300.0, 200.0], rect, 10.0), Some(CropDragHandle::BottomRight));
        assert_eq!(hit_test_crop_handle([200.0, 150.0], rect, 10.0), Some(CropDragHandle::Move));
        assert_eq!(hit_test_crop_handle([10.0, 10.0], rect, 10.0), None);

        // Ratio-locked 2:1 corner resize
        let next = apply_crop_drag(
            [100, 100, 200, 100],
            CropDragHandle::BottomRight,
            [100.0, 20.0],
            [800, 600],
            SizeLocks::with_ratio_locked(),
            2.0,
        );
        assert_eq!(next, [100, 100, 300, 150]);

        // Move clamped inside image bounds
        let moved = apply_crop_drag(
            [100, 100, 200, 100],
            CropDragHandle::Move,
            [900.0, 900.0],
            [800, 600],
            SizeLocks::none(),
            2.0,
        );
        assert_eq!(moved, [600, 500, 200, 100]);
    }

    #[test]
    fn parses_and_formats_hex_colors() {
        assert_eq!(parse_hex_rgba("#fff"), Some([255, 255, 255, 255]));
        assert_eq!(parse_hex_rgba("1e88e5"), Some([30, 136, 229, 255]));
        assert_eq!(format_hex_rgb([30, 136, 229, 255]), "#1E88E5");
        assert_eq!(parse_hex_rgba("zzzzzz"), None);
    }
}
