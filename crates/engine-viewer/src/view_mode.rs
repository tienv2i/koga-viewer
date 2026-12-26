//! Reading View Modes (`Single`, `DualSpread` Manga, `ManhwaScroll` Infinite Scroll) and
//! smart spread pairing (`L2`, zero GUI).
//!
//! Editing (`Extra Tools`) is strictly disabled while in `DualSpread` or `ManhwaScroll`.

use photon_image_viewer_engine_core::registry::{CommandSpec, Table, parse_params};
use photon_image_viewer_engine_core::{EngineError, Result, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::extra_tools::{reset_extra_tool_states, sync_extra_tool_activation};
use crate::state::ViewerState;

/// Active reading layout mode in the image viewer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    #[default]
    Single,
    DualSpread,
    ManhwaScroll,
}

impl ViewMode {
    pub const ALL: &'static [Self] = &[Self::Single, Self::DualSpread, Self::ManhwaScroll];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::DualSpread => "dual",
            Self::ManhwaScroll => "manhwa",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Single => "viewer.view_mode.single",
            Self::DualSpread => "viewer.view_mode.dual",
            Self::ManhwaScroll => "viewer.view_mode.manhwa",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "single" => Some(Self::Single),
            "dual" | "dual_spread" | "manga" => Some(Self::DualSpread),
            "manhwa" | "manhwa_scroll" | "webtoon" => Some(Self::ManhwaScroll),
            _ => None,
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Single => Self::DualSpread,
            Self::DualSpread => Self::ManhwaScroll,
            Self::ManhwaScroll => Self::Single,
        }
    }
}

/// Column width fit mode for Manhwa / Infinite Scroll reading mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManhwaFitMode {
    #[default]
    Auto,
    Width,
    Height,
    Original,
}

impl ManhwaFitMode {
    pub const ALL: &'static [Self] = &[Self::Auto, Self::Width, Self::Height, Self::Original];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Width => "width",
            Self::Height => "height",
            Self::Original => "original",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Auto => "viewer.view_mode.fit.auto",
            Self::Width => "viewer.view_mode.fit.width",
            Self::Height => "viewer.view_mode.fit.height",
            Self::Original => "viewer.view_mode.fit.original",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "width" => Some(Self::Width),
            "height" => Some(Self::Height),
            "original" => Some(Self::Original),
            _ => None,
        }
    }
}

/// One visual spread slot in Dual / Manga mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSpread {
    Solo(usize),
    Pair(usize, usize),
}

impl PageSpread {
    pub const fn first_index(self) -> usize {
        match self {
            Self::Solo(a) | Self::Pair(a, _) => a,
        }
    }

    pub const fn contains(self, idx: usize) -> bool {
        match self {
            Self::Solo(a) => a == idx,
            Self::Pair(a, b) => a == idx || b == idx,
        }
    }

    /// Returns visual `(left_page_index, optional_right_page_index)` honoring reading order (`rtl`).
    pub const fn visual_slots(self, rtl: bool) -> (usize, Option<usize>) {
        match self {
            Self::Solo(a) => (a, None),
            Self::Pair(a, b) => {
                if rtl {
                    (b, Some(a))
                } else {
                    (a, Some(b))
                }
            }
        }
    }
}

/// Computes smart Dual / Manga spreads from optional probed `(width, height)` per playlist entry:
/// - Page `0` stands alone as a cover when `cover_separate && len > 1`.
/// - Any landscape page (`w > h`) stands alone so panoramic spreads never shift subsequent pairs.
pub fn compute_spreads(dims: &[Option<(u32, u32)>], cover_separate: bool) -> Vec<PageSpread> {
    let count = dims.len();
    if count == 0 {
        return Vec::new();
    }
    let is_landscape = |idx: usize| dims.get(idx).and_then(|d| *d).is_some_and(|(w, h)| w > h && h > 0);
    let mut out = Vec::with_capacity(count);
    let mut i = 0usize;
    if cover_separate && count > 1 {
        out.push(PageSpread::Solo(0));
        i = 1;
    }
    while i < count {
        if is_landscape(i) || i + 1 >= count || is_landscape(i + 1) {
            out.push(PageSpread::Solo(i));
            i += 1;
        } else {
            out.push(PageSpread::Pair(i, i + 1));
            i += 2;
        }
    }
    out
}

/// Returns the first playlist index of the neighbouring spread (`delta = +1` forward, `-1` backward).
pub fn step_spread_index(spreads: &[PageSpread], current_index: usize, delta: isize) -> Option<usize> {
    if spreads.is_empty() {
        return None;
    }
    let cur_sp = spreads.iter().position(|s| s.contains(current_index)).unwrap_or(0);
    let len = spreads.len() as isize;
    let next_sp = ((cur_sp as isize + delta).rem_euclid(len)) as usize;
    Some(spreads[next_sp].first_index())
}

