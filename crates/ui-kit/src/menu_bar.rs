//! Shared hierarchical menu-bar model & layout metrics (`L4`, zero GUI).
//!
//! Pure data model and layout metrics for menus (`L4`, zero GUI).
//! future multi-pane views) drive their top menu bar and dropdown submenus strictly from
//! engine state, command specs, and localized labels.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Metrics defining seamless IDE top menubar & dropdown popovers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuBarMetrics {
    pub strip_height: f32,
    pub item_pad_x: f32,
    pub item_pad_y: f32,
    pub dropdown_width: f32,
    pub row_height: f32,
    pub font_size: f32,
}

impl Default for MenuBarMetrics {
    fn default() -> Self {
        Self {
            strip_height: 32.0,
            item_pad_x: 8.0,
            item_pad_y: 5.0,
            dropdown_width: 248.0,
            row_height: 26.0,
            font_size: 12.0,
        }
    }
}

/// Action/checkbox/submenu node inside a top-level menu dropdown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MenuNode {
    Action {
        id: String,
        label: String,
        #[serde(default)]
        shortcut: String,
        command_id: String,
        #[serde(default)]
        params: Value,
        enabled: bool,
        #[serde(default)]
        checked: Option<bool>,
    },
    Submenu {
        id: String,
        label: String,
        enabled: bool,
        children: Vec<MenuNode>,
    },
    Separator,
}

/// One top-level menu header (`File`, `Edit`, `Image`, ...) and its child items.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopMenuSpec {
    pub id: String,
    pub label: String,
    pub items: Vec<MenuNode>,
}

/// Complete hierarchical menu-bar specification rendered uniformly by `ui-iced-kit`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MenuBarModel {
    pub menus: Vec<TopMenuSpec>,
}

impl MenuBarModel {
    pub fn find_menu(&self, id: &str) -> Option<&TopMenuSpec> {
        self.menus.iter().find(|m| m.id == id)
    }

    pub fn action(
        id: impl Into<String>,
        label: impl Into<String>,
        shortcut: impl Into<String>,
        command_id: impl Into<String>,
        params: Value,
        enabled: bool,
    ) -> MenuNode {
        MenuNode::Action {
            id: id.into(),
            label: label.into(),
            shortcut: shortcut.into(),
            command_id: command_id.into(),
            params,
            enabled,
            checked: None,
        }
    }

    pub fn check(
        id: impl Into<String>,
        label: impl Into<String>,
        shortcut: impl Into<String>,
        command_id: impl Into<String>,
        params: Value,
        enabled: bool,
        checked: bool,
    ) -> MenuNode {
        MenuNode::Action {
            id: id.into(),
            label: label.into(),
            shortcut: shortcut.into(),
            command_id: command_id.into(),
            params,
            enabled,
            checked: Some(checked),
        }
    }
}

/// Default minimum dynamic width for dropdown menus, submenus, and flyouts.
pub const MENU_WIDTH_MIN_PX: f32 = 180.0;
/// Default maximum dynamic width for dropdown menus, submenus, and flyouts.
pub const MENU_WIDTH_MAX_PX: f32 = 420.0;
/// Horizontal viewport safety margin subtracted when clamping menu widths on compact windows.
pub const MENU_VIEWPORT_MARGIN_PX: f32 = 16.0;

/// Pure glyph-advance estimator for proportional sans-serif UI text (handles ASCII, uppercase,
/// Vietnamese diacritics, and CJK/wide glyphs with zero GUI dependency).
#[must_use]
pub fn estimate_menu_text_width(text: &str, font_size: f32) -> f32 {
    if text.is_empty() || font_size <= 0.0 {
        return 0.0;
    }
    let mut units = 0.0_f32;
    for ch in text.chars() {
        let factor = match ch {
            ' ' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | '`' => 0.30,
            'i' | 'l' | 'I' | 'j' | 't' | 'f' | 'r' | '(' | ')' | '[' | ']' | '/' | '\\' | '-' => 0.38,
            'm' | 'w' | 'M' | 'W' | '@' | '%' | '…' => 0.84,
            '+' | '=' | '×' => 0.62,
            c if c.is_ascii_uppercase() => 0.68,
            c if c.is_ascii_digit() => 0.58,
            c if c.is_ascii() => 0.54,
            // Vietnamese accented Latin characters share Latin widths (slightly wider with uppercase/diacritics).
            c if ('\u{00C0}'..='\u{024F}').contains(&c) || ('\u{1E00}'..='\u{1EFF}').contains(&c) => {
                if c.is_uppercase() { 0.70 } else { 0.56 }
            }
            // Fallback for CJK / wide symbols.
            _ => 0.96,
        };
        units += factor;
    }
    (units * font_size).ceil()
}

