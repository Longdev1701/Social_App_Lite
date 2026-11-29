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
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use apps::{AppId, ALLOWED_ALL_IDB_DOMAINS};
use lite_core::adblock;
use lite_core::updater::{self, ReleaseInfo, UpdateConfig};
use lite_core::{
    acquire_single_instance_mutex, cleanup_user_data, ensure_ntfs_compression_async,
    get_dir_size_bytes, get_total_ram_mb, is_startup_enabled, load_app_icon,
    open_in_default_browser, parse_unread_count, remove_tray_icon, setup_tray_icon,
    show_tray_balloon, show_webview2_missing_dialog, to_wide, toggle_startup,
    trim_all_processes_memory, update_tray_tooltip, CleanupMode,
};
use sidebar::{SIDEBAR_HTML, SIDEBAR_LOGICAL_WIDTH};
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

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, DestroyMenu, GetClientRect, GetCursorPos,
    MessageBoxW, PostMessageW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TrackPopupMenu, GWLP_WNDPROC, ICON_BIG, ICON_SMALL, IDNO,
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, MB_YESNOCANCEL,
    MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SW_HIDE, SW_RESTORE, SW_SHOW,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
    WM_SETICON, WM_USER, WNDPROC,
};

#[derive(Debug, Clone, Copy)]
pub enum UserEvent {
    ToggleWindow,
    ShowWindow,
    SwitchTab(AppId),
    UnloadTab(AppId),
    ReloadActiveTab,
    ToggleActiveMute,
    ToggleGlobalMute,
    ToggleAdBlock,
    ToggleYouTubeBgAudio,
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
    TitleChanged(AppId, u32),
    AudioStateChanged(AppId, bool),
    FullscreenChanged(AppId, bool),
    TabSuspended(AppId, bool),
}

const APP_NAME: &str = "Social Lite";
const STARTUP_REG_NAME: &str = "SocialLite";
const SINGLE_INSTANCE_MUTEX: &str = "Local\\SocialLiteHubSingleInstanceMutex";
const WAKE_INSTANCE_MSG: &str = "WM_SHOW_SOCIALLITE_INSTANCE";
const AUTO_CACHE_CLEAN_THRESHOLD_BYTES: u64 = 350 * 1024 * 1024; // 350 MB across 4 platforms

const UPDATE_CONFIG: UpdateConfig = UpdateConfig {
    asset_name: "social-lite.exe",
    user_agent_prefix: "SocialLite-Rust",
    current_version: updater::CURRENT_VERSION,
};

const WM_TRAYICON: u32 = WM_USER + 102;
const HOTKEY_ALT_X: i32 = 9002;
const TRAY_UID: u32 = 1002;

const IDM_TOGGLE: usize = 3001;
const IDM_TAB_ZALO: usize = 3002;
const IDM_TAB_YT: usize = 3003;
const IDM_TAB_MSG: usize = 3004;
const IDM_TAB_FB: usize = 3005;
const IDM_YT_BG_AUDIO: usize = 3006;
const IDM_GLOBAL_MUTE: usize = 3007;
const IDM_ADBLOCK: usize = 3015;
const IDM_SLEEP_OTHERS: usize = 3008;
const IDM_RAM_CLEAN: usize = 3009;
const IDM_DISK_CLEAN: usize = 3010;
const IDM_RELOAD: usize = 3011;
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
static EVENT_PROXY: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();
static USER_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static LATEST_UPDATE: Mutex<Option<ReleaseInfo>> = Mutex::new(None);
static LAST_UPDATE_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Exact Chromium args shared identically across the sidebar and every lazy-loaded child WebView.
/// Passing the exact same arguments to all WebViews sharing one `WebContext` prevents WebView2
/// environment-mismatch errors (`0x8007139F`).
fn shared_browser_args() -> String {
    [
        "--renderer-process-limit=5",
        "--disk-cache-size=62914560",
        "--media-cache-size=41943040",
        "--disable-crash-reporter",
        "--disable-component-update",
        "--disable-domain-reliability",
        "--disable-sync",
        "--no-pings",
        "--disable-features=Translate,OptimizationHints,MediaRouter",
        "--enable-features=msWebView2BrowserHitTransparent",
    ]
    .join(" ")
}