pub fn view_mode_table() -> Table {
    ("engine-viewer-view-mode", || {
        vec![
            CommandSpec {
                id: "viewer.viewMode.set",
                label: "Set View Mode",
                summary: "Switch between Single, Dual (Manga), and Manhwa (Infinite Scroll) modes",
                params_schema: json!({
                    "type": "object",
                    "required": ["mode"],
                    "properties": {
                        "mode": { "type": "string", "enum": ["single", "dual", "manhwa"] }
                    }
                }),
                enabled: |_| Ok(()),
                run: cmd_set_view_mode,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "viewer.viewMode.cycle",
                label: "Cycle View Mode",
                summary: "Cycle Single -> Dual (Manga) -> Manhwa (Infinite Scroll)",
                params_schema: json!({ "type": "object" }),
                enabled: |_| Ok(()),
                run: cmd_cycle_view_mode,
                journal: true,
                undoable: false,
            },
            CommandSpec {
                id: "viewer.viewMode.options",
                label: "Set View Mode Options",
                summary: "Configure Manga RTL, separate cover, page gap, or Manhwa fit mode",
                params_schema: json!({
                    "type": "object",
                    "properties": {
                        "rtl": { "type": "boolean" },
                        "cover_separate": { "type": "boolean" },
                        "page_gap": { "type": "integer", "minimum": 0, "maximum": 64 },
                        "manhwa_fit": { "type": "string", "enum": ["auto", "width", "height", "original"] }
                    }
                }),
                enabled: |_| Ok(()),
                run: cmd_set_view_mode_options,
                journal: true,
                undoable: false,
            },
        ]
    })
}

fn apply_view_mode(s: &mut Session, mode: ViewMode) -> Result<Value> {
    let leaving_single = {
        let v = s.slot_mut::<ViewerState>()?;
        let changed = v.view_mode != mode;
        v.view_mode = mode;
        if mode != ViewMode::Single {
            v.extra_tools_open = false;
        }
        changed && mode != ViewMode::Single
    };
    if leaving_single {
        reset_extra_tool_states(s);
        sync_extra_tool_activation(s);
    }
    Ok(json!({ "view_mode": mode.as_str() }))
}

fn cmd_set_view_mode(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        mode: String,
    }
    let p: P = parse_params("viewer.viewMode.set", params)?;
    let mode = ViewMode::from_id(&p.mode).ok_or_else(|| EngineError::InvalidParams {
        command: "viewer.viewMode.set".to_string(),
        message: format!("unknown view mode `{}`", p.mode),
    })?;
    apply_view_mode(s, mode)
}

fn cmd_cycle_view_mode(s: &mut Session, _: &Value) -> Result<Value> {
    let next = s.slot::<ViewerState>()?.view_mode.next();
    apply_view_mode(s, next)
}

fn cmd_set_view_mode_options(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize, Default)]
    struct P {
        rtl: Option<bool>,
        cover_separate: Option<bool>,
        page_gap: Option<u16>,
        manhwa_fit: Option<String>,
    }
    let p: P = parse_params("viewer.viewMode.options", params)?;
    let v = s.slot_mut::<ViewerState>()?;
    if let Some(rtl) = p.rtl {
        v.manga_rtl = rtl;
    }
    if let Some(cover) = p.cover_separate {
        v.manga_cover_separate = cover;
    }
    if let Some(gap) = p.page_gap {
        v.manga_page_gap = gap.min(64);
    }
    if let Some(raw_fit) = p.manhwa_fit {
        let fit = ManhwaFitMode::from_id(&raw_fit).ok_or_else(|| EngineError::InvalidParams {
            command: "viewer.viewMode.options".to_string(),
            message: format!("unknown manhwa fit `{raw_fit}`"),
        })?;
        v.manhwa_fit_mode = fit;
    }
    Ok(json!({
        "rtl": v.manga_rtl,
        "cover_separate": v.manga_cover_separate,
        "page_gap": v.manga_page_gap,
        "manhwa_fit": v.manhwa_fit_mode.as_str(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreads_keep_cover_and_landscape_pages_solo() {
        let dims = vec![
            Some((800, 1200)),  // 0: cover
            Some((800, 1200)),  // 1: portrait
            Some((800, 1200)),  // 2: portrait
            Some((1600, 1200)), // 3: landscape double-page
            Some((800, 1200)),  // 4: portrait
            Some((1600, 1000)), // 5: landscape -> forces 4 solo too
            Some((800, 1200)),  // 6: portrait
            Some((800, 1200)),  // 7: portrait
        ];
        let spreads = compute_spreads(&dims, true);
        assert_eq!(
            spreads,
            vec![
                PageSpread::Solo(0),
                PageSpread::Pair(1, 2),
                PageSpread::Solo(3),
                PageSpread::Solo(4),
                PageSpread::Solo(5),
                PageSpread::Pair(6, 7),
            ]
        );
        assert_eq!(spreads[1].visual_slots(false), (1, Some(2)));
        assert_eq!(spreads[1].visual_slots(true), (2, Some(1)));
        assert_eq!(step_spread_index(&spreads, 1, 1), Some(3));
        assert_eq!(step_spread_index(&spreads, 3, -1), Some(1));
    }
}
