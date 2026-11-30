use lite_core::adblock::{
    FACEBOOK_ADBLOCK_SCRIPT, INSTAGRAM_ADBLOCK_SCRIPT, YOUTUBE_ADBLOCK_SCRIPT, ZALO_ADBLOCK_SCRIPT,
};
use lite_core::{extract_url_host, host_matches_any};

/// 3-tier lifecycle classification for integrated WebView2 platforms:
/// - `Messaging`: stays awake once opened to keep realtime notifications & active chats intact.
/// - `HeavyMedia`: pauses media on leave (except background audio), sleeps after 2m, unloads to 0 MB after 5m.
/// - `Workspace`: AI & productivity tools with long sleep timeout (15-20m) and NEVER auto-unloaded
///   so unsent prompts, streaming responses, and Google Sheets edits are never lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTier {
    Messaging,
    HeavyMedia,
    Workspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum AppId {
    Zalo = 0,
    YouTube = 1,
    Messenger = 2,
    Facebook = 3,
    Telegram = 4,
    Instagram = 5,
    Gemini = 6,
    Sheets = 7,
}

impl AppId {
    pub const COUNT: usize = 8;
    pub const ALL: [AppId; Self::COUNT] = [
        AppId::Zalo,
        AppId::YouTube,
        AppId::Messenger,
        AppId::Facebook,
        AppId::Telegram,
        AppId::Instagram,
        AppId::Gemini,
        AppId::Sheets,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "zalo" | "1" => Some(Self::Zalo),
            "youtube" | "yt" | "2" => Some(Self::YouTube),
            "messenger" | "msg" | "3" => Some(Self::Messenger),
            "facebook" | "fb" | "4" => Some(Self::Facebook),
            "telegram" | "tg" | "tele" | "5" => Some(Self::Telegram),
            "instagram" | "ig" | "insta" | "6" => Some(Self::Instagram),
            "gemini" | "ai" | "7" => Some(Self::Gemini),
            "sheets" | "sheet" | "gsheets" | "8" => Some(Self::Sheets),
            _ => None,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Zalo => "zalo",
            Self::YouTube => "youtube",
            Self::Messenger => "messenger",
            Self::Facebook => "facebook",
            Self::Telegram => "telegram",
            Self::Instagram => "instagram",
            Self::Gemini => "gemini",
            Self::Sheets => "sheets",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Zalo => "Zalo",
            Self::YouTube => "YouTube",
            Self::Messenger => "Messenger",
            Self::Facebook => "Facebook",
            Self::Telegram => "Telegram",
            Self::Instagram => "Instagram",
            Self::Gemini => "Chat Gemini",
            Self::Sheets => "Google Sheets",
        }
    }

    pub const fn tier(self) -> AppTier {
        match self {
            Self::Zalo | Self::Messenger | Self::Telegram => AppTier::Messaging,
            Self::YouTube | Self::Facebook | Self::Instagram => AppTier::HeavyMedia,
            Self::Gemini | Self::Sheets => AppTier::Workspace,
        }
    }

    /// Official entry URL for each platform.
    /// - Messenger uses `facebook.com/messages/t/` sharing one `WebContext` with Facebook.
    /// - Telegram defaults to Web K (`web.telegram.org/k/`) for the lowest RAM footprint.
    /// - Gemini & Google Sheets share Google auth cookies with YouTube inside the same `WebContext`.
    pub const fn url(self) -> &'static str {
        match self {
            Self::Zalo => "https://chat.zalo.me/",
            Self::YouTube => "https://www.youtube.com/",
            Self::Messenger => "https://www.facebook.com/messages/t/",
            Self::Facebook => "https://www.facebook.com/",
            Self::Telegram => "https://web.telegram.org/k/",
            Self::Instagram => "https://www.instagram.com/",
            Self::Gemini => "https://gemini.google.com/",
            Self::Sheets => "https://docs.google.com/spreadsheets/",
        }
    }

    /// Show Windows tray balloon popups & unread count badges only for realtime messaging apps
    /// (Zalo, Messenger, Telegram) to avoid noisy notification spam or false unread badges on
    /// spreadsheet/video titles.
    pub const fn notify_balloon(self) -> bool {
        matches!(self.tier(), AppTier::Messaging)
    }

    /// Inactivity duration (seconds) before an inactive tab is automatically suspended via
    /// `ICoreWebView2_3::TrySuspend`.
    /// - Tier 1 (Zalo, Messenger, Telegram): never auto-suspended so WebSocket/MTProto stay alive.
    /// - Tier 2 (YouTube, Facebook, Instagram): 2 minutes (protected automatically if playing audio).
    /// - Tier 3 (Chat Gemini, Google Sheets): 15-20 minutes so long AI streams & Sheets autosave finish safely.
    pub const fn auto_sleep_after_secs(self) -> Option<u64> {
        match self {
            Self::Zalo | Self::Messenger | Self::Telegram => None,
            Self::YouTube | Self::Facebook | Self::Instagram => Some(120),
            Self::Gemini => Some(900),
            Self::Sheets => Some(1200),
        }
    }

    /// Inactivity duration (seconds) before an inactive heavy tab is completely dropped back to 0 MB
    /// (preserving `last_url` so clicking it again restores where you left off).
    /// - Tier 1 (Zalo, Messenger, Telegram): NEVER auto-unloaded once opened.
    /// - Tier 2 (YouTube, Facebook, Instagram): auto-unloads after 5 minutes inactive (unless playing audio).
    /// - Tier 3 (Chat Gemini, Google Sheets): NEVER auto-unloaded to guarantee zero data/draft loss
    ///   (right-click icon on Sidebar to manually drop to 0 MB anytime).
    pub const fn auto_unload_after_secs(self) -> Option<u64> {
        match self {
            Self::Zalo | Self::Messenger | Self::Telegram => None,
            Self::YouTube | Self::Facebook | Self::Instagram => Some(300),
            Self::Gemini | Self::Sheets => None,
        }
    }

    /// Returns whether `url` is safe to save and restore after unloading a tab
    /// (avoids saving transient OAuth/login/checkpoint redirects or blank pages).
    pub fn is_restorable_url(self, url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        let Some(host) = extract_url_host(&lower) else {
            return false;
        };
        if lower.contains("/login")
            || lower.contains("/checkpoint")
            || lower.contains("/recover")
            || lower.contains("/two_step")
            || lower.contains("/signin")
            || lower.contains("/accounts/")
            || lower.contains("consent.")
        {
            return false;
        }
        match self {
            Self::Zalo => host_matches_any(&host, &["chat.zalo.me"]),
            Self::YouTube => host_matches_any(&host, &["youtube.com"]),
            Self::Messenger => {
                host_matches_any(&host, &["messenger.com"])
                    || (host_matches_any(&host, &["facebook.com"]) && lower.contains("/messages"))
            }
            Self::Facebook => {
                host_matches_any(&host, &["facebook.com"]) && !lower.contains("/messages")
            }
            Self::Telegram => host_matches_any(&host, &["web.telegram.org"]),
            Self::Instagram => host_matches_any(&host, &["instagram.com"]),
            Self::Gemini => host_matches_any(&host, &["gemini.google.com"]),
            Self::Sheets => {
                host_matches_any(&host, &["docs.google.com"]) && lower.contains("/spreadsheets")
            }
        }
    }

    /// Pause `<video>/<audio>` elements automatically when switching away or hiding the window.
    /// Applies to heavy auto-playing feed apps (Facebook & Instagram Reels/Stories).
    pub const fn pause_media_on_leave(self) -> bool {
        matches!(self, Self::Facebook | Self::Instagram)
    }

    /// Returns `true` when a `window.open` / `_blank` request should navigate the CURRENT WebView
    /// in-place instead of spawning an unmanaged floating popup window or leaving Social Lite.
    ///
    /// Crucially handles Google Sheets clicking a file from `docs.google.com/spreadsheets/`
    /// (which normally calls `window.open("https://docs.google.com/spreadsheets/d/...")`),
    /// while leaving Drive Picker, Print, Export, and OAuth popups untouched.
    pub fn should_navigate_in_place(self, url: &str) -> bool {
        if self != Self::Sheets {
            return false;
        }
        let lower = url.trim().to_ascii_lowercase();
        let Some(host) = extract_url_host(&lower) else {
            return false;
        };
        host == "docs.google.com"
            && lower.contains("/spreadsheets")
            && !lower.contains("/picker")
            && !lower.contains("/export")
            && !lower.contains("/print")
            && !lower.contains("format=")
    }

    /// Returns whether a popup/new-window URL should remain inside WebView2 (platform / OAuth /
    /// 2FA / CDN) or be delegated to the user's default browser (third-party external links).
    pub fn is_allowed_in_app_url(self, url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        if lower.starts_with("about:")
            || lower.starts_with("blob:")
            || lower.starts_with("data:")
            || lower.starts_with("javascript:")
        {
            return true;
        }

        let Some(host) = extract_url_host(&lower) else {
            return true;
        };

        // Always open Meta, YouTube, and Google outbound link redirectors in the default browser
        if matches!(
            host.as_str(),
            "l.facebook.com" | "lm.facebook.com" | "l.instagram.com"
        ) {
            return false;
        }
        if host_matches_any(&host, &["youtube.com"]) && lower.contains("/redirect") {
            return false;
        }
        if host == "www.google.com" && (lower.contains("/url?") || lower.ends_with("/url")) {
            return false;
        }

        match self {
            Self::Zalo => host_matches_any(
                &host,
                &["zalo.me", "zaloapp.com", "zadn.vn", "zdn.vn", "zing.vn"],
            ),
            Self::YouTube => {
                if host_matches_any(
                    &host,
                    &[
                        "youtube.com",
                        "youtu.be",
                        "googlevideo.com",
                        "ytimg.com",
                        "accounts.google.com",
                        "accounts.youtube.com",
                        "myaccount.google.com",
                        "consent.google.com",
                        "consent.youtube.com",
                        "gstatic.com",
                        "googleusercontent.com",
                        "ogs.google.com",
                        "apis.google.com",
                    ],
                ) {
                    return true;
                }
                is_google_auth_subpath(&host, &lower)
            }
            Self::Messenger | Self::Facebook => host_matches_any(
                &host,
                &[
                    "facebook.com",
                    "messenger.com",
                    "fb.com",
                    "fbcdn.net",
                    "fbsbx.com",
                    "meta.com",
                ],
            ),
            Self::Telegram => host_matches_any(&host, &["web.telegram.org", "telegram.org"]),
            Self::Instagram => host_matches_any(
                &host,
                &[
                    "instagram.com",
                    "cdninstagram.com",
                    "fbcdn.net",
                    "facebook.com",
                    "meta.com",
                ],
            ),
            Self::Gemini => {
                if host_matches_any(
                    &host,
                    &[
                        "gemini.google.com",
                        "accounts.google.com",
                        "myaccount.google.com",
                        "consent.google.com",
                        "gstatic.com",
                        "googleusercontent.com",
                        "ogs.google.com",
                        "apis.google.com",
                        "clients6.google.com",
                        "drive.google.com",
                        "docs.google.com",
                    ],
                ) {
                    return true;
                }
                is_google_auth_subpath(&host, &lower)
            }
            Self::Sheets => {
                if host_matches_any(
                    &host,
                    &[
                        "docs.google.com",
                        "drive.google.com",
                        "sheets.googleapis.com",
                        "clients6.google.com",
                        "accounts.google.com",
                        "myaccount.google.com",
                        "consent.google.com",
                        "gstatic.com",
                        "googleusercontent.com",
                        "ogs.google.com",
                        "apis.google.com",
                    ],
                ) {
                    return true;
                }
                is_google_auth_subpath(&host, &lower)
            }
        }
    }

    /// Attach Chromium network-level AdBlock filters only to ad-bearing platforms.
    /// Skipping ad-free platforms (Telegram, Chat Gemini, Google Sheets) prevents synthetic
    /// `204 No Content` responses from ever interfering with Google Workspace app scripts.
    pub const fn uses_network_adblock(self) -> bool {
        matches!(
            self,
            Self::Zalo | Self::YouTube | Self::Messenger | Self::Facebook | Self::Instagram
        )
    }

    /// Scoped initialization scripts per app:
    /// - Adds Ctrl+1..8 tab-switching hotkeys via IPC (never intercepting Shift/Alt combos)
    /// - Provides `window.__slPauseAllMedia()` for clean media pausing
    /// - Applies platform-specific AdBlock scripts strictly scoped by hostname
    pub const fn init_scripts(self) -> &'static [&'static str] {
        match self {
            Self::Zalo => &[SHARED_CONTENT_SCRIPT, ZALO_ADBLOCK_SCRIPT],
            Self::YouTube => &[SHARED_CONTENT_SCRIPT, YOUTUBE_ADBLOCK_SCRIPT],
            Self::Messenger | Self::Facebook => &[SHARED_CONTENT_SCRIPT, FACEBOOK_ADBLOCK_SCRIPT],
            Self::Instagram => &[SHARED_CONTENT_SCRIPT, INSTAGRAM_ADBLOCK_SCRIPT],
            Self::Telegram | Self::Gemini | Self::Sheets => &[SHARED_CONTENT_SCRIPT],
        }
    }
}

