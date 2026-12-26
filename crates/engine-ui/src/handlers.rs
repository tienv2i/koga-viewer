use std::collections::BTreeMap;

use photon_image_viewer_engine_core::registry::parse_params;
use photon_image_viewer_engine_core::{CommandInvocation, CommandSource, EngineError, Result, Session};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::settings::{SettingsSlot, persist_if_attached};
use crate::{
    ButtonVariant, DIALOG_TAB_FIELD_KEY, DialogButton, DialogButtonSlot, DialogFieldSpec, DialogState,
    DialogTabPlacement, DialogTabSpec, Locale, LogicalWindow, Notice, UiState, UiThemeMode,
};

pub(crate) fn has_open_dialog(s: &Session) -> std::result::Result<(), String> {
    let Ok(ui) = s.slot::<UiState>() else {
        return Err("ui slot missing".to_string());
    };
    if ui.dialogs.is_empty() { Err("no dialog is currently open".to_string()) } else { Ok(()) }
}

pub(crate) fn cmd_theme_set(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        mode: UiThemeMode,
    }
    let p: P = parse_params("ui.theme.set", params)?;
    let (theme, rev) = {
        let ui = s.slot_mut::<UiState>()?;
        ui.theme = p.mode;
        ui.bump_revision();
        (ui.theme, ui.revision)
    };
    if let Ok(slot) = s.slot_mut::<SettingsSlot>() {
        slot.settings.theme = theme;
        let _ = persist_if_attached(s);
    }
    Ok(json!({ "theme": theme, "revision": rev }))
}

pub(crate) fn cmd_locale_set(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        locale: Locale,
    }
    let p: P = parse_params("ui.locale.set", params)?;
    let (locale, rev) = {
        let ui = s.slot_mut::<UiState>()?;
        ui.locale = p.locale;
        ui.bump_revision();
        (ui.locale, ui.revision)
    };
    if let Ok(slot) = s.slot_mut::<SettingsSlot>() {
        slot.settings.locale = locale;
        let _ = persist_if_attached(s);
    }
    Ok(json!({ "locale": locale, "revision": rev }))
}

pub(crate) fn cmd_view_select(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        view: String,
    }
    let p: P = parse_params("ui.view.select", params)?;
    let ui = s.slot_mut::<UiState>()?;
    ui.active_view = p.view;
    ui.bump_revision();
    Ok(json!({ "active_view": ui.active_view, "revision": ui.revision }))
}

pub(crate) fn cmd_panel_set(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        panel: String,
        open: bool,
    }
    let p: P = parse_params("ui.panel.set", params)?;
    let ui = s.slot_mut::<UiState>()?;
    ui.panels.insert(p.panel.clone(), p.open);
    ui.bump_revision();
    Ok(json!({ "panel": p.panel, "open": p.open, "revision": ui.revision }))
}

pub(crate) fn cmd_panel_toggle(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        panel: String,
    }
    let p: P = parse_params("ui.panel.toggle", params)?;
    let ui = s.slot_mut::<UiState>()?;
    let next = !ui.panels.get(&p.panel).copied().unwrap_or(false);
    ui.panels.insert(p.panel.clone(), next);
    ui.bump_revision();
    Ok(json!({ "panel": p.panel, "open": next, "revision": ui.revision }))
}

pub(crate) fn cmd_control_trigger(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        control_id: String,
        #[serde(default)]
        params: Option<Value>,
    }
    let p: P = parse_params("ui.control.trigger", params)?;
    let spec = {
        let ui = s.slot::<UiState>()?;
        ui.controls
            .get(&p.control_id)
            .cloned()
            .ok_or_else(|| EngineError::Failed(format!("unknown control_id `{}`", p.control_id)))?
    };
    let merged = p.params.unwrap_or(spec.params);
    let out = s.execute_from(
        CommandSource::Gui { window_id: "control".to_string(), control_id: spec.control_id.clone() },
        CommandInvocation::new(spec.command_id, merged),
    )?;
    Ok(json!({ "control_id": spec.control_id, "dispatched": out.command_id, "result": out.data }))
}

pub(crate) fn cmd_button_click(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        control_id: Option<String>,
        command_id: Option<String>,
        #[serde(default)]
        params: Value,
    }
    let p: P = parse_params("ui.button.click", params)?;
    if let Some(cid) = p.control_id {
        return cmd_control_trigger(
            s,
            &json!({ "control_id": cid, "params": (!p.params.is_null()).then_some(p.params) }),
        );
    }
    let Some(cmd_id) = p.command_id else {
        return Err(EngineError::InvalidParams {
            command: "ui.button.click".to_string(),
            message: "expected `control_id` or `command_id`".to_string(),
        });
    };
    if cmd_id == "ui.button.click" || cmd_id == "ui.control.trigger" {
        return Err(EngineError::InvalidParams {
            command: "ui.button.click".to_string(),
            message: "recursive button click is not allowed".to_string(),
        });
    }
    let out = s.execute(CommandInvocation::new(cmd_id, p.params))?;
    Ok(json!({ "dispatched": out.command_id, "result": out.data }))
}

