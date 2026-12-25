//! Extra Tools lifecycle: automatic activation on tool open/switch and unsaved-changes prompt (`L2`, zero GUI).

use photon_image_viewer_codecs::{
    GeminiWatermarkParams, is_lama_model_downloaded, is_onnx_model_downloaded, remove_gemini_watermark_for_preview,
    remove_gemini_watermark_with_report,
};
use photon_image_viewer_engine_core::registry::parse_params;
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::bg_remove::{BgEngineKind, BgRemoveState};
use crate::denoise::DenoiseState;
use crate::gemini::{GeminiModeKind, GeminiWatermarkState};
use crate::quick_edit::QuickEditState;
use crate::state::{ExtraToolKind, LoadedImage, ViewerState};
use crate::watermark::{WatermarkMethodKind, WatermarkState};

/// Synchronizes AI/Extra Tool `enabled` flags so that whichever tool is currently open in the
/// Extra Tools sidebar is automatically active without needing a manual Enable toggle.
pub fn sync_extra_tool_activation(s: &mut Session) {
    let (open, tool, just_saved) = match s.slot_mut::<ViewerState>() {
        Ok(v) => (v.extra_tools_open, v.extra_tool, v.just_saved_tool.take()),
        Err(_) => return,
    };
    let baked = |target: ExtraToolKind| open && tool == target && just_saved == Some(target);

    if let Ok(dn) = s.slot_mut::<DenoiseState>() {
        dn.enabled = open && tool == ExtraToolKind::Denoise;
        if baked(ExtraToolKind::Denoise) {
            dn.saved = true;
            dn.preview_baked = true;
        }
    }
    if let Ok(bg) = s.slot_mut::<BgRemoveState>() {
        bg.enabled = open && tool == ExtraToolKind::AiBackgroundRemover;
        if baked(ExtraToolKind::AiBackgroundRemover) {
            bg.saved = true;
            bg.preview_baked = true;
        }
    }
    if let Ok(wm) = s.slot_mut::<WatermarkState>() {
        wm.enabled = open && tool == ExtraToolKind::AiWatermarkRemover;
        if baked(ExtraToolKind::AiWatermarkRemover) {
            wm.saved = true;
            wm.preview_baked = true;
        }
    }
    if let Ok(dn) = s.slot_mut::<DenoiseState>() {
        *dn = DenoiseState::default();
    }
    if let Ok(gm) = s.slot_mut::<GeminiWatermarkState>() {
        gm.enabled = open && tool == ExtraToolKind::GeminiLogoRemover;
        if baked(ExtraToolKind::GeminiLogoRemover) {
            gm.saved = true;
            gm.preview_baked = true;
        }
    }
}

/// Resets all Extra Tool state slots to their defaults and clears undo history.
pub fn reset_extra_tool_states(s: &mut Session) {
    if let Ok(edit) = s.slot_mut::<QuickEditState>() {
        *edit = QuickEditState::default();
    }
    if let Ok(dn) = s.slot_mut::<DenoiseState>() {
        *dn = DenoiseState::default();
    }
    if let Ok(gm) = s.slot_mut::<GeminiWatermarkState>() {
        *gm = GeminiWatermarkState::default();
    }
    if let Ok(bg) = s.slot_mut::<BgRemoveState>() {
        *bg = BgRemoveState::default();
    }
    if let Ok(wm) = s.slot_mut::<WatermarkState>() {
        *wm = WatermarkState::default();
    }
    s.clear_history();
}

