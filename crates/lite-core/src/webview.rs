use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Profile3, ICoreWebView2Profile6, ICoreWebView2Settings4,
    ICoreWebView2Settings8, ICoreWebView2_13, ICoreWebView2_8,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
};
use windows::core::Interface;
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