fn client_physical_size(hwnd: HWND) -> (i32, i32) {
    let mut rc: RECT = unsafe { zeroed() };
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))
}

fn compute_layout_rects(window: &Window, hwnd: HWND, fullscreen: bool) -> (Rect, Rect) {
    let (w, h) = client_physical_size(hwnd);
    if fullscreen {
        let hidden_sidebar = Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(0, h).into(),
        };
        let full_content = Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(w, h).into(),
        };
        return (hidden_sidebar, full_content);
    }

    let scale = window.scale_factor();
    let sidebar_w = ((SIDEBAR_LOGICAL_WIDTH * scale).round() as i32).clamp(44, w / 2);
    let content_w = (w - sidebar_w).max(1);

    let sidebar_rect = Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new(sidebar_w, h).into(),
    };
    let content_rect = Rect {
        position: PhysicalPosition::new(sidebar_w, 0).into(),
        size: PhysicalSize::new(content_w, h).into(),
    };
    (sidebar_rect, content_rect)
}

struct TabState {
    webview: Option<WebView>,
    unread: u32,
    playing_audio: bool,
    suspended: bool,
    last_inactive_at: Option<Instant>,
}

impl TabState {
    fn new() -> Self {
        Self {
            webview: None,
            unread: 0,
            playing_audio: false,
            suspended: false,
            last_inactive_at: None,
        }
    }
}

struct HubState {
    tabs: [TabState; AppId::COUNT],
    active: AppId,
    fullscreen: bool,
    last_ram_mb: f64,
}

impl HubState {
    fn new() -> Self {
        Self {
            tabs: [
                TabState::new(),
                TabState::new(),
                TabState::new(),
                TabState::new(),
            ],
            active: AppId::Zalo,
            fullscreen: false,
            last_ram_mb: 0.0,
        }
    }

    fn any_playing_audio(&self) -> bool {
        self.tabs.iter().any(|t| t.webview.is_some() && t.playing_audio)
    }

    fn total_chat_unread(&self) -> (u32, u32) {
        (
            self.tabs[AppId::Zalo.index()].unread,
            self.tabs[AppId::Messenger.index()].unread,
        )
    }

    fn sync_sidebar(&self, sidebar_wv: &WebView) {
        let active_muted = self.tabs[self.active.index()]
            .webview
            .as_ref()
            .is_some_and(webview_com::is_muted);

        let js = format!(
            "window.__updateSidebar && window.__updateSidebar({{\"active\":{},\"loaded\":[{},{},{},{}],\"sleeping\":[{},{},{},{}],\"audio\":[{},{},{},{}],\"unread\":[{},{},{},{}],\"activeMuted\":{},\"adblock\":{},\"blocked\":{},\"ramMb\":{:.1}}});",
            self.active.index(),
            self.tabs[0].webview.is_some(),
            self.tabs[1].webview.is_some(),
            self.tabs[2].webview.is_some(),
            self.tabs[3].webview.is_some(),
            self.tabs[0].suspended,
            self.tabs[1].suspended,
            self.tabs[2].suspended,
            self.tabs[3].suspended,
            self.tabs[0].playing_audio,
            self.tabs[1].playing_audio,
            self.tabs[2].playing_audio,
            self.tabs[3].playing_audio,
            self.tabs[0].unread,
            self.tabs[1].unread,
            self.tabs[2].unread,
            self.tabs[3].unread,
            active_muted,
            adblock::is_adblock_enabled(),
            adblock::blocked_count(),
            self.last_ram_mb,
        );
        let _ = sidebar_wv.evaluate_script(&js);
    }

    fn update_window_and_tray_title(&self, window: &Window, hwnd: HWND) {
        let (zalo_unread, msg_unread) = self.total_chat_unread();
        let total = zalo_unread + msg_unread;
        let win_title = if total > 0 {
            format!("({}) Social Lite - {}", total, self.active.name())
        } else {
            format!("Social Lite - {}", self.active.name())
        };
        window.set_title(&win_title);

        let tip = if total > 0 {
            format!(
                "Social Lite - Zalo: {} | Messenger: {} (Alt + X)",
                zalo_unread, msg_unread
            )
        } else {
            "Social Lite (Zalo • YouTube • Messenger • Facebook) - Alt + X".to_string()
        };
        unsafe {
            update_tray_tooltip(hwnd, TRAY_UID, &tip);
        }
    }