/// Computes a content-fitted width for a list of `(label, shortcut, has_trailing_indicator)` menu rows,
/// clamped to `[min_w, max_w]` and further constrained by `window_w - MENU_VIEWPORT_MARGIN_PX`.
#[must_use]
pub fn compute_menu_rows_width(
    rows: &[(&str, &str, bool)],
    font_size: f32,
    min_w: f32,
    max_w: f32,
    window_w: f32,
) -> f32 {
    let shortcut_font = (font_size - 1.5).max(9.0);
    let mut widest = min_w;
    for &(label, shortcut, has_trailing) in rows {
        let label_w = estimate_menu_text_width(label, font_size);
        let trailing_w = if !shortcut.is_empty() {
            20.0 + estimate_menu_text_width(shortcut, shortcut_font)
        } else if has_trailing {
            16.0 + 14.0
        } else {
            0.0
        };
        // 18 px leading check/icon gutter + 28 px horizontal card/row padding + 6 px safety buffer.
        let row_w = 18.0 + label_w + trailing_w + 34.0;
        if row_w > widest {
            widest = row_w;
        }
    }
    let viewport_cap = (window_w - MENU_VIEWPORT_MARGIN_PX).max(120.0);
    widest.clamp(min_w, max_w).min(viewport_cap).ceil()
}

/// Computes a content-fitted width for a hierarchical [`MenuNode`] list (top dropdown or submenu).
#[must_use]
pub fn compute_menu_nodes_width(nodes: &[MenuNode], font_size: f32, min_w: f32, max_w: f32, window_w: f32) -> f32 {
    let rows: Vec<(&str, &str, bool)> = nodes
        .iter()
        .filter_map(|node| match node {
            MenuNode::Action { label, shortcut, .. } => Some((label.as_str(), shortcut.as_str(), false)),
            MenuNode::Submenu { label, .. } => Some((label.as_str(), "", true)),
            MenuNode::Separator => None,
        })
        .collect();
    compute_menu_rows_width(&rows, font_size, min_w, max_w, window_w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dynamic_menu_width_expands_for_vietnamese_and_long_shortcuts() {
        let short_en = vec![MenuBarModel::action("a", "Open", "Ctrl+O", "cmd.open", json!({}), true)];
        let long_vi = vec![MenuBarModel::action(
            "b",
            "Tạo tài liệu mới từ bộ nhớ tạm",
            "Ctrl+Shift+Alt+S",
            "cmd.new",
            json!({}),
            true,
        )];
        let w_en = compute_menu_nodes_width(&short_en, 12.0, MENU_WIDTH_MIN_PX, MENU_WIDTH_MAX_PX, 1280.0);
        let w_vi = compute_menu_nodes_width(&long_vi, 12.0, MENU_WIDTH_MIN_PX, MENU_WIDTH_MAX_PX, 1280.0);
        assert!(w_en >= MENU_WIDTH_MIN_PX);
        assert!(w_vi > w_en + 80.0, "expected Vietnamese + long shortcut ({w_vi}) >> short En ({w_en})");
        assert!(w_vi <= MENU_WIDTH_MAX_PX);
    }

    #[test]
    fn dynamic_menu_width_clamps_cleanly_on_compact_window() {
        let huge = vec![MenuBarModel::action(
            "x",
            "A very long localized menu entry title that would exceed a narrow viewport",
            "Ctrl+Shift+Alt+Delete",
            "cmd.x",
            json!({}),
            true,
        )];
        let w_640 = compute_menu_nodes_width(&huge, 12.0, MENU_WIDTH_MIN_PX, MENU_WIDTH_MAX_PX, 640.0);
        assert!(w_640 <= MENU_WIDTH_MAX_PX);
        let w_260 = compute_menu_nodes_width(&huge, 12.0, MENU_WIDTH_MIN_PX, MENU_WIDTH_MAX_PX, 260.0);
        assert_eq!(w_260, 244.0);
    }
}