/// Returns `true` if the currently active Extra Tool has unsaved modifications on the loaded image.
pub fn has_unsaved_extra_tool_changes(s: &Session) -> bool {
    let Ok(v) = s.slot::<ViewerState>() else {
        return false;
    };
    if !v.extra_tools_open {
        return false;
    }
    let Some(img) = v.image.as_ref() else {
        return false;
    };
    match v.extra_tool {
        ExtraToolKind::QuickEdit => s.slot::<QuickEditState>().is_ok_and(|qe| qe.is_dirty(img.width, img.height)),
        ExtraToolKind::Denoise => s.slot::<DenoiseState>().is_ok_and(DenoiseState::is_modified),
        ExtraToolKind::AiBackgroundRemover => s.slot::<BgRemoveState>().is_ok_and(|bg| {
            bg.enabled
                && !bg.saved
                && (bg.engine != BgEngineKind::Onnx || is_onnx_model_downloaded(bg.rembg_model.to_codec()))
        }),
        ExtraToolKind::AiWatermarkRemover => s.slot::<WatermarkState>().is_ok_and(|wm| {
            wm.enabled
                && !wm.saved
                && !wm.regions.is_empty()
                && (wm.method != WatermarkMethodKind::AiInpaint || is_lama_model_downloaded())
        }),
        ExtraToolKind::GeminiLogoRemover => s.slot::<GeminiWatermarkState>().is_ok_and(|gm| {
            if !gm.enabled || gm.saved {
                return false;
            }
            if gm.mode == GeminiModeKind::Inpaint || gm.force || !gm.auto_detect || gm.has_custom_params() {
                return true;
            }
            gemini_would_apply(img, &gm.to_params())
        }),
    }
}

fn gemini_would_apply(img: &LoadedImage, params: &GeminiWatermarkParams) -> bool {
    let ov_w = img.overview_width.max(1);
    let ov_h = img.overview_height.max(1);
    let res = if let Some(lvl0) = img.pyramid.as_ref().and_then(|pyr| pyr.first()) {
        remove_gemini_watermark_for_preview(
            (lvl0.width, lvl0.height, lvl0.rgba8.as_ref()),
            (ov_w, ov_h, img.rgba8.as_ref().clone()),
            params,
        )
    } else {
        remove_gemini_watermark_with_report(ov_w, ov_h, img.rgba8.as_ref().clone(), params)
    };
    res.is_ok_and(|(_, rep)| rep.applied)
}

/// If the active Extra Tool has unsaved changes, opens a Save / Don't Save / Cancel confirmation
/// dialog that will resume `next_command` with `next_params` once resolved.
pub fn prompt_unsaved_if_needed(s: &mut Session, next_command: &str, next_params: Value) -> Result<Option<Value>> {
    if !has_unsaved_extra_tool_changes(s) {
        return Ok(None);
    }
    let tool = s.slot::<ViewerState>()?.extra_tool;
    let message = {
        let ui = s.slot::<UiState>()?;
        let tool_name = ui.tr(tool.label_key());
        ui.tr("viewer.unsaved.message").replace("{tool}", &tool_name)
    };

    let discard_params = json!({
        "action": "discard",
        "next_command": next_command,
        "next_params": next_params,
    });
    let save_params = json!({
        "action": "save",
        "next_command": next_command,
        "next_params": next_params,
    });

    let out = s.execute(CommandInvocation::new(
        "ui.dialog.open",
        json!({
            "kind": "confirm_unsaved_extra_tool",
            "title": "Unsaved Changes",
            "title_key": "viewer.unsaved.title",
            "confirm_command": "viewer.extraTools.resolveUnsaved",
            "fields": { "message": message },
            "field_specs": [
                {
                    "key": "message",
                    "label": "Notice",
                    "label_key": "viewer.unsaved.label",
                    "kind": { "kind": "info" },
                    "disabled": true
                }
            ],
            "buttons": [
                {
                    "id": "discard",
                    "label": "Don't Save",
                    "label_key": "viewer.unsaved.dont_save",
                    "command_id": "viewer.extraTools.resolveUnsaved",
                    "params": discard_params,
                    "use_dialog_fields": false,
                    "close_on_success": true,
                    "variant": "danger",
                    "slot": "left"
                },
                {
                    "id": "cancel",
                    "label": "Cancel",
                    "label_key": "ui.button.cancel",
                    "command_id": "ui.dialog.cancel",
                    "params": {},
                    "use_dialog_fields": false,
                    "close_on_success": false,
                    "variant": "secondary",
                    "slot": "right"
                },
                {
                    "id": "confirm",
                    "label": "Save",
                    "label_key": "viewer.unsaved.save",
                    "command_id": "viewer.extraTools.resolveUnsaved",
                    "params": save_params,
                    "use_dialog_fields": false,
                    "close_on_success": true,
                    "variant": "primary",
                    "slot": "right"
                }
            ]
        }),
    ))?;
    Ok(Some(json!({ "prompted": true, "dialog": out.data })))
}

