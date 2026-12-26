use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::{ImageFormat, Rgba, RgbaImage};
use photon_image_viewer_engine_core::registry::Install;
use photon_image_viewer_engine_core::{CommandInvocation, Session};
use photon_image_viewer_engine_viewer::{
    DecodeBudget, LoadStatus, ViewerState, decode_file_with_budget, enable_async_decode,
};
use serde_json::json;

fn test_session() -> Session {
    let mut install = Install::new();
    photon_image_viewer_engine_ui::register(&mut install);
    photon_image_viewer_engine_viewer::register(&mut install);
    let mut s = Session::from_install(install);
    let _ = photon_image_viewer_engine_viewer::install_viewer_controls(&mut s);
    s
}

#[test]
fn opens_valid_image_by_mime_and_drives_viewer_commands() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_viewer_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let png_path = dir.join("sample.png");
    let bad_path = dir.join("not_an_image.txt");

    let mut img = RgbaImage::new(4, 4);
    img.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)?;
    std::fs::write(&png_path, &buf)?;
    std::fs::write(&bad_path, b"hello plain text")?;

    let mut session = test_session();

    // Non-image MIME type is rejected cleanly.
    let bad = session.execute(CommandInvocation::new("viewer.openFile", json!({ "path": bad_path })));
    assert!(bad.is_err());

    // Valid PNG is detected as image/png and decoded.
    let opened = session.execute(CommandInvocation::new("viewer.openFile", json!({ "path": png_path })))?;
    assert_eq!(opened.data["mime_type"], "image/png");
    assert_eq!(opened.data["width"], 4);

    // Zoom, pan, rotate, filmstrip, and fullscreen commands work through engine controls.
    let _ =
        session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.zoom.actual" })))?;
    let _ = session.execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.zoom.in" })))?;
    let _ = session
        .execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.rotate.right" })))?;
    let _ = session.execute(CommandInvocation::new("viewer.pan.by", json!({ "dx": 12.0, "dy": -5.0 })))?;
    let _ = session
        .execute(CommandInvocation::new("ui.control.trigger", json!({ "control_id": "viewer.filmstrip.toggle" })))?;

    let v = session.slot::<ViewerState>()?;
    assert!((v.zoom - 1.25).abs() < 0.01);
    assert!((v.rotation_deg - 90.0).abs() < 0.01);
    assert_eq!(v.pan, [12.0, -5.0]);
    assert!(v.filmstrip);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn streams_png_overview_when_exceeding_ram_budget() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_stream_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let png_path = dir.join("large_pattern.png");

    let img = RgbaImage::from_fn(256, 128, |x, y| Rgba([(x % 256) as u8, (y % 256) as u8, 120, 255]));
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)?;
    std::fs::write(&png_path, &buf)?;

    let budget = DecodeBudget {
        ram_budget_bytes: 1024, // 256*128*4 = 131072 > 1024 -> triggers Tier 3 streaming overview
        single_tex_max_edge: 4096,
        single_tex_max_bytes: 64 * 1024 * 1024,
        overview_max_edge: 64,
    };
    let decoded = decode_file_with_budget(&png_path, &budget)?;
    assert_eq!(decoded.width, 256);
    assert_eq!(decoded.height, 128);
    assert!(decoded.overview_width <= 64);
    assert!(decoded.overview_height <= 64);
    assert!(decoded.pyramid.is_none());

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn async_open_populates_image_and_sibling_playlist() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("photon_image_viewer_async_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let p1 = dir.join("a.png");
    let p2 = dir.join("b.png");
    for p in [&p1, &p2] {
        let img = RgbaImage::from_pixel(8, 8, Rgba([10, 20, 30, 255]));
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)?;
        std::fs::write(p, &buf)?;
    }

    let session = Arc::new(Mutex::new(test_session()));
    enable_async_decode(&session, Arc::new(|| {}));
    {
        let mut guard = session.lock().map_err(|_| "lock poisoned")?;
        let out = guard.execute(CommandInvocation::new("viewer.openFile", json!({ "path": p1 })))?;
        assert_eq!(out.data["status"], "loading");
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(guard) = session.lock()
            && let Ok(v) = guard.slot::<ViewerState>()
            && v.load_status == LoadStatus::Ready
            && v.playlist.len() == 2
        {
            assert_eq!(v.current_index, Some(0));
            break;
        }
        if Instant::now() >= deadline {
            return Err("timed out waiting for async decode and sibling scan".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
