use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_2, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
};
use webview2_com::WebResourceRequestedEventHandler;
use windows::core::{Interface, HSTRING};
use windows::Win32::System::WinRT::EventRegistrationToken;

static ADBLOCK_ENABLED: AtomicBool = AtomicBool::new(true);
static BLOCKED_REQUESTS: AtomicU64 = AtomicU64::new(0);

pub fn is_adblock_enabled() -> bool {
    ADBLOCK_ENABLED.load(Ordering::Relaxed)
}

pub fn set_adblock_enabled(enabled: bool) {
    ADBLOCK_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn toggle_adblock() -> bool {
    let next = !is_adblock_enabled();
    set_adblock_enabled(next);
    next
}

pub fn blocked_count() -> u64 {
    BLOCKED_REQUESTS.load(Ordering::Relaxed)
}

/// Targeted WebView2 wildcard filters matched natively inside Chromium's C++ network stack.
/// Because we only register ad/tracker patterns instead of `*`, normal traffic (Zalo images,
/// YouTube video streams, Facebook photos, login/OAuth) incurs ZERO IPC overhead.
pub const AD_URL_FILTERS: &[&str] = &[
    // Google / YouTube ad & heavy telemetry endpoints
    "*://*.doubleclick.net/*",
    "*://doubleclick.net/*",
    "*://*.googlesyndication.com/*",
    "*://googlesyndication.com/*",
    "*://*.googleadservices.com/*",
    "*://googleadservices.com/*",
    "*://*.adservice.google.com/*",
    "*://*.adservice.google.com.vn/*",
    "*://*.google-analytics.com/*",
    "*://*.googletagmanager.com/*",
    "*://*.googletagservices.com/*",
    "*://*.youtube.com/pagead/*",
    "*://*.youtube.com/api/stats/ads*",
    "*://*.youtube.com/api/stats/atr*",
    "*://*.youtube.com/ptracking*",
    "*://*.youtube.com/get_midroll_*",
    "*://*.youtube.com/youtubei/v1/log_event*",
    "*://*.youtube.com/pcs/activeview*",
    "*://*.google.com/pagead/*",
    // Facebook / Meta ad & tracking telemetry (huge RAM/CPU saver on Facebook feed)
    "*://*.facebook.com/tr/*",
    "*://*.facebook.com/tr?*",
    "*://pixel.facebook.com/*",
    "*://*.facebook.com/ajax/bz*",
    "*://*.facebook.com/ads/img/*",
    "*://*.facebook.com/ads/audience_network/*",
    "*://*.facebook.com/adnw_*",
    "*://connect.facebook.net/signals/*",
    "*://*.atdmt.com/*",
    // Zalo / Vietnam ad networks & loggers (never blocks zdn.vn/zadn.vn media CDNs!)
    "*://ads.zalo.me/*",
    "*://*.ads.zalo.me/*",
    "*://log.zalo.me/*",
    "*://*.log.zalo.me/*",
    "*://*.zaloapp.com/ads/*",
    "*://*.adtima.vn/*",
    "*://adtima.vn/*",
    "*://*.adtimaserver.vn/*",
    "*://*.admicro.vn/*",
    "*://*.ants.vn/*",
    // Global third-party ad networks & heavy trackers
    "*://*.criteo.com/*",
    "*://*.criteo.net/*",
    "*://*.taboola.com/*",
    "*://*.outbrain.com/*",
    "*://*.amazon-adsystem.com/*",
    "*://*.adnxs.com/*",
    "*://*.pubmatic.com/*",
    "*://*.rubiconproject.com/*",
    "*://*.openx.net/*",
    "*://*.casalemedia.com/*",
    "*://*.scorecardresearch.com/*",
    "*://*.moatads.com/*",
    "*://*.quantserve.com/*",
    "*://*.hotjar.com/*",
    "*://*.mixpanel.com/*",
    "*://*.segment.io/*",
    "*://*.sentry.io/*",
    "*://analytics.tiktok.com/*",
];

/// Attaches the native WebView2 network-level ad & tracker blocker to `core`.
/// Blocked requests immediately receive a lightweight `204 No Content` with CORS headers,
/// preventing ad downloads, script execution, and aggressive retry loops.
pub fn attach_network_adblock(core: &ICoreWebView2) {
    let Ok(core2) = core.cast::<ICoreWebView2_2>() else {
        return;
    };
    let Ok(env) = (unsafe { core2.Environment() }) else {
        return;
    };

    for pattern in AD_URL_FILTERS {
        let wide = HSTRING::from(*pattern);
        let _ = unsafe {
            core.AddWebResourceRequestedFilter(&wide, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
        };
    }

    let mut token = EventRegistrationToken::default();
    let _ = unsafe {
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if !is_adblock_enabled() {
                    return Ok(());
                }
                let Some(args) = args else {
                    return Ok(());
                };
                if let Ok(resp) = env.CreateWebResourceResponse(
                    None,
                    204,
                    &HSTRING::from("No Content"),
                    &HSTRING::from("Access-Control-Allow-Origin: *\r\nCache-Control: no-store\r\n"),
                ) {
                    let _ = args.SetResponse(&resp);
                    BLOCKED_REQUESTS.fetch_add(1, Ordering::Relaxed);
                }
                Ok(())
            })),
            &mut token,
        )
    };
}

