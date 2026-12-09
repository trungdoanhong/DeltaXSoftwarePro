//! The plugin store end to end, on the two test stores of `fixtures/`: `store-old` (list 1:
//! Art, Hello, Bad) and `store` (list 2: Bad is withdrawn). Both are signed with the test key
//! `fixtures/store/test-only.key` (`npm run store -- --dir … --sign-test-key …`).

use deltax_core::plugin_market::StoreAddress;
use deltax_core::*;
use serde_json::json;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn test_key() -> String {
    std::fs::read_to_string(fixtures().join("store/test-only.key.pub"))
        .unwrap()
        .trim()
        .to_string()
}

fn store(folder: &Path) -> StoreAddress {
    StoreAddress {
        url: format!("file://{}", folder.display()),
        public_key: test_key(),
    }
}

fn manual() -> CommandOrigin {
    CommandOrigin::Manual
}

async fn engine(dir: &Path) -> std::sync::Arc<Engine> {
    Engine::with_dirs(dir.join("data"), dir.join("projects"))
        .await
        .unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.join("plugins")).unwrap();
    for name in ["index.json", "index.json.sig"] {
        std::fs::copy(from.join(name), to.join(name)).unwrap();
    }
    for entry in std::fs::read_dir(from.join("plugins")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), to.join("plugins").join(entry.file_name())).unwrap();
    }
}

#[tokio::test]
async fn a_plugin_from_the_store_and_a_withdrawn_one() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path()).await;
    let mut events = engine.subscribe();

    // This build's own store, not read yet: nothing is fetched until asked.
    let view = engine.plugin_store(false).await.unwrap();
    assert!(view.configured);
    assert!(view.plugins.is_empty());
    assert_eq!(view.checked_at, None);

    engine.set_plugin_store(store(&fixtures().join("store-old")));
    let view = engine.plugin_store(true).await.unwrap();
    assert!(view.configured);
    assert_eq!(view.error, None);
    assert_eq!(view.sequence, 1);
    let ids: Vec<&str> = view
        .plugins
        .iter()
        .map(|p| p.manifest.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "com.deltaxrobot.art",
            "com.example.bad",
            "com.example.hello"
        ]
    );
    // The latest file of each plugin.
    let hello = &view.plugins[2];
    assert_eq!(hello.manifest.version, "1.0.0");
    assert_eq!(hello.tier, PluginTier::Reviewed);
    assert_eq!(view.plugins[0].tier, PluginTier::Official);
    assert_eq!(hello.installed, None);

    // Installing from the store: what it grants first, then the plugin, marked as reviewed.
    let preview = engine
        .plugin_store_inspect("com.example.hello")
        .await
        .unwrap();
    assert_eq!(preview.source, PluginSource::Store);
    assert_eq!(preview.tier, Some(PluginTier::Reviewed));
    assert_eq!(
        preview.new_permissions,
        [PluginPermission::ProjectRead, PluginPermission::PointsWrite]
    );
    let hello = engine
        .plugin_store_install("com.example.hello", manual())
        .await
        .unwrap();
    assert_eq!(hello.source, PluginSource::Store);
    assert_eq!(hello.tier, Some(PluginTier::Reviewed));
    assert!(hello.enabled);
    assert!(engine
        .plugin_page("com.example.hello")
        .unwrap()
        .contains("Hello 1.0.0"));
    let mut told = false;
    while let Ok(event) = events.try_recv() {
        told |= matches!(event, CoreEvent::Plugins {});
    }
    assert!(told, "the window is told the plugins changed");
    let view = engine.plugin_store(false).await.unwrap();
    assert_eq!(view.plugins[2].installed.as_deref(), Some("1.0.0"));
    assert!(!view.plugins[2].update);
    // Only the person at the computer installs.
    let refused = engine
        .plugin_store_install("com.example.hello", CommandOrigin::Mcp)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::PermissionDenied);

    engine
        .plugin_store_install("com.example.bad", manual())
        .await
        .unwrap();
    assert!(engine.plugin_page("com.example.bad").is_ok());

    // The next list withdraws Bad: it is turned off and stays off.
    engine.set_plugin_store(store(&fixtures().join("store")));
    let view = engine.plugin_store(true).await.unwrap();
    assert_eq!(view.error, None);
    assert_eq!(view.sequence, 2);
    assert_eq!(view.withdrawn.len(), 1);
    let bad = engine
        .plugin_list()
        .into_iter()
        .find(|p| p.manifest.id == "com.example.bad")
        .unwrap();
    assert!(!bad.enabled);
    let reason = bad.withdrawn.as_ref().unwrap().reason["en"].clone();
    assert_eq!(reason, "It overwrites programs it did not make.");
    assert!(engine.plugin_page("com.example.bad").is_err());
    let on = engine
        .plugin_set_enabled("com.example.bad", true, manual())
        .unwrap_err();
    assert_eq!(on.code, ErrorCode::PermissionDenied);
    assert!(on.message.contains("withdrew"), "{}", on.message);
    let call = engine
        .plugin_call("com.example.bad", "storage.get", json!(null), manual())
        .await
        .unwrap_err();
    assert_eq!(call.code, ErrorCode::PermissionDenied);
    // Nor from a file of the same version.
    let file = fixtures().join("store-old/plugins/com.example.bad-1.0.0.dxplugin");
    let again = engine
        .plugin_install(&file.to_string_lossy(), manual())
        .unwrap_err();
    assert!(again.message.contains("withdrew"), "{}", again.message);
    // Hello is untouched; Bad can still be removed.
    assert!(engine.plugin_page("com.example.hello").is_ok());
    engine
        .plugin_uninstall("com.example.bad", manual())
        .unwrap();

    // An old signed list does not bring it back: refused, and the kept list stays in force.
    engine.set_plugin_store(store(&fixtures().join("store-old")));
    let view = engine.plugin_store(true).await.unwrap();
    assert_eq!(view.sequence, 2);
    assert!(view.error.as_deref().unwrap().contains("older list"));
    assert!(engine
        .plugin_install(&file.to_string_lossy(), manual())
        .is_err());

    // A new engine on the same data folder knows the withdrawal before reading the store.
    drop(engine);
    let engine = self::engine(dir.path()).await;
    engine.set_plugin_store(store(&fixtures().join("store")));
    assert!(engine
        .plugin_install(&file.to_string_lossy(), manual())
        .is_err());
    let view = engine.plugin_store(false).await.unwrap();
    assert_eq!(view.sequence, 2);
    assert!(view.checked_at.is_some());
}

