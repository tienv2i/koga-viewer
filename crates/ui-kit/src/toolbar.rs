//! Domain-agnostic toolbar and floating capsule pill-bar metrics, specs & layout geometry (`L4`, zero GUI).
//!
//! Shared identically by `ui-iced`, `ui-egui`, `photon-image-viewer-editor`, and external applications.

use photon_image_viewer_engine_ui::DesignTokens;

/// Shared horizontal top/bottom toolbar layout metrics derived from [`DesignTokens`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarMetrics {
    pub padding: [f32; 2],
    pub item_spacing: f32,
    pub divider_width: f32,
    pub divider_height: f32,
    pub border_width: f32,
}

impl ToolbarMetrics {
    pub const fn from_tokens(tokens: &DesignTokens) -> Self {
        Self {
            padding: [tokens.toolbar_padding[0] as f32, tokens.toolbar_padding[1] as f32],
            item_spacing: tokens.button_spacing,
            divider_width: 1.0,
            divider_height: 18.0,
            border_width: tokens.border_width,
        }
    }
}

/// Action entry placed in a generic toolbar or pill wing: `(control_id, active, is_danger)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PillActionItem<'a> {
    pub control_id: &'a str,
    pub active: bool,
    pub is_danger: bool,
}

impl<'a> PillActionItem<'a> {
    pub const fn new(control_id: &'a str, active: bool) -> Self {
        Self { control_id, active, is_danger: false }
    }

    pub const fn danger(control_id: &'a str) -> Self {
        Self { control_id, active: false, is_danger: true }
    }
}

/// Domain-agnostic slot specification for a bottom control bar
/// `[left_edge ... | left_items | Prev • Orb • Next | right_items | ... right_edge]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PillBarSpec<'a> {
    pub left_edge: &'a [PillActionItem<'a>],
    pub left_items: &'a [PillActionItem<'a>],
    pub prev_id: &'a str,
    pub orb_id: &'a str,
    pub orb_active: bool,
    pub next_id: &'a str,
    pub right_items: &'a [PillActionItem<'a>],
    pub right_edge: &'a [PillActionItem<'a>],
    pub divider_before_last_right: bool,
}

/// Shared geometry tokens for a unified centered bottom pill control bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PillBarMetrics {
    pub strip_height: f32,
    pub pad_y: f32,
    pub capsule_height: f32,
    pub capsule_radius: f32,
    pub capsule_pad_x: f32,
    pub icon_btn_size: f32,
    pub icon_draw_px: f32,
    pub nav_wing_width: f32,
    pub nav_wing_height: f32,
    pub nav_wing_radius: f32,
    pub wing_gap: f32,
    pub div_gap: f32,
    pub orb_size: f32,
    pub orb_overlap: f32,
    pub orb_icon_px: f32,
    pub divider_height: f32,
    pub item_spacing: f32,
}

/// Backwards-compatible alias kept for existing viewer imports.
pub type ViewerPillMetrics = PillBarMetrics;

impl Default for PillBarMetrics {
    fn default() -> Self {
        Self {
            strip_height: 54.0,
            pad_y: 7.0,
            capsule_height: 40.0,
            capsule_radius: 20.0,
            capsule_pad_x: 8.0,
            icon_btn_size: 30.0,
            icon_draw_px: 15.5,
            nav_wing_width: 32.0,
            nav_wing_height: 30.0,
            nav_wing_radius: 15.0,
            wing_gap: 10.0,
            div_gap: 10.0,
            orb_size: 38.0,
            orb_overlap: 0.0,
            orb_icon_px: 16.5,
            divider_height: 16.0,
            item_spacing: 4.0,
        }
    }
}

/// Resolved horizontal layout offsets inside a floating pill bar so `ui-iced` and `ui-egui` stay pixel-locked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PillBarLayout {
    pub capsule_width: f32,
    pub center_gap: f32,
    pub orb_center_x: f32,
    pub orb_left: f32,
    pub left_width: f32,
    pub right_width: f32,
}

impl PillBarLayout {
    /// Computes exact capsule width and orb alignment from the counts of left/right wing items.
    pub fn compute(m: PillBarMetrics, left_count: usize, right_count: usize, has_divider: bool) -> Self {
        let left_width = items_span(left_count, m.icon_btn_size, m.item_spacing);
        let right_base = items_span(right_count, m.icon_btn_size, m.item_spacing);
        let divider_extra = if has_divider && right_count >= 2 {
            // Replaces one standard item_spacing before the last item with `div_gap + 1px + div_gap`.
            (m.div_gap * 2.0 + 1.0) - m.item_spacing
        } else {
            0.0
        };
        let right_width = (right_base + divider_extra).max(0.0);
        let center_gap = (m.orb_size - m.orb_overlap * 2.0).max(0.0);
        let left_gap = if left_count > 0 { m.wing_gap } else { 0.0 };
        let right_gap = if right_count > 0 { m.wing_gap } else { 0.0 };
        let capsule_width = m.capsule_pad_x * 2.0
            + left_width
            + left_gap
            + m.nav_wing_width * 2.0
            + center_gap
            + right_gap
            + right_width;
        let orb_center_x = m.capsule_pad_x + left_width + left_gap + m.nav_wing_width + center_gap * 0.5;
        let orb_left = (orb_center_x - m.orb_size * 0.5).max(0.0);
        Self { capsule_width, center_gap, orb_center_x, orb_left, left_width, right_width }
    }
}

fn items_span(count: usize, btn_size: f32, spacing: f32) -> f32 {
    if count == 0 { 0.0 } else { btn_size * (count as f32) + spacing * (count.saturating_sub(1) as f32) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_layout_aligns_orb_center_between_asymmetric_wings() {
        let m = PillBarMetrics::default();
        let layout = PillBarLayout::compute(m, 4, 3, true);
        let expected_prev_right = m.capsule_pad_x + layout.left_width + m.wing_gap + m.nav_wing_width;
        let expected_next_left = expected_prev_right + layout.center_gap;
        assert!((layout.orb_center_x - (expected_prev_right + expected_next_left) * 0.5).abs() < 0.001);
        assert!((layout.orb_left - (expected_prev_right - m.orb_overlap)).abs() < 0.001);
    }
}