/// YouTube ad blocker:
/// 1. Strips `adPlacements`, `playerAds`, `adSlots` from YouTube player JSON responses & initial data
/// 2. Hides all YouTube feed/sidebar/masthead/companion/merch/overlay ads via CSS
/// 3. Auto-skips any fallback video ad segment & clears anti-adblock nags cleanly
pub const YOUTUBE_ADBLOCK_SCRIPT: &str = r##"
(function() {
    if (!location.hostname.endsWith('youtube.com')) return;
    if (window.__slYtAdBlockInstalled) return;
    window.__slYtAdBlockInstalled = true;
    window.__slAdBlockEnabled = true;

    const stripAds = (obj) => {
        if (!window.__slAdBlockEnabled || !obj || typeof obj !== 'object') return obj;
        try {
            if (Array.isArray(obj.adPlacements)) obj.adPlacements = [];
            if (Array.isArray(obj.playerAds)) obj.playerAds = [];
            if (Array.isArray(obj.adSlots)) obj.adSlots = [];
            if (obj.adBreakHeartbeatParams) delete obj.adBreakHeartbeatParams;
            if (obj.playerResponse && typeof obj.playerResponse === 'object') {
                stripAds(obj.playerResponse);
            }
            if (Array.isArray(obj)) {
                for (let i = 0; i < obj.length; i++) {
                    if (obj[i] && obj[i].playerResponse) stripAds(obj[i].playerResponse);
                }
            }
        } catch (_) {}
        return obj;
    };

    // Intercept initial ytInitialPlayerResponse before player reads it
    let _ytInitResp;
    try {
        Object.defineProperty(window, 'ytInitialPlayerResponse', {
            configurable: true,
            get() { return _ytInitResp; },
            set(val) { _ytInitResp = stripAds(val); }
        });
    } catch (_) {}

    // Lightweight JSON.parse wrapper for player/next responses
    const origParse = JSON.parse;
    JSON.parse = function(text, reviver) {
        const res = origParse.call(this, text, reviver);
        if (window.__slAdBlockEnabled && typeof text === 'string' &&
            (text.indexOf('"adPlacements"') !== -1 || text.indexOf('"playerAds"') !== -1 || text.indexOf('"adSlots"') !== -1)) {
            stripAds(res);
        }
        return res;
    };

    // Lightweight Response.prototype.json wrapper for fetch('/youtubei/v1/player')
    if (window.Response && Response.prototype.json) {
        const origJson = Response.prototype.json;
        Response.prototype.json = function() {
            return origJson.call(this).then((data) => stripAds(data));
        };
    }

    const CSS_ID = '__sl-yt-adblock-css';
    const CSS_TEXT = `
        ytd-ad-slot-renderer,
        ytd-banner-promo-renderer,
        ytd-promoted-sparkles-web-renderer,
        ytd-promoted-sparkles-text-search-renderer,
        ytd-promoted-video-renderer,
        ytd-display-ad-renderer,
        ytd-companion-slot-renderer,
        ytd-player-legacy-desktop-watch-ads-renderer,
        ytd-in-feed-ad-layout-renderer,
        ytd-statement-banner-renderer,
        ytd-action-companion-ad-renderer,
        ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"],
        ytd-merch-shelf-renderer,
        ytd-rich-item-renderer:has(ytd-ad-slot-renderer),
        ytd-rich-section-renderer:has(ytd-statement-banner-renderer),
        #masthead-ad,
        #player-ads,
        .ytp-ad-overlay-container,
        .ytp-ad-text-overlay,
        .ytp-ad-module,
        .ytp-suggested-action,
        .ytd-mealbar-promo-renderer,
        tp-yt-paper-dialog:has(ytd-enforcement-message-view-model) {
            display: none !important;
        }
    `;

    const applyCss = () => {
        const existing = document.getElementById(CSS_ID);
        if (!window.__slAdBlockEnabled) {
            if (existing) existing.remove();
            return;
        }
        if (existing) return;
        const style = document.createElement('style');
        style.id = CSS_ID;
        style.textContent = CSS_TEXT;
        (document.head || document.documentElement).appendChild(style);
    };

    window.__slSetAdBlock = (enabled) => {
        window.__slAdBlockEnabled = !!enabled;
        applyCss();
    };

    const skipFallbackAd = () => {
        if (!window.__slAdBlockEnabled) return;
        try {
            const player = document.querySelector('.html5-video-player');
            if (player && player.classList.contains('ad-showing')) {
                const video = player.querySelector('video');
                if (video) {
                    video.muted = true;
                    if (isFinite(video.duration) && video.duration > 0) {
                        video.currentTime = video.duration;
                    }
                }
                const skipBtn = document.querySelector(
                    '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button-slot button'
                );
                if (skipBtn) skipBtn.click();
            }
            // Dismiss anti-adblock popup if rendered and restore playback
            const nag = document.querySelector('ytd-enforcement-message-view-model');
            if (nag) {
                const dialog = nag.closest('tp-yt-paper-dialog');
                if (dialog) dialog.remove();
                const backdrop = document.querySelector('tp-yt-iron-overlay-backdrop');
                if (backdrop) backdrop.remove();
                const video = document.querySelector('video');
                if (video && video.paused) video.play().catch(() => {});
            }
        } catch (_) {}
    };

    const start = () => {
        applyCss();
        setInterval(skipFallbackAd, 450);
    };

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', start);
    } else {
        start();
    }
})();
"##;