pub(crate) fn cmd_extra_tools_toggle(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize, Default)]
    struct P {
        #[serde(default)]
        force: bool,
    }
    let p: P = parse_params("viewer.extraTools.toggle", params)?;
    let currently_open = s.slot::<ViewerState>()?.extra_tools_open;
    if currently_open
        && !p.force
        && let Some(prompted) = prompt_unsaved_if_needed(s, "viewer.extraTools.toggle", json!({ "force": true }))?
    {
        return Ok(prompted);
    }
    let next_open = !currently_open;
    s.slot_mut::<ViewerState>()?.extra_tools_open = next_open;
    if !next_open {
        reset_extra_tool_states(s);
    }
    sync_extra_tool_activation(s);
    Ok(json!({ "extra_tools_open": next_open }))
}

pub(crate) fn cmd_extra_tools_select(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        tool: String,
        #[serde(default)]
        force: bool,
    }
    let p: P = parse_params("viewer.extraTools.select", params)?;
    let tool = ExtraToolKind::from_id(&p.tool).ok_or_else(|| EngineError::InvalidParams {
        command: "viewer.extraTools.select".to_string(),
        message: format!("unknown extra tool `{}`", p.tool),
    })?;
    let (open, current) = {
        let v = s.slot::<ViewerState>()?;
        (v.extra_tools_open, v.extra_tool)
    };
    if open
        && tool != current
        && !p.force
        && let Some(prompted) =
            prompt_unsaved_if_needed(s, "viewer.extraTools.select", json!({ "tool": tool.as_str(), "force": true }))?
    {
        return Ok(prompted);
    }
    if tool != current {
        reset_extra_tool_states(s);
    }
    s.slot_mut::<ViewerState>()?.extra_tool = tool;
    sync_extra_tool_activation(s);
    Ok(json!({ "extra_tool": tool.as_str() }))
}

