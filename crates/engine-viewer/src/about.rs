use photon_image_viewer_engine_core::{CommandInvocation, Result, Session};
use serde_json::{Value, json};

/// Release version with the Git revision when built from a checkout.
pub const BUILD_VERSION: &str = env!("KOGA_BUILD_VERSION");

pub(crate) fn open(s: &mut Session, _: &Value) -> Result<Value> {
    let out = s.execute(CommandInvocation::new("ui.dialog.open", json!({
        "kind": "about",
        "title_key": "viewer.dialog.about.title",
        "confirm_command": "ui.dialog.cancel",
        "fields": {
            "version": BUILD_VERSION,
            "license": env!("CARGO_PKG_LICENSE"),
            "source": "github.com/tienv2i/photon-image-viewer"
        },
        "field_specs": [
            {"key":"version", "label":"Version", "label_key":"viewer.about.version", "kind":{"kind":"info"}, "disabled":true},
            {"key":"license", "label":"License", "label_key":"viewer.about.license", "kind":{"kind":"info"}, "disabled":true},
            {"key":"source", "label":"Source code", "label_key":"viewer.about.source", "kind":{"kind":"info"}, "disabled":true}
        ],
        "buttons": [{
            "id":"confirm", "label":"Close", "label_key":"ui.button.close", "variant":"primary",
            "command_id":"ui.dialog.cancel", "params":{}, "use_dialog_fields":false, "close_on_success":false
        }]
    })))?;
    Ok(out.data)
}
