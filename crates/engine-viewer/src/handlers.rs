use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use photon_image_viewer_codecs::{DecodeBudget, DecodedImageData, decode_file_with_budget, mime_from_extension};
use photon_image_viewer_engine_core::registry::{CommandSpec, Table, always_enabled, parse_params};
use photon_image_viewer_engine_core::{CommandInvocation, EngineError, Result, Session};
use photon_image_viewer_engine_ui::{IconId, UiState};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::export::{
    cmd_export_dialog, cmd_export_file, cmd_export_preview, cmd_print_dialog, cmd_print_submit, resolve_startup_path,
};
use crate::state::{AsyncDecodeHook, LoadStatus, LoadedImage, PlaylistEntry, ViewerState};

/// Enables non-blocking background decoding for `viewer.openFile` and filmstrip thumbnails.
pub fn enable_async_decode_with<S>(session: &Arc<Mutex<S>>, wake: Arc<dyn Fn() + Send + Sync>)
where
    S: std::ops::DerefMut<Target = Session> + Send + 'static,
{
    let weak = Arc::downgrade(session);
    if let Ok(mut guard) = session.lock() {
        install_async_hooks(
            &mut guard,
            move |apply| {
                if let Some(sess_arc) = weak.upgrade()
                    && let Ok(mut g) = sess_arc.lock()
                {
                    apply(&mut g);
                }
            },
            wake,
        );
    }
}

/// Enables non-blocking background decoding directly on a core [`Session`].
pub fn enable_async_decode(session: &Arc<Mutex<Session>>, wake: Arc<dyn Fn() + Send + Sync>) {
    let weak = Arc::downgrade(session);
    if let Ok(mut guard) = session.lock() {
        install_async_hooks(
            &mut guard,
            move |apply| {
                if let Some(sess_arc) = weak.upgrade()
                    && let Ok(mut g) = sess_arc.lock()
                {
                    apply(&mut g);
                }
            },
            wake,
        );
    }
}

fn install_async_hooks<F>(session: &mut Session, with_session: F, wake: Arc<dyn Fn() + Send + Sync>)
where
    F: Fn(&mut dyn FnMut(&mut Session)) + Send + Sync + 'static,
{
    let shared_fn = Arc::new(with_session);
    let decode_fn = Arc::clone(&shared_fn);
    let scan_fn = shared_fn;
    let wake_decode = Arc::clone(&wake);
    let wake_scan = wake;
    if let Ok(slot) = session.slot_mut::<AsyncDecodeHook>() {
        slot.dispatcher = Some(build_async_hook(decode_fn, wake_decode));
        slot.scan_dispatcher = Some(build_scan_hook(scan_fn, wake_scan));
    }
}

fn build_async_hook(
    with_session: Arc<impl Fn(&mut dyn FnMut(&mut Session)) + Send + Sync + 'static>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Arc<dyn Fn(u64, PathBuf) + Send + Sync> {
    Arc::new(move |seq: u64, path: PathBuf| {
        let with_fn = Arc::clone(&with_session);
        let wake_cb = Arc::clone(&wake);
        std::thread::spawn(move || {
            let decoded = decode_file_with_budget(&path, &DecodeBudget::default());
            with_fn(&mut |s| commit_async_decode(s, seq, &path, decoded_clone_err(&decoded)));
            wake_cb();
        });
    })
}

fn build_scan_hook(
    with_session: Arc<impl Fn(&mut dyn FnMut(&mut Session)) + Send + Sync + 'static>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Arc<dyn Fn(u64, PathBuf) + Send + Sync> {
    Arc::new(move |seq: u64, path: PathBuf| {
        let with_fn = Arc::clone(&with_session);
        let wake_cb = Arc::clone(&wake);
        std::thread::spawn(move || {
            let playlist = scan_sibling_images(&path);
            let current_index = find_playlist_index(&playlist, &path);
            with_fn(&mut |s| {
                commit_async_scan(s, seq, &path, playlist.clone(), current_index);
            });
            wake_cb();
        });
    })
}