    fn apply_layout(&self, window: &Window, hwnd: HWND, sidebar_wv: &WebView) {
        let (sidebar_rect, content_rect) = compute_layout_rects(window, hwnd, self.fullscreen);
        if self.fullscreen {
            let _ = sidebar_wv.set_visible(false);
        } else {
            let _ = sidebar_wv.set_bounds(sidebar_rect);
            let _ = sidebar_wv.set_visible(true);
        }

        for app in AppId::ALL {
            if let Some(ref wv) = self.tabs[app.index()].webview {
                let _ = wv.set_bounds(content_rect);
                let _ = wv.set_visible(app == self.active);
            }
        }
    }
}

fn spawn_app_webview(
    window: &Window,
    hwnd: HWND,
    web_context: &mut WebContext,
    browser_args: &str,
    app: AppId,
    proxy: EventLoopProxy<UserEvent>,
    visible: bool,
) -> Result<WebView, wry::Error> {
    let (_, content_rect) = compute_layout_rects(window, hwnd, false);
    let title_proxy = proxy.clone();
    let ipc_proxy = proxy.clone();

    let mut builder = WebViewBuilder::with_web_context(web_context)
        .with_url(app.url())
        .with_bounds(content_rect)
        .with_visible(visible)
        .with_autoplay(true)
        .with_clipboard(true)
        .with_additional_browser_args(browser_args);

    for script in app.init_scripts() {
        builder = builder.with_initialization_script(script);
    }

    let wv = builder
        .with_ipc_handler(move |req| {
            handle_ipc_message(req.body(), &ipc_proxy);
        })
        .with_new_window_req_handler(move |url: String| {
            if app.is_allowed_in_app_url(&url) {
                true
            } else {
                open_in_default_browser(&url);
                false
            }
        })
        .with_document_title_changed_handler(move |title: String| {
            let unread = parse_unread_count(&title);
            let _ = title_proxy.send_event(UserEvent::TitleChanged(app, unread));
        })
        .build_as_child(window)?;

    webview_com::attach_com_handlers(&wv, app, proxy);
    if GLOBAL_MUTED.load(Ordering::Relaxed) {
        webview_com::set_muted(&wv, true);
    }
    Ok(wv)
}

