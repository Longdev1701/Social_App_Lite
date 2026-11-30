use lite_core::adblock;
use lite_core::config::TrackingPreventionLevel;
use lite_core::webview as core_webview;
use lite_core::{extract_url_host, host_matches_any};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_3, ICoreWebView2_8, COREWEBVIEW2_PERMISSION_KIND,
    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
};
use webview2_com::{
    take_pwstr, ContainsFullScreenElementChangedEventHandler,
    IsDocumentPlayingAudioChangedEventHandler, PermissionRequestedEventHandler,
    TrySuspendCompletedHandler,
};
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::WinRT::EventRegistrationToken;
use wry::{WebView, WebViewExtWindows};

use crate::apps::{AppId, TRUSTED_PERMISSION_DOMAINS};
use crate::UserEvent;

/// Attaches native WebView2 COM event handlers for:
/// 1. Native Chromium network-level Ad & Tracker blocker (`WebResourceRequested`)
/// 2. Fullscreen transitions (YouTube / Facebook video fullscreen)
/// 3. Trusted permissions (Microphone, Camera, Notifications, Clipboard, Autoplay)
/// 4. Live audio playback state (`IsDocumentPlayingAudioChanged`)
///
/// Every asynchronous callback tags its event with `generation` so stale callbacks
/// arriving after a tab is unloaded/recreated are safely ignored.
pub fn attach_com_handlers(
    webview: &WebView,
    app: AppId,
    generation: u64,
    tracking: TrackingPreventionLevel,
    proxy: EventLoopProxy<UserEvent>,
) {
    let controller = webview.controller();
    let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
        return;
    };

    // 0. Lean WebView2 COM settings & profile (SmartScreen off, Autofill/Password off, HostObjects off, Tracking Prevention)
    core_webview::apply_lean_settings(&core, tracking);

    // 0b. Strip wry's non-configurable `window.ipc` global before registering our init scripts
    //     or navigating (fixes Google Sheets Homescreen `SyntaxError: Identifier 'ipc' has already been declared`).
    core_webview::strip_wry_ipc_global(&core);
    for script in app.init_scripts() {
        core_webview::add_init_script(&core, script);
    }
    if !adblock::is_adblock_enabled() {
        core_webview::add_init_script(
            &core,
            "if (window.__slSetAdBlock) window.__slSetAdBlock(false);",
        );
    }

    // 1. Native network-level AdBlock (only on ad-bearing platforms; skips Google Sheets/Gemini/Telegram)
    if app.uses_network_adblock() {
        adblock::attach_network_adblock(&core);
    }

    // 2. Fullscreen handler (hides native sidebar + enters borderless fullscreen on video)
    let fs_proxy = proxy.clone();
    let mut fs_token = EventRegistrationToken::default();
    let _ = unsafe {
        core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let mut is_fs = BOOL(0);
                    if wv.ContainsFullScreenElement(&mut is_fs).is_ok() {
                        let _ = fs_proxy.send_event(UserEvent::FullscreenChanged(
                            app,
                            generation,
                            is_fs.as_bool(),
                        ));
                    }
                }
                Ok(())
            })),
            &mut fs_token,
        )
    };

    // 3. Trusted permission handler (Microphone/Camera for Zalo & Messenger calls, Notifications, Clipboard)
    let mut perm_token = EventRegistrationToken::default();
    let _ = unsafe {
        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut uri_ptr = PWSTR::null();
                if args.Uri(&mut uri_ptr).is_ok() {
                    let uri = take_pwstr(uri_ptr);
                    if let Some(host) = extract_url_host(&uri) {
                        if host_matches_any(&host, TRUSTED_PERMISSION_DOMAINS) {
                            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                            if args.PermissionKind(&mut kind).is_ok()
                                && (kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                                    || kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA
                                    || kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS
                                    || kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ
                                    || kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY)
                            {
                                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                            }
                        }
                    }
                }
                Ok(())
            })),
            &mut perm_token,
        )
    };

    // 4. Native Chromium audio state change handler (protects YouTube background music from suspension/unload)
    if let Ok(wv8) = core.cast::<ICoreWebView2_8>() {
        let audio_proxy = proxy;
        let mut audio_token = EventRegistrationToken::default();
        let _ = unsafe {
            wv8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(wv) = sender {
                        if let Ok(inner8) = wv.cast::<ICoreWebView2_8>() {
                            let mut playing = BOOL(0);
                            if inner8.IsDocumentPlayingAudio(&mut playing).is_ok() {
                                let _ = audio_proxy.send_event(UserEvent::AudioStateChanged(
                                    app,
                                    generation,
                                    playing.as_bool(),
                                ));
                            }
                        }
                    }
                    Ok(())
                })),
                &mut audio_token,
            )
        };
    }
}