pub(crate) fn cmd_dialog_open(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        kind: String,
        title: Option<String>,
        title_key: Option<String>,
        confirm_command: String,
        #[serde(default)]
        fields: BTreeMap<String, Value>,
        #[serde(default)]
        reset_fields: BTreeMap<String, Value>,
        #[serde(default)]
        field_specs: Vec<DialogFieldSpec>,
        #[serde(default)]
        tabs: Vec<DialogTabSpec>,
        #[serde(default)]
        tab_placement: DialogTabPlacement,
        #[serde(default)]
        preferred_width: Option<f32>,
        #[serde(default)]
        active_tab: Option<String>,
        #[serde(default)]
        show_live_preview: bool,
        #[serde(default)]
        live_preview: bool,
        #[serde(default)]
        preview_command: Option<String>,
        #[serde(default)]
        cancel_command: Option<String>,
        #[serde(default)]
        buttons: Vec<DialogButton>,
    }
    let p: P = parse_params("ui.dialog.open", params)?;
    if s.registry().find(&p.confirm_command).is_none() {
        return Err(EngineError::UnknownCommand(p.confirm_command));
    }
    let ui = s.slot_mut::<UiState>()?;
    let id = ui.fresh_id();
    let buttons = if p.buttons.is_empty() { default_dialog_buttons(id, &p.confirm_command) } else { p.buttons };
    let reset_fields = if p.reset_fields.is_empty() { p.fields.clone() } else { p.reset_fields };
    let active_tab =
        p.active_tab.filter(|id| p.tabs.iter().any(|t| &t.id == id)).or_else(|| p.tabs.first().map(|t| t.id.clone()));
    let dialog = DialogState {
        id,
        title: p.title.unwrap_or_else(|| p.kind.clone()),
        title_key: p.title_key,
        kind: p.kind,
        confirm_command: p.confirm_command,
        fields: p.fields,
        reset_fields,
        field_specs: p.field_specs,
        tabs: p.tabs,
        tab_placement: p.tab_placement,
        preferred_width: p.preferred_width,
        active_tab,
        show_live_preview: p.show_live_preview,
        live_preview: p.live_preview,
        preview_command: p.preview_command,
        cancel_command: p.cancel_command,
        buttons,
        error: None,
        progress: None,
    };
    ui.dialogs.push(dialog.clone());
    ui.bump_revision();
    Ok(serde_json::to_value(dialog).unwrap_or(Value::Null))
}

fn default_dialog_buttons(dialog_id: u64, confirm_command: &str) -> Vec<DialogButton> {
    vec![
        DialogButton {
            id: "reset".to_string(),
            label: "Reset".to_string(),
            label_key: Some("ui.button.reset".to_string()),
            command_id: "ui.dialog.reset".to_string(),
            params: json!({ "dialog_id": dialog_id }),
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Left,
        },
        DialogButton {
            id: "confirm".to_string(),
            label: "OK".to_string(),
            label_key: Some("ui.button.ok".to_string()),
            command_id: confirm_command.to_string(),
            params: Value::Null,
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "apply".to_string(),
            label: "Apply".to_string(),
            label_key: Some("ui.button.apply".to_string()),
            command_id: confirm_command.to_string(),
            params: Value::Null,
            use_dialog_fields: true,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "cancel".to_string(),
            label: "Cancel".to_string(),
            label_key: Some("ui.button.cancel".to_string()),
            command_id: "ui.dialog.cancel".to_string(),
            params: json!({ "dialog_id": dialog_id }),
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
    ]
}

pub(crate) fn cmd_dialog_set_field(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dialog_id: Option<u64>,
        field: String,
        value: Value,
        #[serde(default)]
        skip_preview: bool,
    }
    let p: P = parse_params("ui.dialog.setField", params)?;
    let (updated, preview) = {
        let ui = s.slot_mut::<UiState>()?;
        let idx = ui.find_dialog_index(p.dialog_id)?;
        let dialog = &mut ui.dialogs[idx];
        if p.field == DIALOG_TAB_FIELD_KEY {
            if let Some(tab_id) = p.value.as_str()
                && dialog.tabs.iter().any(|t| t.id == tab_id)
            {
                dialog.active_tab = Some(tab_id.to_string());
                ui.bump_revision();
            }
            let updated = ui.dialogs[idx].clone();
            return Ok(serde_json::to_value(updated).unwrap_or(Value::Null));
        }
        dialog.fields.insert(p.field, p.value);
        dialog.error = None;
        let preview =
            (!p.skip_preview && dialog.live_preview).then(|| dialog.preview_command.clone()).flatten().map(|cmd| {
                let map: serde_json::Map<String, Value> =
                    dialog.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                (cmd, Value::Object(map))
            });
        let updated = dialog.clone();
        ui.bump_revision();
        (updated, preview)
    };
    if let Some((cmd_id, payload)) = preview {
        let _ = s.execute(CommandInvocation::new(cmd_id, payload));
    }
    Ok(serde_json::to_value(updated).unwrap_or(Value::Null))
}

