//! Separated Export and Print dialogs, file encoding, clipboard helpers, and startup path/window resolution.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use photon_image_viewer_codecs::{
    EXPORT_FORMATS, apply_quick_edit_and_encode, mime_from_extension, probe_image_dimensions, rotate_and_encode_rgba,
};
use photon_image_viewer_engine_core::registry::parse_params;
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::{
    ButtonVariant, DialogButton, DialogButtonSlot, DialogChoice, DialogFieldKind, DialogFieldSpec, UiState,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::state::ViewerState;

/// Resolves a CLI/launch argument (supporting `file://` URIs and directories) to an image path.
pub fn resolve_startup_path(raw: &Path) -> PathBuf {
    let raw_str = raw.to_string_lossy();
    let decoded = if let Some(rest) = raw_str.strip_prefix("file://") {
        let stripped = rest.strip_prefix("localhost").unwrap_or(rest);
        PathBuf::from(percent_decode(stripped))
    } else {
        raw.to_path_buf()
    };

    if decoded.is_dir()
        && let Some(first) = first_image_in_dir(&decoded)
    {
        return first;
    }
    decoded
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn first_image_in_dir(dir: &Path) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && mime_from_extension(p).is_some())
        .collect();
    files.sort();
    files.into_iter().next()
}

/// Computes startup window inner size fitted to `initial_file` dimensions within `[min_size, max_size]`.
pub fn compute_startup_window_size(initial_file: Option<&Path>, min_size: [f32; 2], max_size: [f32; 2]) -> [f32; 2] {
    let Some(path) = initial_file else {
        return [1080.0, 720.0];
    };
    let resolved = resolve_startup_path(path);
    let Ok((iw, ih)) = probe_image_dimensions(&resolved) else {
        return [1080.0, 720.0];
    };
    if iw == 0 || ih == 0 {
        return [1080.0, 720.0];
    }
    let chrome_h = 110.0;
    let avail_w = (max_size[0] - 32.0).max(min_size[0]);
    let avail_h = (max_size[1] - chrome_h).max(min_size[1] - chrome_h);
    let scale = (avail_w / iw as f32).min(avail_h / ih as f32).min(1.0);
    let w = (iw as f32 * scale + 32.0).clamp(min_size[0], max_size[0]).round();
    let h = (ih as f32 * scale + chrome_h).clamp(min_size[1], max_size[1]).round();
    [w, h]
}

fn suggested_export_path(source: &Path, fmt: &str) -> String {
    let stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let ext = format_extension(fmt);
    let name = format!("{stem}-edited.{ext}");
    match source.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(name).to_string_lossy().into_owned(),
        _ => name,
    }
}

fn format_extension(fmt: &str) -> &'static str {
    match fmt.to_ascii_lowercase().as_str() {
        "jpeg" | "jpg" => "jpg",
        "webp" => "webp",
        "bmp" => "bmp",
        "tiff" | "tif" => "tiff",
        "pdf" => "pdf",
        _ => "png",
    }
}

