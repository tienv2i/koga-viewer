use std::path::PathBuf;
use std::sync::Arc;

use photon_image_viewer_engine::{
    AppConfig, AppSettings, CommandInvocation, CommandSource, DialogButtonSlot, EngineError, LoadedImage, Locale,
    Session, SettingsSlot, StartupWindowFit, UiState, UiThemeMode, ViewerState, attach_storage,
};
use serde_json::json;

#[test]
fn cli_and_dialog_driven_flow_goes_through_engine_core() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new();

    // Triggering a button by control_id executes its command and records CommandSource::Gui.
    let _ = session
        .execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "dialog.open_setting" })))?;
    assert_eq!(session.slot::<UiState>()?.dialogs.len(), 1);

    // Invalid empty key keeps the dialog open and records an error in UiState.
    let _ = session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "key", "value": "" })))?;
    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "value", "value": "dark" })))?;
    let err = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "confirm" })));
    assert!(matches!(err, Err(EngineError::InvalidParams { .. })));
    assert_eq!(session.slot::<UiState>()?.dialogs.len(), 1);
    assert!(session.slot::<UiState>()?.dialogs[0].error.is_some());

    // Fix field, press `apply` (keeps dialog open!), then press `confirm` (closes dialog).
    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "key", "value": "theme" })))?;
    let _ = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "apply" })))?;
    assert_eq!(session.slot::<UiState>()?.dialogs.len(), 1);
    assert_eq!(session.slot::<AppConfig>()?.values.get("theme"), Some(&json!("dark")));

    let _ = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "confirm" })))?;
    assert!(session.slot::<UiState>()?.dialogs.is_empty());

    // CLI triggers theme button by control_id without mouse/keyboard.
    let _ = session.execute_from(
        CommandSource::Cli,
        CommandInvocation::new("ui.control.trigger", json!({ "control_id": "theme.light" })),
    )?;
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::Light);

    // Undo button via `ui.control.trigger` restores previous AppConfig.
    let _ = session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "history.undo" })))?;
    assert_eq!(session.slot::<AppConfig>()?.values.get("theme"), Some(&json!("dark")));

    // Debug logs recorded every action with CLI equivalent.
    assert!(!session.debug_logs().is_empty());
    Ok(())
}

