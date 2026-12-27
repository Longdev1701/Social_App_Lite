#![windows_subsystem = "windows"]

mod apps;
mod sidebar;
mod webview_com;

use std::env;
use std::fs;
use std::mem::zeroed;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use apps::{AppId, ALLOWED_ALL_IDB_DOMAINS};
use lite_core::adblock;
use lite_core::config::{
    build_browser_args, AppConfig, BrowserArgsProfile, TrackingPreventionLevel,
};
use lite_core::updater::{self, ReleaseInfo, UpdateConfig};
use lite_core::{
    acquire_single_instance_mutex, apply_window_titlebar_theme, cleanup_user_data,
    ensure_ntfs_compression_async, get_dir_size_bytes, get_total_ram_mb, is_startup_enabled,
    load_app_icon, open_folder_in_explorer, open_in_default_browser, parse_unread_count,
    remove_tray_icon, set_all_processes_efficiency_mode, setup_tray_icon, show_tray_balloon,
    show_webview2_missing_dialog, to_wide, toggle_startup, trim_all_processes_memory,
    update_tray_tooltip, CleanupMode,
};
use sidebar::{NativeChrome, NativeUiSnapshot, SIDEBAR_LOGICAL_WIDTH};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowExtWindows;
use tao::window::{Fullscreen, Window, WindowBuilder};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{
    MemoryUsageLevel, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, SetFocus, UnregisterHotKey, MOD_ALT, VK_CONTROL, VK_F5, VK_MENU,
    VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, DestroyMenu, GetClientRect, GetCursorPos,
    IsIconic, MessageBoxW, PostMessageW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TrackPopupMenu, GWLP_WNDPROC, ICON_BIG, ICON_SMALL, IDYES,
    MB_ICONERROR, MB_ICONINFORMATION, MB_YESNO, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETICON, WM_USER,
    WNDPROC,
};

#[derive(Debug, Clone)]
pub enum UserEvent {
    ToggleWindow,
    ShowWindow,
    SwitchTab(AppId),
    UnloadTab(AppId),
    UnloadAllInactive,
    ReloadActiveTab,
    GoBackActiveTab,
    OpenActiveInBrowser,
    NavigateInPlace(AppId, u64, String),
    ToggleActiveMute,
    ToggleGlobalMute,
    ToggleAdBlock,
    ToggleYouTubeBgAudio,
    ToggleUiTheme,
    ToggleDisableGpu,
    ToggleLowRamMode,
    ToggleStrictTracking,
    OpenConfigFolder,
    SleepInactiveTabs,
    TrimRamNow,
    CleanDiskStorage,
    CheckForUpdates,
    NotifyUpdateAvailable,
    PromptInstallUpdate,
    NotifyUpToDate,
    NotifyUpdateError,
    ToggleStartup,
    ExitApp,
    MaintenanceTick,
    TitleChanged(AppId, u64, u32),
    AudioStateChanged(AppId, u64, bool),
    FullscreenChanged(AppId, u64, bool),
    TabSuspended(AppId, u64, bool),
}

const APP_NAME: &str = "Social Lite";
const STARTUP_REG_NAME: &str = "SocialLite";
const SINGLE_INSTANCE_MUTEX: &str = "Local\\SocialLiteHubSingleInstanceMutex";
const WAKE_INSTANCE_MSG: &str = "WM_SHOW_SOCIALLITE_INSTANCE";
const AUTO_CACHE_CLEAN_THRESHOLD_BYTES: u64 = 350 * 1024 * 1024; // 350 MB pure browser cache (excludes IndexedDB)
const TRAY_IDLE_TOOLTIP: &str = "Social Lite (8 nền tảng All-in-One) - Alt + X";

const UPDATE_CONFIG: UpdateConfig = UpdateConfig {
    asset_name: "social-lite.exe",
    user_agent_prefix: "SocialLite-Rust",
    current_version: updater::CURRENT_VERSION,
};

const WM_TRAYICON: u32 = WM_USER + 102;
const HOTKEY_ALT_X: i32 = 9002;
const TRAY_UID: u32 = 1002;

const IDM_TOGGLE: usize = 3001;
const IDM_TAB_BASE: usize = 3100;
const IDM_YT_BG_AUDIO: usize = 3006;
const IDM_GLOBAL_MUTE: usize = 3007;
const IDM_ADBLOCK: usize = 3015;
const IDM_SLEEP_OTHERS: usize = 3008;
const IDM_UNLOAD_INACTIVE: usize = 3016;
const IDM_RAM_CLEAN: usize = 3009;
const IDM_DISK_CLEAN: usize = 3010;
const IDM_RELOAD: usize = 3011;
const IDM_GO_BACK: usize = 3017;
const IDM_OPEN_EXTERNAL: usize = 3018;
const IDM_THEME_TOGGLE: usize = 3023;
const IDM_OPT_DISABLE_GPU: usize = 3019;
const IDM_OPT_LOW_RAM: usize = 3020;
const IDM_OPT_STRICT_TRACK: usize = 3021;
const IDM_OPT_CONFIG_DIR: usize = 3022;
const IDM_UPDATE: usize = 3012;
const IDM_STARTUP: usize = 3013;
const IDM_EXIT: usize = 3014;

static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static WM_WAKE_INSTANCE: AtomicU32 = AtomicU32::new(0);
static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static IS_WINDOW_VISIBLE: AtomicBool = AtomicBool::new(true);
static IS_UPDATING: AtomicBool = AtomicBool::new(false);
static YT_BG_AUDIO_ENABLED: AtomicBool = AtomicBool::new(true);
static GLOBAL_MUTED: AtomicBool = AtomicBool::new(false);
static IS_SPAWNING_WEBVIEW: AtomicBool = AtomicBool::new(false);
static PENDING_TAB_SWITCH: AtomicU8 = AtomicU8::new(u8::MAX);
static EVENT_PROXY: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();
static USER_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static APP_DIR: OnceLock<PathBuf> = OnceLock::new();
static CONFIG_PATH: OnceLock<PathBuf> = OnceLock::new();
static APP_CONFIG: OnceLock<Mutex<AppConfig>> = OnceLock::new();
static LATEST_UPDATE: Mutex<Option<ReleaseInfo>> = Mutex::new(None);
static LAST_UPDATE_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn current_app_config() -> AppConfig {
    APP_CONFIG
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
        .unwrap_or_default()
}

/// Serializes rapid tab switches while a WebView2 controller is initializing on the UI thread
/// (prevents nested Win32 modal-loop re-entrancy bugs and Z-order overlap).
pub fn request_tab_switch(target: AppId) {
    if IS_SPAWNING_WEBVIEW.load(Ordering::SeqCst) {
        PENDING_TAB_SWITCH.store(target.index() as u8, Ordering::SeqCst);
        return;
    }
    if let Some(proxy) = EVENT_PROXY.get() {
        let _ = proxy.send_event(UserEvent::SwitchTab(target));
    }
}

/// Spawns a fresh instance with `arg` and exits the current instance cleanly so Chromium
/// environment flags (`--disable-gpu`, `--js-flags`, Tracking Prevention, `--clean-safe`)
/// reload smoothly within ~1 second while preserving normal priority on the restarted process.
fn restart_self_with_arg(
    hwnd: HWND,
    instance_mutex: HANDLE,
    arg: &str,
    control_flow: &mut ControlFlow,
) {
    set_all_processes_efficiency_mode(false);
    if let Ok(exe) = env::current_exe() {
        let _ = Command::new(exe).arg(arg).spawn();
        unsafe {
            let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_X);
            remove_tray_icon(hwnd, TRAY_UID);
            if !instance_mutex.is_null() {
                CloseHandle(instance_mutex);
            }
        }
        *control_flow = ControlFlow::Exit;
    }
}