pub(crate) fn cmd_export_dialog(s: &mut Session, _: &Value) -> Result<Value> {
    let source_path = {
        let v = s.slot::<ViewerState>()?;
        v.image.as_ref().map(|i| i.path.clone()).ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?
    };
    let default_out = suggested_export_path(&source_path, "png");

    let field_specs = vec![
        DialogFieldSpec {
            key: "format".to_string(),
            label: "Format".to_string(),
            label_key: Some("viewer.export.format".to_string()),
            kind: DialogFieldKind::LocalizedSelect {
                options: vec![
                    DialogChoice { value: "png".into(), label: "viewer.export.fmt.png".into() },
                    DialogChoice { value: "jpeg".into(), label: "viewer.export.fmt.jpeg".into() },
                    DialogChoice { value: "webp".into(), label: "viewer.export.fmt.webp".into() },
                    DialogChoice { value: "bmp".into(), label: "viewer.export.fmt.bmp".into() },
                    DialogChoice { value: "tiff".into(), label: "viewer.export.fmt.tiff".into() },
                    DialogChoice { value: "pdf".into(), label: "viewer.export.fmt.pdf".into() },
                ],
            },
            disabled: false,
        },
        DialogFieldSpec {
            key: "output".to_string(),
            label: "Output File".to_string(),
            label_key: Some("viewer.export.output".to_string()),
            kind: DialogFieldKind::SavePath,
            disabled: false,
        },
        DialogFieldSpec {
            key: "quality".to_string(),
            label: "JPEG Quality (1-100)".to_string(),
            label_key: Some("viewer.export.quality".to_string()),
            kind: DialogFieldKind::Number { min: 1.0, max: 100.0, step: 1.0 },
            disabled: false,
        },
        DialogFieldSpec {
            key: "bake_rotation".to_string(),
            label: "Apply View Rotation".to_string(),
            label_key: Some("viewer.export.bake_rotation".to_string()),
            kind: DialogFieldKind::Toggle,
            disabled: false,
        },
    ];

    let fields = json!({
        "format": "png",
        "output": default_out,
        "quality": 90,
        "bake_rotation": true,
    });
    let buttons = vec![
        DialogButton {
            id: "reset".to_string(),
            label: "Reset".to_string(),
            label_key: Some("ui.button.reset".to_string()),
            command_id: "ui.dialog.reset".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Left,
        },
        DialogButton {
            id: "confirm".to_string(),
            label: "Export".to_string(),
            label_key: Some("viewer.dialog.export.action".to_string()),
            command_id: "viewer.exportFile".to_string(),
            params: Value::Null,
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "cancel".to_string(),
            label: "Cancel".to_string(),
            label_key: Some("ui.button.cancel".to_string()),
            command_id: "ui.dialog.cancel".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
    ];

    let out = s.execute(CommandInvocation::new(
        "ui.dialog.open",
        json!({
            "kind": "export_image",
            "title": "Export Image",
            "title_key": "viewer.dialog.export.title",
            "confirm_command": "viewer.exportFile",
            "fields": fields,
            "reset_fields": fields,
            "field_specs": field_specs,
            "show_live_preview": false,
            "live_preview": true,
            "preview_command": "viewer.exportPreview",
            "buttons": buttons,
        }),
    ))?;
    Ok(out.data)
}

pub(crate) fn cmd_export_preview(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        format: Option<String>,
        output: Option<String>,
    }
    let p: P = parse_params("viewer.exportPreview", params)?;
    let fmt = p.format.as_deref().unwrap_or("png");
    let new_ext = format_extension(fmt);
    let current = p.output.unwrap_or_default();
    let updated_path = if current.trim().is_empty() {
        let src = s
            .slot::<ViewerState>()?
            .image
            .as_ref()
            .map(|i| i.path.clone())
            .unwrap_or_else(|| PathBuf::from("image.png"));
        suggested_export_path(&src, fmt)
    } else {
        let path = PathBuf::from(&current);
        let replaced = path.with_extension(new_ext);
        replaced.to_string_lossy().into_owned()
    };

    if let Ok(ui) = s.slot_mut::<UiState>()
        && let Some(d) = ui.dialogs.iter_mut().rev().find(|d| d.kind == "export_image")
    {
        d.fields.insert("output".to_string(), json!(updated_path));
        ui.bump_revision();
    }
    Ok(json!({ "output": updated_path, "format": fmt }))
}

fn default_fmt() -> String {
    "png".to_string()
}
fn default_quality() -> f64 {
    90.0
}
fn default_true() -> bool {
    true
}
fn default_paper() -> String {
    "A4".to_string()
}
fn default_fit() -> String {
    "Contain".to_string()
}
fn default_copies() -> f64 {
    1.0
}