/// Facebook & Messenger ad / sponsored post blocker:
/// Removes Sponsored ("Được tài trợ" / "Sponsored") feed cards, right-rail ads, and
/// stops/unloads auto-playing ad `<video>` decoders to dramatically cut Facebook RAM & CPU.
pub const FACEBOOK_ADBLOCK_SCRIPT: &str = r##"
(function() {
    if (!location.hostname.endsWith('facebook.com')) return;
    if (window.__slFbAdBlockInstalled) return;
    window.__slFbAdBlockInstalled = true;
    window.__slAdBlockEnabled = true;

    const CSS_ID = '__sl-fb-adblock-css';
    const CSS_TEXT = `
        [data-sl-ad="1"] {
            display: none !important;
            content-visibility: hidden !important;
        }
        [aria-label="Advertiser"],
        [aria-label="Sponsored"],
        [aria-label="Được tài trợ"],
        a[href*="/ads/about"],
        a[href*="facebook.com/ads/"] {
            display: none !important;
        }
    `;

    const applyCss = () => {
        const existing = document.getElementById(CSS_ID);
        if (!window.__slAdBlockEnabled) {
            if (existing) existing.remove();
            document.querySelectorAll('[data-sl-ad="1"]').forEach((el) => el.removeAttribute('data-sl-ad'));
            return;
        }
        if (existing) return;
        const style = document.createElement('style');
        style.id = CSS_ID;
        style.textContent = CSS_TEXT;
        (document.head || document.documentElement).appendChild(style);
    };

    // Extracts only actually visible characters (defeats Facebook's hidden-span Sponsored obfuscation)
    const getVisibleText = (root) => {
        if (!root) return '';
        let out = '';
        const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, null);
        let node;
        while ((node = walker.nextNode())) {
            const txt = node.nodeValue;
            if (!txt || !txt.trim()) continue;
            const parent = node.parentElement;
            if (!parent) continue;
            const cs = getComputedStyle(parent);
            if (cs.display === 'none' || cs.visibility === 'hidden' || cs.opacity === '0' || parseFloat(cs.fontSize) < 1) {
                continue;
            }
            const rect = parent.getBoundingClientRect();
            if (rect.width === 0 && rect.height === 0) continue;
            out += txt;
        }
        return out.replace(/\s+/g, ' ').trim().toLowerCase();
    };

    const isSponsoredLabel = (s) => {
        return s === 'sponsored' || s === 'được tài trợ' || s === 'quảng cáo';
    };

    const neutralizeAdNode = (node) => {
        if (!node || node.getAttribute('data-sl-ad') === '1') return;
        node.setAttribute('data-sl-ad', '1');
        // Free video/audio decoder memory immediately!
        try {
            node.querySelectorAll('video, audio').forEach((m) => {
                try {
                    m.pause();
                    m.removeAttribute('src');
                    m.load();
                } catch (_) {}
            });
        } catch (_) {}
    };

    const scanAds = () => {
        if (!window.__slAdBlockEnabled) return;
        try {
            // 1. Right-rail Sponsored section (Feed sidebar)
            const rightRail = document.querySelector('[data-pagelet="RightRail"]');
            if (rightRail) {
                rightRail.querySelectorAll('a[href*="/ads/"], a[href*="ad_id="], a[href*="fb_ad"]').forEach((a) => {
                    const card = a.closest('div[data-pagelet]') || a.closest('section') || a.parentElement;
                    if (card && card !== rightRail) neutralizeAdNode(card);
                });
                rightRail.querySelectorAll('h3, span').forEach((el) => {
                    const t = (el.textContent || '').trim().toLowerCase();
                    if (isSponsoredLabel(t)) {
                        const sec = el.closest('div[data-pagelet]') || el.parentElement?.parentElement?.parentElement;
                        if (sec && sec !== rightRail) neutralizeAdNode(sec);
                    }
                });
            }

            // 2. Main Newsfeed / Watch / Marketplace Sponsored cards
            const articles = document.querySelectorAll('[data-pagelet^="FeedUnit"], [role="article"]');
            for (let i = 0; i < articles.length; i++) {
                const art = articles[i];
                if (art.getAttribute('data-sl-ad') === '1') continue;

                // Fast path: direct ad link or aria-label
                if (
                    art.querySelector('a[href*="/ads/about"], a[href*="ad_id="], a[aria-label="Sponsored"], a[aria-label="Được tài trợ"], span[aria-label="Sponsored"], span[aria-label="Được tài trợ"]')
                ) {
                    neutralizeAdNode(art);
                    continue;
                }

                // Header subtitle check (only scan top header links to keep CPU near zero)
                const links = art.querySelectorAll('a[role="link"], span > a');
                const limit = Math.min(links.length, 8);
                for (let j = 0; j < limit; j++) {
                    const link = links[j];
                    const href = link.getAttribute('href') || '';
                    if (href.indexOf('__cft__') !== -1 || href === '#' || href.indexOf('/ads/') !== -1) {
                        const vis = getVisibleText(link);
                        if (isSponsoredLabel(vis)) {
                            neutralizeAdNode(art);
                            break;
                        }
                    }
                }
            }
        } catch (_) {}
    };

    let timer = null;
    const scheduleScan = () => {
        if (timer) return;
        timer = setTimeout(() => {
            timer = null;
            scanAds();
        }, 350);
    };

    window.__slSetAdBlock = (enabled) => {
        window.__slAdBlockEnabled = !!enabled;
        applyCss();
        if (window.__slAdBlockEnabled) scanAds();
    };

    const start = () => {
        applyCss();
        scanAds();
        const mo = new MutationObserver(scheduleScan);
        if (document.body) {
            mo.observe(document.body, { childList: true, subtree: true });
        }
    };

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', start);
    } else {
        start();
    }
})();
"##;