pub(crate) fn cmd_dialog_flush_preview(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dialog_id: Option<u64>,
    }
    let p: P = parse_params("ui.dialog.flushPreview", params)?;
    let preview = {
        let ui = s.slot::<UiState>()?;
        let idx = ui.find_dialog_index(p.dialog_id)?;
        let dialog = &ui.dialogs[idx];
        dialog.live_preview.then(|| dialog.preview_command.clone()).flatten().map(|cmd| {
            let map: serde_json::Map<String, Value> =
                dialog.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            (cmd, Value::Object(map))
        })
    };
    let ran = if let Some((cmd_id, payload)) = preview {
        let _ = s.execute(CommandInvocation::new(cmd_id, payload));
        true
    } else {
        false
    };
    Ok(json!({ "flushed": ran }))
}

pub(crate) fn cmd_dialog_press_button(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dialog_id: Option<u64>,
        button_id: String,
    }
    let p: P = parse_params("ui.dialog.pressButton", params)?;
    let (id, btn, payload) = {
        let ui = s.slot::<UiState>()?;
        let idx = ui.find_dialog_index(p.dialog_id)?;
        let d = &ui.dialogs[idx];
        let btn = d
            .buttons
            .iter()
            .find(|b| b.id == p.button_id)
            .cloned()
            .ok_or_else(|| EngineError::Failed(format!("dialog {} has no button `{}`", d.id, p.button_id)))?;
        let payload = build_button_payload(d, &btn);
        (d.id, btn, payload)
    };

    match s.execute(CommandInvocation::new(btn.command_id.clone(), payload)) {
        Ok(out) => {
            if btn.close_on_success {
                let ui = s.slot_mut::<UiState>()?;
                if let Ok(idx) = ui.find_dialog_index(Some(id)) {
                    ui.dialogs.remove(idx);
                    ui.bump_revision();
                }
            }
            Ok(json!({ "dialog_id": id, "button_id": btn.id, "result": out.data }))
        }
        Err(err) => {
            let msg = err.to_string();
            let ui = s.slot_mut::<UiState>()?;
            if let Ok(idx) = ui.find_dialog_index(Some(id)) {
                ui.dialogs[idx].error = Some(msg);
                ui.bump_revision();
            }
            Err(err)
        }
    }
}

fn build_button_payload(dialog: &DialogState, btn: &DialogButton) -> Value {
    if !btn.use_dialog_fields {
        return btn.params.clone();
    }
    let mut map: serde_json::Map<String, Value> = dialog.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    if let Some(extra) = btn.params.as_object() {
        for (k, v) in extra {
            map.insert(k.clone(), v.clone());
        }
    }
    Value::Object(map)
}

pub(crate) fn cmd_dialog_confirm(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dialog_id: Option<u64>,
    }
    let p: P = parse_params("ui.dialog.confirm", params)?;
    cmd_dialog_press_button(s, &json!({ "dialog_id": p.dialog_id, "button_id": "confirm" }))
}

pub(crate) fn cmd_dialog_cancel(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dialog_id: Option<u64>,
    }
    let p: P = parse_params("ui.dialog.cancel", params)?;
    let (removed, rev) = {
        let ui = s.slot_mut::<UiState>()?;
        let idx = ui.find_dialog_index(p.dialog_id)?;
        let removed = ui.dialogs.remove(idx);
        ui.bump_revision();
        (removed, ui.revision)
    };
    if let Some(cancel_cmd) = removed.cancel_command {
        let _ = s.execute(CommandInvocation::new(cancel_cmd, json!({})));
    }
    Ok(json!({ "cancelled_dialog_id": removed.id, "revision": rev }))
}