fn commit_async_scan(
    session: &mut Session,
    seq: u64,
    path: &Path,
    playlist: Vec<PlaylistEntry>,
    current_index: Option<usize>,
) {
    if let Ok(v) = session.slot_mut::<ViewerState>() {
        if v.load_seq != seq {
            return;
        }
        let still_active = v.loading_path.as_deref() == Some(path) || v.image.as_ref().is_some_and(|i| i.path == path);
        if !still_active {
            return;
        }
        if v.playlist != playlist {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
            v.playlist = playlist;
        }
        v.current_index = current_index;
    }
    if let Ok(ui) = session.slot_mut::<UiState>() {
        ui.revision = ui.revision.saturating_add(1);
    }
    session.bump_revision();
}

fn decoded_clone_err(res: &Result<DecodedImageData>) -> Result<DecodedImageData> {
    match res {
        Ok(d) => Ok(DecodedImageData {
            name: d.name.clone(),
            mime_type: d.mime_type.clone(),
            width: d.width,
            height: d.height,
            overview_width: d.overview_width,
            overview_height: d.overview_height,
            overview_rgba8: Arc::clone(&d.overview_rgba8),
            pyramid: d.pyramid.clone(),
        }),
        Err(e) => Err(EngineError::Failed(e.to_string())),
    }
}

fn commit_async_decode(session: &mut Session, seq: u64, path: &Path, decoded: Result<DecodedImageData>) {
    if let Ok(v) = session.slot_mut::<ViewerState>() {
        if v.load_seq != seq {
            return;
        }
        match decoded {
            Ok(data) => {
                let generation = v.next_gen();
                v.image = Some(LoadedImage {
                    path: path.to_path_buf(),
                    name: data.name,
                    mime_type: data.mime_type,
                    width: data.width,
                    height: data.height,
                    overview_width: data.overview_width,
                    overview_height: data.overview_height,
                    rgba8: data.overview_rgba8,
                    pyramid: data.pyramid,
                    generation,
                });
                v.load_status = LoadStatus::Ready;
                v.load_error = None;
                v.loading_path = None;
                v.fit_mode = true;
                v.pan = [0.0, 0.0];
                v.rotation_deg = 0.0;
            }
            Err(err) => {
                v.image = None;
                v.load_status = LoadStatus::Error;
                v.load_error = Some(err.to_string());
                v.loading_path = None;
            }
        }
    }
    crate::extra_tools::reset_extra_tool_states(session);
    crate::extra_tools::sync_extra_tool_activation(session);
    if let Ok(ui) = session.slot_mut::<UiState>() {
        ui.revision = ui.revision.saturating_add(1);
    }
    session.bump_revision();
}

/// Returns the viewer command table.
pub fn viewer_table() -> Table {
    ("engine-viewer", || {
        let mut specs = file_and_dialog_specs();
        specs.extend(transform_and_nav_specs());
        specs
    })
}

fn single_view_mode(s: &Session) -> std::result::Result<(), String> {
    if s.slot::<ViewerState>().is_ok_and(|v| v.view_mode == crate::view_mode::ViewMode::Single) {
        Ok(())
    } else {
        Err("editing is only available in single-page view mode".to_string())
    }
}

fn has_image(s: &Session) -> std::result::Result<(), String> {
    match s.slot::<ViewerState>() {
        Ok(v) if v.image.is_some() => Ok(()),
        _ => Err("no image loaded".to_string()),
    }
}

fn has_playlist_nav(s: &Session) -> std::result::Result<(), String> {
    match s.slot::<ViewerState>() {
        Ok(v) if v.playlist.len() > 1 => Ok(()),
        _ => Err("need at least 2 images in folder".to_string()),
    }
}