#[tokio::test]
async fn nothing_unsigned_or_changed_is_believed() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path()).await;

    // A list changed after it was signed.
    let changed = dir.path().join("changed");
    copy_dir(&fixtures().join("store"), &changed);
    let index = std::fs::read_to_string(changed.join("index.json")).unwrap();
    std::fs::write(
        changed.join("index.json"),
        index.replace("\"reviewed\"", "\"official\""),
    )
    .unwrap();
    engine.set_plugin_store(store(&changed));
    let view = engine.plugin_store(true).await.unwrap();
    assert!(view.plugins.is_empty());
    assert!(
        view.error.as_deref().unwrap().contains("not signed"),
        "{:?}",
        view.error
    );

    // The right list, checked with another key.
    let other_key = StoreAddress {
        public_key: "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDg5Qzg2REFGQjE1MUZEMjkKUldRcC9WR3hyMjNJaVdGM3c0bGNyRVZvSFd3SHpDYXpKTzRzSytvK1FNa3BuOFlTT1E3NEU3SWkK".into(),
        ..store(&fixtures().join("store"))
    };
    engine.set_plugin_store(other_key);
    let view = engine.plugin_store(true).await.unwrap();
    assert!(view.plugins.is_empty());
    assert!(
        view.error.as_deref().unwrap().contains("does not match"),
        "{:?}",
        view.error
    );

    // A plugin file swapped for another: the list is fine, the file is refused.
    let swapped = dir.path().join("swapped");
    copy_dir(&fixtures().join("store"), &swapped);
    std::fs::copy(
        swapped.join("plugins/com.example.hello-0.9.0.dxplugin"),
        swapped.join("plugins/com.example.hello-1.0.0.dxplugin"),
    )
    .unwrap();
    engine.set_plugin_store(store(&swapped));
    let view = engine.plugin_store(true).await.unwrap();
    assert_eq!(view.error, None);
    let refused = engine
        .plugin_store_inspect("com.example.hello")
        .await
        .unwrap_err();
    assert!(
        refused.message.contains("not the one its list names"),
        "{}",
        refused.message
    );
    assert!(engine
        .plugin_store_install("com.example.hello", manual())
        .await
        .is_err());
    assert!(engine.plugin_list().is_empty());

    // A store that cannot be reached: the error is reported, nothing breaks.
    engine.set_plugin_store(store(&dir.path().join("nowhere")));
    let view = engine.plugin_store(true).await.unwrap();
    assert!(view.error.as_deref().unwrap().contains("could not reach"));
    let missing = engine
        .plugin_store_inspect("com.example.nothing")
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_newer_version_in_the_store_is_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path()).await;
    // Hello 0.9.0 installed from a file, unreviewed.
    let old = fixtures().join("store/plugins/com.example.hello-0.9.0.dxplugin");
    let info = engine
        .plugin_install(&old.to_string_lossy(), manual())
        .unwrap();
    assert_eq!(info.source, PluginSource::File);
    assert_eq!(info.tier, None);

    engine.set_plugin_store(store(&fixtures().join("store")));
    let view = engine.plugin_store(true).await.unwrap();
    let hello = view
        .plugins
        .iter()
        .find(|p| p.manifest.id == "com.example.hello")
        .unwrap();
    assert_eq!(hello.installed.as_deref(), Some("0.9.0"));
    assert!(hello.update);
    // The update asks for one more permission, shown as new.
    let preview = engine
        .plugin_store_inspect("com.example.hello")
        .await
        .unwrap();
    assert_eq!(preview.installed.as_deref(), Some("0.9.0"));
    assert_eq!(preview.new_permissions, [PluginPermission::PointsWrite]);
    let info = engine
        .plugin_store_install("com.example.hello", manual())
        .await
        .unwrap();
    assert_eq!(info.manifest.version, "1.0.0");
    assert_eq!(info.source, PluginSource::Store);
    let view = engine.plugin_store(false).await.unwrap();
    assert!(!view.plugins.iter().any(|p| p.update));
}