/// Zalo Web ad & promotional banner blocker (strictly scoped to `zalo.me`).
pub const ZALO_ADBLOCK_SCRIPT: &str = r##"
(function() {
    if (!location.hostname.endsWith('zalo.me')) return;
    if (window.__slZaloAdBlockInstalled) return;
    window.__slZaloAdBlockInstalled = true;
    window.__slAdBlockEnabled = true;

    const CSS_ID = '__sl-zalo-adblock-css';
    const CSS_TEXT = `
        .banner-download-pc,
        .za-banner-download,
        [class*='download-pc'],
        [class*='BannerDownload'],
        [class*='ad-banner'],
        [class*='ads-container'],
        [id*='adtima'],
        iframe[src*='adtima'],
        iframe[src*='ads.zalo'] {
            display: none !important;
        }
    `;

    const applyCss = () => {
        const existing = document.getElementById(CSS_ID);
        if (!window.__slAdBlockEnabled) {
            if (existing) existing.remove();
            return;
        }
        if (existing) return;
        const style = document.createElement('style');
        style.id = CSS_ID;
        style.textContent = CSS_TEXT;
        (document.head || document.documentElement).appendChild(style);
    };

    window.__slSetAdBlock = (enabled) => {
        window.__slAdBlockEnabled = !!enabled;
        applyCss();
    };

    if (document.head) applyCss();
    else document.addEventListener('DOMContentLoaded', applyCss);
})();
"##;