fn file_and_dialog_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "viewer.openFile",
            label: "Open Image File",
            summary: "Validate image MIME type, decode RGBA8 pixels, and load folder playlist",
            params_schema: json!({ "type": "object", "required": ["path"], "properties": { "path": { "type": "string" } } }),
            enabled: always_enabled,
            run: cmd_open_file,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.openRequest",
            label: "Open",
            summary: "Request opening an image via file picker (GUI) or open dialog",
            params_schema: json!({ "type": "object", "properties": { "force": { "type": "boolean" } } }),
            enabled: always_enabled,
            run: |s, params| {
                #[derive(Deserialize, Default)]
                struct P {
                    #[serde(default)]
                    force: bool,
                }
                let p: P = parse_params("viewer.openRequest", params)?;
                if !p.force
                    && let Some(prompted) =
                        crate::extra_tools::prompt_unsaved_if_needed(s, "viewer.openRequest", json!({ "force": true }))?
                {
                    return Ok(prompted);
                }
                let seq = {
                    let v = s.slot_mut::<ViewerState>()?;
                    v.open_request_seq = v.open_request_seq.saturating_add(1);
                    v.open_request_seq
                };
                Ok(json!({ "open_request_seq": seq }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.export",
            label: "Export",
            summary: "Open Export dialog to save image to PNG/JPEG/WebP/BMP/TIFF",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: cmd_export_dialog,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.exportPreview",
            label: "Preview Export Output",
            summary: "Sync export output path extension when format changes",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: cmd_export_preview,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.exportFile",
            label: "Export File",
            summary: "Encode and write the active image to disk",
            params_schema: json!({
                "type": "object",
                "required": ["output"],
                "properties": {
                    "output": { "type": "string" },
                    "format": { "type": "string", "enum": ["png", "jpeg", "webp", "bmp", "tiff", "pdf"] },
                    "quality": { "type": "number" },
                    "bake_rotation": { "type": "boolean" }
                }
            }),
            enabled: has_image,
            run: cmd_export_file,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.print",
            label: "Print",
            summary: "Open separated Print dialog for the active image",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: cmd_print_dialog,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.printSubmit",
            label: "Submit Print",
            summary: "Submit print job parameters to system printer or preview notice",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: cmd_print_submit,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.about.open",
            label: "About Photon Image Viewer",
            summary: "Show the build version, license and source repository",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: crate::about::open,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.help",
            label: "Help",
            summary: "Open Help dialog describing viewer controls and CLI commands",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: cmd_help_dialog,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.copyImage",
            label: "Copy Image",
            summary: "Copy active image content to the system clipboard",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: cmd_copy_image,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.copyPath",
            label: "Copy Path",
            summary: "Push active image path notice for clipboard integration",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: cmd_copy_path,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.openWith",
            label: "Open With",
            summary: "Open the active image with another application via the OS Open With chooser",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: crate::external::cmd_open_with,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.editWithEditor",
            label: "Edit with Editor",
            summary: "Open the active image in the external editor configured in Settings",
            params_schema: json!({
                "type": "object",
                "properties": {
                    "editor": { "type": "string" },
                    "dry_run": { "type": "boolean" }
                }
            }),
            enabled: has_image,
            run: crate::external::cmd_edit_with_editor,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.inspect",
            label: "Inspect Viewer",
            summary: "Inspect active image metadata, MIME type, zoom, pan, and rotation",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: cmd_inspect,
            journal: false,
            undoable: false,
        },
    ]
}

