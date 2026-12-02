//! macOS menu bar: App (About, Hide, Quit), Edit (so undo/redo/cut/copy/paste/select-all
//! work in the webview's text fields), View (full screen), Window, Help (documentation).
//!
//! Windows and Linux keep no menu bar: the app's own UI has every command.
//!
//! Items are titled with the product name: a predefined item without a title uses the
//! process name (`deltax-pro`) outside a bundle.
//!
//! Key equivalents the page uses itself (⌘K palette, ⌘, settings, Esc STOP) are not bound
//! here: a menu key equivalent would take them before the webview sees them. "Close Window"
//! is ⇧⌘W rather than ⌘W, so a stray ⌘W cannot quit a running cell.

use tauri::menu::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_opener::OpenerExt;

pub const DOCS_URL: &str = "https://docs.deltaxrobot.com";
const DOCS_ID: &str = "help-docs";
const CLOSE_WINDOW_ID: &str = "close-window";

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let name = deltax_core::APP_NAME;
    let about = AboutMetadata {
        name: Some(name.into()),
        version: Some(app.package_info().version.to_string()),
        copyright: app.config().bundle.copyright.clone(),
        website: Some(DOCS_URL.into()),
        website_label: Some("docs.deltaxrobot.com".into()),
        ..Default::default()
    };

    let app_menu = Submenu::with_items(
        app,
        name,
        true,
        &[
            &PredefinedMenuItem::about(app, Some(&format!("About {name}")), Some(about))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::services(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, Some(&format!("Hide {name}")))?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some(&format!("Quit {name}")))?,
        ],
    )?;

    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;

    let view_menu = Submenu::with_items(
        app,
        "View",
        true,
        &[&PredefinedMenuItem::fullscreen(app, None)?],
    )?;

    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(
                app,
                CLOSE_WINDOW_ID,
                "Close Window",
                true,
                Some("Shift+CmdOrCtrl+W"),
            )?,
        ],
    )?;

    let help_menu = Submenu::with_items(
        app,
        "Help",
        true,
        &[&MenuItem::with_id(
            app,
            DOCS_ID,
            format!("{name} Documentation"),
            true,
            None::<&str>,
        )?],
    )?;

    Menu::with_items(
        app,
        &[&app_menu, &edit_menu, &view_menu, &window_menu, &help_menu],
    )
}

pub fn handle<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    if event.id() == DOCS_ID {
        if let Err(e) = app.opener().open_url(DOCS_URL, None::<&str>) {
            tracing::warn!(error = %e, "cannot open the documentation");
        }
    } else if event.id() == CLOSE_WINDOW_ID {
        if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
            let _ = window.close();
        }
    }
}
