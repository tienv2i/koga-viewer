//! External application launch handlers (`viewer.openWith` and `viewer.editWithEditor`, `L2`, zero GUI).

use std::path::Path;
use std::process::{Command, Stdio};

use photon_image_viewer_engine_core::registry::parse_params;
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::{SettingsSlot, UiState};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::state::ViewerState;

/// Requests the GUI shell to open the OS native "Open With" chooser for the active image.
pub(crate) fn cmd_open_with(s: &mut Session, _params: &Value) -> Result<Value> {
    let (path, seq) = {
        let v = s.slot_mut::<ViewerState>()?;
        let path = v
            .image
            .as_ref()
            .map(|i| i.path.clone())
            .ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        v.open_with_request_seq = v.open_with_request_seq.saturating_add(1);
        (path, v.open_with_request_seq)
    };
    Ok(json!({
        "path": path,
        "open_with_request_seq": seq,
    }))
}

/// Launches the active image in the configured external editor (or opens Settings if unset).
pub(crate) fn cmd_edit_with_editor(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize, Default)]
    struct P {
        #[serde(default)]
        editor: Option<String>,
        #[serde(default)]
        dry_run: bool,
    }
    let p: P = parse_params("viewer.editWithEditor", params)?;
    let img_path = {
        let v = s.slot::<ViewerState>()?;
        v.image.as_ref().map(|i| i.path.clone()).ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?
    };

    let editor_raw = p
        .editor
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty())
        .or_else(|| {
            s.slot::<SettingsSlot>()
                .ok()
                .map(|slot| slot.settings.external_editor.trim().to_string())
                .filter(|e| !e.is_empty())
        })
        .unwrap_or_default();

    if editor_raw.is_empty() {
        let msg = s.slot::<UiState>()?.tr("viewer.edit_with.not_configured");
        let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));
        let _ = s.execute(CommandInvocation::new("settings.open", json!({})));
        return Ok(json!({
            "launched": false,
            "configured": false,
            "opened_settings": true,
            "path": img_path,
        }));
    }

    let Some((program, args)) = parse_editor_command(&editor_raw) else {
        return Err(EngineError::InvalidParams {
            command: "viewer.editWithEditor".to_string(),
            message: format!("invalid external editor command `{editor_raw}`"),
        });
    };

    if !p.dry_run
        && let Err(err) = spawn_external_editor(&program, &args, &img_path)
    {
        let msg = s
            .slot::<UiState>()?
            .tr("viewer.edit_with.failed")
            .replace("{editor}", &editor_display_name(&program))
            .replace("{error}", &err);
        let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));
        return Err(EngineError::Failed(format!("failed to launch `{program}`: {err}")));
    }

    let file_name = img_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| img_path.display().to_string());
    let editor_name = editor_display_name(&program);
    let msg = s
        .slot::<UiState>()?
        .tr("viewer.edit_with.launched")
        .replace("{file}", &file_name)
        .replace("{editor}", &editor_name);
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));

    Ok(json!({
        "launched": !p.dry_run,
        "configured": true,
        "editor": editor_raw,
        "program": program,
        "args": args,
        "path": img_path,
    }))
}

fn editor_display_name(program: &str) -> String {
    Path::new(program)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| program.to_string())
}

/// Parses an external editor setting into `(program, args)`.
///
/// If the full string points to an existing path on disk (for example a path containing spaces
/// picked via file chooser), it is treated directly as the executable path. Otherwise tokens are
/// split on ASCII whitespace with simple single/double quote support.
pub fn parse_editor_command(raw: &str) -> Option<(String, Vec<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if Path::new(trimmed).exists() {
        return Some((trimmed.to_string(), Vec::new()));
    }
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in trimmed.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch.is_ascii_whitespace() => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    let mut iter = parts.into_iter();
    let program = iter.next()?;
    Some((program, iter.collect()))
}

fn spawn_external_editor(program: &str, args: &[String], image_path: &Path) -> std::result::Result<(), String> {
    let mut cmd = build_editor_command(program, args, image_path);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn build_editor_command(program: &str, args: &[String], image_path: &Path) -> Command {
    #[cfg(target_os = "macos")]
    if args.is_empty() && program.ends_with(".app") {
        let mut cmd = Command::new("open");
        cmd.arg("-a").arg(program).arg(image_path);
        return cmd;
    }
    #[cfg(target_os = "linux")]
    if args.is_empty() && program.ends_with(".desktop") {
        let mut cmd = Command::new("gio");
        cmd.arg("launch").arg(program).arg(image_path);
        return cmd;
    }
    let mut cmd = Command::new(program);
    cmd.args(args).arg(image_path);
    cmd
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use photon_image_viewer_engine_core::registry::Install;

    #[test]
    fn parse_editor_command_handles_simple_args_and_quotes() {
        assert_eq!(parse_editor_command("gimp"), Some(("gimp".to_string(), vec![])));
        assert_eq!(
            parse_editor_command("flatpak run org.gimp.GIMP"),
            Some(("flatpak".to_string(), vec!["run".to_string(), "org.gimp.GIMP".to_string()]))
        );
        assert_eq!(
            parse_editor_command("\"/opt/My Editor/bin\" --new-window"),
            Some(("/opt/My Editor/bin".to_string(), vec!["--new-window".to_string()]))
        );
        assert_eq!(parse_editor_command("   "), None);
    }

    #[test]
    fn open_with_and_edit_with_editor_behave_deterministically_headlessly() -> Result<()> {
        let mut install = Install::new();
        photon_image_viewer_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut session = Session::from_install(install);

        // Disabled when no image is loaded.
        assert!(session.execute(CommandInvocation::new("viewer.openWith", json!({}))).is_err());
        assert!(session.execute(CommandInvocation::new("viewer.editWithEditor", json!({ "dry_run": true }))).is_err());

        // Inject a synthetic loaded image.
        {
            let v = session.slot_mut::<ViewerState>()?;
            v.image = Some(crate::LoadedImage {
                path: PathBuf::from("/tmp/sample.png"),
                name: "sample.png".to_string(),
                mime_type: "image/png".to_string(),
                width: 4,
                height: 4,
                overview_width: 4,
                overview_height: 4,
                rgba8: std::sync::Arc::new(vec![255; 4 * 4 * 4]),
                pyramid: None,
                generation: 1,
            });
        }

        // Open With bumps sequence and returns active path.
        let ow = session.execute(CommandInvocation::new("viewer.openWith", json!({})))?;
        assert_eq!(ow.data["open_with_request_seq"], json!(1));
        assert_eq!(ow.data["path"], json!("/tmp/sample.png"));

        // Edit With Editor when unconfigured opens Settings dialog and pushes notice.
        let unset = session.execute(CommandInvocation::new("viewer.editWithEditor", json!({ "dry_run": true })))?;
        assert_eq!(unset.data["configured"], json!(false));
        assert_eq!(unset.data["opened_settings"], json!(true));
        assert_eq!(session.slot::<UiState>()?.dialogs.len(), 1);
        assert_eq!(session.slot::<UiState>()?.dialogs[0].kind, "app_settings");

        // Configure external editor via settings.apply and invoke dry_run.
        session.execute(CommandInvocation::new("settings.apply", json!({ "external_editor": "krita --nosplash" })))?;
        let run = session.execute(CommandInvocation::new("viewer.editWithEditor", json!({ "dry_run": true })))?;
        assert_eq!(run.data["configured"], json!(true));
        assert_eq!(run.data["program"], json!("krita"));
        assert_eq!(run.data["args"], json!(["--nosplash"]));
        Ok(())
    }
}
