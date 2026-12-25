//! Freedesktop Trash specification helper & `viewer.trash` handler (`L2`, zero GUI).

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use photon_image_viewer_engine_core::registry::parse_params;
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::UiState;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::handlers::cmd_open_file;
use crate::state::{LoadStatus, ViewerState};

#[derive(Deserialize, Default)]
struct TrashParams {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    trash_dir: Option<String>,
}

/// Moves the active (or specified) image file to the system Trash and advances the playlist cleanly.
pub(crate) fn cmd_trash_active(s: &mut Session, params: &Value) -> Result<Value> {
    let p: TrashParams = parse_params("viewer.trash", params)?;
    let target = match p.path {
        Some(raw) => PathBuf::from(raw),
        None => {
            let v = s.slot::<ViewerState>()?;
            let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no active image to trash".to_string()))?;
            img.path.clone()
        }
    };
    if !target.exists() {
        return Err(EngineError::Failed(format!("file does not exist: {}", target.display())));
    }

    let trash_root = resolve_trash_dir(p.trash_dir.as_deref())?;
    let trashed_to = move_file_to_trash(&target, &trash_root)?;
    let trashed_name =
        target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| target.display().to_string());

    let (next_path, remaining, _epoch) = detach_trashed_entry(s, &target)?;
    if let Some(next) = next_path.as_ref() {
        cmd_open_file(s, &json!({ "path": next }))?;
    }

    let notice_msg = s.slot::<UiState>().map(|ui| ui.tr("viewer.trash.moved").replace("{file}", &trashed_name)).ok();
    if let Some(message) = notice_msg {
        let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": message })));
    }

    Ok(json!({
        "trashed": target,
        "trash_file": trashed_to,
        "next": next_path,
        "remaining": remaining,
    }))
}

fn detach_trashed_entry(s: &mut Session, target: &Path) -> Result<(Option<PathBuf>, usize, u64)> {
    let canon = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    let v = s.slot_mut::<ViewerState>()?;
    let removed_idx = v
        .playlist
        .iter()
        .position(|e| e.path == target || fs::canonicalize(&e.path).unwrap_or_else(|_| e.path.clone()) == canon);
    let idx_before = removed_idx.or(v.current_index).unwrap_or(0);
    if let Some(idx) = removed_idx {
        v.playlist.remove(idx);
    }
    v.playlist_epoch = v.playlist_epoch.saturating_add(1);
    let remaining = v.playlist.len();
    let next_path = if remaining == 0 {
        let _ = v.next_load_seq();
        v.image = None;
        v.load_status = LoadStatus::Idle;
        v.loading_path = None;
        v.load_error = None;
        v.current_index = None;
        v.zoom = 1.0;
        v.fit_mode = true;
        v.pan = [0.0, 0.0];
        v.rotation_deg = 0.0;
        v.playing = false;
        None
    } else {
        Some(v.playlist[idx_before.min(remaining - 1)].path.clone())
    };
    Ok((next_path, remaining, v.playlist_epoch))
}

/// Resolves the Trash base folder (`override` -> `PHOTON_IMAGE_VIEWER_TRASH_DIR` -> `$XDG_DATA_HOME/Trash` -> `~/.local/share/Trash`).
pub fn resolve_trash_dir(explicit: Option<&str>) -> Result<PathBuf> {
    if let Some(dir) = explicit.filter(|d| !d.trim().is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if let Ok(env_dir) = std::env::var("PHOTON_IMAGE_VIEWER_TRASH_DIR")
        && !env_dir.trim().is_empty()
    {
        return Ok(PathBuf::from(env_dir));
    }
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME")
        && !xdg_data.trim().is_empty()
    {
        return Ok(PathBuf::from(xdg_data).join("Trash"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Ok(PathBuf::from(home).join(".local/share/Trash"));
    }
    Err(EngineError::Failed("cannot locate user Trash directory".to_string()))
}

/// Moves `source` into `trash_root/{files,info}` writing a `.trashinfo` descriptor first.
pub fn move_file_to_trash(source: &Path, trash_root: &Path) -> Result<PathBuf> {
    let files_dir = trash_root.join("files");
    let info_dir = trash_root.join("info");
    fs::create_dir_all(&files_dir).map_err(|e| EngineError::Failed(format!("create Trash/files failed: {e}")))?;
    fs::create_dir_all(&info_dir).map_err(|e| EngineError::Failed(format!("create Trash/info failed: {e}")))?;

    let abs_source = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let file_name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "image".to_string());

    let (dest_file, info_file) = reserve_trash_slot(&files_dir, &info_dir, &file_name, &abs_source)?;
    if let Err(err) = relocate_file(source, &dest_file) {
        let _ = fs::remove_file(&info_file);
        return Err(EngineError::Failed(format!("failed moving {} to Trash: {err}", source.display())));
    }
    Ok(dest_file)
}

fn reserve_trash_slot(
    files_dir: &Path,
    info_dir: &Path,
    file_name: &str,
    abs_source: &Path,
) -> Result<(PathBuf, PathBuf)> {
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, Some(e)),
        _ => (file_name, None),
    };
    let timestamp = utc_iso8601_timestamp();
    let encoded_path = percent_encode_path(&abs_source.to_string_lossy());
    let body = format!("[Trash Info]\nPath={encoded_path}\nDeletionDate={timestamp}\n");

    for attempt in 0..10_000_u32 {
        let candidate = match (attempt, ext) {
            (0, _) => file_name.to_string(),
            (n, Some(e)) => format!("{stem}.{n}.{e}"),
            (n, None) => format!("{stem}.{n}"),
        };
        let dest_file = files_dir.join(&candidate);
        if dest_file.exists() {
            continue;
        }
        let info_file = info_dir.join(format!("{candidate}.trashinfo"));
        match OpenOptions::new().write(true).create_new(true).open(&info_file) {
            Ok(mut handle) => {
                if let Err(e) = handle.write_all(body.as_bytes()) {
                    let _ = fs::remove_file(&info_file);
                    return Err(EngineError::Failed(format!("failed writing trashinfo: {e}")));
                }
                return Ok((dest_file, info_file));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(EngineError::Failed(format!("failed creating trashinfo: {e}"))),
        }
    }
    Err(EngineError::Failed("exhausted Trash filename attempts".to_string()))
}

fn relocate_file(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst)?;
            fs::remove_file(src)
        }
    }
}

fn percent_encode_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        let keep = matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/');
        if keep {
            out.push(*byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn utc_iso8601_timestamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil-from-days algorithm in pure safe Rust.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}")
}
