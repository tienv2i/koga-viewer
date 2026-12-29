//! Shared modal dialog metrics & view-model builder (`L4`, zero GUI).

use photon_image_viewer_engine_ui::{
    ButtonVariant, DesignTokens, DialogButtonSlot, DialogFieldKind, DialogState, DialogTabPlacement, UiState,
};

/// Minimum dialog width required to render a left vertical tab rail before collapsing to a compact picker.
pub const VERTICAL_TAB_COMPACT_BREAKPOINT: f32 = 516.0;
/// Fixed width of the left vertical tab rail inside multi-section dialogs (e.g., Settings).
pub const VERTICAL_TAB_RAIL_WIDTH: f32 = 164.0;
use serde_json::Value;

/// Standardized layout dimensions for centered modal dialogs across `ui-iced` and `ui-egui`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogMetrics {
    pub card_width: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub max_width: f32,
    pub max_height: f32,
    pub resize_grip_size: f32,
    pub inline_label_width: f32,
    pub header_padding: [f32; 2],
    pub body_padding: f32,
    pub footer_padding: [f32; 2],
    pub section_spacing: f32,
    pub field_spacing: f32,
    pub footer_spacing: f32,
    pub border_width: f32,
    pub radius: f32,
    pub title_font_size: f32,
    pub label_font_size: f32,
    pub input_padding: [f32; 2],
}

impl DialogMetrics {
    pub const fn from_tokens(tokens: &DesignTokens) -> Self {
        Self {
            card_width: 528.0,
            min_width: 380.0,
            min_height: 220.0,
            max_width: tokens.dialog_max_width,
            max_height: 680.0,
            resize_grip_size: 14.0,
            inline_label_width: 204.0,
            header_padding: [14.0, 9.0],
            body_padding: 14.0,
            footer_padding: [14.0, 10.0],
            section_spacing: 10.0,
            field_spacing: 4.0,
            footer_spacing: 8.0,
            border_width: 1.0,
            radius: tokens.radius_md,
            title_font_size: tokens.font_size_lg,
            label_font_size: tokens.font_size_sm,
            input_padding: [8.0, 6.0],
        }
    }

    /// Returns the maximum `(width, height)` a modal card may occupy inside `avail` viewport bounds.
    pub fn max_viewport_size(self, avail: [f32; 2]) -> [f32; 2] {
        let max_w = (avail[0] - 24.0).clamp(160.0, self.max_width);
        let max_h = (avail[1] - 24.0).clamp(120.0, self.max_height);
        [max_w, max_h]
    }

    /// Clamps a resizable modal dialog `(width, height)` cleanly inside available viewport bounds,
    /// gracefully shrinking below `min_width`/`min_height` when the host window itself is smaller.
    pub fn clamp_size(self, avail: [f32; 2], desired: [f32; 2]) -> [f32; 2] {
        let [cap_w, cap_h] = self.max_viewport_size(avail);
        let min_w = self.min_width.min(cap_w);
        let min_h = self.min_height.min(cap_h);
        [desired[0].clamp(min_w, cap_w), desired[1].clamp(min_h, cap_h)]
    }

    /// Computes the initial top-left `(x, y)` for a newly opened modal dialog:
    /// horizontally centered, vertically biased slightly upward (optical center ~35% of free space)
    /// so dialogs sit comfortably in the upper-middle zone and remain top-left anchored on tab switches.
    pub fn initial_top_left(self, avail: [f32; 2], card_size: [f32; 2]) -> [f32; 2] {
        let x = (avail[0] - card_size[0]) * 0.5;
        let optical_y = ((avail[1] - card_size[1]) * 0.35).min(avail[1] * 0.22);
        self.clamp_top_left(avail, card_size, [x, optical_y])
    }

    /// Clamps a top-left anchored dialog position `(x, y)` inside available viewport bounds.
    pub fn clamp_top_left(self, avail: [f32; 2], card_size: [f32; 2], pos: [f32; 2]) -> [f32; 2] {
        let margin = 12.0;
        let max_x = (avail[0] - card_size[0] - margin).max(margin);
        let max_y = (avail[1] - card_size[1] - margin).max(margin);
        [pos[0].clamp(margin, max_x), pos[1].clamp(margin, max_y)]
    }

    /// Effective initial card width honoring an optional `preferred_width` while staying clamped to viewport.
    pub fn effective_card_width(self, avail: [f32; 2], preferred_width: Option<f32>) -> f32 {
        let [cap_w, _] = self.max_viewport_size(avail);
        preferred_width.unwrap_or(self.card_width).max(self.min_width).min(cap_w)
    }

