use std::sync::{Arc, Mutex};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Profile3, ICoreWebView2Profile6, ICoreWebView2Settings4,
    ICoreWebView2Settings8, ICoreWebView2_13, ICoreWebView2_8,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
};
use webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::BOOL;

use crate::config::TrackingPreventionLevel;

/// Applies lean WebView2 COM settings & profile optimizations shared by both `zalo-lite`
/// and `social-lite`. Every versioned COM cast uses graceful `if let Ok(...)` so older
/// WebView2 Runtime installations remain 100% compatible without crashing.
///
/// Configured behaviors:
/// - `SetAreHostObjectsAllowed(false)`: disables unused WinRT Host Objects bridge (keeps `window.ipc`).
/// - `SetIsGeneralAutofillEnabled(false)` & `SetIsPasswordAutosaveEnabled(false)` on both
///   `ICoreWebView2Settings4` and `ICoreWebView2Profile6`: eliminates Edge autofill/password SQLite I/O.
/// - `SetIsReputationCheckingRequired(false)` (`ICoreWebView2Settings8`): disables SmartScreen URL
///   reputation checks at the COM layer so `EBWebView\SmartScreen` stops regenerating.
/// - `SetPreferredTrackingPreventionLevel` (`ICoreWebView2Profile3`): applies `Balanced` (default,
///   preserving Google/Meta OAuth) or opt-in `Strict`.
pub fn apply_lean_settings(core: &ICoreWebView2, tracking: TrackingPreventionLevel) {
    if let Ok(settings) = unsafe { core.Settings() } {
        let _ = unsafe { settings.SetAreHostObjectsAllowed(false) };

        if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
            let _ = unsafe { s4.SetIsGeneralAutofillEnabled(false) };
            let _ = unsafe { s4.SetIsPasswordAutosaveEnabled(false) };
        }

        if let Ok(s8) = settings.cast::<ICoreWebView2Settings8>() {
            let _ = unsafe { s8.SetIsReputationCheckingRequired(false) };
        }
    }

    if let Ok(wv13) = core.cast::<ICoreWebView2_13>() {
        if let Ok(profile) = unsafe { wv13.Profile() } {
            if let Ok(p6) = profile.cast::<ICoreWebView2Profile6>() {
                let _ = unsafe { p6.SetIsGeneralAutofillEnabled(false) };
                let _ = unsafe { p6.SetIsPasswordAutosaveEnabled(false) };
            }

            if let Ok(p3) = profile.cast::<ICoreWebView2Profile3>() {
                let level = match tracking {
                    TrackingPreventionLevel::Balanced => {
                        COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED
                    }
                    TrackingPreventionLevel::Strict => {
                        COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT
                    }
                };
                let _ = unsafe { p3.SetPreferredTrackingPreventionLevel(level) };
            }
        }
    }
}

/// Checks whether the WebView2 document is currently playing audio (e.g., YouTube music,
/// Zalo/Messenger voice/video call, Gemini Live) via `ICoreWebView2_8::IsDocumentPlayingAudio`.
/// Used to guard Windows Efficiency Mode (`EcoQoS`) so active audio never stutters.
pub fn is_core_playing_audio(core: &ICoreWebView2) -> bool {
    let Ok(wv8) = core.cast::<ICoreWebView2_8>() else {
        return false;
    };
    let mut playing = BOOL(0);
    unsafe { wv8.IsDocumentPlayingAudio(&mut playing).is_ok() && playing.as_bool() }
}

