#![windows_subsystem = "windows"]

mod updater;

use std::collections::HashSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowExtWindows;
use tao::window::WindowBuilder;
use wry::WebViewBuilderExtWindows;
use wry::{WebContext, WebViewBuilder};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, FALSE, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_SZ,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetCurrentProcessId, OpenProcess, SetProcessWorkingSetSize,
    PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA, PROCESS_VM_READ,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, MessageBoxW, PostMessageW,
    RegisterWindowMessageW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TrackPopupMenu,
    GWLP_WNDPROC, HICON, HWND_BROADCAST, ICON_BIG, ICON_SMALL, IDI_APPLICATION, IDNO, IDYES, MB_ICONERROR,
    MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, MB_YESNOCANCEL, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_HOTKEY,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETICON, WM_USER, WNDPROC,
};

#[derive(Debug, Clone, Copy)]
enum UserEvent {
    ToggleWindow,
    ShowWindow,
    ReloadPage,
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

const WM_TRAYICON: u32 = WM_USER + 101;
const HOTKEY_ALT_Z: i32 = 9001;
const TRAY_UID: u32 = 1001;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const IDM_TOGGLE: usize = 2001;
const IDM_RAM_CLEAN: usize = 2002;
const IDM_DISK_CLEAN: usize = 2003;
const IDM_RELOAD: usize = 2004;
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
static LATEST_UPDATE: Mutex<Option<updater::ReleaseInfo>> = Mutex::new(None);
static LAST_UPDATE_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn copy_wide_fixed(dst: &mut [u16], s: &str) {
    let wide = to_wide(s);
    let len = wide.len().min(dst.len());
    dst[..len].copy_from_slice(&wide[..len]);
    if len == dst.len() && len > 0 {
        dst[len - 1] = 0;
    }
}

unsafe fn load_app_icon() -> HICON {
    let hinstance = GetModuleHandleW(null());
    // MAKEINTRESOURCEW(1) - icon embedded with resource ID 1 by build.rs
    let icon = LoadIconW(hinstance, std::ptr::without_provenance::<u16>(1));
    if !icon.is_null() {
        icon
    } else {
        LoadIconW(null_mut(), IDI_APPLICATION)
    }
}

fn open_in_default_browser(url: &str) {
    let verb = to_wide("open");
    let target = to_wide(url);
    unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOW);
    }
}

fn is_zalo_or_internal_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("about:") || lower.starts_with("blob:") || lower.starts_with("data:") {
        return true;
    }
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    let Some(after_scheme) = rest else {
        return true;
    };
    let host_port = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    matches!(host, "zalo.me" | "zaloapp.com" | "zadn.vn" | "zdn.vn")
        || host.ends_with(".zalo.me")
        || host.ends_with(".zaloapp.com")
        || host.ends_with(".zadn.vn")
        || host.ends_with(".zdn.vn")
}

fn get_dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            total = total.saturating_add(get_dir_size_bytes(&entry.path()));
        }
    }
    total
}

fn remove_path_best_effort(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        if fs::remove_dir_all(path).is_err() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    remove_path_best_effort(&entry.path());
                }
            }
            let _ = fs::remove_dir(path);
        }
    } else {
        let _ = fs::remove_file(path);
    }
}

/// Cleans WebView2 temporary caches & junk while preserving login session (`Network/Cookies`, `Local Storage`).
/// When `deep_clean` is true, also clears `EBWebView/Default/IndexedDB` (Zalo Web re-syncs recent chats from server).
fn cleanup_user_data(user_data_dir: &Path, deep_clean: bool) -> (u64, u64) {
    let before = get_dir_size_bytes(user_data_dir);
    let eb = user_data_dir.join("EBWebView");
    let default_profile = eb.join("Default");

    let safe_eb_targets = [
        "BrowserMetrics",
        "BrowserMetrics-spare.pma",
        "Crashpad",
        "CrashpadMetrics-active.pma",
        "Snapshots",
        "GrShaderCache",
        "GraphiteDawnCache",
        "ShaderCache",
        "SmartScreen",
    ];
    for rel in safe_eb_targets {
        remove_path_best_effort(&eb.join(rel));
    }

    let safe_default_targets = [
        "Cache",
        "Code Cache",
        "GPUCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "GrShaderCache",
        "blob_storage",
        "File System",
        "Service Worker\\CacheStorage",
        "Service Worker\\ScriptCache",
        "VideoDecodeStats",
        "BudgetDatabase",
        "DIPS-wal",
        "settings_diagnostic.log.old",
    ];
    for rel in safe_default_targets {
        remove_path_best_effort(&default_profile.join(rel));
    }

    // Remove IndexedDB entries for non-Zalo domains (or all IndexedDB when deep_clean is requested)
    let idb_dir = default_profile.join("IndexedDB");
    if deep_clean {
        remove_path_best_effort(&idb_dir);
    } else if let Ok(entries) = fs::read_dir(&idb_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let is_zalo_idb = name.contains("zalo.me") || name.contains("zaloapp.com");
            if !is_zalo_idb {
                remove_path_best_effort(&entry.path());
            }
        }
    }

    let after = get_dir_size_bytes(user_data_dir);
    (before.saturating_sub(after), after)
}