/// Instagram Sponsored / Ad post blocker (strictly scoped to `instagram.com`).
/// Hides Sponsored ("Sponsored" / "Được tài trợ" / "Quảng cáo") feed & Reels ad cards
/// and unloads their `<video>`/`<audio>` decoders immediately to save RAM & GPU.
pub const INSTAGRAM_ADBLOCK_SCRIPT: &str = r##"
(function() {
    if (!location.hostname.endsWith('instagram.com')) return;
    if (window.__slIgAdBlockInstalled) return;
    window.__slIgAdBlockInstalled = true;
    window.__slAdBlockEnabled = true;

    const CSS_ID = '__sl-ig-adblock-css';
    const CSS_TEXT = `
        [data-sl-ad="1"] {
            display: none !important;
            content-visibility: hidden !important;
        }
    `;

    const applyCss = () => {
        const existing = document.getElementById(CSS_ID);
        if (!window.__slAdBlockEnabled) {
            if (existing) existing.remove();
            document.querySelectorAll('[data-sl-ad="1"]').forEach((el) => el.removeAttribute('data-sl-ad'));
            return;
        }
        if (existing) return;
        const style = document.createElement('style');
        style.id = CSS_ID;
        style.textContent = CSS_TEXT;
        (document.head || document.documentElement).appendChild(style);
    };

    const isSponsoredLabel = (s) => {
        return s === 'sponsored' || s === 'được tài trợ' || s === 'quảng cáo' || s === 'paid partnership';
    };

    const neutralizeAdNode = (node) => {
        if (!node || node.getAttribute('data-sl-ad') === '1') return;
        node.setAttribute('data-sl-ad', '1');
        try {
            node.querySelectorAll('video, audio').forEach((m) => {
                try {
                    m.pause();
                    m.removeAttribute('src');
                    m.load();
                } catch (_) {}
            });
        } catch (_) {}
    };

    const scanAds = () => {
        if (!window.__slAdBlockEnabled) return;
        try {
            const articles = document.querySelectorAll('article');
            for (let i = 0; i < articles.length; i++) {
                const art = articles[i];
                if (art.getAttribute('data-sl-ad') === '1') continue;

                const header = art.querySelector('header') || art;
                const spans = header.querySelectorAll('span, a');
                const limit = Math.min(spans.length, 16);
                for (let j = 0; j < limit; j++) {
                    const txt = (spans[j].textContent || '').trim().toLowerCase();
                    if (isSponsoredLabel(txt)) {
                        neutralizeAdNode(art);
                        break;
                    }
                }
            }
        } catch (_) {}
    };

    let timer = null;
    const scheduleScan = () => {
        if (timer) return;
        timer = setTimeout(() => {
            timer = null;
            scanAds();
        }, 350);
    };

    window.__slSetAdBlock = (enabled) => {
        window.__slAdBlockEnabled = !!enabled;
        applyCss();
        if (window.__slAdBlockEnabled) scanAds();
    };

    const start = () => {
        applyCss();
        scanAds();
        const mo = new MutationObserver(scheduleScan);
        if (document.body) {
            mo.observe(document.body, { childList: true, subtree: true });
        }
    };

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', start);
    } else {
        start();
    }
})();
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ad_filters_never_block_core_media_cdns() {
        for pattern in AD_URL_FILTERS {
            assert!(
                !pattern.contains("googlevideo.com"),
                "Must not block YouTube video streams: {pattern}"
            );
            assert!(
                !pattern.contains("fbcdn.net"),
                "Must not block Facebook/Messenger media CDN: {pattern}"
            );
            assert!(
                !pattern.contains("cdninstagram.com") && !pattern.contains("instagram.com"),
                "Must not block Instagram media CDN or app: {pattern}"
            );
            assert!(
                !pattern.contains("telegram.org"),
                "Must not block Telegram Web: {pattern}"
            );
            assert!(
                !pattern.contains("zadn.vn") && !pattern.contains("zdn.vn"),
                "Must not block Zalo image CDN: {pattern}"
            );
            assert!(
                !pattern.contains("accounts.google.com")
                    && !pattern.contains("apis.google.com")
                    && !pattern.contains("gstatic.com")
                    && !pattern.contains("googleusercontent.com")
                    && !pattern.contains("gemini.google.com")
                    && !pattern.contains("docs.google.com")
                    && !pattern.contains("drive.google.com")
                    && !pattern.contains("sheets.googleapis.com"),
                "Must not block Google Auth, Gemini, or Google Sheets infrastructure: {pattern}"
            );
        }
        assert!(AD_URL_FILTERS.iter().any(|p| p.contains("doubleclick.net")));
        assert!(AD_URL_FILTERS.iter().any(|p| p.contains("youtube.com/pagead")));
        assert!(AD_URL_FILTERS.iter().any(|p| p.contains("facebook.com/tr")));
        assert!(AD_URL_FILTERS.iter().any(|p| p.contains("adtima.vn")));
    }

    #[test]
    fn test_adblock_toggle_state() {
        set_adblock_enabled(true);
        assert!(is_adblock_enabled());
        assert!(!toggle_adblock());
        assert!(!is_adblock_enabled());
        assert!(toggle_adblock());
        assert!(is_adblock_enabled());
    }
}