/// Reads the current URL synchronously from the WebView2 Browser Process via COM `Source()`.
/// Works reliably even when the tab's renderer is already suspended via `TrySuspend()`.
pub fn current_url(webview: &WebView) -> Option<String> {
    let controller = webview.controller();
    let core = unsafe { controller.CoreWebView2() }.ok()?;
    let mut uri_ptr = PWSTR::null();
    if unsafe { core.Source(&mut uri_ptr) }.is_ok() && !uri_ptr.is_null() {
        let uri = take_pwstr(uri_ptr);
        if !uri.is_empty() {
            return Some(uri);
        }
    }
    None
}

/// Navigates an existing WebView2 instance in-place via COM `Navigate()` (used both for initial
/// load after stripping `wry`'s `window.ipc` script and for Google Sheets spreadsheet links that
/// otherwise call `window.open(..., "_blank")`).
pub fn navigate(webview: &WebView, url: &str) {
    let controller = webview.controller();
    if let Ok(core) = unsafe { controller.CoreWebView2() } {
        core_webview::navigate(&core, url);
    }
}

/// Navigates back one entry in the WebView2 history stack if possible (helpful after opening a
/// Google Sheet file in-place to return to the Sheets home list).
pub fn go_back(webview: &WebView) -> bool {
    let controller = webview.controller();
    if let Ok(core) = unsafe { controller.CoreWebView2() } {
        let mut can_back = BOOL(0);
        if unsafe { core.CanGoBack(&mut can_back) }.is_ok() && can_back.as_bool() {
            return unsafe { core.GoBack() }.is_ok();
        }
    }
    false
}

/// Synchronizes live JS cosmetic adblock state without forcing a page reload.
pub fn sync_adblock_js(webview: &WebView, enabled: bool) {
    let js = format!("window.__slSetAdBlock && window.__slSetAdBlock({});", enabled);
    let _ = webview.evaluate_script(&js);
}

pub fn is_playing_audio(webview: &WebView) -> bool {
    let controller = webview.controller();
    let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
        return false;
    };
    core_webview::is_core_playing_audio(&core)
}

pub fn is_muted(webview: &WebView) -> bool {
    let controller = webview.controller();
    let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
        return false;
    };
    let Ok(wv8) = core.cast::<ICoreWebView2_8>() else {
        return false;
    };
    let mut muted = BOOL(0);
    unsafe { wv8.IsMuted(&mut muted).is_ok() && muted.as_bool() }
}

pub fn set_muted(webview: &WebView, muted: bool) {
    let controller = webview.controller();
    if let Ok(core) = unsafe { controller.CoreWebView2() } {
        if let Ok(wv8) = core.cast::<ICoreWebView2_8>() {
            let _ = unsafe { wv8.SetIsMuted(muted) };
        }
    }
}

pub fn is_suspended(webview: &WebView) -> bool {
    let controller = webview.controller();
    let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
        return false;
    };
    let Ok(wv3) = core.cast::<ICoreWebView2_3>() else {
        return false;
    };
    let mut suspended = BOOL(0);
    unsafe { wv3.IsSuspended(&mut suspended).is_ok() && suspended.as_bool() }
}

/// Suspends a hidden WebView2 renderer process to slash RAM usage while keeping scroll/DOM state.
/// Caller must ensure `webview.set_visible(false)` has been called first.
pub fn try_suspend(
    webview: &WebView,
    app: AppId,
    generation: u64,
    proxy: EventLoopProxy<UserEvent>,
) {
    let controller = webview.controller();
    let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
        return;
    };
    let Ok(wv3) = core.cast::<ICoreWebView2_3>() else {
        return;
    };
    let _ = unsafe {
        wv3.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(
            move |err, is_successful| {
                if err.is_ok() {
                    let _ = proxy.send_event(UserEvent::TabSuspended(app, generation, is_successful));
                }
                Ok(())
            },
        )))
    };
}

pub fn resume(webview: &WebView) {
    let controller = webview.controller();
    if let Ok(core) = unsafe { controller.CoreWebView2() } {
        if let Ok(wv3) = core.cast::<ICoreWebView2_3>() {
            let mut suspended = BOOL(0);
            if unsafe { wv3.IsSuspended(&mut suspended).is_ok() && suspended.as_bool() } {
                let _ = unsafe { wv3.Resume() };
            }
        }
    }
}