fn is_google_auth_subpath(host: &str, lower_url: &str) -> bool {
    host == "www.google.com"
        && (lower_url.contains("/recaptcha")
            || lower_url.contains("/signin")
            || lower_url.contains("/accounts"))
}

/// Allowed `IndexedDB` domain substrings preserved during startup & Safe Clean.
/// Crucially preserves:
/// - `zalo.me` / `zaloapp.com` (Zalo chat cache)
/// - `facebook.com` / `messenger.com` (Messenger E2EE keys/PIN cache)
/// - `telegram.org` (Telegram Web K/A chat & session cache)
/// - `instagram.com`, `gemini.google.com`, `docs.google.com`, `drive.google.com`
pub const ALLOWED_ALL_IDB_DOMAINS: &[&str] = &[
    "zalo.me",
    "zaloapp.com",
    "facebook.com",
    "messenger.com",
    "youtube.com",
    "telegram.org",
    "instagram.com",
    "gemini.google.com",
    "docs.google.com",
    "drive.google.com",
    "sheets.googleapis.com",
    "accounts.google.com",
];

/// Trusted origins auto-granted Microphone/Camera/Notification/Clipboard/Autoplay permissions
/// inside Social Lite (including Clipboard Read for Google Sheets & Chat Gemini).
pub const TRUSTED_PERMISSION_DOMAINS: &[&str] = &[
    "zalo.me",
    "zaloapp.com",
    "facebook.com",
    "messenger.com",
    "youtube.com",
    "telegram.org",
    "instagram.com",
    "gemini.google.com",
    "docs.google.com",
    "drive.google.com",
];

