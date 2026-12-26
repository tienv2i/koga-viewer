use std::fs;
use std::path::Path;

use photon_image_viewer_engine::{CommandInvocation, Session, UiState};
use serde_json::json;

fn collect_rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn extract_tr_keys(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let needle = ".tr(\"";
    let mut rest = source;
    while let Some(idx) = rest.find(needle) {
        let after = &rest[idx + needle.len()..];
        if let Some(end) = after.find('"') {
            keys.push(after[..end].to_string());
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    keys
}

#[test]
fn all_ui_tr_keys_resolve_in_en_and_vi() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&manifest_dir.join("src"), &mut files)?;
    collect_rs_files(&manifest_dir.join("../ui-iced-kit/src"), &mut files)?;

    let mut keys = Vec::new();
    for file in &files {
        let src = fs::read_to_string(file)?;
        keys.extend(extract_tr_keys(&src));
    }
    keys.sort();
    keys.dedup();
    assert!(!keys.is_empty());

    for locale in ["en", "vi"] {
        let mut session = Session::viewer();
        session.execute(CommandInvocation::new("ui.locale.set", json!({ "locale": locale })))?;
        let ui = session.slot::<UiState>()?;
        let missing: Vec<&str> = keys
            .iter()
            .filter_map(|key| {
                let translated = ui.tr(key);
                if translated.trim().is_empty() || translated == *key { Some(key.as_str()) } else { None }
            })
            .collect();
        assert!(missing.is_empty(), "locale `{locale}` missing translations for keys: {missing:?}");
    }
    Ok(())
}

fn contains_bare_call(source: &str, ident: &str) -> bool {
    let bytes = source.as_bytes();
    let needle = format!("{ident}(");
    let mut offset = 0;
    while let Some(pos) = source[offset..].find(&needle) {
        let abs = offset + pos;
        let prev_is_ident = abs > 0 && (bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
        if !prev_is_ident {
            return true;
        }
        offset = abs + needle.len();
    }
    false
}

#[test]
fn l6_components_use_shared_pick_list_and_collapsible_widget_cards() -> Result<(), Box<dyn std::error::Error>> {
    let components_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/components");
    let mut files = Vec::new();
    collect_rs_files(&components_dir, &mut files)?;
    for file in files {
        let src = fs::read_to_string(&file)?;
        assert!(!contains_bare_call(&src, "pick_list"), "raw pick_list() found in {}", file.display());
        assert!(
            !contains_bare_call(&src, "widget_card"),
            "non-collapsible widget_card() found in {}; use widget_card_collapsible",
            file.display()
        );
    }
    Ok(())
}
