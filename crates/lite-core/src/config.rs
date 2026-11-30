use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Edge WebView2 Tracking Prevention level applied via `ICoreWebView2Profile3`.
/// Defaults to `Balanced` so Google OAuth, reCAPTCHA, and Meta cross-domain auth never break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackingPreventionLevel {
    Balanced,
    Strict,
}

/// Native Win32/GDI+ chrome theme for Social Lite Sidebar, Welcome Launcher, and Window Title Bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTheme {
    Dark,
    Light,
}

impl UiTheme {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("light") {
            Self::Light
        } else {
            Self::Dark
        }
    }

    pub const fn is_light(self) -> bool {
        matches!(self, Self::Light)
    }

    pub const fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

impl TrackingPreventionLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Strict => "strict",
        }
    }

    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("strict") {
            Self::Strict
        } else {
            Self::Balanced
        }
    }
}

/// Persistent per-edition configuration loaded from `%LOCALAPPDATA%\<Edition>\config.ini`
/// and optionally overridden by CLI flags (`--no-gpu`, `--low-ram`, `--strict-tracking`,
/// `--webview2-dir <path>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    /// Disable GPU process (`--disable-gpu`) to save 40-100 MB RAM at the cost of higher CPU
    /// during video playback/scrolling. Requires app restart when toggled.
    pub disable_gpu: bool,
    /// Aggressive low-RAM V8 mode: tightens `--max-old-space-size` and adds `--optimize-for-size`.
    pub low_ram_mode: bool,
    /// Edge built-in Tracking Prevention level (`Balanced` default vs `Strict` advanced).
    pub tracking_prevention: TrackingPreventionLevel,
    /// Native UI theme (`Dark` default vs `Light` Airbnb tactile white). Applies live without restart.
    pub theme: UiTheme,
    /// Optional path to a WebView2 Fixed Version runtime directory.
    /// When set and valid on disk, applied via `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`.
    pub fixed_webview2_dir: Option<PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            disable_gpu: false,
            low_ram_mode: false,
            tracking_prevention: TrackingPreventionLevel::Balanced,
            theme: UiTheme::Dark,
            fixed_webview2_dir: None,
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> Self {
        let mut cfg = Self::default();
        let Ok(content) = fs::read_to_string(path) else {
            return cfg;
        };
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "disable_gpu" => cfg.disable_gpu = parse_bool(val),
                "low_ram_mode" => cfg.low_ram_mode = parse_bool(val),
                "tracking_prevention" => {
                    cfg.tracking_prevention = TrackingPreventionLevel::parse(val);
                }
                "theme" => {
                    cfg.theme = UiTheme::parse(val);
                }
                "fixed_webview2_dir" => {
                    if !val.is_empty() {
                        cfg.fixed_webview2_dir = Some(PathBuf::from(val));
                    } else {
                        cfg.fixed_webview2_dir = None;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let fixed_dir = self
            .fixed_webview2_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let text = format!(
            "# Zalo Lite / Social Lite Configuration\n\
             # Changes to GPU / Low-RAM / WebView2 runtime take effect on next restart.\n\
             disable_gpu={}\n\
             low_ram_mode={}\n\
             tracking_prevention={}\n\
             theme={}\n\
             # Optional: full path to an extracted WebView2 Fixed Version runtime folder\n\
             fixed_webview2_dir={}\n",
            self.disable_gpu,
            self.low_ram_mode,
            self.tracking_prevention.as_str(),
            self.theme.as_str(),
            fixed_dir
        );
        fs::write(path, text)
    }

    /// Applies one-shot CLI overrides (`--no-gpu`, `--gpu`, `--low-ram`, `--strict-tracking`,
    /// `--balanced-tracking`, `--webview2-dir <path>`).
    pub fn apply_cli_overrides(&mut self, args: &[String]) {
        for (i, arg) in args.iter().enumerate() {
            if arg.eq_ignore_ascii_case("--no-gpu") {
                self.disable_gpu = true;
            } else if arg.eq_ignore_ascii_case("--gpu") {
                self.disable_gpu = false;
            } else if arg.eq_ignore_ascii_case("--low-ram") {
                self.low_ram_mode = true;
            } else if arg.eq_ignore_ascii_case("--strict-tracking") {
                self.tracking_prevention = TrackingPreventionLevel::Strict;
            } else if arg.eq_ignore_ascii_case("--balanced-tracking") {
                self.tracking_prevention = TrackingPreventionLevel::Balanced;
            } else if arg.eq_ignore_ascii_case("--light") {
                self.theme = UiTheme::Light;
            } else if arg.eq_ignore_ascii_case("--dark") {
                self.theme = UiTheme::Dark;
            } else if arg.eq_ignore_ascii_case("--webview2-dir") {
                if let Some(next) = args.get(i + 1) {
                    let trimmed = next.trim();
                    if !trimmed.is_empty() {
                        self.fixed_webview2_dir = Some(PathBuf::from(trimmed));
                    }
                }
            }
        }
    }

    /// Configures `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` when a valid Fixed Version WebView2
    /// runtime directory is configured. Must be called BEFORE creating the WebView2 environment.
    pub fn apply_fixed_runtime_env(&self) {
        if let Some(ref dir) = self.fixed_webview2_dir {
            if dir.is_dir() {
                env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", dir);
            }
        }
    }
}

fn parse_bool(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserArgsProfile {
    ZaloLite,
    SocialLite,
}

/// Builds the exact Chromium additional browser arguments string for `wry`.
///
/// Key guarantees:
/// 1. **Single `--disable-features=...` flag** (comma-joined) so Chromium never silently drops
///    earlier feature flags.
/// 2. **Restores `wry`'s default flags** that are otherwise silently overridden when calling
///    `.with_additional_browser_args(...)`: `msWebOOUI`, `msPdfOOUI`, `msSmartScreenProtection`,
///    and `--autoplay-policy=no-user-gesture-required` (for `SocialLite`).
/// 3. **Disables `BackForwardCache`, `Prerender2`, `AutofillServerCommunication`** to eliminate
///    20-80 MB of stale DOM/JS snapshots and speculative background renders.
/// 4. **Safe V8 Old-Space Heap ceilings** (`384 MB` for `ZaloLite`, `512 MB` for `SocialLite`;
///    tightened to `256 MB` / `384 MB` + `--optimize-for-size` when `low_ram_mode` is enabled).
/// 5. **Optional `--disable-gpu`** when `disable_gpu` is enabled via `config.ini` or `--no-gpu`.
pub fn build_browser_args(profile: BrowserArgsProfile, config: &AppConfig) -> String {
    let mut args: Vec<String> = Vec::with_capacity(16);

    match profile {
        BrowserArgsProfile::ZaloLite => {
            args.push("--renderer-process-limit=2".to_string());
            args.push("--disk-cache-size=41943040".to_string());
            args.push("--media-cache-size=20971520".to_string());
        }
        BrowserArgsProfile::SocialLite => {
            // 6 renderer processes across 8 platforms prevents forcing heavy Sheets/Instagram
            // into the same renderer as always-alive chat apps (Zalo/Messenger/Telegram).
            args.push("--renderer-process-limit=6".to_string());
            args.push("--disk-cache-size=104857600".to_string());
            args.push("--media-cache-size=62914560".to_string());
            args.push("--disable-background-networking".to_string());
            // Restore wry's autoplay flag (otherwise silently skipped by with_additional_browser_args)
            args.push("--autoplay-policy=no-user-gesture-required".to_string());
        }
    }

    args.push("--disable-crash-reporter".to_string());
    args.push("--disable-component-update".to_string());
    args.push("--disable-domain-reliability".to_string());
    args.push("--disable-sync".to_string());
    args.push("--no-pings".to_string());

    // V8 Heap cap (Phase 2) + optional Low-RAM mode (Phase 3)
    let heap_mb: u32 = match (profile, config.low_ram_mode) {
        (BrowserArgsProfile::ZaloLite, false) => 384,
        (BrowserArgsProfile::ZaloLite, true) => 256,
        (BrowserArgsProfile::SocialLite, false) => 512,
        (BrowserArgsProfile::SocialLite, true) => 384,
    };
    if config.low_ram_mode {
        args.push(format!(
            "--js-flags=\"--max-old-space-size={heap_mb} --optimize-for-size\""
        ));
    } else {
        args.push(format!("--js-flags=--max-old-space-size={heap_mb}"));
    }

    if config.disable_gpu {
        args.push("--disable-gpu".to_string());
    }

    // Single comma-separated --disable-features flag (never pass two --disable-features flags!)
    let mut disabled_features = vec![
        "Translate",
        "OptimizationHints",
        "MediaRouter",
        "BackForwardCache",
        "Prerender2",
        "AutofillServerCommunication",
        "msWebOOUI",
        "msPdfOOUI",
        "msSmartScreenProtection",
    ];
    if profile == BrowserArgsProfile::ZaloLite {
        disabled_features.push("CalculateNativeWinOcclusion");
    }
    args.push(format!("--disable-features={}", disabled_features.join(",")));
    args.push("--enable-features=msWebView2BrowserHitTransparent".to_string());

    args.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_browser_args_single_disable_features_and_restored_wry_defaults() {
        let cfg = AppConfig::default();

        for profile in [BrowserArgsProfile::ZaloLite, BrowserArgsProfile::SocialLite] {
            let args = build_browser_args(profile, &cfg);
            assert_eq!(
                args.matches("--disable-features=").count(),
                1,
                "Chromium requires a single --disable-features flag: {args}"
            );
            for feat in [
                "BackForwardCache",
                "Prerender2",
                "AutofillServerCommunication",
                "msWebOOUI",
                "msPdfOOUI",
                "msSmartScreenProtection",
            ] {
                assert!(args.contains(feat), "Missing feature {feat} in {args}");
            }
            assert!(!args.contains("--disable-gpu"));
        }

        let zalo = build_browser_args(BrowserArgsProfile::ZaloLite, &cfg);
        assert!(zalo.contains("--js-flags=--max-old-space-size=384"));
        assert!(zalo.contains("CalculateNativeWinOcclusion"));

        let social = build_browser_args(BrowserArgsProfile::SocialLite, &cfg);
        assert!(social.contains("--js-flags=--max-old-space-size=512"));
        assert!(social.contains("--autoplay-policy=no-user-gesture-required"));
        assert!(!social.contains("CalculateNativeWinOcclusion"));
    }

    #[test]
    fn test_browser_args_low_ram_and_disable_gpu_modes() {
        let cfg = AppConfig {
            disable_gpu: true,
            low_ram_mode: true,
            tracking_prevention: TrackingPreventionLevel::Strict,
            theme: UiTheme::Light,
            fixed_webview2_dir: None,
        };

        let zalo = build_browser_args(BrowserArgsProfile::ZaloLite, &cfg);
        assert!(zalo.contains("--disable-gpu"));
        assert!(zalo.contains("--js-flags=\"--max-old-space-size=256 --optimize-for-size\""));

        let social = build_browser_args(BrowserArgsProfile::SocialLite, &cfg);
        assert!(social.contains("--disable-gpu"));
        assert!(social.contains("--js-flags=\"--max-old-space-size=384 --optimize-for-size\""));
    }

    #[test]
    fn test_config_round_trip_and_cli_overrides() {
        let tmp = env::temp_dir().join("lite_core_test_config.ini");
        let original = AppConfig {
            disable_gpu: true,
            low_ram_mode: true,
            tracking_prevention: TrackingPreventionLevel::Strict,
            theme: UiTheme::Light,
            fixed_webview2_dir: Some(PathBuf::from("C:\\WebView2Fixed")),
        };
        original.save(&tmp).expect("save config.ini");
        let mut loaded = AppConfig::load(&tmp);
        let _ = fs::remove_file(&tmp);
        assert_eq!(loaded, original);

        loaded.apply_cli_overrides(&[
            "app.exe".to_string(),
            "--gpu".to_string(),
            "--balanced-tracking".to_string(),
            "--dark".to_string(),
            "--webview2-dir".to_string(),
            "D:\\EdgeRuntime".to_string(),
        ]);
        assert!(!loaded.disable_gpu);
        assert!(loaded.low_ram_mode);
        assert_eq!(loaded.tracking_prevention, TrackingPreventionLevel::Balanced);
        assert_eq!(loaded.theme, UiTheme::Dark);
        assert_eq!(loaded.fixed_webview2_dir, Some(PathBuf::from("D:\\EdgeRuntime")));
    }
}
