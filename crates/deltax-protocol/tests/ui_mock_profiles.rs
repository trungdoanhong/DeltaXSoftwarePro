//! The UI's mock backend (`npm run dev`) shows the same profiles as the app: it reads
//! `src/api/mock/devices/profiles.json`, which must equal what the registry builds from
//! `profiles/*.toml`. After changing a profile, refresh the file with
//!
//! ```text
//! UPDATE_UI_PROFILES=1 cargo test -p deltax-protocol --test ui_mock_profiles
//! ```

use deltax_contract::ProfileSource;
use deltax_protocol::ProfileRegistry;
use std::path::PathBuf;

fn ui_file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src/api/mock/devices/profiles.json")
}

#[test]
fn the_ui_mock_backend_has_the_real_profiles() {
    let built = serde_json::to_value(ProfileRegistry::builtin().list()).expect("profiles as JSON");
    let path = ui_file();
    if std::env::var_os("UPDATE_UI_PROFILES").is_some() {
        let mut text = serde_json::to_string_pretty(&built).expect("pretty JSON");
        text.push('\n');
        std::fs::write(&path, text).expect("write the UI profiles");
        return;
    }
    let text = std::fs::read_to_string(&path).expect("the UI profiles file");
    let in_ui: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    assert!(
        in_ui == built,
        "{} is out of date; run UPDATE_UI_PROFILES=1 cargo test -p deltax-protocol --test ui_mock_profiles",
        path.display()
    );
}