pub(crate) fn cmd_dialog_reset(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dialog_id: Option<u64>,
    }
    let p: P = parse_params("ui.dialog.reset", params)?;
    let (updated, preview) = {
        let ui = s.slot_mut::<UiState>()?;
        let idx = ui.find_dialog_index(p.dialog_id)?;
        let dialog = &mut ui.dialogs[idx];
        dialog.fields = dialog.reset_fields.clone();
        dialog.error = None;
        let preview = dialog.live_preview.then(|| dialog.preview_command.clone()).flatten().map(|cmd| {
            let map: serde_json::Map<String, Value> =
                dialog.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            (cmd, Value::Object(map))
        });
        let updated = dialog.clone();
        ui.bump_revision();
        (updated, preview)
    };
    if let Some((cmd_id, payload)) = preview {
        let _ = s.execute(CommandInvocation::new(cmd_id, payload));
    }
    Ok(serde_json::to_value(updated).unwrap_or(Value::Null))
}

pub(crate) fn cmd_dialog_set_live_preview(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dialog_id: Option<u64>,
        enabled: bool,
    }
    let p: P = parse_params("ui.dialog.setLivePreview", params)?;
    let (updated, cmd_to_run) = {
        let ui = s.slot_mut::<UiState>()?;
        let idx = ui.find_dialog_index(p.dialog_id)?;
        let dialog = &mut ui.dialogs[idx];
        dialog.live_preview = p.enabled;
        let cmd_to_run = if p.enabled {
            dialog.preview_command.clone().map(|cmd| {
                let map: serde_json::Map<String, Value> =
                    dialog.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                (cmd, Value::Object(map))
            })
        } else {
            dialog.cancel_command.clone().map(|cmd| (cmd, json!({})))
        };
        let updated = dialog.clone();
        ui.bump_revision();
        (updated, cmd_to_run)
    };
    if let Some((cmd_id, payload)) = cmd_to_run {
        let _ = s.execute(CommandInvocation::new(cmd_id, payload));
    }
    Ok(serde_json::to_value(updated).unwrap_or(Value::Null))
}

pub(crate) fn cmd_window_open(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        kind: Option<String>,
        title: Option<String>,
    }
    let p: P = parse_params("ui.window.open", params)?;
    let ui = s.slot_mut::<UiState>()?;
    let id = ui.fresh_id();
    let kind = p.kind.unwrap_or_else(|| "mirror".to_string());
    let title = p.title.unwrap_or_else(|| format!("Photon Image Viewer ({kind})"));
    let win = LogicalWindow { id, kind, title };
    ui.windows.push(win.clone());
    ui.bump_revision();
    Ok(serde_json::to_value(win).unwrap_or(Value::Null))
}

pub(crate) fn cmd_window_close(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        window_id: u64,
    }
    let p: P = parse_params("ui.window.close", params)?;
    let ui = s.slot_mut::<UiState>()?;
    let pos = ui
        .windows
        .iter()
        .position(|w| w.id == p.window_id)
        .ok_or_else(|| EngineError::Failed(format!("window {} not found", p.window_id)))?;
    let removed = ui.windows.remove(pos);
    ui.bump_revision();
    Ok(json!({ "closed_window_id": removed.id, "revision": ui.revision }))
}

pub(crate) fn cmd_notice_push(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        message: String,
    }
    let p: P = parse_params("ui.notice.push", params)?;
    let ui = s.slot_mut::<UiState>()?;
    let id = ui.fresh_id();
    let notice = Notice { id, message: p.message };
    ui.notices.push(notice.clone());
    ui.bump_revision();
    Ok(serde_json::to_value(notice).unwrap_or(Value::Null))
}

pub(crate) fn cmd_debug_screenshot(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: String,
    }
    let p: P = parse_params("ui.debug.screenshot", params)?;
    if p.path.trim().is_empty() {
        return Err(EngineError::InvalidParams {
            command: "ui.debug.screenshot".to_string(),
            message: "path must not be empty".to_string(),
        });
    }
    let report = {
        let ui = s.slot_mut::<UiState>()?;
        let id = ui.fresh_id();
        let req = crate::DebugScreenshotRequest { id, path: p.path };
        ui.pending_screenshot = Some(req.clone());
        ui.bump_revision();
        req
    };
    s.bump_revision();
    Ok(serde_json::to_value(report).unwrap_or(Value::Null))
}

pub(crate) fn cmd_debug_complete_screenshot(s: &mut Session, params: &Value) -> Result<Value> {
    let report: crate::DebugScreenshotReport = parse_params("ui.debug.completeScreenshot", params)?;
    {
        let ui = s.slot_mut::<UiState>()?;
        if ui.pending_screenshot.as_ref().is_some_and(|r| r.id == report.id) {
            ui.pending_screenshot = None;
        }
        ui.last_screenshot = Some(report.clone());
        ui.bump_revision();
    }
    s.bump_revision();
    Ok(serde_json::to_value(report).unwrap_or(Value::Null))
}