    /// Maximum scrollable body height inside a modal card of height `card_max_h`,
    /// preserving the header strip, optional tab strip, and footer action buttons intact.
    pub fn body_max_height(self, card_max_h: f32, has_tabs: bool) -> f32 {
        let chrome_h = if has_tabs { 142.0 } else { 102.0 };
        (card_max_h - chrome_h).max(48.0)
    }

    /// Clamps a dragged dialog center offset `(dx, dy)` inside available viewport bounds.
    pub fn clamp_offset(self, avail: [f32; 2], card_size: [f32; 2], offset: [f32; 2]) -> [f32; 2] {
        let max_dx = ((avail[0] - card_size[0] - 32.0) * 0.5).max(0.0);
        let max_dy = ((avail[1] - card_size[1] - 32.0) * 0.5).max(0.0);
        [offset[0].clamp(-max_dx, max_dx), offset[1].clamp(-max_dy, max_dy)]
    }
}

/// Resolved dialog field ready for pure UI rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogFieldModel {
    pub key: String,
    pub label: String,
    pub kind: DialogFieldKind,
    pub disabled: bool,
    pub text_value: String,
    pub bool_value: bool,
    pub number_value: f64,
}

impl DialogFieldModel {
    /// Returns `true` when the control should sit on the same horizontal row as its label:
    /// toggles, dropdowns (`LocalizedSelect` or `Select` with `> 5` options), and compact
    /// segmented groups (`<= 2` options or `3` concise `<= 14`-char options).
    pub fn is_inline_row(&self) -> bool {
        match &self.kind {
            DialogFieldKind::Toggle | DialogFieldKind::LocalizedSelect { .. } => true,
            DialogFieldKind::Select { options } => {
                options.len() > 5
                    || options.len() <= 2
                    || (options.len() == 3 && options.iter().all(|o| o.chars().count() <= 14))
            }
            _ => false,
        }
    }
}

/// Resolved footer action button in a modal dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogButtonModel {
    pub id: String,
    pub label: String,
    pub variant: ButtonVariant,
    pub slot: DialogButtonSlot,
}

/// Resolved tab entry in a tabbed modal dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogTabModel {
    pub id: String,
    pub label: String,
    pub active: bool,
}

/// Complete domain-agnostic modal dialog model consumed identically by `ui-iced` and `ui-egui`.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogViewModel {
    pub id: u64,
    pub title: String,
    pub tabs: Vec<DialogTabModel>,
    pub tab_placement: DialogTabPlacement,
    pub preferred_width: Option<f32>,
    pub active_tab: Option<String>,
    pub fields: Vec<DialogFieldModel>,
    pub error: Option<String>,
    pub progress: Option<(u8, String)>,
    pub show_live_preview: bool,
    pub live_preview: bool,
    pub live_preview_label: String,
    pub left_buttons: Vec<DialogButtonModel>,
    pub right_buttons: Vec<DialogButtonModel>,
}

impl DialogViewModel {
    /// Builds a localized, ready-to-render dialog model from engine `UiState`.
    pub fn from_active(ui: &UiState) -> Option<Self> {
        let dialog = ui.dialogs.last()?;
        Some(Self::from_dialog(ui, dialog))
    }