pub(crate) fn cmd_resolve_unsaved(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        action: String,
        next_command: String,
        #[serde(default)]
        next_params: Value,
    }
    let p: P = parse_params("viewer.extraTools.resolveUnsaved", params)?;
    match p.action.as_str() {
        "save" => {
            let tool = s.slot::<ViewerState>()?.extra_tool;
            let save_cmd = match tool {
                ExtraToolKind::QuickEdit => "viewer.edit.save",
                ExtraToolKind::Denoise => "viewer.denoise.save",
                ExtraToolKind::AiBackgroundRemover => "viewer.bg.save",
                ExtraToolKind::AiWatermarkRemover => "viewer.watermark.save",
                ExtraToolKind::GeminiLogoRemover => "viewer.gemini.save",
            };
            let _ = s.execute(CommandInvocation::new(save_cmd, json!({})))?;
        }
        "discard" => {
            reset_extra_tool_states(s);
        }
        other => {
            return Err(EngineError::InvalidParams {
                command: "viewer.extraTools.resolveUnsaved".to_string(),
                message: format!("unknown action `{other}`"),
            });
        }
    }
    let next_params = if p.next_params.is_null() { json!({}) } else { p.next_params };
    let out = s.execute(CommandInvocation::new(p.next_command, next_params))?;
    Ok(json!({ "resolved": p.action, "next": out.data }))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use photon_image_viewer_engine_core::registry::Install;

    use super::*;

    static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(1);

    struct TempTestDir(PathBuf);

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_session_with_file() -> std::result::Result<(Session, TempTestDir, PathBuf), Box<dyn std::error::Error>> {
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("koga-extra-tools-test-{}-{id}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let img_path = dir.join("sample.png");
        let rgba = vec![240u8; 64 * 64 * 4];
        let encoded = photon_image_viewer_codecs::apply_quick_edit_and_encode(64, 64, rgba, &Default::default(), "png", 92)?;
        std::fs::write(&img_path, encoded.2)?;

        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut s = Session::from_install(install);
        s.execute(CommandInvocation::new("viewer.openFile", json!({ "path": img_path.to_string_lossy() })))?;
        Ok((s, TempTestDir(dir), img_path))
    }

    #[test]
    fn opening_or_selecting_extra_tool_auto_enables_it() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let (mut s, _dir, _path) = test_session_with_file()?;
        assert!(!s.slot::<BgRemoveState>()?.enabled);
        assert!(!s.slot::<GeminiWatermarkState>()?.enabled);
        assert!(!s.slot::<GeminiWatermarkState>()?.show_region);

        // Open sidebar (QuickEdit by default)
        s.execute(CommandInvocation::new("viewer.extraTools.toggle", json!({})))?;
        assert!(s.slot::<ViewerState>()?.extra_tools_open);

        // Select Gemini -> auto-enabled, show_region still false by default
        s.execute(CommandInvocation::new("viewer.extraTools.select", json!({ "tool": "gemini_logo_remover" })))?;
        assert!(s.slot::<GeminiWatermarkState>()?.enabled);
        assert!(!s.slot::<GeminiWatermarkState>()?.show_region);
        assert!(!s.slot::<BgRemoveState>()?.enabled);

        // Select Background Remover (no Gemini logo on solid white -> no prompt!) -> auto-enabled
        s.execute(CommandInvocation::new("viewer.extraTools.select", json!({ "tool": "ai_bg_remover" })))?;
        assert!(s.slot::<BgRemoveState>()?.enabled);
        assert!(!s.slot::<GeminiWatermarkState>()?.enabled);
        assert!(s.slot::<UiState>()?.dialogs.is_empty());
        Ok(())
    }

    #[test]
    fn unsaved_changes_prompt_allows_discard_or_save() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let (mut s, _dir, _path) = test_session_with_file()?;
        s.execute(CommandInvocation::new("viewer.extraTools.toggle", json!({})))?;
        s.execute(CommandInvocation::new("viewer.edit.rotate", json!({ "delta_quarters": 1 })))?;

        // Closing Extra Tools prompts instead of closing immediately
        let out = s.execute(CommandInvocation::new("viewer.extraTools.toggle", json!({})))?;
        assert_eq!(out.data["prompted"], json!(true));
        assert!(s.slot::<ViewerState>()?.extra_tools_open);
        assert_eq!(s.slot::<UiState>()?.dialogs.len(), 1);

        // Cancel keeps Extra Tools open and edits intact
        s.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
        assert!(s.slot::<ViewerState>()?.extra_tools_open);
        assert_eq!(s.slot::<QuickEditState>()?.quarter_turns, 1);

        // Try switching tool -> prompts again -> click "discard"
        let out2 =
            s.execute(CommandInvocation::new("viewer.extraTools.select", json!({ "tool": "ai_watermark_remover" })))?;
        assert_eq!(out2.data["prompted"], json!(true));
        s.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "discard" })))?;
        assert!(s.slot::<UiState>()?.dialogs.is_empty());
        assert_eq!(s.slot::<ViewerState>()?.extra_tool, ExtraToolKind::AiWatermarkRemover);
        assert!(s.slot::<WatermarkState>()?.enabled);
        assert_eq!(s.slot::<QuickEditState>()?.quarter_turns, 0);

        // Add a watermark region -> try closing -> click "confirm" (Save)
        s.execute(CommandInvocation::new("viewer.watermark.addRegion", json!({})))?;
        let out3 = s.execute(CommandInvocation::new("viewer.extraTools.toggle", json!({})))?;
        assert_eq!(out3.data["prompted"], json!(true));
        s.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "confirm" })))?;
        assert!(s.slot::<UiState>()?.dialogs.is_empty());
        assert!(!s.slot::<ViewerState>()?.extra_tools_open);
        assert!(!s.slot::<WatermarkState>()?.enabled);
        Ok(())
    }

    #[test]
    fn bg_remove_save_marks_saved_so_closing_does_not_prompt() -> std::result::Result<(), Box<dyn std::error::Error>> {
        let (mut s, _dir, _path) = test_session_with_file()?;
        s.execute(CommandInvocation::new("viewer.extraTools.toggle", json!({})))?;
        s.execute(CommandInvocation::new("viewer.extraTools.select", json!({ "tool": "ai_bg_remover" })))?;
        assert!(has_unsaved_extra_tool_changes(&s));

        s.execute(CommandInvocation::new("viewer.bg.save", json!({})))?;
        assert!(!has_unsaved_extra_tool_changes(&s));
        assert!(s.slot::<BgRemoveState>()?.preview_baked);

        let out = s.execute(CommandInvocation::new("viewer.extraTools.toggle", json!({})))?;
        assert_eq!(out.data["extra_tools_open"], json!(false));
        assert!(s.slot::<UiState>()?.dialogs.is_empty());
        Ok(())
    }
}