fn transform_and_nav_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "viewer.zoom.in",
            label: "Zoom In",
            summary: "Zoom in by 1.25x",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: |s, _| adjust_zoom(s, 1.25),
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.zoom.out",
            label: "Zoom Out",
            summary: "Zoom out by 0.8x",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: |s, _| adjust_zoom(s, 0.8),
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.zoom.step",
            label: "Zoom Step",
            summary: "Adjust zoom smoothly from normalized scroll delta with optional cursor anchor",
            params_schema: json!({
                "type": "object",
                "required": ["delta"],
                "properties": {
                    "delta": { "type": "number" },
                    "canvas_size": { "type": "array", "items": { "type": "number" } },
                    "anchor": { "type": "array", "items": { "type": "number" } }
                }
            }),
            enabled: has_image,
            run: cmd_zoom_step,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.zoom.actual",
            label: "100%",
            summary: "Set zoom to 100% (1:1 pixels)",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: |s, _| {
                let v = s.slot_mut::<ViewerState>()?;
                v.fit_mode = false;
                v.zoom = 1.0;
                Ok(json!({ "zoom": v.zoom, "fit_mode": v.fit_mode }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.zoom.fit",
            label: "Fit",
            summary: "Fit image inside viewport and reset pan",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: |s, _| {
                let v = s.slot_mut::<ViewerState>()?;
                v.fit_mode = true;
                v.pan = [0.0, 0.0];
                Ok(json!({ "fit_mode": true }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.pan.by",
            label: "Pan",
            summary: "Pan image canvas by (dx, dy) pixels",
            params_schema: json!({
                "type": "object",
                "required": ["dx", "dy"],
                "properties": {
                    "dx": { "type": "number" },
                    "dy": { "type": "number" },
                    "canvas_size": { "type": "array", "items": { "type": "number" } }
                }
            }),
            enabled: has_image,
            run: cmd_pan_by,
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.nav.prev",
            label: "Prev",
            summary: "Open previous image in folder",
            params_schema: json!({ "type": "object", "properties": { "force": { "type": "boolean" } } }),
            enabled: has_playlist_nav,
            run: |s, params| {
                #[derive(Deserialize, Default)]
                struct P {
                    #[serde(default)]
                    force: bool,
                }
                let p: P = parse_params("viewer.nav.prev", params)?;
                if !p.force
                    && let Some(prompted) =
                        crate::extra_tools::prompt_unsaved_if_needed(s, "viewer.nav.prev", json!({ "force": true }))?
                {
                    return Ok(prompted);
                }
                step_playlist(s, -1)
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.nav.next",
            label: "Next",
            summary: "Open next image in folder",
            params_schema: json!({ "type": "object", "properties": { "force": { "type": "boolean" } } }),
            enabled: has_playlist_nav,
            run: |s, params| {
                #[derive(Deserialize, Default)]
                struct P {
                    #[serde(default)]
                    force: bool,
                }
                let p: P = parse_params("viewer.nav.next", params)?;
                if !p.force
                    && let Some(prompted) =
                        crate::extra_tools::prompt_unsaved_if_needed(s, "viewer.nav.next", json!({ "force": true }))?
                {
                    return Ok(prompted);
                }
                step_playlist(s, 1)
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.nav.select",
            label: "Select Playlist Image",
            summary: "Open image at playlist index",
            params_schema: json!({
                "type": "object",
                "required": ["index"],
                "properties": { "index": { "type": "integer" }, "force": { "type": "boolean" } }
            }),
            enabled: has_image,
            run: cmd_nav_select,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.slideshow.toggle",
            label: "Play",
            summary: "Toggle slideshow play/pause",
            params_schema: json!({ "type": "object" }),
            enabled: has_playlist_nav,
            run: cmd_slideshow_toggle,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.slideshow.tick",
            label: "Slideshow Tick",
            summary: "Advance slideshow if playing",
            params_schema: json!({ "type": "object" }),
            enabled: has_playlist_nav,
            run: |s, _| {
                let playing = s.slot::<ViewerState>()?.playing;
                if playing { step_playlist(s, 1) } else { Ok(json!({ "playing": false })) }
            },
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.rotate.right",
            label: "Rotate R",
            summary: "Rotate image 90 degrees clockwise",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: |s, _| rotate_by(s, 90.0),
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.rotate.left",
            label: "Rotate L",
            summary: "Rotate image 90 degrees counter-clockwise",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: |s, _| rotate_by(s, -90.0),
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.rotate.reset",
            label: "0°",
            summary: "Reset rotation angle to 0 degrees",
            params_schema: json!({ "type": "object" }),
            enabled: has_image,
            run: |s, _| {
                let v = s.slot_mut::<ViewerState>()?;
                v.rotation_deg = 0.0;
                Ok(json!({ "rotation_deg": 0.0 }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.filmstrip.toggle",
            label: "Film Strip",
            summary: "Toggle bottom film strip visibility",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |s, _| {
                let v = s.slot_mut::<ViewerState>()?;
                v.filmstrip = !v.filmstrip;
                Ok(json!({ "filmstrip": v.filmstrip }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.fullscreen.toggle",
            label: "Full Screen",
            summary: "Toggle fullscreen window mode",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |s, _| {
                let v = s.slot_mut::<ViewerState>()?;
                v.fullscreen = !v.fullscreen;
                Ok(json!({ "fullscreen": v.fullscreen }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.extraTools.toggle",
            label: "Extra Tools",
            summary: "Toggle right-hand Extra Tools sidebar visibility",
            params_schema: json!({ "type": "object", "properties": { "force": { "type": "boolean" } } }),
            enabled: single_view_mode,
            run: crate::extra_tools::cmd_extra_tools_toggle,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.extraTools.select",
            label: "Select Extra Tool",
            summary: "Select the active tool in the Extra Tools sidebar",
            params_schema: json!({
                "type": "object",
                "required": ["tool"],
                "properties": {
                    "tool": {
                        "type": "string",
                        "enum": [
                            "transform",
                            "crop",
                            "resize",
                            "denoise",
                            "color_adjustments",
                            "ai_bg_remover",
                            "ai_watermark_remover",
                            "gemini_logo_remover"
                        ]
                    },
                    "force": { "type": "boolean" }
                }
            }),
            enabled: single_view_mode,
            run: crate::extra_tools::cmd_extra_tools_select,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.extraTools.resolveUnsaved",
            label: "Resolve Unsaved Extra Tool Changes",
            summary: "Save or discard unsaved Extra Tool changes and continue the pending action",
            params_schema: json!({
                "type": "object",
                "required": ["action", "next_command"],
                "properties": {
                    "action": { "type": "string", "enum": ["save", "discard"] },
                    "next_command": { "type": "string" },
                    "next_params": { "type": "object" }
                }
            }),
            enabled: always_enabled,
            run: crate::extra_tools::cmd_resolve_unsaved,
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "viewer.trash",
            label: "Move to Trash",
            summary: "Move active image file to system Trash",
            params_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "trash_dir": { "type": "string" }
                }
            }),
            enabled: has_image,
            run: crate::trash::cmd_trash_active,
            journal: true,
            undoable: false,
        },
    ]
}

fn cmd_slideshow_toggle(s: &mut Session, _: &Value) -> Result<Value> {
    let playing = {
        let v = s.slot_mut::<ViewerState>()?;
        v.playing = !v.playing;
        v.playing
    };
    if let Ok(ui) = s.slot_mut::<UiState>()
        && let Some(ctrl) = ui.controls.get_mut("viewer.slideshow.toggle")
    {
        ctrl.label = if playing { "Pause".to_string() } else { "Play".to_string() };
        ctrl.label_key =
            Some(if playing { "viewer.ctrl.slideshow.pause" } else { "viewer.ctrl.slideshow.play" }.to_string());
        ctrl.icon = Some(if playing { IconId::Pause } else { IconId::Play });
    }
    Ok(json!({ "playing": playing }))
}

pub(crate) fn cmd_open_file(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        path: String,
    }
    let p: P = parse_params("viewer.openFile", params)?;
    let path = resolve_startup_path(&PathBuf::from(&p.path));

    let hooks = s.slot::<AsyncDecodeHook>().ok().cloned().unwrap_or_default();
    if let Some(dispatcher) = hooks.dispatcher {
        let (seq, already_in_playlist) = {
            let v = s.slot_mut::<ViewerState>()?;
            let seq = v.next_load_seq();
            let existing_idx = find_playlist_index_fast(&v.playlist, &path);
            let in_playlist = existing_idx.is_some();
            if let Some(idx) = existing_idx {
                v.current_index = Some(idx);
            } else {
                let single_entry = single_playlist_entry(&path);
                let new_list: Vec<PlaylistEntry> = single_entry.into_iter().collect();
                if v.playlist != new_list {
                    v.playlist_epoch = v.playlist_epoch.saturating_add(1);
                    v.playlist = new_list;
                }
                v.current_index = if v.playlist.is_empty() { None } else { Some(0) };
            }
            v.load_status = LoadStatus::Loading;
            v.loading_path = Some(path.clone());
            v.load_error = None;
            (seq, in_playlist)
        };
        // Start image decode BEFORE scanning sibling directory entries so first frame has 0 directory-scan wait.
        dispatcher(seq, path.clone());
        if !already_in_playlist && let Some(scan_dispatcher) = hooks.scan_dispatcher {
            scan_dispatcher(seq, path);
        }
        return Ok(json!({ "status": "loading", "load_seq": seq }));
    }

    let playlist = scan_sibling_images(&path);
    let current_index = find_playlist_index(&playlist, &path);

    let data = decode_file_with_budget(&path, &DecodeBudget::default())?;
    let name = data.name.clone();
    let mime = data.mime_type.clone();
    let width = data.width;
    let height = data.height;
    let tiled = data.pyramid.is_some();

    let generation = {
        let v = s.slot_mut::<ViewerState>()?;
        let generation = v.next_gen();
        let _ = v.next_load_seq();
        if v.playlist != playlist {
            v.playlist_epoch = v.playlist_epoch.saturating_add(1);
            v.playlist = playlist;
        }
        v.image = Some(LoadedImage {
            path,
            name: data.name,
            mime_type: data.mime_type,
            width,
            height,
            overview_width: data.overview_width,
            overview_height: data.overview_height,
            rgba8: data.overview_rgba8,
            pyramid: data.pyramid,
            generation,
        });
        v.load_status = LoadStatus::Ready;
        v.loading_path = None;
        v.load_error = None;
        v.current_index = current_index;
        v.fit_mode = true;
        v.pan = [0.0, 0.0];
        v.rotation_deg = 0.0;
        generation
    };
    crate::extra_tools::reset_extra_tool_states(s);
    crate::extra_tools::sync_extra_tool_activation(s);

    Ok(json!({
        "name": name,
        "mime_type": mime,
        "width": width,
        "height": height,
        "tiled": tiled,
        "generation": generation,
    }))
}

fn single_playlist_entry(path: &Path) -> Option<PlaylistEntry> {
    let mime = mime_from_extension(path)?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some(PlaylistEntry { path: path.to_path_buf(), name, mime_type: mime.to_string() })
}

fn find_playlist_index_fast(playlist: &[PlaylistEntry], path: &Path) -> Option<usize> {
    playlist.iter().position(|e| e.path == path)
}

fn find_playlist_index(playlist: &[PlaylistEntry], path: &Path) -> Option<usize> {
    if let Some(exact) = find_playlist_index_fast(playlist, path) {
        return Some(exact);
    }
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    playlist.iter().position(|e| fs::canonicalize(&e.path).unwrap_or_else(|_| e.path.clone()) == canon)
}

fn scan_sibling_images(path: &Path) -> Vec<PlaylistEntry> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let Ok(rd) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut entries: Vec<PlaylistEntry> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter_map(|p| {
            let mime = mime_from_extension(&p)?;
            let name = p.file_name()?.to_string_lossy().into_owned();
            Some(PlaylistEntry { path: p, name, mime_type: mime.to_string() })
        })
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    entries
}

fn step_playlist(s: &mut Session, delta: isize) -> Result<Value> {
    let next_path = {
        let v = s.slot::<ViewerState>()?;
        let len = v.playlist.len();
        if len == 0 {
            return Err(EngineError::Failed("playlist is empty".to_string()));
        }
        let cur = v.current_index.unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        v.playlist[next].path.to_string_lossy().into_owned()
    };
    cmd_open_file(s, &json!({ "path": next_path }))
}

fn cmd_nav_select(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        index: usize,
        #[serde(default)]
        force: bool,
    }
    let p: P = parse_params("viewer.nav.select", params)?;
    if !p.force
        && let Some(prompted) = crate::extra_tools::prompt_unsaved_if_needed(
            s,
            "viewer.nav.select",
            json!({ "index": p.index, "force": true }),
        )?
    {
        return Ok(prompted);
    }
    let path = {
        let v = s.slot::<ViewerState>()?;
        v.playlist
            .get(p.index)
            .map(|e| e.path.to_string_lossy().into_owned())
            .ok_or_else(|| EngineError::Failed(format!("playlist index {} out of range", p.index)))?
    };
    cmd_open_file(s, &json!({ "path": path }))
}

fn apply_zoom_factor(
    s: &mut Session,
    factor: f32,
    canvas_size: Option<[f32; 2]>,
    anchor: Option<[f32; 2]>,
) -> Result<Value> {
    let v = s.slot_mut::<ViewerState>()?;
    if let Some([w, h]) = canvas_size
        && w > 1.0
        && h > 1.0
    {
        v.last_canvas_size = [w, h];
    }
    let [cw, ch] = v.last_canvas_size;
    let z0 = v.effective_zoom(cw, ch);
    let z1 = (z0 * factor).clamp(0.05, 32.0);
    v.fit_mode = false;
    v.zoom = z1;

    if z0 > f32::EPSILON {
        let ratio = z1 / z0;
        if let Some([ax, ay]) = anchor {
            let cx = cw * 0.5;
            let cy = ch * 0.5;
            let rel_x = ax - (cx + v.pan[0]);
            let rel_y = ay - (cy + v.pan[1]);
            v.pan[0] = ax - cx - rel_x * ratio;
            v.pan[1] = ay - cy - rel_y * ratio;
        } else {
            v.pan[0] *= ratio;
            v.pan[1] *= ratio;
        }
    }
    v.clamp_pan(cw, ch);
    Ok(json!({ "zoom": v.zoom, "fit_mode": v.fit_mode, "pan": v.pan }))
}

fn adjust_zoom(s: &mut Session, factor: f32) -> Result<Value> {
    apply_zoom_factor(s, factor, None, None)
}

fn cmd_zoom_step(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        delta: f32,
        #[serde(default)]
        canvas_size: Option<[f32; 2]>,
        #[serde(default)]
        anchor: Option<[f32; 2]>,
    }
    let p: P = parse_params("viewer.zoom.step", params)?;
    let steps = (p.delta / 50.0).clamp(-4.0, 4.0);
    let factor = 1.12_f32.powf(steps);
    apply_zoom_factor(s, factor, p.canvas_size, p.anchor)
}

fn cmd_pan_by(s: &mut Session, params: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct P {
        dx: f32,
        dy: f32,
        #[serde(default)]
        canvas_size: Option<[f32; 2]>,
    }
    let p: P = parse_params("viewer.pan.by", params)?;
    let v = s.slot_mut::<ViewerState>()?;
    if let Some([w, h]) = p.canvas_size
        && w > 1.0
        && h > 1.0
    {
        v.last_canvas_size = [w, h];
    }
    let [cw, ch] = v.last_canvas_size;
    v.pan[0] += p.dx;
    v.pan[1] += p.dy;
    v.clamp_pan(cw, ch);
    Ok(json!({ "pan": v.pan }))
}

fn rotate_by(s: &mut Session, deg: f32) -> Result<Value> {
    let v = s.slot_mut::<ViewerState>()?;
    v.rotation_deg = (v.rotation_deg + deg).rem_euclid(360.0);
    Ok(json!({ "rotation_deg": v.rotation_deg }))
}

fn cmd_copy_image(s: &mut Session, _: &Value) -> Result<Value> {
    let (w, h) = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        let turns = ((v.rotation_deg.round() as i32).rem_euclid(360) / 90) % 2;
        if turns == 1 { (img.height, img.width) } else { (img.width, img.height) }
    };
    let msg = {
        let ui = s.slot::<UiState>()?;
        ui.tr("viewer.copy_image.done").replace("{w}", &w.to_string()).replace("{h}", &h.to_string())
    };
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));
    Ok(json!({ "width": w, "height": h }))
}

fn cmd_copy_path(s: &mut Session, _: &Value) -> Result<Value> {
    let path_str = {
        let v = s.slot::<ViewerState>()?;
        let img = v.image.as_ref().ok_or_else(|| EngineError::Failed("no image loaded".to_string()))?;
        img.path.to_string_lossy().into_owned()
    };
    let msg = {
        let ui = s.slot::<UiState>()?;
        ui.tr("viewer.copy_path.done").replace("{path}", &path_str)
    };
    let _ = s.execute(CommandInvocation::new("ui.notice.push", json!({ "message": msg })));
    Ok(json!({ "path": path_str }))
}

fn cmd_help_dialog(s: &mut Session, _: &Value) -> Result<Value> {
    let (mouse_info, toolbar_info) = {
        let ui = s.slot::<UiState>()?;
        (ui.tr("viewer.help.mouse"), ui.tr("viewer.help.toolbar"))
    };
    let out = s.execute(CommandInvocation::new(
        "ui.dialog.open",
        json!({
            "kind": "help",
            "title": "Help — Controls & CLI",
            "title_key": "viewer.dialog.help.title",
            "confirm_command": "ui.notice.clear",
            "fields": {
                "mouse": mouse_info,
                "toolbar": toolbar_info,
                "cli": "photon-image-viewer-cli --attach 127.0.0.1:7878 run viewer.zoom.in"
            },
            "field_specs": [
                { "key": "mouse", "label": "Mouse", "label_key": "viewer.field.mouse", "kind": { "kind": "info" }, "disabled": true },
                { "key": "toolbar", "label": "Toolbar", "label_key": "viewer.field.toolbar", "kind": { "kind": "info" }, "disabled": true },
                { "key": "cli", "label": "CLI", "label_key": "viewer.field.cli", "kind": { "kind": "info" }, "disabled": true }
            ]
        }),
    ))?;
    Ok(out.data)
}

fn cmd_inspect(s: &mut Session, _: &Value) -> Result<Value> {
    let v = s.slot::<ViewerState>()?;
    let img = v.image.as_ref().map(|i| {
        json!({
            "path": i.path,
            "name": i.name,
            "mime_type": i.mime_type,
            "width": i.width,
            "height": i.height,
            "overview_width": i.overview_width,
            "overview_height": i.overview_height,
            "tiled": i.pyramid.is_some(),
            "generation": i.generation,
        })
    });
    Ok(json!({
        "image": img,
        "load_status": v.load_status,
        "load_error": v.load_error,
        "playlist_len": v.playlist.len(),
        "current_index": v.current_index,
        "zoom": v.zoom,
        "fit_mode": v.fit_mode,
        "pan": v.pan,
        "rotation_deg": v.rotation_deg,
        "playing": v.playing,
        "filmstrip": v.filmstrip,
        "fullscreen": v.fullscreen,
        "extra_tools_open": v.extra_tools_open,
        "extra_tool": v.extra_tool.as_str(),
    }))
}