/// Enables transparent NTFS compression on UserData so IndexedDB/LevelDB & caches occupy ~40-60% less disk space.
fn enable_ntfs_compression_async(user_data_dir: PathBuf) {
    std::thread::spawn(move || {
        let dir_arg = format!("/s:{}", user_data_dir.display());
        let _ = Command::new("compact.exe")
            .args(["/c", &dir_arg, "/i", "/q"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    });
}

fn get_child_pids(root_pid: u32) -> Vec<u32> {
    let mut all_procs: Vec<(u32, u32)> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap != -1isize as HANDLE && !snap.is_null() {
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) != FALSE {
                loop {
                    all_procs.push((entry.th32ProcessID, entry.th32ParentProcessID));
                    if Process32NextW(snap, &mut entry) == FALSE {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
    }

    let mut visited = HashSet::new();
    let mut stack = vec![root_pid];
    while let Some(pid) = stack.pop() {
        for &(child, parent) in &all_procs {
            if parent == pid && visited.insert(child) {
                stack.push(child);
            }
        }
    }
    visited.into_iter().collect()
}

fn trim_all_processes_memory() {
    unsafe {
        let self_handle = GetCurrentProcess();
        K32EmptyWorkingSet(self_handle);
        SetProcessWorkingSetSize(self_handle, usize::MAX, usize::MAX);

        let root_pid = GetCurrentProcessId();
        for pid in get_child_pids(root_pid) {
            let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION, FALSE, pid);
            if !h.is_null() {
                K32EmptyWorkingSet(h);
                SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
                CloseHandle(h);
            }
        }
    }
}

fn get_total_ram_mb() -> (f64, f64) {
    unsafe {
        let mut self_bytes: usize = 0;
        let mut total_bytes: usize = 0;
        let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;

        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != FALSE {
            self_bytes = pmc.WorkingSetSize;
            total_bytes += pmc.WorkingSetSize;
        }

        let root_pid = GetCurrentProcessId();
        for pid in get_child_pids(root_pid) {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pid);
            if !h.is_null() {
                let mut child_pmc: PROCESS_MEMORY_COUNTERS = zeroed();
                child_pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                if K32GetProcessMemoryInfo(h, &mut child_pmc, child_pmc.cb) != FALSE {
                    total_bytes += child_pmc.WorkingSetSize;
                }
                CloseHandle(h);
            }
        }

        let self_mb = (self_bytes as f64) / (1024.0 * 1024.0);
        let total_mb = (total_bytes as f64) / (1024.0 * 1024.0);
        (self_mb, total_mb)
    }
}

fn is_startup_enabled() -> bool {
    unsafe {
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = to_wide("ZaloLite");
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
            let res = RegQueryValueExW(hkey, val_name.as_ptr(), null(), null_mut(), null_mut(), null_mut());
            RegCloseKey(hkey);
            return res == 0;
        }
        false
    }
}

fn toggle_startup() -> bool {
    unsafe {
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = to_wide("ZaloLite");
        let old_zalo = to_wide("Zalo");
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ | KEY_WRITE, &mut hkey) == 0 {
            let enabled = is_startup_enabled();
            if enabled {
                RegDeleteValueW(hkey, val_name.as_ptr());
                RegCloseKey(hkey);
                return false;
            } else {
                if let Ok(exe) = env::current_exe() {
                    let cmd = format!("\"{}\" --minimized", exe.display());
                    let wide_cmd = to_wide(&cmd);
                    RegSetValueExW(
                        hkey,
                        val_name.as_ptr(),
                        0,
                        REG_SZ,
                        wide_cmd.as_ptr() as *const u8,
                        (wide_cmd.len() * 2) as u32,
                    );
                    // Also remove heavy Electron Zalo auto-start if present
                    RegDeleteValueW(hkey, old_zalo.as_ptr());
                }
                RegCloseKey(hkey);
                return true;
            }
        }
        false
    }
}

