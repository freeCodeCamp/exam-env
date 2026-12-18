//! Creates the main window, and handles a webview that cannot be created
//! (EXAM-ENV-AK).
//!
//! The window is declared in `tauri.conf.json` with `"create": false` and built
//! here instead. Left to tauri, a failed webview panics inside the event loop
//! ("Failed to setup app"), and the app vanishes without saying why. Most of
//! these failures come from the user's machine (a broken or missing WebView2
//! runtime, an unusable profile folder), so the useful response is to retry
//! once with a fresh profile, then tell the user how to repair WebView2.

use tauri::{App, AppHandle, WebviewWindowBuilder};

pub const LABEL: &str = "main";

/// Builds the main window. Returns `false` if it could not be built; the user
/// is then being told why, and the app exits once they close the dialog.
pub fn create(app: &App) -> bool {
    #[cfg(windows)]
    let runtime_version = match tauri::webview_version() {
        Ok(version) => version,
        Err(e) => {
            // tauri would show its own dialog and then panic. The message
            // keeps the "webview runtime" wording that `sentry_filter` groups
            // on.
            tracing::error!(
                tags.webview2.runtime_version = "absent",
                "Could not find the webview runtime: {e}"
            );
            windows::report(app, windows::RUNTIME_MISSING, e.to_string());
            return false;
        }
    };

    let first_error = match build(app, None) {
        Ok(()) => return true,
        Err(e) => e,
    };

    #[cfg(windows)]
    {
        let (data_directory, recovery) = windows::recovery_data_directory(app);

        match build(app, data_directory.clone()) {
            Ok(()) => {
                // A log, not an event: the user got their window. Search the
                // logs for this message to see how often the retry helps.
                tracing::warn!(
                    webview2.runtime_version = %runtime_version,
                    webview2.recovery = recovery,
                    first_error = %first_error,
                    "main window created on the second attempt"
                );
                true
            }
            Err(e) => {
                // The message carries the WebView2 error, so `sentry_filter`
                // groups it with the other webview-unavailable events.
                tracing::error!(
                    tags.webview2.runtime_version = %runtime_version,
                    tags.webview2.recovery = recovery,
                    first_error = %first_error,
                    data_directory = ?data_directory,
                    "failed to create the main window: {e}"
                );
                windows::report(app, windows::CREATION_FAILED, e.to_string());
                false
            }
        }
    }

    #[cfg(not(windows))]
    {
        tracing::error!("failed to create the main window: {first_error}");
        exit(app.handle());
        false
    }
}

/// Builds the window from its `tauri.conf.json` entry. `None` keeps tauri's
/// default profile folder, the app's local data folder.
fn build(app: &App, data_directory: Option<std::path::PathBuf>) -> tauri::Result<()> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == LABEL)
        .expect("tauri.conf.json declares the main window");

    let mut builder = WebviewWindowBuilder::from_config(app, config)?;
    if let Some(data_directory) = data_directory {
        builder = builder.data_directory(data_directory);
    }
    builder.build().map(|_| ())
}

/// Exits through the event loop, so `RunEvent::Exit` still runs.
fn exit(app: &AppHandle) {
    // tauri ends the process with `process::exit`, which never drops the
    // Sentry guard: send the error first.
    if let Some(client) = sentry::Hub::main().client() {
        client.flush(Some(std::time::Duration::from_secs(2)));
    }
    app.exit(1);
}

#[cfg(windows)]
mod windows {
    use std::path::PathBuf;

    use tauri::{App, Manager};
    use tauri_plugin_opener::OpenerExt;

    use super::exit;

    const DOWNLOAD_BUTTON: &str = "Download WebView2";
    const DOWNLOAD_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/#download";

    pub const RUNTIME_MISSING: &str = "The app needs the Microsoft Edge WebView2 Runtime, which is missing or damaged for this Windows account.";

    pub const CREATION_FAILED: &str = "The app could not open its window because Microsoft Edge WebView2 failed to start. Reinstalling WebView2 usually fixes this.";

    /// Picks the profile folder for the second attempt, and names the choice
    /// for Sentry.
    ///
    /// WebView2 keeps its profile in `EBWebView` inside the folder it is
    /// given. If that profile exists, it may be corrupt: move it aside and
    /// retry in the same place, so a repaired profile is kept for later
    /// launches. The frontend keeps nothing in browser storage, so nothing is
    /// lost. Otherwise, or if it cannot be moved (another process holds it),
    /// try a fresh profile in the temp folder.
    pub fn recovery_data_directory(app: &App) -> (Option<PathBuf>, &'static str) {
        if let Ok(base) = app.path().app_local_data_dir() {
            let profile = base.join("EBWebView");
            if profile.exists() {
                let broken = base.join("EBWebView.broken");
                let _ = std::fs::remove_dir_all(&broken);
                match std::fs::rename(&profile, &broken) {
                    Ok(()) => return (None, "reset_profile"),
                    Err(e) => tracing::warn!(
                        error = %e,
                        path = %profile.display(),
                        "could not move the WebView2 profile aside"
                    ),
                }
            }
        }

        let temp = std::env::temp_dir().join(&app.config().identifier);
        let _ = std::fs::remove_dir_all(temp.join("EBWebView"));
        (Some(temp), "temp_profile")
    }

    /// Tells the user what failed in a native dialog, since no webview exists
    /// to show one, then exits the app once they close it.
    ///
    /// The dialog runs on its own thread so setup returns and the event loop
    /// keeps running: tao destroys the windows of the failed attempts from
    /// the event loop, so blocking it would leave them blank behind the
    /// dialog.
    pub fn report(app: &App, problem: &'static str, error: String) {
        let app = app.handle().clone();
        std::thread::spawn(move || {
            let download = rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("freeCodeCamp Exam Environment")
                .set_description(format!(
                    "{problem}\n\n\
                     Choose \"{DOWNLOAD_BUTTON}\", download the Evergreen Standalone Installer for your computer, run it as administrator, then reopen the app.\n\n\
                     Details: {error}"
                ))
                .set_buttons(rfd::MessageButtons::OkCancelCustom(
                    DOWNLOAD_BUTTON.to_string(),
                    "Close".to_string(),
                ))
                .show()
                == rfd::MessageDialogResult::Custom(DOWNLOAD_BUTTON.to_string());

            if download && let Err(e) = app.opener().open_url(DOWNLOAD_URL, None::<&str>) {
                tracing::warn!(error = %e, "could not open the WebView2 download page");
            }
            exit(&app);
        });
    }
}
