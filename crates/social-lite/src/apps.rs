use lite_core::adblock::{FACEBOOK_ADBLOCK_SCRIPT, YOUTUBE_ADBLOCK_SCRIPT, ZALO_ADBLOCK_SCRIPT};
use lite_core::{extract_url_host, host_matches_any};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum AppId {
    Zalo = 0,
    YouTube = 1,
    Messenger = 2,
    Facebook = 3,
}

impl AppId {
    pub const COUNT: usize = 4;
    pub const ALL: [AppId; Self::COUNT] = [
        AppId::Zalo,
        AppId::YouTube,
        AppId::Messenger,
        AppId::Facebook,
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
            _ => None,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Zalo => "zalo",
            Self::YouTube => "youtube",
            Self::Messenger => "messenger",
            Self::Facebook => "facebook",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Zalo => "Zalo",
            Self::YouTube => "YouTube",
            Self::Messenger => "Messenger",
            Self::Facebook => "Facebook",
        }
    }

    /// Official entry URL for each platform.
    /// Note: Meta retired standalone `messenger.com` in April 2026 and redirects all web chat
    /// traffic to `facebook.com/messages`. Sharing one WebContext means logging into Facebook
    /// once automatically signs into Messenger too.
    pub const fn url(self) -> &'static str {
        match self {
            Self::Zalo => "https://chat.zalo.me/",
            Self::YouTube => "https://www.youtube.com/",
            Self::Messenger => "https://www.facebook.com/messages/t/",
            Self::Facebook => "https://www.facebook.com/",
        }
    }

    /// Show Windows tray balloon popups only for realtime messaging apps (Zalo & Messenger)
    /// to avoid noisy YouTube/Facebook notification spam.
    pub const fn notify_balloon(self) -> bool {
        matches!(self, Self::Zalo | Self::Messenger)
    }

    /// Inactivity duration (seconds) before an inactive tab is automatically suspended via
    /// `ICoreWebView2_3::TrySuspend`.
    /// - Zalo & Messenger stay awake once opened so active chats & WebSocket notifications never drop.
    /// - Facebook sleeps after 2 minutes inactive.
    /// - YouTube sleeps after 2 minutes ONLY when NOT playing audio.
    pub const fn auto_sleep_after_secs(self) -> Option<u64> {
        match self {
            Self::Zalo | Self::Messenger => None,
            Self::Facebook => Some(120),
            Self::YouTube => Some(120),
        }
    }

    /// Inactivity duration (seconds) before an inactive heavy tab is completely dropped back to 0 MB
    /// (preserving `last_url` so clicking it again restores where you left off).
    /// - Zalo & Messenger are NEVER auto-unloaded once opened (right-click icon to unload manually).
    /// - Facebook auto-unloads after 5 minutes inactive.
    /// - YouTube auto-unloads after 5 minutes ONLY when NOT playing audio.
    pub const fn auto_unload_after_secs(self) -> Option<u64> {
        match self {
            Self::Zalo | Self::Messenger => None,
            Self::Facebook => Some(300),
            Self::YouTube => Some(300),
        }
    }

    /// Returns whether `url` is safe to save and restore after auto-unloading a tab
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
        }
    }

    /// Pause `<video>/<audio>` elements automatically when switching away or hiding the window.
    pub const fn pause_media_on_leave(self) -> bool {
        matches!(self, Self::Facebook)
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

        // Always open Facebook & YouTube outbound link redirectors in the default browser
        if matches!(host.as_str(), "l.facebook.com" | "lm.facebook.com") {
            return false;
        }
        if host_matches_any(&host, &["youtube.com"]) && lower.contains("/redirect") {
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
                // Allow Google auth/recaptcha subpaths while sending normal web searches outside
                host == "www.google.com"
                    && (lower.contains("/recaptcha")
                        || lower.contains("/signin")
                        || lower.contains("/accounts"))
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
        }
    }

    /// Scoped initialization scripts per app:
    /// - Adds Ctrl+1/2/3/4 tab-switching hotkeys via IPC
    /// - Provides `window.__slPauseAllMedia()` for clean media pausing
    /// - Applies platform-specific AdBlock scripts strictly scoped by hostname
    pub const fn init_scripts(self) -> &'static [&'static str] {
        match self {
            Self::Zalo => &[SHARED_CONTENT_SCRIPT, ZALO_ADBLOCK_SCRIPT],
            Self::YouTube => &[SHARED_CONTENT_SCRIPT, YOUTUBE_ADBLOCK_SCRIPT],
            Self::Messenger | Self::Facebook => &[SHARED_CONTENT_SCRIPT, FACEBOOK_ADBLOCK_SCRIPT],
        }
    }
}

/// Allowed `IndexedDB` domain substrings preserved during startup & Safe Clean.
/// Crucially preserves `facebook.com` / `messenger.com` so Messenger E2EE keys/PIN cache remain intact.
pub const ALLOWED_ALL_IDB_DOMAINS: &[&str] = &[
    "zalo.me",
    "zaloapp.com",
    "facebook.com",
    "messenger.com",
    "youtube.com",
];

/// Trusted origins auto-granted Microphone/Camera/Notification/Clipboard permissions inside Social Lite.
pub const TRUSTED_PERMISSION_DOMAINS: &[&str] = &[
    "zalo.me",
    "zaloapp.com",
    "facebook.com",
    "messenger.com",
    "youtube.com",
];

const SHARED_CONTENT_SCRIPT: &str = r#"
(function() {
    if (window.__slInitialized) return;
    window.__slInitialized = true;

    window.__slPauseAllMedia = function() {
        try {
            document.querySelectorAll('video, audio').forEach(function(m) {
                try { if (!m.paused) m.pause(); } catch (_) {}
            });
        } catch (_) {}
    };

    window.addEventListener('keydown', function(e) {
        if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
            if (e.key === '1' || e.key === '2' || e.key === '3' || e.key === '4') {
                e.preventDefault();
                if (window.ipc && window.ipc.postMessage) {
                    window.ipc.postMessage('switch:' + e.key);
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
    }

    #[test]
    fn test_sleep_and_notification_policies() {
        assert!(AppId::Zalo.notify_balloon());
        assert!(AppId::Messenger.notify_balloon());
        assert!(!AppId::YouTube.notify_balloon());
        assert!(!AppId::Facebook.notify_balloon());

        assert_eq!(AppId::Zalo.auto_sleep_after_secs(), None);
        assert_eq!(AppId::Messenger.auto_sleep_after_secs(), None);
        assert_eq!(AppId::Facebook.auto_sleep_after_secs(), Some(120));
        assert_eq!(AppId::YouTube.auto_sleep_after_secs(), Some(120));

        assert_eq!(AppId::Zalo.auto_unload_after_secs(), None);
        assert_eq!(AppId::Messenger.auto_unload_after_secs(), None);
        assert_eq!(AppId::Facebook.auto_unload_after_secs(), Some(300));
        assert_eq!(AppId::YouTube.auto_unload_after_secs(), Some(300));

        assert!(AppId::YouTube.is_restorable_url("https://www.youtube.com/watch?v=abc123"));
        assert!(!AppId::YouTube.is_restorable_url("https://accounts.google.com/v3/signin"));
        assert!(AppId::Facebook.is_restorable_url("https://www.facebook.com/groups/rust"));
        assert!(!AppId::Facebook.is_restorable_url("https://www.facebook.com/login/"));
        assert!(!AppId::Facebook.is_restorable_url("https://www.facebook.com/messages/t/123"));
        assert!(AppId::Messenger.is_restorable_url("https://www.facebook.com/messages/t/123"));
    }
}