unsafe fn setup_tray_icon(hwnd: HWND) {
    let hicon = load_app_icon();

    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = hicon;
    copy_wide_fixed(&mut nid.szTip, "Zalo Lite (Rust Edition) - Click hoặc Alt + Z");

    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn show_tray_balloon(hwnd: HWND, title: &str, msg: &str) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    copy_wide_fixed(&mut nid.szInfoTitle, title);
    copy_wide_fixed(&mut nid.szInfo, msg);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn update_tray_tooltip(hwnd: HWND, tip: &str) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_TIP;
    copy_wide_fixed(&mut nid.szTip, tip);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    Shell_NotifyIconW(NIM_DELETE, &nid);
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
    AppendMenuW(hmenu, MF_STRING, IDM_RAM_CLEAN, ram_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_DISK_CLEAN, disk_info_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_RELOAD, reload_str.as_ptr());
    AppendMenuW(hmenu, MF_STRING, IDM_UPDATE, update_str.as_ptr());

    let startup_flags = if is_startup_enabled() {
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
            IDM_RAM_CLEAN => {
                let _ = proxy.send_event(UserEvent::TrimRamNow);
            }
            IDM_DISK_CLEAN => {
                let _ = proxy.send_event(UserEvent::CleanDiskStorage);
            }
            IDM_RELOAD => {
                let _ = proxy.send_event(UserEvent::ReloadPage);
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

unsafe extern "system" fn subclass_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
        setup_tray_icon(hwnd);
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

fn parse_unread_count(title: &str) -> u32 {
    let trimmed = title.trim();
    if let Some(rest) = trimmed.strip_prefix('(') {
        if let Some(end_idx) = rest.find(')') {
            let num_str = rest[..end_idx].trim_end_matches('+');
            if let Ok(n) = num_str.parse::<u32>() {
                return n;
            }
        }
    }
    0
}

fn show_webview2_missing_dialog(err: &dyn std::fmt::Display) {
    let title = to_wide("Zalo Lite - Thiếu Microsoft Edge WebView2 Runtime");
    let body = to_wide(&format!(
        "Không thể khởi tạo WebView2 ({}).\n\nZalo Lite cần Microsoft Edge WebView2 Runtime (có sẵn trên Windows 11 và Windows 10 mới).\n\nBạn có muốn mở trang tải WebView2 Runtime chính thức từ Microsoft không?",
        err
    ));
    unsafe {
        let choice = MessageBoxW(null_mut(), body.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONERROR);
        if choice == IDYES {
            open_in_default_browser("https://go.microsoft.com/fwlink/p/?LinkId=2124703");
        }
    }
}

fn acquire_single_instance_mutex(wake_msg: u32, wait_for_previous: bool) -> Option<HANDLE> {
    let mutex_name = to_wide("Local\\ZaloLiteRustSingleInstanceMutex");
    let max_attempts = if wait_for_previous { 30 } else { 1 };

    for _ in 0..max_attempts {
        unsafe {
            let h = CreateMutexW(null(), FALSE, mutex_name.as_ptr());
            if !h.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                if wait_for_previous {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                } else {
                    PostMessageW(HWND_BROADCAST, wake_msg, 0, 0);
                    return None;
                }
            }
            return Some(h);
        }
    }
    None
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

    let wake_msg = unsafe { RegisterWindowMessageW(to_wide("WM_SHOW_ZALOLITE_INSTANCE").as_ptr()) };
    WM_WAKE_INSTANCE.store(wake_msg, Ordering::Relaxed);

    let taskbar_msg = unsafe { RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr()) };
    WM_TASKBAR_CREATED.store(taskbar_msg, Ordering::Relaxed);

    // Ensure only a single instance runs per user session; wake existing window if already running
    let Some(instance_mutex) = acquire_single_instance_mutex(wake_msg, wait_for_previous) else {
        return;
    };

    if wait_for_previous {
        // Give exiting instance & WebView2 subprocesses a brief moment to release all file locks
        std::thread::sleep(Duration::from_millis(500));
    }

    // Remove leftover `.exe.old` / `.exe.new` from any previous self-update
    updater::cleanup_old_update_files();

    let mut user_data_dir = env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir());
    user_data_dir.push("ZaloLite");
    user_data_dir.push("UserData");
    let _ = fs::create_dir_all(&user_data_dir);
    let _ = USER_DATA_DIR.set(user_data_dir.clone());

    // Automatically clean safe temp/cache junk on every startup (or deep clean IndexedDB if requested)
    let (freed_bytes, remaining_bytes) = cleanup_user_data(&user_data_dir, clean_deep_mode);
    enable_ntfs_compression_async(user_data_dir.clone());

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

    let browser_args = [
        "--renderer-process-limit=2",
        "--disk-cache-size=5242880",
        "--media-cache-size=5242880",
        "--aggressive-cache-discard",
        "--disable-gpu-shader-disk-cache",
        "--disable-gpu-program-cache",
        "--disable-crash-reporter",
        "--disable-background-networking",
        "--disable-component-update",
        "--disable-domain-reliability",
        "--disable-sync",
        "--no-pings",
        "--disable-features=Translate,OptimizationHints,MediaRouter,CalculateNativeWinOcclusion",
        "--enable-features=msWebView2BrowserHitTransparent",
    ]
    .join(" ");

    let init_script = r#"
        (function() {
            const style = document.createElement('style');
            style.textContent = `
                .banner-download-pc, .za-banner-download, [class*='download-pc'], [class*='BannerDownload'] {
                    display: none !important;
                }
            `;
            if (document.head) document.head.appendChild(style);
            else document.addEventListener('DOMContentLoaded', () => document.head.appendChild(style));
        })();
    "#;

    let webview = match WebViewBuilder::with_web_context(&mut web_context)
        .with_url("https://chat.zalo.me/")
        .with_user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .with_additional_browser_args(&browser_args)
        .with_initialization_script(init_script)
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
                        &format!("Zalo Lite (Rust) - {} tin nhắn mới (Click / Alt + Z)", unread),
                    );
                    if unread > prev && !IS_WINDOW_VISIBLE.load(Ordering::Relaxed) {
                        show_tray_balloon(
                            h,
                            "Zalo Lite - Tin nhắn mới",
                            &format!("Bạn có {} tin nhắn chưa đọc trên Zalo.", unread),
                        );
                    }
                } else {
                    update_tray_tooltip(h, "Zalo Lite (Rust Edition) - Click hoặc Alt + Z");
                }
            }
        })
        .build(&window)
    {
        Ok(wv) => wv,
        Err(err) => {
            show_webview2_missing_dialog(&err);
            unsafe {
                if !instance_mutex.is_null() {
                    CloseHandle(instance_mutex);
                }
            }
            return;
        }
    };

    unsafe {
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass_wndproc as *const () as usize as isize);
        ORIG_WNDPROC.store(prev, Ordering::Relaxed);
        let _ = RegisterHotKey(hwnd, HOTKEY_ALT_Z, MOD_ALT, 'Z' as u32);
        setup_tray_icon(hwnd);
        if is_restart_clean {
            let freed_mb = (freed_bytes as f64) / (1024.0 * 1024.0);
            let remain_mb = (remaining_bytes as f64) / (1024.0 * 1024.0);
            show_tray_balloon(
                hwnd,
                "Zalo Lite - Đã dọn dung lượng",
                &format!(
                    "Đã giải phóng {:.1} MB! Dữ liệu còn lại: {:.1} MB (đã bật nén NTFS).",
                    freed_mb, remain_mb
                ),
            );
        } else if let Some(ref tag) = updated_to_tag {
            show_tray_balloon(
                hwnd,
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
            if let Ok(Some(info)) = updater::check_latest_release() {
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

    // Background thread for automatic initial & periodic RAM trimming
    let trim_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(6));
        trim_all_processes_memory();
        std::thread::sleep(Duration::from_secs(8));
        trim_all_processes_memory();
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
                    trim_all_processes_memory();
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Hide to System Tray and aggressively free RAM instead of closing
                window.set_visible(false);
                IS_WINDOW_VISIBLE.store(false, Ordering::Relaxed);
                std::thread::spawn(|| {
                    trim_all_processes_memory();
                });
            }
            Event::UserEvent(user_event) => match user_event {
                UserEvent::ToggleWindow => {
                    if IS_WINDOW_VISIBLE.load(Ordering::Relaxed) && !window.is_minimized() {
                        window.set_visible(false);
                        IS_WINDOW_VISIBLE.store(false, Ordering::Relaxed);
                        std::thread::spawn(|| {
                            trim_all_processes_memory();
                        });
                    } else {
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
                UserEvent::TrimRamNow => {
                    trim_all_processes_memory();
                    let (self_mb, total_mb) = get_total_ram_mb();
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            "Zalo Lite (Rust) - Đã dọn RAM",
                            &format!("RAM tiến trình Rust: {:.1} MB | Tổng cộng: {:.1} MB", self_mb, total_mb),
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
                        "Thư mục dữ liệu hiện đang chiếm {:.1} MB.\n\n• Chọn YES (Dọn tối đa): Xóa toàn bộ cache tạm + cache tin nhắn/ảnh cục bộ (IndexedDB) → giảm xuống ~5–15 MB (vẫn giữ đăng nhập, Zalo tự tải lại tin gần đây).\n• Chọn NO (Dọn an toàn): Chỉ xóa cache tạm & rác trình duyệt, giữ nguyên lịch sử cục bộ.\n• Chọn CANCEL: Hủy.\n\nZalo Lite sẽ khởi động lại nhanh trong 1 giây để giải phóng triệt để.",
                        disk_mb
                    ));
                    let choice = unsafe {
                        MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION)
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
                                let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_Z);
                                remove_tray_icon(hwnd);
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
                                "Zalo Lite - Kiểm tra cập nhật",
                                "Đang kiểm tra phiên bản mới nhất trên GitHub...",
                            );
                        }
                        let check_proxy = proxy.clone();
                        std::thread::spawn(move || match updater::check_latest_release() {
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
                        });
                    }
                }
                UserEvent::NotifyUpdateAvailable => {
                    if let Some(info) = LATEST_UPDATE.lock().ok().and_then(|g| g.clone()) {
                        unsafe {
                            show_tray_balloon(
                                hwnd,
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
                            MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONINFORMATION)
                        };
                        if choice == IDYES {
                            IS_UPDATING.store(true, Ordering::Relaxed);
                            unsafe {
                                show_tray_balloon(
                                    hwnd,
                                    "Zalo Lite - Đang tải cập nhật",
                                    &format!("Đang tải Zalo Lite {} từ GitHub Releases...", info.tag),
                                );
                            }
                            let dl_proxy = proxy.clone();
                            std::thread::spawn(move || match updater::download_and_apply_update(&info) {
                                Ok(exe_path) => {
                                    let _ = Command::new(exe_path).args(["--updated-to", &info.tag]).spawn();
                                    let _ = dl_proxy.send_event(UserEvent::ExitApp);
                                }
                                Err(err) => {
                                    IS_UPDATING.store(false, Ordering::Relaxed);
                                    if let Ok(mut guard) = LAST_UPDATE_ERROR.lock() {
                                        *guard = Some(err);
                                    }
                                    let _ = dl_proxy.send_event(UserEvent::NotifyUpdateError);
                                }
                            });
                        }
                    }
                }
                UserEvent::NotifyUpToDate => {
                    unsafe {
                        show_tray_balloon(
                            hwnd,
                            "Zalo Lite - Đã mới nhất",
                            &format!(
                                "Bạn đang sử dụng phiên bản mới nhất (v{}).",
                                updater::CURRENT_VERSION
                            ),
                        );
                    }
                }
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
                    let enabled = toggle_startup();
                    unsafe {
                        if enabled {
                            show_tray_balloon(
                                hwnd,
                                "Zalo Lite (Rust)",
                                "Đã bật tự khởi động cùng Windows (và tắt Zalo Electron cũ).",
                            );
                        } else {
                            show_tray_balloon(
                                hwnd,
                                "Zalo Lite (Rust)",
                                "Đã tắt tự khởi động cùng Windows.",
                            );
                        }
                    }
                }
                UserEvent::PeriodicTrim => {
                    std::thread::spawn(|| {
                        trim_all_processes_memory();
                    });
                }
                UserEvent::ExitApp => {
                    unsafe {
                        let _ = UnregisterHotKey(hwnd, HOTKEY_ALT_Z);
                        remove_tray_icon(hwnd);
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