fn client_physical_size(hwnd: HWND) -> (i32, i32) {
    let mut rc: RECT = unsafe { zeroed() };
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

fn compute_sidebar_width(w: i32, scale: f64) -> i32 {
    let max_w = (w / 2).max(1);
    let min_w = 44.min(max_w);
    ((SIDEBAR_LOGICAL_WIDTH * scale).round() as i32).clamp(min_w, max_w)
}

fn compute_layout_metrics(window: &Window, hwnd: HWND, fullscreen: bool) -> (i32, i32, i32, Rect) {
    let (w, h) = client_physical_size(hwnd);
    if fullscreen {
        let full_content = Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(w, h).into(),
        };
        return (0, w, h, full_content);
    }

    let scale = window.scale_factor();
    let sidebar_w = compute_sidebar_width(w, scale);
    let content_w = (w - sidebar_w).max(1);

    let content_rect = Rect {
        position: PhysicalPosition::new(sidebar_w, 0).into(),
        size: PhysicalSize::new(content_w, h).into(),
    };
    (sidebar_w, w, h, content_rect)
}

struct TabState {
    webview: Option<WebView>,
    generation: u64,
    last_url: Option<String>,
    unread: u32,
    playing_audio: bool,
    suspended: bool,
    last_inactive_at: Option<Instant>,
}

impl TabState {
    fn new() -> Self {
        Self {
            webview: None,
            generation: 0,
            last_url: None,
            unread: 0,
            playing_audio: false,
            suspended: false,
            last_inactive_at: None,
        }
    }

    /// Drops the underlying WebView2 controller cleanly back to 0 MB.
    /// When `preserve_url` is true, reads the current URL natively via COM (works even while suspended)
    /// and saves it if it is a valid platform URL so reopening resumes where the user left off.
    fn drop_webview(&mut self, app: AppId, preserve_url: bool) {
        if preserve_url {
            if let Some(ref wv) = self.webview {
                if let Some(url) = webview_com::current_url(wv) {
                    if app.is_restorable_url(&url) {
                        self.last_url = Some(url);
                    }
                }
            }
        } else {
            self.last_url = None;
        }
        self.webview = None;
        self.generation = self.generation.wrapping_add(1);
        self.playing_audio = false;
        self.suspended = false;
        self.unread = 0;
        self.last_inactive_at = None;
    }
}

struct HubState {
    tabs: [TabState; AppId::COUNT],
    active: Option<AppId>,
    fullscreen: bool,
    last_ram_mb: f64,
    light_theme: bool,
}

impl HubState {
    fn new(light_theme: bool) -> Self {
        Self {
            tabs: std::array::from_fn(|_| TabState::new()),
            // Strict On-Demand startup: 0/8 platforms loaded until the user clicks one!
            active: None,
            fullscreen: false,
            last_ram_mb: 0.0,
            light_theme,
        }
    }

    fn any_playing_audio(&self) -> bool {
        self.tabs.iter().any(|t| {
            t.webview
                .as_ref()
                .is_some_and(|wv| t.playing_audio || webview_com::is_playing_audio(wv))
        })
    }

    fn total_chat_unread(&self) -> u32 {
        AppId::ALL
            .into_iter()
            .filter(|app| app.notify_balloon())
            .map(|app| self.tabs[app.index()].unread)
            .sum()
    }

    fn sync_chrome(&self, window: &Window, chrome: &NativeChrome) {
        let active_muted = self
            .active
            .and_then(|a| self.tabs[a.index()].webview.as_ref())
            .is_some_and(webview_com::is_muted);

        let snapshot = NativeUiSnapshot {
            active: self.active,
            loaded: std::array::from_fn(|i| self.tabs[i].webview.is_some()),
            sleeping: std::array::from_fn(|i| self.tabs[i].suspended),
            audio: std::array::from_fn(|i| self.tabs[i].playing_audio),
            unread: std::array::from_fn(|i| self.tabs[i].unread),
            active_muted,
            adblock_enabled: adblock::is_adblock_enabled(),
            blocked_count: adblock::blocked_count(),
            ram_mb: self.last_ram_mb,
            scale: window.scale_factor() as f32,
            light_theme: self.light_theme,
        };
        chrome.update_state(snapshot);
    }

    fn update_window_and_tray_title(&self, window: &Window, hwnd: HWND) {
        let total = self.total_chat_unread();
        let win_title = if total > 0 {
            format!("({}) Social Lite", total)
        } else {
            "Social Lite".to_string()
        };
        window.set_title(&win_title);

        let tip = if total > 0 {
            let parts: Vec<String> = AppId::ALL
                .into_iter()
                .filter(|app| app.notify_balloon() && self.tabs[app.index()].unread > 0)
                .map(|app| format!("{}: {}", app.name(), self.tabs[app.index()].unread))
                .collect();
            format!("Social Lite - {} (Alt + X)", parts.join(" | "))
        } else {
            TRAY_IDLE_TOOLTIP.to_string()
        };
        unsafe {
            update_tray_tooltip(hwnd, TRAY_UID, &tip);
        }
    }