/// Registers a JavaScript snippet to execute on every new document created in `core`, waiting
/// synchronously for WebView2 to confirm registration and returning the assigned script ID.
pub fn add_init_script(core: &ICoreWebView2, js: &str) -> Option<String> {
    let core_clone = core.clone();
    let js_owned = js.to_string();
    let script_id = Arc::new(Mutex::new(String::new()));
    let script_id_cb = Arc::clone(&script_id);

    let res = AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            let wide = HSTRING::from(js_owned);
            core_clone
                .AddScriptToExecuteOnDocumentCreated(&wide, &handler)
                .map_err(Into::into)
        }),
        Box::new(move |err, id| {
            if let Ok(mut guard) = script_id_cb.lock() {
                *guard = id;
            }
            err
        }),
    );

    if res.is_ok() {
        script_id
            .lock()
            .ok()
            .map(|g| g.clone())
            .filter(|s| !s.is_empty())
    } else {
        None
    }
}

/// Removes `wry 0.47`'s unconditionally injected `Object.defineProperty(window, 'ipc', ...)`
/// document-created script before any page loads.
///
/// Why this is critical:
/// `wry 0.47` defines `window.ipc` as a **non-configurable** own property on every WebView2
/// instance. Third-party minified web apps whose Closure Compiler / bundler declares a top-level
/// lexical identifier named `ipc` — notably Google Sheets' Vietnamese Homescreen bundle
/// (`homescreen_binary_i18n_core__vi.js`, which defines `ipc` at top-level) — crash immediately
/// with `Uncaught SyntaxError: Identifier 'ipc' has already been declared`, causing
/// `DOCS_initializeModules is not defined` and Google Sheets' "Trouble loading" dialog.
///
/// Safety invariants:
/// - Caller MUST build the `wry::WebView` with **no** `.with_initialization_script(...)` and
///   **no** `.with_url(...)`, then call `strip_wry_ipc_global(&core)` immediately before adding
///   app init scripts and calling `navigate(&core, url)`.
/// - Adds a 1-byte `";"` probe script to discover the current monotonic script ID `n`, removes
///   the probe `n`, and removes ONLY `n - 1` (the single script `wry::attach_ipc_handler` just
///   registered). Earlier WebView2 runtime internal scripts (e.g. ID `"1"` bootstrapping
///   `window.chrome.webview`) are NEVER touched.
/// - IPC handlers registered via `WebViewBuilder::with_ipc_handler` continue working natively
///   when content scripts call `window.chrome.webview.postMessage(...)`.
pub fn strip_wry_ipc_global(core: &ICoreWebView2) -> bool {
    let Some(probe_id) = add_init_script(core, ";") else {
        return false;
    };
    let wide_probe = HSTRING::from(probe_id.as_str());
    let _ = unsafe { core.RemoveScriptToExecuteOnDocumentCreated(&wide_probe) };

    if let Some(wry_id) = compute_wry_ipc_script_id(&probe_id) {
        let wide_wry = HSTRING::from(wry_id.as_str());
        return unsafe { core.RemoveScriptToExecuteOnDocumentCreated(&wide_wry) }.is_ok();
    }
    false
}

/// Navigates `core` to `url` via `ICoreWebView2::Navigate`.
pub fn navigate(core: &ICoreWebView2, url: &str) {
    let wide = HSTRING::from(url);
    let _ = unsafe { core.Navigate(&wide) };
}

fn compute_wry_ipc_script_id(probe_id: &str) -> Option<String> {
    let n = probe_id.trim().parse::<u64>().ok()?;
    let prev = n.checked_sub(1)?;
    if prev >= 1 {
        Some(prev.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_wry_ipc_script_id() {
        // Standard Edge WebView2: ID "1" = runtime internal, ID "2" = wry window.ipc, ID "3" = probe
        assert_eq!(compute_wry_ipc_script_id("3"), Some("2".to_string()));
        assert_eq!(compute_wry_ipc_script_id("2"), Some("1".to_string()));
        assert_eq!(compute_wry_ipc_script_id(" 10 "), Some("9".to_string()));
        // Never underflows or returns "0"
        assert_eq!(compute_wry_ipc_script_id("1"), None);
        assert_eq!(compute_wry_ipc_script_id("0"), None);
        assert_eq!(compute_wry_ipc_script_id("non-numeric"), None);
    }
}