#[test]
fn settings_control_opens_dialog_persists_and_applies_theme_locale() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_it_settings_{}", std::process::id()));
    let cfg_path = dir.join("settings.json");
    let _ = std::fs::remove_dir_all(&dir);

    let mut session = Session::viewer();
    attach_storage(&mut session, Some(cfg_path.clone()))?;

    // Trigger `viewer.settings` button in top toolbar.
    let _ =
        session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.settings" })))?;
    let dialog_kind = session.slot::<UiState>()?.dialogs.last().map(|d| d.kind.clone());
    assert_eq!(dialog_kind.as_deref(), Some("app_settings"));

    // Select FixedSize startup fit, Light theme, Vietnamese locale, then Confirm (`OK`).
    let _ = session.execute(CommandInvocation::new(
        "ui.dialog.setField",
        json!({ "field": "startup_fit", "value": "fixed_size" }),
    ))?;
    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "theme", "value": "light" })))?;
    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "locale", "value": "vi" })))?;
    let _ = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "confirm" })))?;

    let ui = session.slot::<UiState>()?;
    assert!(ui.dialogs.is_empty());
    assert_eq!(ui.theme, UiThemeMode::Light);
    assert_eq!(ui.locale, Locale::Vi);
    assert!(!ui.notices.is_empty());

    let settings_slot = session.slot::<SettingsSlot>()?;
    assert_eq!(settings_slot.settings.startup_fit, StartupWindowFit::FixedSize);

    let disk = AppSettings::load_from(&cfg_path);
    assert_eq!(disk.startup_fit, StartupWindowFit::FixedSize);
    assert_eq!(disk.theme, UiThemeMode::Light);
    assert_eq!(disk.locale, Locale::Vi);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn settings_dialog_live_preview_reset_and_cancel_rollback() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_it_preview_{}", std::process::id()));
    let cfg_path = dir.join("settings.json");
    let _ = std::fs::remove_dir_all(&dir);

    let mut session = Session::viewer();
    attach_storage(&mut session, Some(cfg_path.clone()))?;

    let _ =
        session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.settings" })))?;
    {
        let ui = session.slot::<UiState>()?;
        let d = ui.dialogs.last().ok_or("missing settings dialog")?;
        assert!(d.show_live_preview);
        assert!(d.live_preview);
        assert_eq!(
            d.buttons.iter().filter(|b| b.slot == DialogButtonSlot::Left).map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["reset"]
        );
        assert_eq!(
            d.buttons.iter().filter(|b| b.slot == DialogButtonSlot::Right).map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["confirm", "cancel"]
        );
    }

    // Live preview updates UI immediately without writing disk settings.
    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "theme", "value": "light" })))?;
    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "locale", "value": "vi" })))?;
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::Light);
    assert_eq!(session.slot::<UiState>()?.locale, Locale::Vi);
    assert!(!cfg_path.exists());

    // Pressing `reset` restores defaults live and keeps the dialog open.
    let _ = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "reset" })))?;
    assert_eq!(session.slot::<UiState>()?.dialogs.len(), 1);
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::System);
    assert_eq!(session.slot::<UiState>()?.locale, Locale::En);

    // Disabling live preview restores persisted look immediately and suppresses live edits; Cancel rolls back.
    let _ = session
        .execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "theme", "value": "high_contrast" })))?;
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::HighContrast);
    let _ = session.execute(CommandInvocation::new("ui.dialog.setLivePreview", json!({ "enabled": false })))?;
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::System);
    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "theme", "value": "light" })))?;
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::System);
    let _ = session.execute(CommandInvocation::new("ui.dialog.setLivePreview", json!({ "enabled": true })))?;
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::Light);

    let _ = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "cancel" })))?;
    assert!(session.slot::<UiState>()?.dialogs.is_empty());
    assert_eq!(session.slot::<UiState>()?.theme, UiThemeMode::System);
    assert_eq!(session.slot::<UiState>()?.locale, Locale::En);
    assert!(!cfg_path.exists());

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn zoom_step_exits_fit_mode_continuously_and_clamps_pan() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::viewer();
    {
        let v = session.slot_mut::<ViewerState>()?;
        v.image = Some(LoadedImage {
            path: PathBuf::from("sample.png"),
            name: "sample.png".to_string(),
            mime_type: "image/png".to_string(),
            width: 2000,
            height: 1000,
            overview_width: 2000,
            overview_height: 1000,
            rgba8: Arc::new(Vec::new()),
            pyramid: None,
            generation: 1,
        });
        v.fit_mode = true;
        v.zoom = 1.0;
        v.pan = [0.0, 0.0];
    }

    let eff_before = session.slot::<ViewerState>()?.effective_zoom(1000.0, 500.0);
    let _ = session.execute(CommandInvocation::new(
        "viewer.zoom.step",
        json!({ "delta": 50.0, "canvas_size": [1000.0, 500.0], "anchor": [700.0, 300.0] }),
    ))?;
    {
        let v = session.slot::<ViewerState>()?;
        assert!(!v.fit_mode);
        let expected_zoom = eff_before * 1.12;
        assert!((v.zoom - expected_zoom).abs() < 0.001, "zoom {} vs {}", v.zoom, expected_zoom);
        assert!(v.pan[0] < 0.0, "expected cursor-anchored pan left shift, got {:?}", v.pan);
    }

    let _ = session.execute(CommandInvocation::new("viewer.zoom.actual", json!({})))?;
    let _ = session.execute(CommandInvocation::new(
        "viewer.pan.by",
        json!({ "dx": 9999.0, "dy": -9999.0, "canvas_size": [1000.0, 500.0] }),
    ))?;
    let v = session.slot::<ViewerState>()?;
    assert_eq!(v.pan, [500.0, -250.0]);
    Ok(())
}