fn handle_ipc_message(body: &str, proxy: &EventLoopProxy<UserEvent>) {
    let msg = body.trim();
    if let Some(rest) = msg.strip_prefix("switch:") {
        if let Some(app) = AppId::from_key(rest) {
            let _ = proxy.send_event(UserEvent::SwitchTab(app));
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
        "⚡ Social Lite v{} - All-in-One Rust",
        updater::CURRENT_VERSION
    ));
    let open_str = to_wide("Mở / Ẩn Social Lite (Alt + X)");
    let tab_zalo_str = to_wide("Mở Zalo (Ctrl + 1)");
    let tab_yt_str = to_wide("Mở YouTube (Ctrl + 2)");
    let tab_msg_str = to_wide("Mở Messenger (Ctrl + 3)");
    let tab_fb_str = to_wide("Mở Facebook (Ctrl + 4)");
    let yt_bg_str = to_wide("Cho phép YouTube phát nhạc nền khi ẩn");
    let global_mute_str = to_wide("Tắt tiếng toàn bộ ứng dụng");
    let adblock_str = to_wide(&format!(
        "Chặn quảng cáo & tracker (Đã chặn: {})",
        adblock::blocked_count()
    ));
    let sleep_str = to_wide("Ngủ các tab đang ẩn ngay (Giảm RAM)");
    let ram_info_str = to_wide(&format!(
        "Giải phóng RAM ngay (App: {:.1} MB | Tổng: {:.1} MB)",
        self_mb, total_mb
    ));
    let disk_info_str = to_wide(&format!(
        "Dọn dung lượng ổ đĩa (Đang dùng: {:.1} MB)...",
        disk_mb
    ));
    let reload_str = to_wide("Tải lại tab hiện tại (F5)");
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
    AppendMenuW(hmenu, MF_STRING, IDM_TAB_ZALO, tab_zalo_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_TAB_YT, tab_yt_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_TAB_MSG, tab_msg_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_TAB_FB, tab_fb_str.as_ptr());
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
    AppendMenuW(hmenu, MF_STRING, IDM_SLEEP_OTHERS, sleep_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_RAM_CLEAN, ram_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_DISK_CLEAN, disk_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_RELOAD, reload_str.as_ptr());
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
        match cmd as usize {
            IDM_TOGGLE => {
                let _ = proxy.send_event(UserEvent::ToggleWindow);
            }
            IDM_TAB_ZALO => {
                let _ = proxy.send_event(UserEvent::ShowWindow);
                let _ = proxy.send_event(UserEvent::SwitchTab(AppId::Zalo));
            }
            IDM_TAB_YT => {
                let _ = proxy.send_event(UserEvent::ShowWindow);
                let _ = proxy.send_event(UserEvent::SwitchTab(AppId::YouTube));
            }
            IDM_TAB_MSG => {
                let _ = proxy.send_event(UserEvent::ShowWindow);
                let _ = proxy.send_event(UserEvent::SwitchTab(AppId::Messenger));
            }
            IDM_TAB_FB => {
                let _ = proxy.send_event(UserEvent::ShowWindow);
                let _ = proxy.send_event(UserEvent::SwitchTab(AppId::Facebook));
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
            IDM_SLEEP_OTHERS => {
                let _ = proxy.send_event(UserEvent::SleepInactiveTabs);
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

    let wake_msg = WM_WAKE_INSTANCE.load(Ordering::Relaxed);
    if wake_msg != 0 && msg == wake_msg {
        if let Some(proxy) = EVENT_PROXY.get() {
            let _ = proxy.send_event(UserEvent::ShowWindow);
        }
        return 0;
    }

    let taskbar_msg = WM_TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        setup_tray_icon(
            hwnd,
            TRAY_UID,
            WM_TRAYICON,
            "Social Lite (Zalo • YouTube • Messenger • Facebook) - Alt + X",
        );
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

    // Pause Facebook videos immediately so hidden Reels/Videos never keep playing sound.
    if let Some(ref fb) = state.tabs[AppId::Facebook.index()].webview {
        pause_tab_media(fb);
    }
    // Pause YouTube only when the user disabled background audio.
    if !YT_BG_AUDIO_ENABLED.load(Ordering::Relaxed) {
        if let Some(ref yt) = state.tabs[AppId::YouTube.index()].webview {
            pause_tab_media(yt);
        }
    }

    let active_idx = state.active.index();
    state.tabs[active_idx].last_inactive_at = Some(Instant::now());

    for tab in &mut state.tabs {
        if let Some(ref wv) = tab.webview {
            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
        }
    }

    if !state.any_playing_audio() {
        std::thread::spawn(trim_all_processes_memory);
    }
}

fn show_window_gracefully(window: &Window, hwnd: HWND, state: &mut HubState, sidebar_wv: &WebView) {
    let active_idx = state.active.index();
    state.tabs[active_idx].last_inactive_at = None;
    if let Some(ref wv) = state.tabs[active_idx].webview {
        webview_com::resume(wv);
        state.tabs[active_idx].suspended = false;
        let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
    }

    window.set_visible(true);
    window.set_minimized(false);
    window.set_focus();
    IS_WINDOW_VISIBLE.store(true, Ordering::Relaxed);
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
    state.apply_layout(window, hwnd, sidebar_wv);
    if let Some(ref wv) = state.tabs[active_idx].webview {
        let _ = wv.focus();
    }
    state.sync_sidebar(sidebar_wv);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let start_minimized = args.iter().any(|a| a.eq_ignore_ascii_case("--minimized"));
    let clean_safe_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--clean-safe"));
    let clean_deep_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--clean-deep"));
    let updated_to_tag = args
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case("--updated-to"))
        .map(|w| w[1].clone());
    let is_restart_clean = clean_safe_mode || clean_deep_mode;
    let wait_for_previous = is_restart_clean || updated_to_tag.is_some();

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

    // Isolated UserData directory so Social Lite never collides with Zalo Lite
    let mut user_data_dir = env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir());
    user_data_dir.push("SocialLite");
    user_data_dir.push("UserData");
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
        .with_title("Social Lite - Zalo")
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

    let mut web_context = WebContext::new(Some(user_data_dir));
    let browser_args = shared_browser_args();
    let (sidebar_rect, _) = compute_layout_rects(&window, hwnd, false);

    let sidebar_ipc_proxy = proxy.clone();
    let sidebar_wv = match WebViewBuilder::with_web_context(&mut web_context)
        .with_html(SIDEBAR_HTML)
        .with_bounds(sidebar_rect)
        .with_visible(true)
        .with_additional_browser_args(&browser_args)
        .with_ipc_handler(move |req| {
            handle_ipc_message(req.body(), &sidebar_ipc_proxy);
        })
        .build_as_child(&window)
    {
        Ok(wv) => wv,
        Err(err) => {
            show_webview2_missing_dialog(APP_NAME, &err);
            unsafe {
                if !instance_mutex.is_null() {
                    CloseHandle(instance_mutex);
                }
            }
            return;
        }
    };

    // Lazy loading: start ONLY Zalo initially; YouTube, Messenger & Facebook stay at 0 MB until clicked!
    let mut state = HubState::new();
    match spawn_app_webview(
        &window,
        hwnd,
        &mut web_context,
        &browser_args,
        AppId::Zalo,
        proxy.clone(),
        true,
    ) {
        Ok(zalo_wv) => {
            state.tabs[AppId::Zalo.index()].webview = Some(zalo_wv);
        }
        Err(err) => {
            show_webview2_missing_dialog(APP_NAME, &err);
            unsafe {
                if !instance_mutex.is_null() {
                    CloseHandle(instance_mutex);
                }
            }
            return;
        }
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
        setup_tray_icon(
            hwnd,
            TRAY_UID,
            WM_TRAYICON,
            "Social Lite (Zalo • YouTube • Messenger • Facebook) - Alt + X",
        );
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

    // Periodic 15-second maintenance ticker for Smart Auto-Sleep, live RAM pill, and hidden RAM trim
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
                state.apply_layout(&window, hwnd, &sidebar_wv);
                state.sync_sidebar(&sidebar_wv);
                if start_minimized {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    hide_window_gracefully(&window, &mut state);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                state.apply_layout(&window, hwnd, &sidebar_wv);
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
                        show_window_gracefully(&window, hwnd, &mut state, &sidebar_wv);
                    }
                }
                UserEvent::ShowWindow => {
                    show_window_gracefully(&window, hwnd, &mut state, &sidebar_wv);
                }
                UserEvent::SwitchTab(target) => {
                    if state.fullscreen && target != state.active {
                        state.fullscreen = false;
                        window.set_fullscreen(None);
                    }

                    let prev = state.active;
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

                    state.active = target;
                    let idx = target.index();
                    if state.tabs[idx].webview.is_none() {
                        match spawn_app_webview(
                            &window,
                            hwnd,
                            &mut web_context,
                            &browser_args,
                            target,
                            proxy.clone(),
                            true,
                        ) {
                            Ok(wv) => {
                                state.tabs[idx].webview = Some(wv);
                                state.tabs[idx].suspended = false;
                            }
                            Err(err) => {
                                show_webview2_missing_dialog(APP_NAME, &err);
                            }
                        }
                    }

                    state.tabs[idx].last_inactive_at = None;
                    if let Some(ref wv) = state.tabs[idx].webview {
                        webview_com::resume(wv);
                        state.tabs[idx].suspended = false;
                        let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
                    }

                    state.apply_layout(&window, hwnd, &sidebar_wv);
                    if let Some(ref wv) = state.tabs[idx].webview {
                        let _ = wv.focus();
                    }
                    state.update_window_and_tray_title(&window, hwnd);
                    state.sync_sidebar(&sidebar_wv);
                }
                UserEvent::UnloadTab(target) => {
                    let idx = target.index();
                    if state.tabs[idx].webview.is_none() {
                        return;
                    }
                    // If unloading the active tab, first switch to another loaded tab (or Zalo)
                    if state.active == target {
                        let fallback = AppId::ALL
                            .into_iter()
                            .find(|&a| a != target && state.tabs[a.index()].webview.is_some())
                            .unwrap_or(if target == AppId::Zalo {
                                AppId::Messenger
                            } else {
                                AppId::Zalo
                            });
                        // Drop the target tab cleanly to 0 MB
                        state.tabs[idx].webview = None;
                        state.tabs[idx].playing_audio = false;
                        state.tabs[idx].suspended = false;
                        state.tabs[idx].unread = 0;
                        state.tabs[idx].last_inactive_at = None;

                        if state.tabs[fallback.index()].webview.is_none() {
                            if let Ok(wv) = spawn_app_webview(
                                &window,
                                hwnd,
                                &mut web_context,
                                &browser_args,
                                fallback,
                                proxy.clone(),
                                true,
                            ) {
                                state.tabs[fallback.index()].webview = Some(wv);
                            }
                        }
                        state.active = fallback;
                        if let Some(ref wv) = state.tabs[fallback.index()].webview {
                            webview_com::resume(wv);
                            state.tabs[fallback.index()].suspended = false;
                            let _ = wv.set_memory_usage_level(MemoryUsageLevel::Normal);
                        }
                        state.apply_layout(&window, hwnd, &sidebar_wv);
                    } else {
                        state.tabs[idx].webview = None;
                        state.tabs[idx].playing_audio = false;
                        state.tabs[idx].suspended = false;
                        state.tabs[idx].unread = 0;
                        state.tabs[idx].last_inactive_at = None;
                    }

                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.update_window_and_tray_title(&window, hwnd);
                    state.sync_sidebar(&sidebar_wv);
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
                UserEvent::ReloadActiveTab => {
                    if let Some(ref wv) = state.tabs[state.active.index()].webview {
                        webview_com::resume(wv);
                        state.tabs[state.active.index()].suspended = false;
                        let _ = wv.evaluate_script("window.location.reload();");
                    }
                }
                UserEvent::ToggleActiveMute => {
                    if let Some(ref wv) = state.tabs[state.active.index()].webview {
                        let currently_muted = webview_com::is_muted(wv);
                        webview_com::set_muted(wv, !currently_muted);
                        state.sync_sidebar(&sidebar_wv);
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
                    state.sync_sidebar(&sidebar_wv);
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
                    let js = format!(
                        "window.__slSetAdBlock && window.__slSetAdBlock({});",
                        enabled
                    );
                    for tab in &state.tabs {
                        if let Some(ref wv) = tab.webview {
                            let _ = wv.evaluate_script(&js);
                        }
                    }
                    state.sync_sidebar(&sidebar_wv);
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Social Lite - Chặn quảng cáo",
                            if enabled {
                                "Đã BẬT chặn quảng cáo cho Zalo, YouTube, Messenger & Facebook."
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
                UserEvent::SleepInactiveTabs => {
                    let mut slept = Vec::new();
                    for app in AppId::ALL {
                        if app == state.active {
                            continue;
                        }
                        let tab = &mut state.tabs[app.index()];
                        if let Some(ref wv) = tab.webview {
                            if app == AppId::YouTube && webview_com::is_playing_audio(wv) {
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                continue;
                            }
                            if !tab.suspended && !webview_com::is_suspended(wv) {
                                let _ = wv.set_visible(false);
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                webview_com::try_suspend(wv, app, proxy.clone());
                                slept.push(app.name());
                            }
                        }
                    }
                    trim_all_processes_memory();
                    let (_, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_sidebar(&sidebar_wv);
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
                        show_tray_balloon(hwnd, TRAY_UID, "Social Lite - Ngủ tab tiết kiệm RAM", &detail);
                    }
                }
                UserEvent::TrimRamNow => {
                    trim_all_processes_memory();
                    let (self_mb, total_mb) = get_total_ram_mb();
                    state.last_ram_mb = total_mb;
                    state.sync_sidebar(&sidebar_wv);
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
                    let disk_mb = USER_DATA_DIR
                        .get()
                        .map(|p| get_dir_size_bytes(p) as f64 / (1024.0 * 1024.0))
                        .unwrap_or(0.0);
                    let title = to_wide("Social Lite - Tối ưu dung lượng ổ đĩa");
                    let body = to_wide(&format!(
                        "Thư mục dữ liệu hiện đang chiếm {:.1} MB.\n\n• Chọn YES (Dọn tối đa): Xóa toàn bộ cache tạm + IndexedDB (vẫn giữ đăng nhập, nhưng Messenger có thể yêu cầu nhập lại mã PIN đồng bộ tin nhắn mã hóa đầu cuối).\n• Chọn NO (Dọn an toàn - Khuyến nghị): Xóa cache tạm & rác trình duyệt, GIỮ NGUYÊN lịch sử Zalo & khóa mã hóa Messenger.\n• Chọn CANCEL: Hủy.\n\nSocial Lite sẽ khởi động lại nhanh trong 1 giây để giải phóng triệt để.",
                        disk_mb
                    ));
                    let choice = unsafe {
                        MessageBoxW(
                            hwnd,
                            body.as_ptr(),
                            title.as_ptr(),
                            MB_YESNOCANCEL | MB_ICONQUESTION,
                        )
                    };
                    let flag = if choice == IDYES {
                        Some("--clean-deep")
                    } else if choice == IDNO {
                        Some("--clean-safe")
                    } else {
                        None
                    };
                    if let Some(arg) = flag {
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
                            "Đã có phiên bản mới: Social Lite {} (bạn đang dùng v{}).\n\nBạn có muốn tự động tải về từ GitHub và cập nhật ngay bây giờ không?\n(Ứng dụng sẽ tự khởi động lại trong vài giây và giữ nguyên đăng nhập cả 4 nền tảng)",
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
                    // Auto-sleep inactive heavy tabs (Facebook after 3m; YouTube after 4m if NOT playing audio)
                    for app in AppId::ALL {
                        if app == state.active && IS_WINDOW_VISIBLE.load(Ordering::Relaxed) {
                            continue;
                        }
                        let Some(timeout_secs) = app.auto_sleep_after_secs() else {
                            continue;
                        };
                        let tab = &mut state.tabs[app.index()];
                        let Some(ref wv) = tab.webview else {
                            continue;
                        };
                        if tab.suspended {
                            continue;
                        }
                        // Never interrupt active audio playback (e.g., background YouTube music)
                        let playing = webview_com::is_playing_audio(wv);
                        tab.playing_audio = playing;
                        if playing {
                            tab.last_inactive_at = Some(now);
                            continue;
                        }
                        if let Some(since) = tab.last_inactive_at {
                            if now.duration_since(since).as_secs() >= timeout_secs {
                                let _ = wv.set_visible(false);
                                let _ = wv.set_memory_usage_level(MemoryUsageLevel::Low);
                                webview_com::try_suspend(wv, app, proxy.clone());
                            }
                        }
                    }

                    if IS_WINDOW_VISIBLE.load(Ordering::Relaxed) && !window.is_minimized() {
                        let (_, total_mb) = get_total_ram_mb();
                        state.last_ram_mb = total_mb;
                        state.sync_sidebar(&sidebar_wv);
                    } else if !state.any_playing_audio() {
                        std::thread::spawn(trim_all_processes_memory);
                    }
                }
                UserEvent::TitleChanged(app, unread) => {
                    let tab = &mut state.tabs[app.index()];
                    let prev = tab.unread;
                    tab.unread = unread;

                    let is_hidden_or_other_tab = !IS_WINDOW_VISIBLE.load(Ordering::Relaxed)
                        || window.is_minimized()
                        || state.active != app;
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
                    state.sync_sidebar(&sidebar_wv);
                }
                UserEvent::AudioStateChanged(app, is_playing) => {
                    state.tabs[app.index()].playing_audio = is_playing;
                    state.sync_sidebar(&sidebar_wv);
                }
                UserEvent::FullscreenChanged(app, is_fs) => {
                    if app == state.active {
                        state.fullscreen = is_fs;
                        if is_fs {
                            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                        } else {
                            window.set_fullscreen(None);
                        }
                        state.apply_layout(&window, hwnd, &sidebar_wv);
                    }
                }
                UserEvent::TabSuspended(app, ok) => {
                    if ok && (app != state.active || !IS_WINDOW_VISIBLE.load(Ordering::Relaxed)) {
                        state.tabs[app.index()].suspended = true;
                        state.sync_sidebar(&sidebar_wv);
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