pub(crate) fn cmd_export_file(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        output: String,
        #[serde(default = "default_fmt")]
        format: String,
        #[serde(default = "default_quality")]
        quality: f64,
        #[serde(default = "default_true")]
        bake_rotation: bool,
    }

    let p: P = parse_params("viewer.exportFile", params)?;
    let out_trimmed = p.output.trim();
    if out_trimmed.is_empty() {
        return Err(EngineError::InvalidParams {
            command: "viewer.exportFile".to_string(),
            message: "output path must not be empty".to_string(),
        });
    }
    let fmt = p.format.to_ascii_lowercase();
    if !EXPORT_FORMATS.contains(&fmt.as_str()) {
        return Err(EngineError::InvalidParams {
            command: "viewer.exportFile".to_string(),
            message: format!("unsupported export format `{}`", p.format),
        });
    }
    let quality = p.quality.clamp(1.0, 100.0).round() as u8;

    let (w, h, rgba, rot_deg) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        let (w, h, rgba) = if let Some(lvl0) = img.pyramid.as_ref().and_then(|pyr| pyr.first()) {
            (lvl0.width, lvl0.height, lvl0.rgba8.as_ref().clone())
        } else {
            (img.overview_width, img.overview_height, img.rgba8.as_ref().clone())
        };
        (w, h, rgba, v.rotation_deg)
    };

    let quadrant = if p.bake_rotation { ((rot_deg.rem_euclid(360.0) / 90.0).round() as u32) % 4 } else { 0 };
    let edit_pipe = s.slot::<crate::quick_edit::QuickEditState>().ok().map(|e| e.to_pipeline());
    let (final_w, final_h, encoded) = if let Some(mut pipe) = edit_pipe
        && !pipe.is_identity(w, h)
    {
        pipe.quarter_turns = (pipe.quarter_turns + (quadrant as u8)) % 4;
        apply_quick_edit_and_encode(w, h, rgba, &pipe, &fmt, quality)?
    } else {
        rotate_and_encode_rgba(w, h, rgba, quadrant, &fmt, quality)?
    };
    let out_path = PathBuf::from(out_trimmed);
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| EngineError::Failed(format!("failed to create directory `{}`: {e}", parent.display())))?;
    }
    fs::write(&out_path, &encoded)
        .map_err(|e| EngineError::Failed(format!("failed to write `{}`: {e}", out_path.display())))?;

    let msg = {
        let ui = s.slot::<UiState>()?;
        let name = out_path.file_name().and_then(|n| n.to_str()).unwrap_or(out_trimmed);
        ui.tr("viewer.export.saved").replace("{file}", name)
    };
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));

    Ok(json!({
        "path": out_path,
        "format": fmt,
        "width": final_w,
        "height": final_h,
        "bytes": encoded.len(),
    }))
}

pub(crate) fn cmd_print_dialog(s: &mut Session, _: &Value) -> Result<Value> {
    let (name, dims_label) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        (img.name.clone(), format!("{}x{} ({})", img.width, img.height, img.mime_type))
    };
    let printer = detect_default_cups_printer().unwrap_or_else(|| "System Default".to_string());
    let fields = json!({
        "file": name,
        "dimensions": dims_label,
        "printer": printer,
        "paper": "A4",
        "fit": "Contain",
        "copies": 1,
    });
    let field_specs = vec![
        info_spec("file", "File", "viewer.field.file"),
        info_spec("dimensions", "Dimensions", "viewer.field.dimensions"),
        DialogFieldSpec {
            key: "printer".to_string(),
            label: "Printer Queue".to_string(),
            label_key: Some("viewer.print.printer".to_string()),
            kind: DialogFieldKind::Text,
            disabled: false,
        },
        DialogFieldSpec {
            key: "paper".to_string(),
            label: "Paper Size".to_string(),
            label_key: Some("viewer.print.paper".to_string()),
            kind: DialogFieldKind::Select { options: vec!["A4".into(), "Letter".into(), "A3".into()] },
            disabled: false,
        },
        DialogFieldSpec {
            key: "fit".to_string(),
            label: "Page Fit".to_string(),
            label_key: Some("viewer.print.fit".to_string()),
            kind: DialogFieldKind::LocalizedSelect {
                options: vec![
                    DialogChoice { value: "Contain".into(), label: "viewer.print.fit.contain".into() },
                    DialogChoice { value: "Cover".into(), label: "viewer.print.fit.cover".into() },
                    DialogChoice { value: "Actual".into(), label: "viewer.print.fit.actual".into() },
                ],
            },
            disabled: false,
        },
        DialogFieldSpec {
            key: "copies".to_string(),
            label: "Copies".to_string(),
            label_key: Some("viewer.print.copies".to_string()),
            kind: DialogFieldKind::Number { min: 1.0, max: 99.0, step: 1.0 },
            disabled: false,
        },
    ];
    let buttons = vec![
        DialogButton {
            id: "reset".to_string(),
            label: "Reset".to_string(),
            label_key: Some("ui.button.reset".to_string()),
            command_id: "ui.dialog.reset".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Left,
        },
        DialogButton {
            id: "confirm".to_string(),
            label: "Print".to_string(),
            label_key: Some("viewer.dialog.print.action".to_string()),
            command_id: "viewer.printSubmit".to_string(),
            params: Value::Null,
            use_dialog_fields: true,
            close_on_success: true,
            variant: ButtonVariant::Primary,
            slot: DialogButtonSlot::Right,
        },
        DialogButton {
            id: "cancel".to_string(),
            label: "Cancel".to_string(),
            label_key: Some("ui.button.cancel".to_string()),
            command_id: "ui.dialog.cancel".to_string(),
            params: Value::Null,
            use_dialog_fields: false,
            close_on_success: false,
            variant: ButtonVariant::Secondary,
            slot: DialogButtonSlot::Right,
        },
    ];

    let out = s.execute(CommandInvocation::new(
        "ui.dialog.open",
        json!({
            "kind": "print_image",
            "title": "Print Image",
            "title_key": "viewer.dialog.print.title",
            "confirm_command": "viewer.printSubmit",
            "fields": fields,
            "reset_fields": fields,
            "field_specs": field_specs,
            "buttons": buttons,
        }),
    ))?;
    Ok(out.data)
}