#[test]
fn separated_export_print_dialogs_and_export_file_work_headlessly() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_it_export_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let src_png = dir.join("input.png");
    let out_jpg = dir.join("exported.jpg");

    let img = image::RgbaImage::from_fn(32, 16, |x, _| {
        if x < 16 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 255, 0, 255]) }
    });
    img.save(&src_png)?;

    let mut session = Session::viewer();
    let _ = session.execute(CommandInvocation::new("viewer.openFile", json!({ "path": src_png })))?;

    // Separated Export dialog (`export_image`)
    let _ = session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.export" })))?;
    assert_eq!(session.slot::<UiState>()?.dialogs.last().map(|d| d.kind.as_str()), Some("export_image"));

    let _ =
        session.execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "format", "value": "jpeg" })))?;
    let _ = session.execute(CommandInvocation::new(
        "ui.dialog.setField",
        json!({ "field": "output", "value": out_jpg.to_string_lossy() }),
    ))?;
    let _ = session.execute(CommandInvocation::new("viewer.rotate.right", json!({})))?;
    let _ = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "confirm" })))?;

    assert!(session.slot::<UiState>()?.dialogs.is_empty());
    assert!(out_jpg.is_file());
    let (ew, eh) = image::image_dimensions(&out_jpg)?;
    assert_eq!((ew, eh), (16, 32), "90-degree rotation should be baked into exported image");

    // Separated Print dialog (`print_image`)
    let _ = session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.print" })))?;
    assert_eq!(session.slot::<UiState>()?.dialogs.last().map(|d| d.kind.as_str()), Some("print_image"));
    let print_out = session.execute(CommandInvocation::new("viewer.printSubmit", json!({ "dry_run": true })))?;
    assert_eq!(print_out.data["cups_submitted"], false);
    let _ = session.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;

    // Directory / startup sizing helpers (after removing exported file so input.png is the only file)
    let _ = std::fs::remove_file(&out_jpg);
    assert_eq!(photon_image_viewer_engine::resolve_startup_path(&dir), src_png);
    let uri_path = PathBuf::from(format!("file://{}", src_png.display()));
    assert_eq!(photon_image_viewer_engine::resolve_startup_path(&uri_path), src_png);
    let dims = photon_image_viewer_engine::compute_startup_window_size(Some(&src_png), [720.0, 480.0], [1400.0, 920.0]);
    assert!(dims[0] >= 720.0 && dims[1] >= 480.0);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn settings_toggles_chrome_visibility() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_it_toggles_{}", std::process::id()));
    let cfg_path = dir.join("settings.json");
    let _ = std::fs::remove_dir_all(&dir);

    let mut session = Session::viewer();
    attach_storage(&mut session, Some(cfg_path.clone()))?;
    assert!(!session.slot::<UiState>()?.auto_hide_toolbar);
    assert!(session.slot::<UiState>()?.show_viewer_controls);
    assert!(!session.slot::<UiState>()?.show_status_bar);
    assert!(session.slot::<UiState>()?.anti_aliasing);
    assert_eq!(session.slot::<UiState>()?.preview_filter, photon_image_viewer_engine::PreviewFilter::Auto);

    let _ =
        session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.settings" })))?;
    let _ = session.execute(CommandInvocation::new(
        "ui.dialog.setField",
        json!({ "field": "auto_hide_toolbar", "value": true }),
    ))?;
    let _ = session.execute(CommandInvocation::new(
        "ui.dialog.setField",
        json!({ "field": "show_viewer_controls", "value": false }),
    ))?;
    let _ = session
        .execute(CommandInvocation::new("ui.dialog.setField", json!({ "field": "show_status_bar", "value": true })))?;
    let _ = session.execute(CommandInvocation::new(
        "ui.dialog.setField",
        json!({ "field": "preview_filter", "value": "nearest" }),
    ))?;

    // Live preview applied immediately without confirm
    assert!(session.slot::<UiState>()?.auto_hide_toolbar);
    assert!(!session.slot::<UiState>()?.show_viewer_controls);
    assert!(session.slot::<UiState>()?.show_status_bar);
    assert!(!session.slot::<UiState>()?.anti_aliasing);
    assert_eq!(session.slot::<UiState>()?.preview_filter, photon_image_viewer_engine::PreviewFilter::Nearest);

    // Cancel rolls chrome and rendering flags back
    let _ = session.execute(CommandInvocation::new("ui.dialog.cancel", json!({})))?;
    assert!(!session.slot::<UiState>()?.auto_hide_toolbar);
    assert!(session.slot::<UiState>()?.show_viewer_controls);
    assert!(!session.slot::<UiState>()?.show_status_bar);
    assert!(session.slot::<UiState>()?.anti_aliasing);
    assert_eq!(session.slot::<UiState>()?.preview_filter, photon_image_viewer_engine::PreviewFilter::Auto);

    // Confirm persists preview_filter=nearest to disk, and legacy toggle command flips it back to bilinear
    let _ =
        session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.settings" })))?;
    let _ = session.execute(CommandInvocation::new(
        "ui.dialog.setField",
        json!({ "field": "preview_filter", "value": "nearest" }),
    ))?;
    let _ = session.execute(CommandInvocation::new("ui.dialog.pressButton", json!({ "button_id": "confirm" })))?;
    assert!(!session.slot::<UiState>()?.anti_aliasing);
    assert_eq!(session.slot::<UiState>()?.preview_filter, photon_image_viewer_engine::PreviewFilter::Nearest);
    assert!(!AppSettings::load_from(&cfg_path).anti_aliasing);
    assert_eq!(
        AppSettings::load_from(&cfg_path).effective_preview_filter(),
        photon_image_viewer_engine::PreviewFilter::Nearest
    );

    let _ = session.execute(CommandInvocation::new("settings.antiAliasing.toggle", json!({})))?;
    assert!(session.slot::<UiState>()?.anti_aliasing);
    assert_eq!(session.slot::<UiState>()?.preview_filter, photon_image_viewer_engine::PreviewFilter::Bilinear);
    assert!(AppSettings::load_from(&cfg_path).anti_aliasing);
    assert_eq!(
        AppSettings::load_from(&cfg_path).effective_preview_filter(),
        photon_image_viewer_engine::PreviewFilter::Bilinear
    );

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn move_to_trash_relocates_file_with_trashinfo_and_advances_playlist() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("photon_image_viewer_it_trash_{}", std::process::id()));
    let img_dir = root.join("imgs");
    let trash_dir = root.join("trash");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&img_dir)?;

    let a_png = img_dir.join("01_first.png");
    let b_png = img_dir.join("02_second.png");
    let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([200, 40, 60, 255]));
    img.save(&a_png)?;
    img.save(&b_png)?;

    let mut session = Session::viewer();
    let _ = session.execute(CommandInvocation::new("viewer.openFile", json!({ "path": a_png })))?;
    assert_eq!(session.slot::<ViewerState>()?.playlist.len(), 2);

    let out = session.execute(CommandInvocation::new("viewer.trash", json!({ "trash_dir": trash_dir })))?;
    assert!(!a_png.exists());
    assert!(trash_dir.join("files/01_first.png").is_file());
    let info_text = std::fs::read_to_string(trash_dir.join("info/01_first.png.trashinfo"))?;
    assert!(info_text.contains("[Trash Info]"));
    assert!(info_text.contains("Path="));
    assert!(info_text.contains("DeletionDate="));
    assert_eq!(out.data["remaining"], 1);
    assert_eq!(session.slot::<ViewerState>()?.image.as_ref().map(|i| i.name.as_str()), Some("02_second.png"));

    let _ = session.execute(CommandInvocation::new("viewer.trash", json!({ "trash_dir": trash_dir })))?;
    assert!(!b_png.exists());
    assert!(session.slot::<ViewerState>()?.image.is_none());

    let _ = std::fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn mime_and_icns_decoder_support_avif_heic_icns_and_ico() -> Result<(), Box<dyn std::error::Error>> {
    for mime in [
        "image/avif",
        "image/avif-sequence",
        "image/heic",
        "image/heic-sequence",
        "image/heif",
        "image/icns",
        "image/x-icns",
        "image/vnd.microsoft.icon",
        "image/x-icon",
    ] {
        assert!(photon_image_viewer_engine::SUPPORTED_IMAGE_MIME_TYPES.contains(&mime), "missing {mime}");
    }

    assert_eq!(
        photon_image_viewer_engine::detect_mime_type(
            std::path::Path::new("x.bin"),
            b"\x00\x00\x00\x18ftypavif\x00\x00\x00\x00avifmif1"
        ),
        Some("image/avif")
    );
    assert_eq!(
        photon_image_viewer_engine::detect_mime_type(
            std::path::Path::new("x.bin"),
            b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00heicmif1"
        ),
        Some("image/heic")
    );
    assert_eq!(
        photon_image_viewer_engine::detect_mime_type(
            std::path::Path::new("x.bin"),
            b"\x00\x00\x00\x18ftypmif1\x00\x00\x00\x00mif1heic"
        ),
        Some("image/heic")
    );
    assert_eq!(photon_image_viewer_engine::mime_from_extension(std::path::Path::new("icon.icns")), Some("image/icns"));
    assert_eq!(photon_image_viewer_engine::mime_from_extension(std::path::Path::new("icon.ico")), Some("image/x-icon"));
    assert_eq!(photon_image_viewer_engine::mime_from_extension(std::path::Path::new("scan.jp2")), Some("image/jp2"));
    assert_eq!(
        photon_image_viewer_engine::mime_from_extension(std::path::Path::new("scan.j2k")),
        Some("image/x-jp2-codestream")
    );
    assert_eq!(
        photon_image_viewer_engine::detect_mime_type(std::path::Path::new("x.bin"), b"\x00\x00\x00\x0CjP  \r\n\x87\n"),
        Some("image/jp2")
    );
    assert_eq!(
        photon_image_viewer_engine::detect_mime_type(std::path::Path::new("x.bin"), b"\xFF\x4F\xFF\x51"),
        Some("image/x-jp2-codestream")
    );
    assert!(photon_image_viewer_engine::SUPPORTED_IMAGE_MIME_TYPES.contains(&"image/jp2"));
    assert!(photon_image_viewer_engine::SUPPORTED_IMAGE_MIME_TYPES.contains(&"image/jpx"));
    assert!(photon_image_viewer_engine::SUPPORTED_IMAGE_MIME_TYPES.contains(&"image/x-jp2-codestream"));

    // Build a valid `.icns` container embedding a 16x16 PNG inside an `icp4` chunk.
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_it_icns_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let icns_path = dir.join("app.icns");

    let mut png_bytes = Vec::new();
    let sample = image::RgbaImage::from_pixel(16, 16, image::Rgba([30, 140, 240, 255]));
    sample.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)?;
    let chunk_len = (8 + png_bytes.len()) as u32;
    let total_len = 8 + chunk_len;
    let mut icns_bytes = Vec::with_capacity(total_len as usize);
    icns_bytes.extend_from_slice(b"icns");
    icns_bytes.extend_from_slice(&total_len.to_be_bytes());
    icns_bytes.extend_from_slice(b"icp4");
    icns_bytes.extend_from_slice(&chunk_len.to_be_bytes());
    icns_bytes.extend_from_slice(&png_bytes);
    std::fs::write(&icns_path, &icns_bytes)?;

    let mut session = Session::viewer();
    let out = session.execute(CommandInvocation::new("viewer.openFile", json!({ "path": icns_path })))?;
    assert_eq!(out.data["mime_type"], "image/icns");
    assert_eq!(out.data["width"], 16);
    assert_eq!(out.data["height"], 16);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
