#![windows_subsystem = "windows"]

use std::env;
use std::fs;
use std::mem::zeroed;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use lite_core::adblock;
use lite_core::config::{
    build_browser_args, AppConfig, BrowserArgsProfile, TrackingPreventionLevel,
};
use lite_core::updater::{self, ReleaseInfo, UpdateConfig};
use lite_core::webview as core_webview;
use lite_core::{
    acquire_single_instance_mutex, cleanup_user_data, ensure_ntfs_compression_async,
    extract_url_host, get_dir_size_bytes, get_total_ram_mb, host_matches_any, is_startup_enabled,
    load_app_icon, open_folder_in_explorer, open_in_default_browser, parse_unread_count,
    remove_tray_icon, set_all_processes_efficiency_mode, setup_tray_icon, show_tray_balloon,
    show_webview2_missing_dialog, to_wide, toggle_startup, trim_all_processes_memory,
    update_tray_tooltip, CleanupMode,
};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowExtWindows;
use tao::window::WindowBuilder;
use wry::{
    MemoryUsageLevel, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, DestroyMenu, GetCursorPos, MessageBoxW,
    PostMessageW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    ShowWindow, TrackPopupMenu, GWLP_WNDPROC, ICON_BIG, ICON_SMALL, IDNO, IDYES, MB_ICONERROR,
    MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, MB_YESNOCANCEL, MF_CHECKED, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETICON,
    WM_USER, WNDPROC,
};

#[derive(Debug, Clone, Copy)]
enum UserEvent {
    ToggleWindow,
    ShowWindow,
    ReloadPage,
    ToggleAdBlock,
    ToggleDisableGpu,
    ToggleLowRamMode,
    ToggleStrictTracking,
    OpenConfigFolder,
    TrimRamNow,
    CleanDiskStorage,
    CheckForUpdates,
    NotifyUpdateAvailable,
    PromptInstallUpdate,
    NotifyUpToDate,
    NotifyUpdateError,
    ToggleStartup,
    ExitApp,
    PeriodicTrim,
}

const APP_NAME: &str = "Zalo Lite";
const STARTUP_REG_NAME: &str = "ZaloLite";
const LEGACY_STARTUP_REG_NAME: &str = "Zalo";
const SINGLE_INSTANCE_MUTEX: &str = "Local\\ZaloLiteRustSingleInstanceMutex";
const WAKE_INSTANCE_MSG: &str = "WM_SHOW_ZALOLITE_INSTANCE";
const ALLOWED_ZALO_DOMAINS: &[&str] = &["zalo.me", "zaloapp.com", "zadn.vn", "zdn.vn", "zing.vn"];
const ALLOWED_ZALO_IDB_DOMAINS: &[&str] = &["zalo.me", "zaloapp.com"];
const AUTO_CACHE_CLEAN_THRESHOLD_BYTES: u64 = 200 * 1024 * 1024; // 200 MB

const UPDATE_CONFIG: UpdateConfig = UpdateConfig {
    asset_name: "zalo-lite.exe",
    user_agent_prefix: "ZaloLite-Rust",
    current_version: updater::CURRENT_VERSION,
};

const WM_TRAYICON: u32 = WM_USER + 101;
const HOTKEY_ALT_Z: i32 = 9001;
const TRAY_UID: u32 = 1001;

const IDM_TOGGLE: usize = 2001;
const IDM_ADBLOCK: usize = 2008;
const IDM_RAM_CLEAN: usize = 2002;
const IDM_DISK_CLEAN: usize = 2003;
const IDM_RELOAD: usize = 2004;
const IDM_OPT_DISABLE_GPU: usize = 2009;
const IDM_OPT_LOW_RAM: usize = 2010;
const IDM_OPT_STRICT_TRACK: usize = 2011;
const IDM_OPT_CONFIG_DIR: usize = 2012;
const IDM_UPDATE: usize = 2005;
const IDM_STARTUP: usize = 2006;
const IDM_EXIT: usize = 2007;