    /// Builds a localized, ready-to-render dialog model from a specific [`DialogState`].
    pub fn from_dialog(ui: &UiState, dialog: &DialogState) -> Self {
        let title = dialog.resolved_title(&ui.i18n, ui.locale);
        let active_tab = dialog
            .active_tab
            .as_ref()
            .filter(|id| dialog.tabs.iter().any(|t| &t.id == *id))
            .cloned()
            .or_else(|| dialog.tabs.first().map(|t| t.id.clone()));
        let tabs: Vec<DialogTabModel> = dialog
            .tabs
            .iter()
            .map(|t| DialogTabModel {
                id: t.id.clone(),
                label: t.resolved_label(&ui.i18n, ui.locale),
                active: active_tab.as_deref() == Some(t.id.as_str()),
            })
            .collect();
        let active_tab_fields: Option<&[String]> =
            active_tab.as_deref().and_then(|id| dialog.tabs.iter().find(|t| t.id == id)).map(|t| t.fields.as_slice());
        let specs = dialog.resolved_fields(&ui.i18n, ui.locale);
        let fields = specs
            .into_iter()
            .filter(|spec| active_tab_fields.is_none_or(|allowed| allowed.iter().any(|k| k == &spec.key)))
            .map(|spec| {
                let raw = dialog.fields.get(&spec.key);
                let text_value = match raw {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Null) | None => String::new(),
                    Some(other) => other.to_string(),
                };
                let bool_value = raw.and_then(Value::as_bool).unwrap_or(false);
                let default_num = match spec.kind {
                    DialogFieldKind::Number { min, .. } => min,
                    _ => 0.0,
                };
                let number_value = raw
                    .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok())))
                    .unwrap_or(default_num);
                DialogFieldModel {
                    key: spec.key,
                    label: spec.label,
                    kind: spec.kind,
                    disabled: spec.disabled,
                    text_value,
                    bool_value,
                    number_value,
                }
            })
            .collect();

        let error = dialog.error.as_ref().map(|e| format!("{}: {e}", ui.tr("ui.error.prefix")));
        let progress = dialog.progress.as_ref().map(|p| (p.percent.min(100), ui.tr(&p.label_key)));
        let mut left_buttons = Vec::new();
        let mut right_buttons = Vec::new();
        for b in &dialog.buttons {
            let model = DialogButtonModel {
                id: b.id.clone(),
                label: b.resolved_label(&ui.i18n, ui.locale),
                variant: b.variant,
                slot: b.slot,
            };
            match b.slot {
                DialogButtonSlot::Left => left_buttons.push(model),
                DialogButtonSlot::Right => right_buttons.push(model),
            }
        }

        Self {
            id: dialog.id,
            title,
            tabs,
            tab_placement: dialog.tab_placement,
            preferred_width: dialog.preferred_width,
            active_tab,
            fields,
            error,
            progress,
            show_live_preview: dialog.show_live_preview,
            live_preview: dialog.live_preview,
            live_preview_label: ui.tr("ui.button.live_preview"),
            left_buttons,
            right_buttons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use photon_image_viewer_engine_core::Session;
    use photon_image_viewer_engine_core::registry::Install;

    #[test]
    fn dialog_view_model_resolves_localized_fields_footer_slots_and_live_preview()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);

        let _ = session.execute(photon_image_viewer_engine_core::CommandInvocation::new(
            "ui.locale.set",
            serde_json::json!({ "locale": "vi" }),
        ))?;
        let _ = session
            .execute(photon_image_viewer_engine_core::CommandInvocation::new("settings.open", serde_json::json!({})))?;

        let ui = session.slot::<UiState>()?;
        let vm = DialogViewModel::from_active(ui);
        assert!(vm.is_some());
        if let Some(model) = vm {
            assert_eq!(model.title, "Cài đặt");
            assert_eq!(model.tab_placement, DialogTabPlacement::Left);
            assert_eq!(model.preferred_width, Some(760.0));
            let tab_summary: Vec<(&str, &str, bool)> =
                model.tabs.iter().map(|t| (t.id.as_str(), t.label.as_str(), t.active)).collect();
            assert_eq!(
                tab_summary,
                vec![
                    ("general", "Chung", true),
                    ("appearance", "Giao diện", false),
                    ("ocr_translate", "OCR & Dịch", false),
                    ("debug", "Debug", false),
                ]
            );
            assert_eq!(model.fields.len(), 7);
            assert!(
                model.fields.iter().any(|f| {
                    f.key == "external_editor"
                        && f.label == "Phần mềm chỉnh sửa"
                        && matches!(f.kind, DialogFieldKind::OpenPath)
                }),
                "external_editor OpenPath field should be localized in General tab"
            );
            assert!(
                model.fields.iter().filter(|f| f.key == "auto_hide_toolbar").all(DialogFieldModel::is_inline_row),
                "toggle fields should sit inline with label"
            );
            assert!(
                model.fields.iter().any(|f| f.key == "preview_filter" && f.label == "Bộ lọc xem & thu phóng"),
                "preview_filter select should be localized"
            );
            assert!(model.show_live_preview);
            assert!(model.live_preview);
            assert_eq!(model.live_preview_label, "Xem trước");
            assert_eq!(model.left_buttons.len(), 1);
            assert_eq!(model.left_buttons[0].label, "Đặt lại");
            assert_eq!(model.right_buttons.len(), 2);
            assert_eq!(model.right_buttons[0].label, "OK");
            assert_eq!(model.right_buttons[1].label, "Huỷ");
        }
        Ok(())
    }

    #[test]
    fn settings_appearance_tab_exposes_theme_font_icon_and_scale() -> Result<(), Box<dyn std::error::Error>> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);

        let _ = session.execute(photon_image_viewer_engine_core::CommandInvocation::new(
            "ui.locale.set",
            serde_json::json!({ "locale": "vi" }),
        ))?;
        let _ = session
            .execute(photon_image_viewer_engine_core::CommandInvocation::new("settings.open", serde_json::json!({})))?;
        let _ = session.execute(photon_image_viewer_engine_core::CommandInvocation::new(
            "ui.dialog.setField",
            serde_json::json!({ "field": photon_image_viewer_engine_ui::DIALOG_TAB_FIELD_KEY, "value": "appearance" }),
        ))?;
        let ui = session.slot::<UiState>()?;
        let app_vm = DialogViewModel::from_active(ui);
        assert!(app_vm.is_some());
        if let Some(model) = app_vm {
            assert_eq!(model.active_tab.as_deref(), Some("appearance"));
            assert!(model.tabs[1].active);
            assert_eq!(model.fields.len(), 5);
            assert!(
                model
                    .fields
                    .iter()
                    .filter(|f| matches!(f.kind, DialogFieldKind::LocalizedSelect { .. }))
                    .all(DialogFieldModel::is_inline_row),
                "all dropdowns in Appearance tab must sit inline beside their labels"
            );
            assert!(
                model
                    .fields
                    .iter()
                    .find(|f| f.key == "theme")
                    .is_some_and(|f| matches!(&f.kind, photon_image_viewer_engine_ui::DialogFieldKind::LocalizedSelect { options } if options.len() == 4 && options[0].value == "system")),
                "theme should expose 4 options starting with system"
            );
            let keys: Vec<&str> = model.fields.iter().map(|f| f.key.as_str()).collect();
            assert_eq!(keys, vec!["theme", "ui_font", "font_size", "icon_size", "ui_scale"]);
        }
        Ok(())
    }

    #[test]
    fn settings_debug_tab_exposes_ime_text_input() -> Result<(), Box<dyn std::error::Error>> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        let mut session = Session::from_install(install);

        let _ = session.execute(photon_image_viewer_engine_core::CommandInvocation::new(
            "ui.locale.set",
            serde_json::json!({ "locale": "vi" }),
        ))?;
        let _ = session
            .execute(photon_image_viewer_engine_core::CommandInvocation::new("settings.open", serde_json::json!({})))?;
        let _ = session.execute(photon_image_viewer_engine_core::CommandInvocation::new(
            "ui.dialog.setField",
            serde_json::json!({ "field": photon_image_viewer_engine_ui::DIALOG_TAB_FIELD_KEY, "value": "debug" }),
        ))?;
        let _ = session.execute(photon_image_viewer_engine_core::CommandInvocation::new(
            "ui.dialog.setField",
            serde_json::json!({ "field": "debug_ime_input", "value": "Tiếng Việt có dấu" }),
        ))?;

        let ui = session.slot::<UiState>()?;
        let dbg_vm = DialogViewModel::from_active(ui);
        assert!(dbg_vm.is_some());
        if let Some(model) = dbg_vm {
            assert_eq!(model.active_tab.as_deref(), Some("debug"));
            assert!(model.tabs[3].active);
            assert_eq!(model.fields.len(), 1);
            assert_eq!(model.fields[0].key, "debug_ime_input");
            assert_eq!(model.fields[0].label, "Ô nhập kiểm tra IME");
            assert_eq!(model.fields[0].text_value, "Tiếng Việt có dấu");
        }
        Ok(())
    }

    #[test]
    fn clamp_offset_respects_viewport_margin_on_both_axes() {
        let metrics =
            DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_image_viewer_engine_ui::UiThemeMode::Dark));
        let clamped = metrics.clamp_offset([1000.0, 800.0], [500.0, 400.0], [999.0, -999.0]);
        assert_eq!(clamped, [234.0, -184.0]);
    }

    #[test]
    fn initial_top_left_is_horizontally_centered_and_biased_upward() {
        let metrics =
            DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_image_viewer_engine_ui::UiThemeMode::Dark));
        let avail = [1280.0, 800.0];
        let card = [528.0, 400.0];
        let [x, y] = metrics.initial_top_left(avail, card);
        assert_eq!(x, (1280.0 - 528.0) * 0.5);
        let geometric_center_y = (800.0 - 400.0) * 0.5;
        assert!(y < geometric_center_y, "initial y ({y}) should sit above geometric center ({geometric_center_y})");
        assert!(y >= 12.0);
    }

    #[test]
    fn clamp_size_shrinks_gracefully_below_min_when_window_is_tiny() {
        let metrics =
            DialogMetrics::from_tokens(&DesignTokens::from_mode(photon_image_viewer_engine_ui::UiThemeMode::Dark));
        let [w, h] = metrics.clamp_size([320.0, 200.0], [528.0, 420.0]);
        assert!(w <= 320.0 - 24.0);
        assert!(h <= 200.0 - 24.0);
        assert!(metrics.body_max_height(h, true) >= 48.0);
    }
}