    fn apply_layout(&self, window: &Window, hwnd: HWND, chrome: &NativeChrome) {
        let (sidebar_w, total_w, total_h, content_rect) =
            compute_layout_metrics(window, hwnd, self.fullscreen);
        let show_welcome = self
            .active
            .is_none_or(|a| self.tabs[a.index()].webview.is_none());
        chrome.apply_layout(sidebar_w, total_w, total_h, self.fullscreen, show_welcome);

        for app in AppId::ALL {
            if let Some(ref wv) = self.tabs[app.index()].webview {
                let _ = wv.set_bounds(content_rect);
                let _ = wv.set_visible(self.active == Some(app));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_app_webview(
    window: &Window,
    hwnd: HWND,
    web_context: &mut WebContext,
    browser_args: &str,
    tracking: TrackingPreventionLevel,
    app: AppId,
    url: &str,
    generation: u64,
    proxy: EventLoopProxy<UserEvent>,
    visible: bool,
) -> Result<WebView, wry::Error> {
    let (_, _, _, content_rect) = compute_layout_metrics(window, hwnd, false);
    let title_proxy = proxy.clone();
    let ipc_proxy = proxy.clone();
    let nav_proxy = proxy.clone();

    // Build without `.with_url()` or `.with_initialization_script()` so `attach_com_handlers()`
    // can apply lean settings, strip `wry`'s non-configurable `window.ipc` global (which collides
    // with Google Sheets' Closure-minified `ipc` class), register our scoped init scripts, and
    // attach network AdBlock BEFORE the very first byte of `url` is navigated.
    let wv = WebViewBuilder::with_web_context(web_context)
        .with_bounds(content_rect)
        .with_visible(visible)
        .with_autoplay(true)
        .with_clipboard(true)
        .with_additional_browser_args(browser_args)
        .with_ipc_handler(move |req| {
            handle_ipc_message(req.body(), &ipc_proxy);
        })
        .with_new_window_req_handler(move |url: String| {
            if app.should_navigate_in_place(&url) {
                let _ = nav_proxy.send_event(UserEvent::NavigateInPlace(app, generation, url));
                false
            } else if app.is_allowed_in_app_url(&url) {
                true
            } else {
                open_in_default_browser(&url);
                false
            }
        })
        .with_document_title_changed_handler(move |title: String| {
            if app.notify_balloon() {
                let unread = parse_unread_count(&title);
                let _ = title_proxy.send_event(UserEvent::TitleChanged(app, generation, unread));
            }
        })
        .build_as_child(window)?;

    webview_com::attach_com_handlers(&wv, app, generation, tracking, proxy);
    if GLOBAL_MUTED.load(Ordering::Relaxed) {
        webview_com::set_muted(&wv, true);
    }
    webview_com::navigate(&wv, url);
    Ok(wv)
}

fn handle_ipc_message(body: &str, proxy: &EventLoopProxy<UserEvent>) {
    let msg = body.trim();
    if let Some(rest) = msg.strip_prefix("switch:") {
        if let Some(app) = AppId::from_key(rest) {
            request_tab_switch(app);
        }
    } else if let Some(rest) = msg.strip_prefix("unload:") {
        if let Some(app) = AppId::from_key(rest) {
            let _ = proxy.send_event(UserEvent::UnloadTab(app));
        }
    } else {
        match msg {
            "reload" => {
                let _ = proxy.send_event(UserEvent::ReloadActiveTab);
            }
            "go_back" => {
                let _ = proxy.send_event(UserEvent::GoBackActiveTab);
            }
            "open_external" => {
                let _ = proxy.send_event(UserEvent::OpenActiveInBrowser);
            }
            "mute" => {
                let _ = proxy.send_event(UserEvent::ToggleActiveMute);
            }
            "adblock" => {
                let _ = proxy.send_event(UserEvent::ToggleAdBlock);
            }
            "sleep_others" => {
                let _ = proxy.send_event(UserEvent::SleepInactiveTabs);
            }
            "trim_ram" => {
                let _ = proxy.send_event(UserEvent::TrimRamNow);
            }
            "disk_clean" => {
                let _ = proxy.send_event(UserEvent::CleanDiskStorage);
            }
            _ => {}
        }
    }
}

unsafe fn show_tray_context_menu(hwnd: HWND) {
    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return;
    }

    let (self_mb, total_mb) = get_total_ram_mb();
    let disk_mb = USER_DATA_DIR
        .get()
        .map(|p| get_dir_size_bytes(p) as f64 / (1024.0 * 1024.0))
        .unwrap_or(0.0);

    let badge_str = to_wide(&format!(
        "⚡ Social Lite v{} - 8-in-1 Smart On-Demand Rust",
        updater::CURRENT_VERSION
    ));
    let open_str = to_wide("Mở / Ẩn Social Lite (Alt + X)");
    let tab_labels: Vec<Vec<u16>> = AppId::ALL
        .into_iter()
        .enumerate()
        .map(|(i, app)| to_wide(&format!("Mở {} (Ctrl + {})", app.name(), i + 1)))
        .collect();
    let yt_bg_str = to_wide("Cho phép YouTube phát nhạc nền khi ẩn");
    let global_mute_str = to_wide("Tắt tiếng toàn bộ ứng dụng");
    let adblock_str = to_wide(&format!(
        "Chặn quảng cáo & tracker (Đã chặn: {})",
        adblock::blocked_count()
    ));
    let sleep_str = to_wide("Ngủ các tab đang ẩn ngay (Giảm RAM)");
    let unload_inactive_str = to_wide("Đóng hết các tab đang ẩn về 0 MB (Giữ âm thanh nền)");
    let ram_info_str = to_wide(&format!(
        "Giải phóng RAM ngay (App: {:.1} MB | Tổng: {:.1} MB)",
        self_mb, total_mb
    ));
    let disk_info_str = to_wide(&format!(
        "Dọn an toàn dung lượng ổ đĩa (Đang dùng: {:.1} MB)",
        disk_mb
    ));
    let reload_str = to_wide("Tải lại tab hiện tại (F5)");
    let go_back_str = to_wide("Quay lại trang trước (Alt + ←)");
    let open_ext_str = to_wide("Mở tab hiện tại bằng trình duyệt ngoài");
    let update_label = match LATEST_UPDATE.lock().ok().and_then(|g| g.clone()) {
        Some(info) => format!(
            "⬆ Cập nhật bản mới {} (Hiện tại: v{})",
            info.tag,
            updater::CURRENT_VERSION
        ),
        None => format!("Kiểm tra cập nhật từ GitHub (v{})", updater::CURRENT_VERSION),
    };
    let update_str = to_wide(&update_label);
    let startup_str = to_wide("Khởi động cùng Windows");
    let exit_str = to_wide("Thoát hoàn toàn");

    AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, badge_str.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    AppendMenuW(hmenu, MF_STRING, IDM_TOGGLE, open_str.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    for (i, label) in tab_labels.iter().enumerate() {
        AppendMenuW(hmenu, MF_STRING, IDM_TAB_BASE + i, label.as_ptr());
    }
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

    let yt_bg_flags = if YT_BG_AUDIO_ENABLED.load(Ordering::Relaxed) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, yt_bg_flags, IDM_YT_BG_AUDIO, yt_bg_str.as_ptr());

    let mute_flags = if GLOBAL_MUTED.load(Ordering::Relaxed) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, mute_flags, IDM_GLOBAL_MUTE, global_mute_str.as_ptr());

    let adblock_flags = if adblock::is_adblock_enabled() {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, adblock_flags, IDM_ADBLOCK, adblock_str.as_ptr());

    let light_theme_on = current_app_config().theme.is_light();
    let theme_str = to_wide("Giao diện Sáng (Airbnb Tactile)");
    AppendMenuW(
        hmenu,
        MF_STRING | if light_theme_on { MF_CHECKED } else { MF_UNCHECKED },
        IDM_THEME_TOGGLE,
        theme_str.as_ptr(),
    );
    AppendMenuW(hmenu, MF_STRING, IDM_SLEEP_OTHERS, sleep_str.as_ptr());
    AppendMenuW(
        hmenu,
        MF_STRING,
        IDM_UNLOAD_INACTIVE,
        unload_inactive_str.as_ptr(),
    );
    AppendMenuW(hmenu, MF_STRING, IDM_RAM_CLEAN, ram_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_DISK_CLEAN, disk_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_RELOAD, reload_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_GO_BACK, go_back_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_OPEN_EXTERNAL, open_ext_str.as_ptr());

    // Phase 3 advanced optimization submenu (GPU / Low-RAM V8 / Strict Tracking / config.ini)
    let opt_menu = CreatePopupMenu();
    if !opt_menu.is_null() {
        let cfg = current_app_config();
        let no_gpu_str = to_wide("Tắt GPU tiết kiệm RAM (--disable-gpu, khởi động lại)");
        let low_ram_str = to_wide("Chế độ Low-RAM (V8 Heap 384 MB + optimize-for-size, khởi động lại)");
        let strict_str =
            to_wide("Chống theo dõi mức Strict (thận trọng Google/Meta OAuth, khởi động lại)");
        let cfg_dir_str = to_wide("Mở thư mục cấu hình (config.ini / WebView2 Fixed Version)");
        let opt_label = to_wide("⚙ Tối ưu nâng cao (GPU / V8 Heap / Tracking)");

        AppendMenuW(
            opt_menu,
            MF_STRING | if cfg.disable_gpu { MF_CHECKED } else { MF_UNCHECKED },
            IDM_OPT_DISABLE_GPU,
            no_gpu_str.as_ptr(),
        );
        AppendMenuW(
            opt_menu,
            MF_STRING | if cfg.low_ram_mode { MF_CHECKED } else { MF_UNCHECKED },
            IDM_OPT_LOW_RAM,
            low_ram_str.as_ptr(),
        );
        AppendMenuW(
            opt_menu,
            MF_STRING
                | if cfg.tracking_prevention == TrackingPreventionLevel::Strict {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                },
            IDM_OPT_STRICT_TRACK,
            strict_str.as_ptr(),
        );
        AppendMenuW(opt_menu, MF_SEPARATOR, 0, null());
        AppendMenuW(opt_menu, MF_STRING, IDM_OPT_CONFIG_DIR, cfg_dir_str.as_ptr());
        AppendMenuW(hmenu, MF_POPUP, opt_menu as usize, opt_label.as_ptr());
    }

    AppendMenuW(hmenu, MF_STRING, IDM_UPDATE, update_str.as_ptr());

    let startup_flags = if is_startup_enabled(STARTUP_REG_NAME) {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, startup_flags, IDM_STARTUP, startup_str.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    AppendMenuW(hmenu, MF_STRING, IDM_EXIT, exit_str.as_ptr());

    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);

    let cmd = TrackPopupMenu(
        hmenu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(hmenu);

    if let Some(proxy) = EVENT_PROXY.get() {
        let cmd_id = cmd as usize;
        if (IDM_TAB_BASE..IDM_TAB_BASE + AppId::COUNT).contains(&cmd_id) {
            let app = AppId::ALL[cmd_id - IDM_TAB_BASE];
            let _ = proxy.send_event(UserEvent::ShowWindow);
            request_tab_switch(app);
            return;
        }
        match cmd_id {
            IDM_TOGGLE => {
                let _ = proxy.send_event(UserEvent::ToggleWindow);
            }
            IDM_YT_BG_AUDIO => {
                let _ = proxy.send_event(UserEvent::ToggleYouTubeBgAudio);
            }
            IDM_GLOBAL_MUTE => {
                let _ = proxy.send_event(UserEvent::ToggleGlobalMute);
            }
            IDM_ADBLOCK => {
                let _ = proxy.send_event(UserEvent::ToggleAdBlock);
            }
            IDM_THEME_TOGGLE => {
                let _ = proxy.send_event(UserEvent::ToggleUiTheme);
            }
            IDM_SLEEP_OTHERS => {
                let _ = proxy.send_event(UserEvent::SleepInactiveTabs);
            }
            IDM_UNLOAD_INACTIVE => {
                let _ = proxy.send_event(UserEvent::UnloadAllInactive);
            }
            IDM_RAM_CLEAN => {
                let _ = proxy.send_event(UserEvent::TrimRamNow);
            }
            IDM_DISK_CLEAN => {
                let _ = proxy.send_event(UserEvent::CleanDiskStorage);
            }
            IDM_RELOAD => {
                let _ = proxy.send_event(UserEvent::ReloadActiveTab);
            }
            IDM_GO_BACK => {
                let _ = proxy.send_event(UserEvent::GoBackActiveTab);
            }
            IDM_OPEN_EXTERNAL => {
                let _ = proxy.send_event(UserEvent::OpenActiveInBrowser);
            }
            IDM_OPT_DISABLE_GPU => {
                let _ = proxy.send_event(UserEvent::ToggleDisableGpu);
            }
            IDM_OPT_LOW_RAM => {
                let _ = proxy.send_event(UserEvent::ToggleLowRamMode);
            }
            IDM_OPT_STRICT_TRACK => {
                let _ = proxy.send_event(UserEvent::ToggleStrictTracking);
            }
            IDM_OPT_CONFIG_DIR => {
                let _ = proxy.send_event(UserEvent::OpenConfigFolder);
            }
            IDM_UPDATE => {
                let _ = proxy.send_event(UserEvent::CheckForUpdates);
            }
            IDM_STARTUP => {
                let _ = proxy.send_event(UserEvent::ToggleStartup);
            }
            IDM_EXIT => {
                let _ = proxy.send_event(UserEvent::ExitApp);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn subclass_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_HOTKEY && wparam as i32 == HOTKEY_ALT_X {
        if let Some(proxy) = EVENT_PROXY.get() {
            let _ = proxy.send_event(UserEvent::ToggleWindow);
        }
        return 0;
    }

    if msg == WM_KEYDOWN {
        let vk = wparam as u32;
        let ctrl_down = GetKeyState(VK_CONTROL as i32) < 0;
        let shift_down = GetKeyState(VK_SHIFT as i32) < 0;
        let alt_down = GetKeyState(VK_MENU as i32) < 0;
        if ctrl_down && !shift_down && !alt_down && (0x31..=0x38).contains(&vk) {
            if let Some(&target) = AppId::ALL.get((vk - 0x31) as usize) {
                request_tab_switch(target);
                return 0;
            }
        } else if vk == VK_F5 as u32 {
            if let Some(proxy) = EVENT_PROXY.get() {
                let _ = proxy.send_event(UserEvent::ReloadActiveTab);
                return 0;
            }
        }
    }

    let wake_msg = WM_WAKE_INSTANCE.load(Ordering::Relaxed);
    if wake_msg != 0 && msg == wake_msg {
        if let Some(proxy) = EVENT_PROXY.get() {
            let _ = proxy.send_event(UserEvent::ShowWindow);
        }
        return 0;
    }

    let taskbar_msg = WM_TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        setup_tray_icon(hwnd, TRAY_UID, WM_TRAYICON, TRAY_IDLE_TOOLTIP);
        return 0;
    }

    if msg == WM_TRAYICON {
        let event_code = (lparam as u32) & 0xFFFF;
        if event_code == WM_LBUTTONUP {
            if let Some(proxy) = EVENT_PROXY.get() {
                let _ = proxy.send_event(UserEvent::ToggleWindow);
            }
            return 0;
        } else if event_code == WM_RBUTTONUP {
            show_tray_context_menu(hwnd);
            return 0;
        }
    }

    let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
    if orig != 0 {
        let proc_fn: WNDPROC = std::mem::transmute(orig);
        return CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam);
    }
    0
}

fn pause_tab_media(wv: &WebView) {
    let _ = wv.evaluate_script("window.__slPauseAllMedia && window.__slPauseAllMedia();");
}

fn hide_window_gracefully(window: &Window, state: &mut HubState) {
    if state.fullscreen {
        state.fullscreen = false;
        window.set_fullscreen(None);
    }
    window.set_visible(false);
    IS_WINDOW_VISIBLE.store(false, Ordering::Relaxed);

    // Pause auto-playing feed videos immediately (Facebook & Instagram Reels/Stories).
    for app in AppId::ALL {
        if app.pause_media_on_leave() {
            if let Some(ref wv) = state.tabs[app.index()].webview {
                pause_tab_media(wv);
            }
        }
    }
    // Pause YouTube only when the user disabled background audio.
    if !YT_BG_AUDIO_ENABLED.load(Ordering::Relaxed) {
        if let Some(ref yt) = state.tabs[AppId::YouTube.index()].webview {
            pause_tab_media(yt);
        }
    }

    if let Some(active_app) = state.active {
        state.tabs[active_app.index()].last_inactive_at = Some(Instant::now());
    }

    for tab in &mut state.tabs {
        if let Some(ref wv) = tab.webview {
            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
        }
    }

    if !state.any_playing_audio() {
        std::thread::spawn(|| {
            set_all_processes_efficiency_mode(true);
            trim_all_processes_memory();
        });
    } else {
        set_all_processes_efficiency_mode(false);
    }
}

fn show_window_gracefully(
    window: &Window,
    hwnd: HWND,
    state: &mut HubState,
    chrome: &NativeChrome,
) {
    // Synchronously restore normal priority & exit EcoQoS BEFORE resuming/painting the UI
    set_all_processes_efficiency_mode(false);

    let was_hidden = !IS_WINDOW_VISIBLE.load(Ordering::Relaxed);
    let was_minimized = window.is_minimized() || unsafe { IsIconic(hwnd) != 0 };

    if let Some(active_app) = state.active {
        let active_idx = active_app.index();
        state.tabs[active_idx].last_inactive_at = None;
        if let Some(ref wv) = state.tabs[active_idx].webview {
            webview_com::resume(wv);
            state.tabs[active_idx].suspended = false;
            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
        }
    }

    if was_hidden {
        window.set_visible(true);
    }
    if was_minimized {
        window.set_minimized(false);
    }
    window.set_focus();
    IS_WINDOW_VISIBLE.store(true, Ordering::Relaxed);
    unsafe {
        if was_minimized {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(hwnd);
    }
    state.apply_layout(window, hwnd, chrome);
    if was_hidden || was_minimized {
        chrome.trigger_unfold_replay();
    }
    if let Some(active_app) = state.active {
        if let Some(ref wv) = state.tabs[active_app.index()].webview {
            let _ = wv.focus();
        }
    } else if !chrome.welcome_hwnd.is_null() {
        unsafe {
            SetFocus(chrome.welcome_hwnd);
        }
    }
    state.sync_chrome(window, chrome);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let start_minimized = args.iter().any(|a| a.eq_ignore_ascii_case("--minimized"));
    let clean_safe_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--clean-safe"));
    let clean_deep_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--clean-deep"));
    let restarted_config = args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--restarted-config"));
    let updated_to_tag = args
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case("--updated-to"))
        .map(|w| w[1].clone());
    let is_restart_clean = clean_safe_mode || clean_deep_mode;
    let wait_for_previous = is_restart_clean || restarted_config || updated_to_tag.is_some();

    let wake_msg = unsafe { RegisterWindowMessageW(to_wide(WAKE_INSTANCE_MSG).as_ptr()) };
    WM_WAKE_INSTANCE.store(wake_msg, Ordering::Relaxed);

    let taskbar_msg = unsafe { RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr()) };
    WM_TASKBAR_CREATED.store(taskbar_msg, Ordering::Relaxed);

    let Some(instance_mutex) =
        acquire_single_instance_mutex(SINGLE_INSTANCE_MUTEX, wake_msg, wait_for_previous)
    else {
        return;
    };

    if wait_for_previous {
        std::thread::sleep(Duration::from_millis(500));
    }

    updater::cleanup_old_update_files();

    // Isolated App & UserData directory so Social Lite never collides with Zalo Lite
    let mut app_dir = env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir());
    app_dir.push("SocialLite");
    let _ = fs::create_dir_all(&app_dir);
    let _ = APP_DIR.set(app_dir.clone());

    let config_path = app_dir.join("config.ini");
    let _ = CONFIG_PATH.set(config_path.clone());
    let mut app_config = AppConfig::load(&config_path);
    if !config_path.exists() {
        let _ = app_config.save(&config_path);
    }
    app_config.apply_cli_overrides(&args);
    app_config.apply_fixed_runtime_env();
    let _ = APP_CONFIG.set(Mutex::new(app_config.clone()));

    let user_data_dir = app_dir.join("UserData");
    let _ = fs::create_dir_all(&user_data_dir);
    let _ = USER_DATA_DIR.set(user_data_dir.clone());

    let cleanup_mode = if clean_deep_mode {
        CleanupMode::DeepClean
    } else if clean_safe_mode {
        CleanupMode::SafeClean
    } else {
        CleanupMode::StartupJunkOnly
    };
    let (freed_bytes, remaining_bytes) = cleanup_user_data(
        &user_data_dir,
        cleanup_mode,
        ALLOWED_ALL_IDB_DOMAINS,
        Some(AUTO_CACHE_CLEAN_THRESHOLD_BYTES),
    );
    ensure_ntfs_compression_async(user_data_dir.clone(), is_restart_clean);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let _ = EVENT_PROXY.set(proxy.clone());

    let window = WindowBuilder::new()
        .with_title("Social Lite")
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(560.0, 520.0))
        .with_visible(!start_minimized)
        .build(&event_loop)
        .expect("Failed to create window");

    let hwnd = window.hwnd() as HWND;
    MAIN_HWND.store(hwnd as isize, Ordering::Relaxed);
    IS_WINDOW_VISIBLE.store(!start_minimized, Ordering::Relaxed);

    unsafe {
        let hicon = load_app_icon();
        if !hicon.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, hicon as LPARAM);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, hicon as LPARAM);
        }
    }

    // Native Win32 + GDI+ Sidebar & Welcome Launcher:
    // ZERO WebView2 processes at startup! Only 1 process (social-lite.exe ~5-8 MB) until user clicks an app.
    let chrome = NativeChrome::create(hwnd, proxy.clone());
    let mut web_context: Option<WebContext> = None;
    let browser_args = build_browser_args(BrowserArgsProfile::SocialLite, &app_config);
    let tracking_level = app_config.tracking_prevention;
    let mut state = HubState::new(app_config.theme.is_light());
    unsafe {
        apply_window_titlebar_theme(hwnd, !state.light_theme);
    }

    let (_, total_mb) = get_total_ram_mb();
    state.last_ram_mb = total_mb;

    unsafe {
        let prev = SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            subclass_wndproc as *const () as usize as isize,
        );
        ORIG_WNDPROC.store(prev, Ordering::Relaxed);
        let _ = RegisterHotKey(hwnd, HOTKEY_ALT_X, MOD_ALT, 'X' as u32);
        setup_tray_icon(hwnd, TRAY_UID, WM_TRAYICON, TRAY_IDLE_TOOLTIP);
        if is_restart_clean {
            let freed_mb = (freed_bytes as f64) / (1024.0 * 1024.0);
            let remain_mb = (remaining_bytes as f64) / (1024.0 * 1024.0);
            show_tray_balloon(
                hwnd,
                TRAY_UID,
                "Social Lite - Đã dọn dung lượng",
                &format!(
                    "Đã giải phóng {:.1} MB! Dữ liệu còn lại: {:.1} MB (đã bật nén NTFS).",
                    freed_mb, remain_mb
                ),
            );
        } else if restarted_config {
            show_tray_balloon(
                hwnd,
                TRAY_UID,
                "Social Lite - Đã áp dụng tối ưu mới",
                &format!(
                    "GPU: {} | Low-RAM: {} | Tracking: {}",
                    if app_config.disable_gpu { "Tắt" } else { "Bật" },
                    if app_config.low_ram_mode { "Bật" } else { "Tắt" },
                    app_config.tracking_prevention.as_str()
                ),
            );
        } else if let Some(ref tag) = updated_to_tag {
            show_tray_balloon(
                hwnd,
                TRAY_UID,
                "Social Lite - Cập nhật thành công!",
                &format!("Bạn đang sử dụng phiên bản mới nhất {}.", tag),
            );
        }
    }

    // Silent GitHub Release update checker (12s after startup, then every 6 hours)
    let update_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(12));
        loop {
            if let Ok(Some(info)) = updater::check_latest_release(&UPDATE_CONFIG) {
                let is_new_notice = if let Ok(mut guard) = LATEST_UPDATE.lock() {
                    let changed = guard.as_ref().map(|g| g.tag.as_str()) != Some(info.tag.as_str());
                    *guard = Some(info);
                    changed
                } else {
                    false
                };
                if is_new_notice {
                    let _ = update_proxy.send_event(UserEvent::NotifyUpdateAvailable);
                }
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });

    // Periodic 15-second maintenance ticker for Smart Auto-Sleep (2m), Auto-Unload (5m), RAM pill & hidden trim
    let maint_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        loop {
            let _ = maint_proxy.send_event(UserEvent::MaintenanceTick);
            std::thread::sleep(Duration::from_secs(15));
        }
    });

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) => {
                state.apply_layout(&window, hwnd, &chrome);
                state.sync_chrome(&window, &chrome);
                if start_minimized {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    hide_window_gracefully(&window, &mut state);
                } else {
                    chrome.trigger_unfold_replay();
                    if !chrome.welcome_hwnd.is_null() {
                        unsafe {
                            SetFocus(chrome.welcome_hwnd);
                        }
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                // Skip layout when minimized (0x0 client rect) so child windows/WebViews are never resized to 0x0.
                if size.width > 0 && size.height > 0 && !window.is_minimized() {
                    state.apply_layout(&window, hwnd, &chrome);
                    state.sync_chrome(&window, &chrome);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                if !window.is_minimized() {
                    state.apply_layout(&window, hwnd, &chrome);
                    state.sync_chrome(&window, &chrome);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(true),
                ..
            } => {
                // Also exit Efficiency Mode when restored via Taskbar click or Alt+Tab
                set_all_processes_efficiency_mode(false);
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                hide_window_gracefully(&window, &mut state);
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::ToggleWindow => {
                    if IS_WINDOW_VISIBLE.load(Ordering::Relaxed) && !window.is_minimized() {
                        hide_window_gracefully(&window, &mut state);
                    } else {
                        show_window_gracefully(&window, hwnd, &mut state, &chrome);
                    }
                }
                UserEvent::ShowWindow => {
                    show_window_gracefully(&window, hwnd, &mut state, &chrome);
                }
                UserEvent::SwitchTab(target) => {
                    if IS_SPAWNING_WEBVIEW.load(Ordering::SeqCst) {
                        PENDING_TAB_SWITCH.store(target.index() as u8, Ordering::SeqCst);
                        return;
                    }

                    if state.fullscreen && state.active != Some(target) {
                        state.fullscreen = false;
                        window.set_fullscreen(None);
                    }

                    if let Some(prev) = state.active {
                        if prev != target {
                            let prev_tab = &mut state.tabs[prev.index()];
                            if let Some(ref prev_wv) = prev_tab.webview {
                                if prev.pause_media_on_leave() {
                                    pause_tab_media(prev_wv);
                                }
                                let _ = prev_wv.set_visible(false);
                                let _ = prev_wv.set_memory_usage_level(MemoryUsageLevel::Low);
                            }
                            prev_tab.last_inactive_at = Some(Instant::now());
                        }
                    }

                    let idx = target.index();
                    let mut spawned_ok = state.tabs[idx].webview.is_some();
                    if !spawned_ok {
                        let next_gen = state.tabs[idx].generation.wrapping_add(1);
                        state.tabs[idx].generation = next_gen;
                        let target_url = state.tabs[idx]
                            .last_url
                            .as_deref()
                            .unwrap_or(target.url())
                            .to_string();

                        IS_SPAWNING_WEBVIEW.store(true, Ordering::SeqCst);
                        let ctx = web_context
                            .get_or_insert_with(|| WebContext::new(Some(user_data_dir.clone())));
                        let spawn_res = spawn_app_webview(
                            &window,
                            hwnd,
                            ctx,
                            &browser_args,
                            tracking_level,
                            target,
                            &target_url,
                            next_gen,
                            proxy.clone(),
                            true,
                        );
                        IS_SPAWNING_WEBVIEW.store(false, Ordering::SeqCst);

                        match spawn_res {
                            Ok(wv) => {
                                state.tabs[idx].webview = Some(wv);
                                state.tabs[idx].suspended = false;
                                state.tabs[idx].last_url = None;
                                spawned_ok = true;
                            }
                            Err(err) => {
                                show_webview2_missing_dialog(APP_NAME, &err);
                            }
                        }
                    }

                    if spawned_ok {
                        chrome.ensure_drawer_open_for(target);
                        state.active = Some(target);
                        state.tabs[idx].last_inactive_at = None;
                        if let Some(ref wv) = state.tabs[idx].webview {
                            webview_com::resume(wv);
                            state.tabs[idx].suspended = false;
                            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
                        }
                    }

                    state.apply_layout(&window, hwnd, &chrome);
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            let _ = wv.focus();
                        }
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.update_window_and_tray_title(&window, hwnd);
                    state.sync_chrome(&window, &chrome);

                    // Flush any rapid tab click queued while WebView2 was initializing
                    let pending = PENDING_TAB_SWITCH.swap(u8::MAX, Ordering::SeqCst);
                    if pending != u8::MAX {
                        if let Some(next_app) = AppId::ALL.get(pending as usize).copied() {
                            if state.active != Some(next_app) {
                                let _ = proxy.send_event(UserEvent::SwitchTab(next_app));
                            }
                        }
                    }
                }
                UserEvent::UnloadTab(target) => {
                    let idx = target.index();
                    if state.tabs[idx].webview.is_none() {
                        return;
                    }

                    if state.fullscreen && state.active == Some(target) {
                        state.fullscreen = false;
                        window.set_fullscreen(None);
                    }

                    // Drop the target tab cleanly to 0 MB (explicit manual close resets to homepage)
                    state.tabs[idx].drop_webview(target, false);

                    if state.active == Some(target) {
                        // Switch to another ALREADY loaded tab if any exists; otherwise return cleanly
                        // to the 0 MB Welcome Launcher instead of forcibly spawning Zalo/Messenger!
                        let fallback = AppId::ALL
                            .into_iter()
                            .find(|&a| a != target && state.tabs[a.index()].webview.is_some());
                        state.active = fallback;
                        if let Some(next_app) = fallback {
                            let next_idx = next_app.index();
                            state.tabs[next_idx].last_inactive_at = None;
                            if let Some(ref wv) = state.tabs[next_idx].webview {
                                webview_com::resume(wv);
                                state.tabs[next_idx].suspended = false;
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
                            }
                        }
                    }

                    state.apply_layout(&window, hwnd, &chrome);
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            let _ = wv.focus();
                        }
                    } else if !chrome.welcome_hwnd.is_null() {
                        unsafe {
                            SetFocus(chrome.welcome_hwnd);
                        }
                    }

                    if !state.any_playing_audio() {
                        trim_all_processes_memory();
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.update_window_and_tray_title(&window, hwnd);
                    state.sync_chrome(&window, &chrome);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Đã đóng tab tiết kiệm RAM",
                            &format!(
                                "Đã giải phóng hoàn toàn tab {} về 0 MB (bấm lại icon để mở).",
                                target.name()
                            ),
                        );
                    }
                }
                UserEvent::UnloadAllInactive => {
                    let mut unloaded = Vec::new();
                    for app in AppId::ALL {
                        if state.active == Some(app) && IS_WINDOW_VISIBLE.load(Ordering::Relaxed) {
                            continue;
                        }
                        let tab = &mut state.tabs[app.index()];
                        if let Some(ref wv) = tab.webview {
                            // Never interrupt active audio playback (YouTube music, Gemini Live, calls)
                            if webview_com::is_playing_audio(wv) {
                                continue;
                            }
                            tab.drop_webview(app, true);
                            unloaded.push(app.name());
                            if state.active == Some(app) {
                                state.active = None;
                            }
                        }
                    }
                    if !state.any_playing_audio() {
                        trim_all_processes_memory();
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.apply_layout(&window, hwnd, &chrome);
                    state.update_window_and_tray_title(&window, hwnd);
                    state.sync_chrome(&window, &chrome);

                    let detail = if unloaded.is_empty() {
                        format!(
                            "Không có tab ẩn nào cần đóng! Tổng RAM: {:.1} MB.",
                            total_mb
                        )
                    } else {
                        format!(
                            "Đã đóng hoàn toàn {} về 0 MB (Tổng RAM: {:.1} MB).",
                            unloaded.join(", "),
                            total_mb
                        )
                    };
                    unsafe {
                        show_tray_balloon(hwnd, TRAY_UID, "Social Lite - Đóng tab ẩn", &detail);
                    }
                }
                UserEvent::ReloadActiveTab => {
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            webview_com::resume(wv);
                            state.tabs[active_app.index()].suspended = false;
                            let _ = wv.evaluate_script("window.location.reload();");
                        }
                    }
                }
                UserEvent::GoBackActiveTab => {
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            webview_com::resume(wv);
                            state.tabs[active_app.index()].suspended = false;
                            if !webview_com::go_back(wv) && active_app == AppId::Sheets {
                                webview_com::navigate(wv, active_app.url());
                            }
                        }
                    }
                }
                UserEvent::OpenActiveInBrowser => {
                    if let Some(active_app) = state.active {
                        let url = state.tabs[active_app.index()]
                            .webview
                            .as_ref()
                            .and_then(webview_com::current_url)
                            .unwrap_or_else(|| active_app.url().to_string());
                        open_in_default_browser(&url);
                    }
                }
                UserEvent::NavigateInPlace(app, gen, url) => {
                    let tab = &mut state.tabs[app.index()];
                    if tab.generation != gen {
                        return;
                    }
                    if let Some(ref wv) = tab.webview {
                        webview_com::resume(wv);
                        tab.suspended = false;
                        webview_com::navigate(wv, &url);
                    }
                }
                UserEvent::ToggleActiveMute => {
                    if let Some(active_app) = state.active {
                        if let Some(ref wv) = state.tabs[active_app.index()].webview {
                            let currently_muted = webview_com::is_muted(wv);
                            webview_com::set_muted(wv, !currently_muted);
                            state.sync_chrome(&window, &chrome);
                        }
                    }
                }
                UserEvent::ToggleGlobalMute => {
                    let next = !GLOBAL_MUTED.load(Ordering::Relaxed);
                    GLOBAL_MUTED.store(next, Ordering::Relaxed);
                    for tab in &state.tabs {
                        if let Some(ref wv) = tab.webview {
                            webview_com::set_muted(wv, next);
                        }
                    }
                    state.sync_chrome(&window, &chrome);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Âm thanh",
                            if next {
                                "Đã tắt tiếng toàn bộ các tab."
                            } else {
                                "Đã bật lại âm thanh."
                            },
                        );
                    }
                }
                UserEvent::ToggleAdBlock => {
                    let enabled = adblock::toggle_adblock();
                    for tab in &state.tabs {
                        if let Some(ref wv) = tab.webview {
                            webview_com::sync_adblock_js(wv, enabled);
                        }
                    }
                    state.sync_chrome(&window, &chrome);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Chặn quảng cáo",
                            if enabled {
                                "Đã BẬT chặn quảng cáo cho Zalo, YouTube, Messenger, Facebook & Instagram."
                            } else {
                                "Đã TẮT tạm thời chặn quảng cáo (tải lại tab nếu cần)."
                            },
                        );
                    }
                }
                UserEvent::ToggleYouTubeBgAudio => {
                    let next = !YT_BG_AUDIO_ENABLED.load(Ordering::Relaxed);
                    YT_BG_AUDIO_ENABLED.store(next, Ordering::Relaxed);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Nhạc nền YouTube",
                            if next {
                                "Đã BẬT: YouTube tiếp tục phát nhạc khi bạn ẩn cửa sổ xuống khay hệ thống."
                            } else {
                                "Đã TẮT: YouTube sẽ tự tạm dừng khi bạn ẩn cửa sổ."
                            },
                        );
                    }
                }
                UserEvent::ToggleUiTheme => {
                    state.light_theme = !state.light_theme;
                    if let (Some(cfg_lock), Some(cfg_path)) = (APP_CONFIG.get(), CONFIG_PATH.get())
                    {
                        if let Ok(mut cfg) = cfg_lock.lock() {
                            cfg.theme = cfg.theme.toggled();
                            let _ = cfg.save(cfg_path);
                        }
                    }
                    unsafe {
                        apply_window_titlebar_theme(hwnd, !state.light_theme);
                    }
                    state.sync_chrome(&window, &chrome);
                }
                UserEvent::ToggleDisableGpu => {
                    if let (Some(cfg_lock), Some(cfg_path)) = (APP_CONFIG.get(), CONFIG_PATH.get())
                    {
                        if let Ok(mut cfg) = cfg_lock.lock() {
                            cfg.disable_gpu = !cfg.disable_gpu;
                            let _ = cfg.save(cfg_path);
                        }
                    }
                    restart_self_with_arg(hwnd, instance_mutex, "--restarted-config", control_flow);
                }
                UserEvent::ToggleLowRamMode => {
                    if let (Some(cfg_lock), Some(cfg_path)) = (APP_CONFIG.get(), CONFIG_PATH.get())
                    {
                        if let Ok(mut cfg) = cfg_lock.lock() {
                            cfg.low_ram_mode = !cfg.low_ram_mode;
                            let _ = cfg.save(cfg_path);
                        }
                    }
                    restart_self_with_arg(hwnd, instance_mutex, "--restarted-config", control_flow);
                }
                UserEvent::ToggleStrictTracking => {
                    if let (Some(cfg_lock), Some(cfg_path)) = (APP_CONFIG.get(), CONFIG_PATH.get())
                    {
                        if let Ok(mut cfg) = cfg_lock.lock() {
                            cfg.tracking_prevention = match cfg.tracking_prevention {
                                TrackingPreventionLevel::Balanced => TrackingPreventionLevel::Strict,
                                TrackingPreventionLevel::Strict => TrackingPreventionLevel::Balanced,
                            };
                            let _ = cfg.save(cfg_path);
                        }
                    }
                    restart_self_with_arg(hwnd, instance_mutex, "--restarted-config", control_flow);
                }
                UserEvent::OpenConfigFolder => {
                    if let Some(dir) = APP_DIR.get() {
                        open_folder_in_explorer(dir);
                    }
                }
                UserEvent::SleepInactiveTabs => {
                    let mut slept = Vec::new();
                    for app in AppId::ALL {
                        if state.active == Some(app) {
                            continue;
                        }
                        let tab = &mut state.tabs[app.index()];
                        let gen = tab.generation;
                        if let Some(ref wv) = tab.webview {
                            if webview_com::is_playing_audio(wv) {
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                continue;
                            }
                            if !tab.suspended && !webview_com::is_suspended(wv) {
                                let _ = wv.set_visible(false);
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                webview_com::try_suspend(wv, app, gen, proxy.clone());
                                slept.push(app.name());
                            }
                        }
                    }
                    if !state.any_playing_audio() {
                        trim_all_processes_memory();
                    }
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_chrome(&window, &chrome);
                    let detail = if slept.is_empty() {
                        format!(
                            "Đã dọn RAM ngay! Tổng RAM hiện tại: {:.1} MB.",
                            total_mb
                        )
                    } else {
                        format!(
                            "Đã đưa {} vào chế độ ngủ & dọn RAM (Tổng: {:.1} MB).",
                            slept.join(", "),
                            total_mb
                        )
                    };
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Ngủ tab tiết kiệm RAM",
                            &detail,
                        );
                    }
                }
                UserEvent::TrimRamNow => {
                    trim_all_processes_memory();
                    let (self_mb, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_chrome(&window, &chrome);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Đã dọn RAM",
                            &format!(
                                "RAM tiến trình Rust: {:.1} MB | Tổng cộng: {:.1} MB",
                                self_mb, total_mb
                            ),
                        );
                    }
                }
                UserEvent::CleanDiskStorage => {
                    // Run Safe Clean (--clean-safe) immediately without confirmation popup:
                    // removes temporary browser caches & junk while preserving login cookies,
                    // Zalo chat history, Messenger E2EE keys, and Telegram/Workspace data.
                    restart_self_with_arg(hwnd, instance_mutex, "--clean-safe", control_flow);
                }
                UserEvent::CheckForUpdates => {
                    if IS_UPDATING.load(Ordering::Relaxed) {
                        unsafe {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Social Lite - Đang cập nhật",
                                "Đang tải bản cập nhật từ GitHub, vui lòng chờ giây lát...",
                            );
                        }
                    } else if LATEST_UPDATE.lock().ok().and_then(|g| g.clone()).is_some() {
                        let _ = proxy.send_event(UserEvent::PromptInstallUpdate);
                    } else {
                        unsafe {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Social Lite - Kiểm tra cập nhật",
                                "Đang kiểm tra phiên bản mới nhất trên GitHub...",
                            );
                        }
                        let check_proxy = proxy.clone();
                        std::thread::spawn(move || {
                            match updater::check_latest_release(&UPDATE_CONFIG) {
                                Ok(Some(info)) => {
                                    if let Ok(mut guard) = LATEST_UPDATE.lock() {
                                        *guard = Some(info);
                                    }
                                    let _ = check_proxy.send_event(UserEvent::PromptInstallUpdate);
                                }
                                Ok(None) => {
                                    let _ = check_proxy.send_event(UserEvent::NotifyUpToDate);
                                }
                                Err(err) => {
                                    if let Ok(mut guard) = LAST_UPDATE_ERROR.lock() {
                                        *guard = Some(err);
                                    }
                                    let _ = check_proxy.send_event(UserEvent::NotifyUpdateError);
                                }
                            }
                        });
                    }
                }
                UserEvent::NotifyUpdateAvailable => {
                    if let Some(info) = LATEST_UPDATE.lock().ok().and_then(|g| g.clone()) {
                        unsafe {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                &format!("Social Lite có bản mới {}!", info.tag),
                                "Chuột phải vào icon Social Lite dưới khay hệ thống -> Cập nhật bản mới để tự nâng cấp.",
                            );
                        }
                    }
                }
                UserEvent::PromptInstallUpdate => {
                    if let Some(info) = LATEST_UPDATE.lock().ok().and_then(|g| g.clone()) {
                        let title = to_wide("Social Lite - Có phiên bản mới trên GitHub");
                        let body = to_wide(&format!(
                            "Đã có phiên bản mới: Social Lite {} (bạn đang dùng v{}).\n\nBạn có muốn tự động tải về từ GitHub và cập nhật ngay bây giờ không?\n(Ứng dụng sẽ tự khởi động lại trong vài giây và giữ nguyên đăng nhập tất cả các nền tảng)",
                            info.tag,
                            updater::CURRENT_VERSION
                        ));
                        let choice = unsafe {
                            MessageBoxW(
                                hwnd,
                                body.as_ptr(),
                                title.as_ptr(),
                                MB_YESNO | MB_ICONINFORMATION,
                            )
                        };
                        if choice == IDYES {
                            IS_UPDATING.store(true, Ordering::Relaxed);
                            unsafe {
                                show_tray_balloon(
                                    hwnd,
                                    TRAY_UID,
                                    "Social Lite - Đang tải cập nhật",
                                    &format!("Đang tải Social Lite {} từ GitHub Releases...", info.tag),
                                );
                            }
                            let dl_proxy = proxy.clone();
                            std::thread::spawn(move || {
                                match updater::download_and_apply_update(&UPDATE_CONFIG, &info) {
                                    Ok(exe_path) => {
                                        let _ = Command::new(exe_path)
                                            .args(["--updated-to", &info.tag])
                                            .spawn();
                                        let _ = dl_proxy.send_event(UserEvent::ExitApp);
                                    }
                                    Err(err) => {
                                        IS_UPDATING.store(false, Ordering::Relaxed);
                                        if let Ok(mut guard) = LAST_UPDATE_ERROR.lock() {
                                            *guard = Some(err);
                                        }
                                        let _ = dl_proxy.send_event(UserEvent::NotifyUpdateError);
                                    }
                                }
                            });
                        }
                    }
                }
                UserEvent::NotifyUpToDate => unsafe {
                    show_tray_balloon(
                        hwnd,
                        TRAY_UID,
                        "Social Lite - Đã mới nhất",
                        &format!(
                            "Bạn đang sử dụng phiên bản mới nhất (v{}).",
                            updater::CURRENT_VERSION
                        ),
                    );
                },
                UserEvent::NotifyUpdateError => {
                    let err_msg = LAST_UPDATE_ERROR
                        .lock()
                        .ok()
                        .and_then(|mut g| g.take())
                        .unwrap_or_else(|| "Không kết nối được tới GitHub".to_string());
                    let title = to_wide("Social Lite - Lỗi cập nhật");
                    let body = to_wide(&format!(
                        "Không thể tự động cập nhật ({}).\n\nBạn có muốn mở trang GitHub Releases trên trình duyệt để tải thủ công không?",
                        err_msg
                    ));
                    let choice = unsafe {
                        MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONERROR)
                    };
                    if choice == IDYES {
                        open_in_default_browser(updater::RELEASES_PAGE_URL);
                    }
                }
                UserEvent::ToggleStartup => {
                    let enabled = toggle_startup(STARTUP_REG_NAME, None);
                    unsafe {
                        if enabled {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Social Lite (Rust)",
                                "Đã bật tự khởi động cùng Windows (chạy ẩn dưới khay hệ thống).",
                            );
                        } else {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Social Lite (Rust)",
                                "Đã tắt tự khởi động cùng Windows.",
                            );
                        }
                    }
                }
                UserEvent::MaintenanceTick => {
                    let now = Instant::now();
                    let window_visible = IS_WINDOW_VISIBLE.load(Ordering::Relaxed);
                    let mut any_auto_unloaded = false;

                    // Smart 2-tier lifecycle for heavy tabs (Facebook & paused YouTube):
                    // - Tier 1 (2 min inactive): TrySuspend() freezes JS/timers
                    // - Tier 2 (5 min inactive): Drop WebView completely to 0 MB (saving last_url!)
                    // - Zalo & Messenger: stay awake once clicked to preserve active chat & notifications
                    // - YouTube playing audio: NEVER suspended and NEVER unloaded!
                    for app in AppId::ALL {
                        if state.active == Some(app) && window_visible {
                            continue;
                        }
                        let sleep_secs = app.auto_sleep_after_secs();
                        let unload_secs = app.auto_unload_after_secs();
                        if sleep_secs.is_none() && unload_secs.is_none() {
                            continue;
                        }

                        let tab = &mut state.tabs[app.index()];
                        let Some(ref wv) = tab.webview else {
                            continue;
                        };

                        // Never interrupt active audio playback (e.g., background YouTube music while using Facebook)
                        let playing = webview_com::is_playing_audio(wv);
                        tab.playing_audio = playing;
                        if playing {
                            tab.last_inactive_at = Some(now);
                            continue;
                        }

                        let Some(since) = tab.last_inactive_at else {
                            tab.last_inactive_at = Some(now);
                            continue;
                        };
                        let elapsed = now.duration_since(since).as_secs();

                        if let Some(u_secs) = unload_secs {
                            if elapsed >= u_secs {
                                tab.drop_webview(app, true);
                                if state.active == Some(app) {
                                    state.active = None;
                                }
                                any_auto_unloaded = true;
                                continue;
                            }
                        }

                        if let Some(s_secs) = sleep_secs {
                            if !tab.suspended && elapsed >= s_secs {
                                let gen = tab.generation;
                                let _ = wv.set_visible(false);
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                webview_com::try_suspend(wv, app, gen, proxy.clone());
                            }
                        }
                    }

                    if any_auto_unloaded {
                        if !state.any_playing_audio() {
                            std::thread::spawn(trim_all_processes_memory);
                        }
                        state.apply_layout(&window, hwnd, &chrome);
                        state.update_window_and_tray_title(&window, hwnd);
                    }

                    if window_visible && !window.is_minimized() {
                        let (_, total_mb) = get_total_ram_mb();
                        state.last_ram_mb = total_mb;
                        state.sync_chrome(&window, &chrome);
                    } else if !state.any_playing_audio() {
                        std::thread::spawn(|| {
                            set_all_processes_efficiency_mode(true);
                            trim_all_processes_memory();
                        });
                    } else {
                        set_all_processes_efficiency_mode(false);
                    }
                }
                UserEvent::TitleChanged(app, gen, unread) => {
                    let tab = &mut state.tabs[app.index()];
                    if tab.webview.is_none() || tab.generation != gen {
                        return;
                    }
                    let prev = tab.unread;
                    tab.unread = unread;

                    let is_hidden_or_other_tab = !IS_WINDOW_VISIBLE.load(Ordering::Relaxed)
                        || window.is_minimized()
                        || state.active != Some(app);
                    if app.notify_balloon() && unread > prev && is_hidden_or_other_tab {
                        unsafe {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                &format!("Social Lite - Tin nhắn mới ({})", app.name()),
                                &format!("Bạn có {} tin nhắn chưa đọc trên {}.", unread, app.name()),
                            );
                        }
                    }
                    state.update_window_and_tray_title(&window, hwnd);
                    state.sync_chrome(&window, &chrome);
                }
                UserEvent::AudioStateChanged(app, gen, is_playing) => {
                    let tab = &mut state.tabs[app.index()];
                    if tab.webview.is_none() || tab.generation != gen {
                        return;
                    }
                    tab.playing_audio = is_playing;
                    if is_playing {
                        tab.last_inactive_at = Some(Instant::now());
                        // Immediately exit Efficiency Mode so background music/calls never stutter
                        set_all_processes_efficiency_mode(false);
                    }
                    state.sync_chrome(&window, &chrome);
                }
                UserEvent::FullscreenChanged(app, gen, is_fs) => {
                    let tab = &state.tabs[app.index()];
                    if tab.webview.is_none() || tab.generation != gen {
                        return;
                    }
                    if state.active == Some(app) {
                        state.fullscreen = is_fs;
                        if is_fs {
                            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                        } else {
                            window.set_fullscreen(None);
                        }
                        state.apply_layout(&window, hwnd, &chrome);
                    }
                }
                UserEvent::TabSuspended(app, gen, ok) => {
                    let tab = &mut state.tabs[app.index()];
                    if tab.webview.is_none() || tab.generation != gen {
                        return;
                    }
                    if ok
                        && (state.active != Some(app)
                            || !IS_WINDOW_VISIBLE.load(Ordering::Relaxed))
                    {
                        tab.suspended = true;
                        state.sync_chrome(&window, &chrome);
                    }
                }
                UserEvent::ExitApp => {
                    unsafe {
                        let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_X);
                        remove_tray_icon(hwnd, TRAY_UID);
                        if !instance_mutex.is_null() {
                            CloseHandle(instance_mutex);
                        }
                    }
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_sidebar_width_never_panics_when_minimized() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for w in [0, 1, 2, 10, 43, 44, 87, 88, 560, 1280] {
                let sw = compute_sidebar_width(w, scale);
                assert!(sw >= 1, "sidebar width must be positive for w={w}, scale={scale}");
                assert!(
                    sw <= (w / 2).max(1),
                    "sidebar width {sw} exceeded half width for w={w}, scale={scale}"
                );
            }
        }
    }
}