pub(crate) fn cmd_print_submit(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        #[serde(default)]
        printer: String,
        #[serde(default = "default_paper")]
        paper: String,
        #[serde(default = "default_fit")]
        fit: String,
        #[serde(default = "default_copies")]
        copies: f64,
        #[serde(default)]
        dry_run: bool,
    }

    let p: P = parse_params("viewer.printSubmit", params)?;
    let copies = (p.copies.round() as i64).clamp(1, 99) as u32;
    let img_path = {
        let v = s.slot::<ViewerState>()?;
        v.image.as_ref().map(|i| i.path.clone()).ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?
    };
    let file_name = img_path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
    let queue_label = if p.printer.trim().is_empty() { "System Default" } else { p.printer.trim() };

    let sent_to_cups = !p.dry_run
        && detect_default_cups_printer().is_some()
        && submit_cups_print(&img_path, queue_label, &p.paper, copies).is_ok();

    let msg = {
        let ui = s.slot::<UiState>()?;
        let key = if sent_to_cups { "viewer.print.sent" } else { "viewer.print.queued" };
        ui.tr(key)
            .replace("{file}", file_name)
            .replace("{printer}", queue_label)
            .replace("{paper}", &p.paper)
            .replace("{copies}", &copies.to_string())
    };
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));

    Ok(json!({
        "file": file_name,
        "printer": queue_label,
        "paper": p.paper,
        "fit": p.fit,
        "copies": copies,
        "cups_submitted": sent_to_cups,
    }))
}

fn info_spec(key: &str, label: &str, label_key: &str) -> DialogFieldSpec {
    DialogFieldSpec {
        key: key.to_string(),
        label: label.to_string(),
        label_key: Some(label_key.to_string()),
        kind: DialogFieldKind::Info,
        disabled: true,
    }
}

fn detect_default_cups_printer() -> Option<String> {
    let out = Command::new("lpstat").arg("-d").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let name = text.split(':').nth(1)?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn submit_cups_print(path: &Path, printer: &str, paper: &str, copies: u32) -> Result<()> {
    let mut cmd = Command::new("lp");
    if printer != "System Default" {
        cmd.arg("-d").arg(printer);
    }
    cmd.arg("-n").arg(copies.to_string()).arg("-o").arg(format!("media={paper}")).arg(path);
    let status = cmd.status().map_err(|e| EngineError::Failed(format!("failed to invoke lp: {e}")))?;
    if !status.success() {
        return Err(EngineError::Failed(format!("lp exited with {status}")));
    }
    Ok(())
}
