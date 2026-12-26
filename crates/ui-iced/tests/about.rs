use iced::{Point, Size, widget::space};
use photon_image_viewer_engine::{BUILD_VERSION, CommandInvocation, Session, UiState, UiThemeMode};
use photon_image_viewer_ui_iced_kit::{kit, theme::ThemeTokens};
use photon_image_viewer_ui_kit::{
    ContextMenuEntry, DialogMetrics, DialogViewModel, build_app_menu, compute_context_entries_width,
};
use serde_json::json;

#[test]
fn about_is_available_without_an_image_and_closes_cleanly() -> Result<(), Box<dyn std::error::Error>> {
    for (locale, title, version, close) in [
        ("en", "About Photon Image Viewer", "Version", "Close"),
        ("vi", "Giới thiệu Photon Image Viewer", "Phiên bản", "Đóng"),
    ] {
        let mut session = Session::viewer();
        session.execute(CommandInvocation::new("ui.locale.set", json!({"locale":locale})))?;
        let entries = build_app_menu(session.slot::<UiState>()?, false);
        assert!(entries.iter().any(|entry|matches!(entry,ContextMenuEntry::Item{command_id:"viewer.about.open",label,enabled:true,..} if label==title)));
        session.execute(CommandInvocation::new("viewer.about.open", json!({})))?;
        let model = DialogViewModel::from_active(session.slot::<UiState>()?).ok_or("missing About")?;
        assert_eq!(model.title, title);
        assert_eq!(model.fields[0].label, version);
        assert_eq!(model.fields[0].text_value, BUILD_VERSION);
        assert!(BUILD_VERSION.starts_with(env!("CARGO_PKG_VERSION")));
        assert!(model.fields.iter().all(|f| f.disabled && !f.label.is_empty() && !f.label.starts_with("viewer.")));
        assert_eq!(model.right_buttons[0].label, close);
        check_overlays(&entries, &model);
        session.execute(CommandInvocation::new("ui.dialog.confirm", json!({})))?;
        assert!(session.slot::<UiState>()?.dialogs.is_empty());
    }
    Ok(())
}

fn check_overlays(entries: &[ContextMenuEntry], model: &DialogViewModel) {
    for mode in [UiThemeMode::Dark, UiThemeMode::Light] {
        let tokens = ThemeTokens::from_mode(mode);
        let metrics = DialogMetrics::from_tokens(&tokens.raw);
        for [w, h] in [[640., 420.], [1280., 800.]] {
            let size = Size::new(w, h);
            assert!(compute_context_entries_width(entries, tokens.raw.font_size_md, w) <= w - 16.);
            let _menu = kit::context_menu_overlay(
                tokens,
                space().into(),
                Point::new(w, 0.),
                size,
                entries,
                1,
                std::convert::identity,
            );
            let card = metrics.clamp_size([w, h], [metrics.card_width, metrics.max_height]);
            let [x, y] = metrics.initial_top_left([w, h], card);
            assert!(x + card[0] <= w && y + card[1] <= h && metrics.body_max_height(card[1], false) > 0.);
            for dense in [false, true] {
                let mut dialog = model.clone();
                if dense {
                    dialog.error = Some(model.title.clone());
                    for _ in 0..5 {
                        dialog.fields.extend_from_slice(&model.fields);
                    }
                }
                let _modal = kit::dialog_model_overlay(
                    tokens,
                    space().into(),
                    dialog,
                    1,
                    None,
                    None,
                    size,
                    std::convert::identity,
                );
            }
        }
    }
}