const SHARED_CONTENT_SCRIPT: &str = r#"
(function() {
    if (window.__slInitialized) return;
    window.__slInitialized = true;

    // Bind native WebView2 bridge at document-start instead of relying on `window.ipc`
    // (which we strip because wry's non-configurable `window.ipc` collides with Google Sheets'
    // Closure-minified top-level `ipc` identifier).
    var postMsg = (window.chrome && window.chrome.webview && typeof window.chrome.webview.postMessage === 'function')
        ? window.chrome.webview.postMessage.bind(window.chrome.webview)
        : null;

    window.__slPauseAllMedia = function() {
        try {
            document.querySelectorAll('video, audio').forEach(function(m) {
                try { if (!m.paused) m.pause(); } catch (_) {}
            });
        } catch (_) {}
    };

    window.addEventListener('keydown', function(e) {
        if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && !e.repeat) {
            if (e.key >= '1' && e.key <= '8' && e.key.length === 1) {
                e.preventDefault();
                if (postMsg) {
                    postMsg('switch:' + e.key);
                }
            }
        }
    }, true);
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_routing_and_oauth_domains() {
        // Zalo
        assert!(AppId::Zalo.is_allowed_in_app_url("https://chat.zalo.me/"));
        assert!(AppId::Zalo.is_allowed_in_app_url("https://id.zalo.me/account"));
        assert!(!AppId::Zalo.is_allowed_in_app_url("https://shopee.vn/item"));

        // YouTube & Google Auth
        assert!(AppId::YouTube.is_allowed_in_app_url("https://www.youtube.com/watch?v=123"));
        assert!(AppId::YouTube.is_allowed_in_app_url("https://accounts.google.com/v3/signin"));
        assert!(AppId::YouTube.is_allowed_in_app_url("https://accounts.youtube.com/accounts/SetSID"));
        assert!(!AppId::YouTube.is_allowed_in_app_url("https://www.youtube.com/redirect?q=https://example.com"));
        assert!(!AppId::YouTube.is_allowed_in_app_url("https://example.com"));

        // Facebook & Messenger (including 2026 facebook.com/messages + outbound l.facebook.com redirect)
        assert!(AppId::Messenger.is_allowed_in_app_url("https://www.facebook.com/messages/t/12345"));
        assert!(AppId::Messenger.is_allowed_in_app_url("https://accountscenter.facebook.com/"));
        assert!(AppId::Facebook.is_allowed_in_app_url("https://www.facebook.com/watch"));
        assert!(!AppId::Facebook.is_allowed_in_app_url("https://l.facebook.com/l.php?u=https%3A%2F%2Fvnexpress.net"));
        assert!(!AppId::Messenger.is_allowed_in_app_url("https://lm.facebook.com/l.php?u=https%3A%2F%2Fshopee.vn"));

        // Telegram Web
        assert!(AppId::Telegram.is_allowed_in_app_url("https://web.telegram.org/k/"));
        assert!(AppId::Telegram.is_allowed_in_app_url("https://web.telegram.org/a/"));
        assert!(AppId::Telegram.is_allowed_in_app_url("https://telegram.org/faq"));
        assert!(!AppId::Telegram.is_allowed_in_app_url("https://github.com/rust-lang/rust"));

        // Instagram (including Facebook login & l.instagram.com outbound redirector)
        assert!(AppId::Instagram.is_allowed_in_app_url("https://www.instagram.com/reels/"));
        assert!(AppId::Instagram.is_allowed_in_app_url("https://www.facebook.com/login.php"));
        assert!(AppId::Instagram.is_allowed_in_app_url("https://accountscenter.meta.com/"));
        assert!(!AppId::Instagram.is_allowed_in_app_url("https://l.instagram.com/?u=https%3A%2F%2Fexample.com"));
        assert!(!AppId::Instagram.is_allowed_in_app_url("https://example.com"));

        // Chat Gemini (Google Auth, Drive & Docs export, external citations outside)
        assert!(AppId::Gemini.is_allowed_in_app_url("https://gemini.google.com/app/abc123"));
        assert!(AppId::Gemini.is_allowed_in_app_url("https://accounts.google.com/v3/signin"));
        assert!(AppId::Gemini.is_allowed_in_app_url("https://drive.google.com/picker"));
        assert!(AppId::Gemini.is_allowed_in_app_url("https://docs.google.com/document/d/123"));
        assert!(!AppId::Gemini.is_allowed_in_app_url("https://www.google.com/url?q=https://example.com"));
        assert!(!AppId::Gemini.is_allowed_in_app_url("https://en.wikipedia.org/wiki/Rust"));

        // Google Sheets (in-place file navigation vs picker/export vs external cell hyperlinks)
        assert!(AppId::Sheets.should_navigate_in_place("https://docs.google.com/spreadsheets/d/1BxiMVs0XRA5nFMdKvBdBZjgmUUqptlbs74OgvE2upms/edit"));
        assert!(AppId::Sheets.should_navigate_in_place("https://docs.google.com/spreadsheets/u/0/create"));
        assert!(!AppId::Sheets.should_navigate_in_place("https://docs.google.com/spreadsheets/d/abc/export?format=xlsx"));
        assert!(!AppId::Sheets.should_navigate_in_place("https://accounts.google.com/v3/signin"));
        assert!(AppId::Sheets.is_allowed_in_app_url("https://docs.google.com/spreadsheets/d/abc/edit"));
        assert!(AppId::Sheets.is_allowed_in_app_url("https://drive.google.com/picker"));
        assert!(!AppId::Sheets.is_allowed_in_app_url("https://www.google.com/url?q=https://shopee.vn"));
        assert!(!AppId::Sheets.is_allowed_in_app_url("https://shopee.vn/item"));
    }

    #[test]
    fn test_3tier_sleep_unload_and_notification_policies() {
        // Tier 1: Messaging
        for app in [AppId::Zalo, AppId::Messenger, AppId::Telegram] {
            assert_eq!(app.tier(), AppTier::Messaging);
            assert!(app.notify_balloon());
            assert_eq!(app.auto_sleep_after_secs(), None);
            assert_eq!(app.auto_unload_after_secs(), None);
            assert!(!app.pause_media_on_leave());
        }

        // Tier 2: Heavy Media
        for app in [AppId::YouTube, AppId::Facebook, AppId::Instagram] {
            assert_eq!(app.tier(), AppTier::HeavyMedia);
            assert!(!app.notify_balloon());
            assert_eq!(app.auto_sleep_after_secs(), Some(120));
            assert_eq!(app.auto_unload_after_secs(), Some(300));
        }
        assert!(!AppId::YouTube.pause_media_on_leave());
        assert!(AppId::Facebook.pause_media_on_leave());
        assert!(AppId::Instagram.pause_media_on_leave());

        // Tier 3: AI & Workspace (long sleep, NEVER auto-unload)
        assert_eq!(AppId::Gemini.tier(), AppTier::Workspace);
        assert_eq!(AppId::Sheets.tier(), AppTier::Workspace);
        assert!(!AppId::Gemini.notify_balloon());
        assert!(!AppId::Sheets.notify_balloon());
        assert_eq!(AppId::Gemini.auto_sleep_after_secs(), Some(900));
        assert_eq!(AppId::Sheets.auto_sleep_after_secs(), Some(1200));
        assert_eq!(AppId::Gemini.auto_unload_after_secs(), None);
        assert_eq!(AppId::Sheets.auto_unload_after_secs(), None);

        // Network AdBlock only on ad-bearing platforms (never on Google Sheets / Gemini / Telegram)
        for app in [
            AppId::Zalo,
            AppId::YouTube,
            AppId::Messenger,
            AppId::Facebook,
            AppId::Instagram,
        ] {
            assert!(app.uses_network_adblock());
        }
        for app in [AppId::Telegram, AppId::Gemini, AppId::Sheets] {
            assert!(!app.uses_network_adblock());
        }

        // Restorable URLs
        assert!(AppId::YouTube.is_restorable_url("https://www.youtube.com/watch?v=abc123"));
        assert!(!AppId::YouTube.is_restorable_url("https://accounts.google.com/v3/signin"));
        assert!(AppId::Facebook.is_restorable_url("https://www.facebook.com/groups/rust"));
        assert!(!AppId::Facebook.is_restorable_url("https://www.facebook.com/login/"));
        assert!(!AppId::Facebook.is_restorable_url("https://www.facebook.com/messages/t/123"));
        assert!(AppId::Messenger.is_restorable_url("https://www.facebook.com/messages/t/123"));
        assert!(AppId::Telegram.is_restorable_url("https://web.telegram.org/k/#@rustlang"));
        assert!(AppId::Instagram.is_restorable_url("https://www.instagram.com/reels/"));
        assert!(!AppId::Instagram.is_restorable_url("https://www.instagram.com/accounts/login/"));
        assert!(AppId::Gemini.is_restorable_url("https://gemini.google.com/app/12345"));
        assert!(AppId::Sheets.is_restorable_url("https://docs.google.com/spreadsheets/d/abc123/edit"));
    }

    #[test]
    fn test_storage_and_permission_whitelists_cover_all_new_platforms() {
        for required in [
            "zalo.me",
            "facebook.com",
            "messenger.com",
            "youtube.com",
            "telegram.org",
            "instagram.com",
            "gemini.google.com",
            "docs.google.com",
            "drive.google.com",
        ] {
            assert!(
                ALLOWED_ALL_IDB_DOMAINS.contains(&required),
                "Missing {required} from ALLOWED_ALL_IDB_DOMAINS"
            );
            assert!(
                TRUSTED_PERMISSION_DOMAINS.contains(&required),
                "Missing {required} from TRUSTED_PERMISSION_DOMAINS"
            );
        }
    }

    #[test]
    fn test_shared_content_script_uses_native_webview_bridge_without_window_ipc() {
        assert!(
            SHARED_CONTENT_SCRIPT.contains("window.chrome.webview.postMessage"),
            "SHARED_CONTENT_SCRIPT must use native WebView2 postMessage bridge"
        );
        assert!(
            !SHARED_CONTENT_SCRIPT.contains("window.ipc."),
            "SHARED_CONTENT_SCRIPT must never depend on stripped window.ipc global"
        );
    }
}