static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static WM_WAKE_INSTANCE: AtomicU32 = AtomicU32::new(0);
static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static IS_WINDOW_VISIBLE: AtomicBool = AtomicBool::new(true);
static IS_UPDATING: AtomicBool = AtomicBool::new(false);
static LAST_UNREAD: AtomicU32 = AtomicU32::new(0);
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

fn is_zalo_playing_audio(webview: &WebView) -> bool {
    let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else {
        return false;
    };
    core_webview::is_core_playing_audio(&core)
}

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
            let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_Z);
            remove_tray_icon(hwnd, TRAY_UID);
            if !instance_mutex.is_null() {
                CloseHandle(instance_mutex);
            }
        }
        *control_flow = ControlFlow::Exit;
    }
}

fn is_zalo_or_internal_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("about:") || lower.starts_with("blob:") || lower.starts_with("data:") {
        return true;
    }
    let Some(host) = extract_url_host(&lower) else {
        return true;
    };
    host_matches_any(&host, ALLOWED_ZALO_DOMAINS)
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

    let open_str = to_wide("Mở / Ẩn Zalo Lite (Alt + Z)");
    let adblock_str = to_wide(&format!(
        "Chặn quảng cáo & tracker (Đã chặn: {})",
        adblock::blocked_count()
    ));
    let ram_info_str = to_wide(&format!(
        "Giải phóng RAM ngay (App: {:.1} MB | Tổng: {:.1} MB)",
        self_mb, total_mb
    ));
    let disk_info_str = to_wide(&format!(
        "Dọn dung lượng ổ đĩa (Đang dùng: {:.1} MB)...",
        disk_mb
    ));
    let reload_str = to_wide("Tải lại trang (F5)");
    let update_label = match LATEST_UPDATE.lock().ok().and_then(|g| g.clone()) {
        Some(info) => format!(
            "⬆ Cập nhật bản mới {} (Hiện tại: v{})",
            info.tag,
            updater::CURRENT_VERSION
        ),
        None => format!("Kiểm tra cập nhật từ GitHub (v{})", updater::CURRENT_VERSION),
    };
    let update_str = to_wide(&update_label);
    let startup_str = to_wide("Khởi động cùng Windows (Thay Zalo cũ)");
    let exit_str = to_wide("Thoát hoàn toàn");
    let badge_str = to_wide(&format!(
        "⚡ Zalo Lite v{} - Native Rust Edition",
        updater::CURRENT_VERSION
    ));

    AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, badge_str.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    AppendMenuW(hmenu, MF_STRING, IDM_TOGGLE, open_str.as_ptr());
    let adblock_flags = if adblock::is_adblock_enabled() {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    AppendMenuW(hmenu, adblock_flags, IDM_ADBLOCK, adblock_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_RAM_CLEAN, ram_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_DISK_CLEAN, disk_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_RELOAD, reload_str.as_ptr());

    // Phase 3 advanced optimization submenu (GPU / Low-RAM V8 / Strict Tracking / config.ini)
    let opt_menu = CreatePopupMenu();
    if !opt_menu.is_null() {
        let cfg = current_app_config();
        let no_gpu_str = to_wide("Tắt GPU tiết kiệm RAM (--disable-gpu, khởi động lại)");
        let low_ram_str = to_wide("Chế độ Low-RAM (V8 Heap 256 MB + optimize-for-size, khởi động lại)");
        let strict_str = to_wide("Chống theo dõi mức Strict (khởi động lại)");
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
        match cmd as usize {
            IDM_TOGGLE => {
                let _ = proxy.send_event(UserEvent::ToggleWindow);
            }
            IDM_ADBLOCK => {
                let _ = proxy.send_event(UserEvent::ToggleAdBlock);
            }
            IDM_RAM_CLEAN => {
                let _ = proxy.send_event(UserEvent::TrimRamNow);
            }
            IDM_DISK_CLEAN => {
                let _ = proxy.send_event(UserEvent::CleanDiskStorage);
            }
            IDM_RELOAD => {
                let _ = proxy.send_event(UserEvent::ReloadPage);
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
    if msg == WM_HOTKEY && wparam as i32 == HOTKEY_ALT_Z {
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
            "Zalo Lite (Rust Edition) - Click hoặc Alt + Z",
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

    let mut app_dir = env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir());
    app_dir.push("ZaloLite");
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
        ALLOWED_ZALO_IDB_DOMAINS,
        Some(AUTO_CACHE_CLEAN_THRESHOLD_BYTES),
    );
    ensure_ntfs_compression_async(user_data_dir.clone(), is_restart_clean);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let _ = EVENT_PROXY.set(proxy.clone());

    let window = WindowBuilder::new()
        .with_title("Zalo Lite (Rust)")
        .with_inner_size(LogicalSize::new(1180.0, 780.0))
        .with_min_inner_size(LogicalSize::new(420.0, 520.0))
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
    let browser_args = build_browser_args(BrowserArgsProfile::ZaloLite, &app_config);
    let tracking_level = app_config.tracking_prevention;

    // Build without `.with_url()` or `.with_initialization_script()` so we can apply lean COM
    // settings, strip `wry`'s non-configurable `window.ipc` global, register Zalo AdBlock, and
    // attach network AdBlock BEFORE the initial navigation begins.
    let webview = match WebViewBuilder::with_web_context(&mut web_context)
        .with_additional_browser_args(&browser_args)
        .with_clipboard(true)
        .with_new_window_req_handler(|url: String| {
            if is_zalo_or_internal_url(&url) {
                true
            } else {
                open_in_default_browser(&url);
                false
            }
        })
        .with_document_title_changed_handler(move |title: String| {
            let unread = parse_unread_count(&title);
            let prev = LAST_UNREAD.swap(unread, Ordering::Relaxed);
            let h = MAIN_HWND.load(Ordering::Relaxed) as HWND;
            unsafe {
                if unread > 0 {
                    update_tray_tooltip(
                        h,
                        TRAY_UID,
                        &format!("Zalo Lite (Rust) - {} tin nhắn mới (Click / Alt + Z)", unread),
                    );
                    if unread > prev && !IS_WINDOW_VISIBLE.load(Ordering::Relaxed) {
                        show_tray_balloon(
                            h,
                            TRAY_UID,
                            "Zalo Lite - Tin nhắn mới",
                            &format!("Bạn có {} tin nhắn chưa đọc trên Zalo.", unread),
                        );
                    }
                } else {
                    update_tray_tooltip(
                        h,
                        TRAY_UID,
                        "Zalo Lite (Rust Edition) - Click hoặc Alt + Z",
                    );
                }
            }
        })
        .build(&window)
    {
        Ok(wv) => {
            if let Ok(core) = unsafe { wv.controller().CoreWebView2() } {
                core_webview::apply_lean_settings(&core, tracking_level);
                core_webview::strip_wry_ipc_global(&core);
                core_webview::add_init_script(&core, adblock::ZALO_ADBLOCK_SCRIPT);
                adblock::attach_network_adblock(&core);
                core_webview::navigate(&core, "https://chat.zalo.me/");
            }
            wv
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
    };

    unsafe {
        let prev = SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            subclass_wndproc as *const () as usize as isize,
        );
        ORIG_WNDPROC.store(prev, Ordering::Relaxed);
        let _ = RegisterHotKey(hwnd, HOTKEY_ALT_Z, MOD_ALT, 'Z' as u32);
        setup_tray_icon(
            hwnd,
            TRAY_UID,
            WM_TRAYICON,
            "Zalo Lite (Rust Edition) - Click hoặc Alt + Z",
        );
        if is_restart_clean {
            let freed_mb = (freed_bytes as f64) / (1024.0 * 1024.0);
            let remain_mb = (remaining_bytes as f64) / (1024.0 * 1024.0);
            show_tray_balloon(
                hwnd,
                TRAY_UID,
                "Zalo Lite - Đã dọn dung lượng",
                &format!(
                    "Đã giải phóng {:.1} MB! Dữ liệu còn lại: {:.1} MB (đã bật nén NTFS).",
                    freed_mb, remain_mb
                ),
            );
        } else if restarted_config {
            show_tray_balloon(
                hwnd,
                TRAY_UID,
                "Zalo Lite - Đã áp dụng tối ưu mới",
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
                "Zalo Lite - Cập nhật thành công!",
                &format!("Bạn đang sử dụng phiên bản mới nhất {}.", tag),
            );
        }
    }

    // Background thread for silent GitHub Release update check (12s after startup, then every 6 hours)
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

    // Background thread for periodic RAM trimming (only triggers while hidden so active image viewing never stutters)
    let trim_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        loop {
            std::thread::sleep(Duration::from_secs(25));
            let _ = trim_proxy.send_event(UserEvent::PeriodicTrim);
        }
    });

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) => {
                if start_minimized {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    let _ = webview.set_memory_usage_level(MemoryUsageLevel::Low);
                    if !is_zalo_playing_audio(&webview) {
                        set_all_processes_efficiency_mode(true);
                        trim_all_processes_memory();
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Focused(true),
                ..
            } => {
                // Synchronously exit Efficiency Mode if restored via Taskbar click or Alt+Tab
                set_all_processes_efficiency_mode(false);
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                window.set_visible(false);
                IS_WINDOW_VISIBLE.store(false, Ordering::Relaxed);
                let _ = webview.set_memory_usage_level(MemoryUsageLevel::Low);
                if !is_zalo_playing_audio(&webview) {
                    std::thread::spawn(|| {
                        set_all_processes_efficiency_mode(true);
                        trim_all_processes_memory();
                    });
                } else {
                    set_all_processes_efficiency_mode(false);
                }
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::ToggleWindow => {
                    if IS_WINDOW_VISIBLE.load(Ordering::Relaxed) && !window.is_minimized() {
                        window.set_visible(false);
                        IS_WINDOW_VISIBLE.store(false, Ordering::Relaxed);
                        let _ = webview.set_memory_usage_level(MemoryUsageLevel::Low);
                        if !is_zalo_playing_audio(&webview) {
                            std::thread::spawn(|| {
                                set_all_processes_efficiency_mode(true);
                                trim_all_processes_memory();
                            });
                        } else {
                            set_all_processes_efficiency_mode(false);
                        }
                    } else {
                        // Synchronously restore normal priority BEFORE showing window
                        set_all_processes_efficiency_mode(false);
                        let _ = webview.set_memory_usage_level(MemoryUsageLevel::Normal);
                        window.set_visible(true);
                        window.set_minimized(false);
                        window.set_focus();
                        IS_WINDOW_VISIBLE.store(true, Ordering::Relaxed);
                        unsafe {
                            ShowWindow(hwnd, SW_RESTORE);
                            ShowWindow(hwnd, SW_SHOW);
                            SetForegroundWindow(hwnd);
                        }
                    }
                }
                UserEvent::ShowWindow => {
                    // Synchronously restore normal priority BEFORE showing window
                    set_all_processes_efficiency_mode(false);
                    let _ = webview.set_memory_usage_level(MemoryUsageLevel::Normal);
                    window.set_visible(true);
                    window.set_minimized(false);
                    window.set_focus();
                    IS_WINDOW_VISIBLE.store(true, Ordering::Relaxed);
                    unsafe {
                        ShowWindow(hwnd, SW_RESTORE);
                        ShowWindow(hwnd, SW_SHOW);
                        SetForegroundWindow(hwnd);
                    }
                }
                UserEvent::ReloadPage => {
                    let _ = webview.evaluate_script("window.location.reload();");
                }
                UserEvent::ToggleAdBlock => {
                    let enabled = adblock::toggle_adblock();
                    let _ = webview.evaluate_script(&format!(
                        "window.__slSetAdBlock && window.__slSetAdBlock({});",
                        enabled
                    ));
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Zalo Lite - Chặn quảng cáo",
                            if enabled {
                                "Đã BẬT chặn quảng cáo & tracker."
                            } else {
                                "Đã TẮT tạm thời chặn quảng cáo."
                            },
                        );
                    }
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
                UserEvent::TrimRamNow => {
                    trim_all_processes_memory();
                    let (self_mb, total_mb) = get_total_ram_mb();
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            TRAY_UID,
                            "Zalo Lite (Rust) - Đã dọn RAM",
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
                    let title = to_wide("Zalo Lite - Tối ưu dung lượng ổ đĩa");
                    let body = to_wide(&format!(
                        "Thư mục dữ liệu hiện đang chiếm {:.1} MB.\n\n• Chọn YES (Dọn tối đa): Xóa toàn bộ cache tạm + cache tin nhắn/ảnh cục bộ (IndexedDB) → giảm xuống ~5–15 MB (vẫn giữ đăng nhập, Zalo tự tải lại tin gần đây).\n• Chọn NO (Dọn an toàn): Xóa cache tạm & rác trình duyệt, giữ nguyên lịch sử cục bộ.\n• Chọn CANCEL: Hủy.\n\nZalo Lite sẽ khởi động lại nhanh trong 1 giây để giải phóng triệt để.",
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
                        restart_self_with_arg(hwnd, instance_mutex, arg, control_flow);
                    }
                }
                UserEvent::CheckForUpdates => {
                    if IS_UPDATING.load(Ordering::Relaxed) {
                        unsafe {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Zalo Lite - Đang cập nhật",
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
                                "Zalo Lite - Kiểm tra cập nhật",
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
                                &format!("Zalo Lite có bản mới {}!", info.tag),
                                "Chuột phải vào icon Zalo dưới khay hệ thống -> Cập nhật bản mới để tự nâng cấp.",
                            );
                        }
                    }
                }
                UserEvent::PromptInstallUpdate => {
                    if let Some(info) = LATEST_UPDATE.lock().ok().and_then(|g| g.clone()) {
                        let title = to_wide("Zalo Lite - Có phiên bản mới trên GitHub");
                        let body = to_wide(&format!(
                            "Đã có phiên bản mới: Zalo Lite {} (bạn đang dùng v{}).\n\nBạn có muốn tự động tải về từ GitHub và cập nhật ngay bây giờ không?\n(Ứng dụng sẽ tự khởi động lại trong vài giây và giữ nguyên đăng nhập)",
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
                                    "Zalo Lite - Đang tải cập nhật",
                                    &format!("Đang tải Zalo Lite {} từ GitHub Releases...", info.tag),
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
                        "Zalo Lite - Đã mới nhất",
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
                    let title = to_wide("Zalo Lite - Lỗi cập nhật");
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
                    let enabled = toggle_startup(STARTUP_REG_NAME, Some(LEGACY_STARTUP_REG_NAME));
                    unsafe {
                        if enabled {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Zalo Lite (Rust)",
                                "Đã bật tự khởi động cùng Windows (và tắt Zalo Electron cũ).",
                            );
                        } else {
                            show_tray_balloon(
                                hwnd,
                                TRAY_UID,
                                "Zalo Lite (Rust)",
                                "Đã tắt tự khởi động cùng Windows.",
                            );
                        }
                    }
                }
                UserEvent::PeriodicTrim => {
                    // Only apply EcoQoS & trim working set while hidden/minimized AND no Zalo call/audio is playing
                    if !IS_WINDOW_VISIBLE.load(Ordering::Relaxed) || window.is_minimized() {
                        if !is_zalo_playing_audio(&webview) {
                            std::thread::spawn(|| {
                                set_all_processes_efficiency_mode(true);
                                trim_all_processes_memory();
                            });
                        } else {
                            set_all_processes_efficiency_mode(false);
                        }
                    }
                }
                UserEvent::ExitApp => {
                    unsafe {
                        let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_Z);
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
