pub mod adblock;
pub mod config;
pub mod updater;
pub mod webview;

use std::collections::HashSet;
use std::env;
use std::ffi::{c_void, OsStr};
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, FALSE, HANDLE, HWND,
};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileAttributesW, FILE_ATTRIBUTE_COMPRESSED, INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetPerformanceInfo, K32GetProcessMemoryInfo, K32QueryWorkingSet,
    PERFORMANCE_INFORMATION, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetCurrentProcessId, OpenProcess, SetPriorityClass,
    SetProcessInformation, SetProcessWorkingSetSize, ProcessPowerThrottling, IDLE_PRIORITY_CLASS,
    NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_INFORMATION, PROCESS_SET_INFORMATION,
    PROCESS_SET_QUOTA, PROCESS_VM_READ,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    LoadIconW, MessageBoxW, PostMessageW, HICON, HWND_BROADCAST, IDI_APPLICATION, IDYES,
    MB_ICONERROR, MB_YESNO, SW_SHOW,
};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupMode {
    /// Runs automatically on every startup: removes telemetry/crash junk and unknown-domain
    /// IndexedDB while preserving HTTP/image caches so avatars, stickers, and photos load fast.
    /// Automatically purges caches only if `UserData` exceeds `auto_cache_threshold_bytes`.
    StartupJunkOnly,
    /// User-triggered safe cleanup: removes caches & temporary browser files while keeping
    /// login cookies, Local Storage, and allowed IndexedDB domains (Zalo chats, Messenger E2EE).
    SafeClean,
    /// User-triggered maximum cleanup: removes caches and all IndexedDB data while preserving
    /// login cookies & Local Storage.
    DeepClean,
}

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn copy_wide_fixed(dst: &mut [u16], s: &str) {
    let wide = to_wide(s);
    let len = wide.len().min(dst.len());
    dst[..len].copy_from_slice(&wide[..len]);
    if len == dst.len() && len > 0 {
        dst[len - 1] = 0;
    }
}

/// Loads the primary icon embedded by `build.rs` (resource ID 1), falling back to default app icon.
///
/// # Safety
/// Calls Win32 `GetModuleHandleW` and `LoadIconW`.
pub unsafe fn load_app_icon() -> HICON {
    let hinstance = GetModuleHandleW(null());
    let icon = LoadIconW(hinstance, std::ptr::without_provenance::<u16>(1));
    if !icon.is_null() {
        icon
    } else {
        LoadIconW(null_mut(), IDI_APPLICATION)
    }
}

pub fn open_in_default_browser(url: &str) {
    let verb = to_wide("open");
    let target = to_wide(url);
    unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOW,
        );
    }
}

pub fn open_folder_in_explorer(dir: &Path) {
    let verb = to_wide("open");
    let target = to_wide(&dir.to_string_lossy());
    unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOW,
        );
    }
}

/// Synchronizes the native Windows 10/11 window title bar frame with Dark or Light mode via DWM.
/// Uses `DWMWA_USE_IMMERSIVE_DARK_MODE` (20) with automatic fallback to pre-20H1 attribute (19).
///
/// # Safety
/// `hwnd` must be a valid top-level window handle (or null, in which case this is a no-op).
pub unsafe fn apply_window_titlebar_theme(hwnd: HWND, dark_mode: bool) {
    if hwnd.is_null() {
        return;
    }
    let val: i32 = if dark_mode { 1 } else { 0 };
    let hr = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        (&val as *const i32).cast::<c_void>(),
        size_of::<i32>() as u32,
    );
    if hr < 0 {
        // Windows 10 1903/1909 fallback attribute ID = 19
        let _ = DwmSetWindowAttribute(
            hwnd,
            19,
            (&val as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
    }
}

/// Extracts the lowercased hostname (without port) from an HTTP(S) URL.
pub fn extract_url_host(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let after_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let host_port = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// Returns `true` if `host` equals any domain in `domains` or is a subdomain of one.
pub fn host_matches_any(host: &str, domains: &[&str]) -> bool {
    domains.iter().any(|&d| {
        host == d
            || host
                .strip_suffix(d)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

pub fn parse_unread_count(title: &str) -> u32 {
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

pub fn get_dir_size_bytes(path: &Path) -> u64 {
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

pub fn remove_path_best_effort(path: &Path) {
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

const CACHE_EB_TARGETS: &[&str] = &["GrShaderCache", "GraphiteDawnCache", "ShaderCache"];
const CACHE_DEFAULT_TARGETS: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GrShaderCache",
    "blob_storage",
    "File System",
    // Always remove the ENTIRE Service Worker directory atomically (Database + CacheStorage +
    // ScriptCache) so Chromium never reads a stale Service Worker Database pointing to wiped
    // cache files (which causes Google Sheets' "Trouble loading / clear app resources" error).
    "Service Worker",
];

/// Measures only purgeable browser cache directories (excluding `IndexedDB`, cookies, and
/// Local Storage) so large chat databases (e.g. Zalo 900+ MB IndexedDB) never falsely trigger
/// cache wipes on every startup.
pub fn get_cache_size_bytes(user_data_dir: &Path) -> u64 {
    let eb = user_data_dir.join("EBWebView");
    let default_profile = eb.join("Default");
    let mut total = 0u64;
    for rel in CACHE_EB_TARGETS {
        total = total.saturating_add(get_dir_size_bytes(&eb.join(rel)));
    }
    for rel in CACHE_DEFAULT_TARGETS {
        total = total.saturating_add(get_dir_size_bytes(&default_profile.join(rel)));
    }
    total
}

/// Cleans WebView2 junk/caches according to `mode` while preserving login cookies & Local Storage.
pub fn cleanup_user_data(
    user_data_dir: &Path,
    mode: CleanupMode,
    allowed_idb_domains: &[&str],
    auto_cache_threshold_bytes: Option<u64>,
) -> (u64, u64) {
    let before = get_dir_size_bytes(user_data_dir);
    let cache_before = get_cache_size_bytes(user_data_dir);
    let eb = user_data_dir.join("EBWebView");
    let default_profile = eb.join("Default");

    // True telemetry/crash junk that can always be removed safely without slowing down image loading.
    let junk_eb_targets = [
        "BrowserMetrics",
        "BrowserMetrics-spare.pma",
        "Crashpad",
        "CrashpadMetrics-active.pma",
        "Snapshots",
        "SmartScreen",
    ];
    for rel in junk_eb_targets {
        remove_path_best_effort(&eb.join(rel));
    }

    let junk_default_targets = [
        "VideoDecodeStats",
        "BudgetDatabase",
        "DIPS-wal",
        "settings_diagnostic.log.old",
    ];
    for rel in junk_default_targets {
        remove_path_best_effort(&default_profile.join(rel));
    }

    let purge_caches = match mode {
        CleanupMode::SafeClean | CleanupMode::DeepClean => true,
        CleanupMode::StartupJunkOnly => {
            auto_cache_threshold_bytes.is_some_and(|threshold| cache_before > threshold)
        }
    };

    if purge_caches {
        for rel in CACHE_EB_TARGETS {
            remove_path_best_effort(&eb.join(rel));
        }

        for rel in CACHE_DEFAULT_TARGETS {
            remove_path_best_effort(&default_profile.join(rel));
        }
    }

    // Remove IndexedDB entries for non-whitelisted domains (or all IndexedDB on DeepClean)
    let idb_dir = default_profile.join("IndexedDB");
    if mode == CleanupMode::DeepClean {
        remove_path_best_effort(&idb_dir);
    } else if let Ok(entries) = fs::read_dir(&idb_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let is_allowed = allowed_idb_domains.iter().any(|d| name.contains(d));
            if !is_allowed {
                remove_path_best_effort(&entry.path());
            }
        }
    }

    let after = get_dir_size_bytes(user_data_dir);
    (before.saturating_sub(after), after)
}

fn is_ntfs_compressed(path: &Path) -> bool {
    let wide = to_wide(&path.to_string_lossy());
    let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_COMPRESSED) != 0
}

/// Enables transparent NTFS compression on `user_data_dir` without causing startup I/O contention
/// on every launch. Once the directory carries `FILE_ATTRIBUTE_COMPRESSED`, Windows automatically
/// compresses new files created inside it. Pass `force = true` after manual disk cleanup.
pub fn ensure_ntfs_compression_async(user_data_dir: PathBuf, force: bool) {
    if !force && is_ntfs_compressed(&user_data_dir) {
        return;
    }
    std::thread::spawn(move || {
        let dir_arg = format!("/s:{}", user_data_dir.display());
        let _ = Command::new("compact.exe")
            .args(["/c", &dir_arg, "/i", "/q"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    });
}

pub fn get_child_pids(root_pid: u32) -> Vec<u32> {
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

pub fn trim_all_processes_memory() {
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

/// Applies or clears Windows Efficiency Mode (EcoQoS) on a single process handle.
///
/// - On Windows 11: enables `PROCESS_POWER_THROTTLING_EXECUTION_SPEED | IGNORE_TIMER_RESOLUTION`
///   together with `IDLE_PRIORITY_CLASS` (triggers the green leaf Efficiency Mode in Task Manager
///   and stops background Chromium from holding the 1 ms system timer resolution).
/// - On Windows 10: gracefully falls back to `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` when
///   `IGNORE_TIMER_RESOLUTION` returns `ERROR_INVALID_PARAMETER`.
unsafe fn apply_efficiency_mode_to_handle(handle: HANDLE, enabled: bool) {
    let full_mask =
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
    let fallback_mask = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;

    if enabled {
        let win11_state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: full_mask,
            StateMask: full_mask,
        };
        let ok = SetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&win11_state as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        if ok == FALSE {
            // Windows 10 fallback: IGNORE_TIMER_RESOLUTION is Windows 11+ only
            let win10_state = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: fallback_mask,
                StateMask: fallback_mask,
            };
            let _ = SetProcessInformation(
                handle,
                ProcessPowerThrottling,
                (&win10_state as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
        }
        let _ = SetPriorityClass(handle, IDLE_PRIORITY_CLASS);
    } else {
        // Restore NORMAL priority first so the UI thread wakes up immediately on show
        let _ = SetPriorityClass(handle, NORMAL_PRIORITY_CLASS);
        let win11_clear = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: full_mask,
            StateMask: 0,
        };
        let ok = SetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&win11_clear as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        if ok == FALSE {
            let win10_clear = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: fallback_mask,
                StateMask: 0,
            };
            let _ = SetProcessInformation(
                handle,
                ProcessPowerThrottling,
                (&win10_clear as *const PROCESS_POWER_THROTTLING_STATE).cast::<c_void>(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
        }
    }
}

/// Enables or disables Windows Efficiency Mode (EcoQoS) across the current Rust process and all
/// child `msedgewebview2.exe` processes.
///
/// **Callers must ensure:**
/// - Only pass `enabled = true` when the window is hidden/minimized AND no audio is playing.
/// - Call `set_all_processes_efficiency_mode(false)` synchronously BEFORE showing the window again.
/// - Re-apply periodically while hidden so late-spawned WebView2 child processes also enter EcoQoS.
pub fn set_all_processes_efficiency_mode(enabled: bool) {
    unsafe {
        apply_efficiency_mode_to_handle(GetCurrentProcess(), enabled);

        let root_pid = GetCurrentProcessId();
        for pid in get_child_pids(root_pid) {
            let h = OpenProcess(
                PROCESS_SET_INFORMATION | PROCESS_QUERY_INFORMATION,
                FALSE,
                pid,
            );
            if !h.is_null() {
                apply_efficiency_mode_to_handle(h, enabled);
                CloseHandle(h);
            }
        }
    }
}

const PSAPI_WS_SHARED_BIT: usize = 1usize << 8;
const MAX_WS_QUERY_ENTRIES: usize = 4 * 1024 * 1024; // 16 GB working-set safety cap

fn system_page_size_bytes() -> u64 {
    static PAGE_SIZE: OnceLock<u64> = OnceLock::new();
    *PAGE_SIZE.get_or_init(|| unsafe {
        let mut info: PERFORMANCE_INFORMATION = zeroed();
        info.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
        if K32GetPerformanceInfo(&mut info, info.cb) != FALSE && info.PageSize > 0 {
            info.PageSize as u64
        } else {
            4096
        }
    })
}

/// Fallback for older Windows 10 (<2004) builds that do not support `PROCESS_MEMORY_COUNTERS_EX2`:
/// walks the process working set via `K32QueryWorkingSet` and counts only non-shared (private)
/// pages so shared DLLs (`msedge.dll`, system DLLs) are never double-counted.
unsafe fn query_private_ws_via_working_set_blocks(handle: HANDLE) -> Option<u64> {
    let mut cap: usize = 4096;
    for _ in 0..3 {
        let mut buf: Vec<usize> = vec![0; cap + 1];
        let cb = (buf.len() * size_of::<usize>()) as u32;
        if K32QueryWorkingSet(handle, buf.as_mut_ptr().cast::<c_void>(), cb) != FALSE {
            let count = buf[0].min(cap);
            let private_pages = buf[1..=count]
                .iter()
                .filter(|&&block| (block & PSAPI_WS_SHARED_BIT) == 0)
                .count() as u64;
            return Some(private_pages.saturating_mul(system_page_size_bytes()));
        }
        let needed = buf[0];
        if needed == 0 || needed > MAX_WS_QUERY_ENTRIES {
            return None;
        }
        // Add headroom because working set size can grow between the two syscalls.
        cap = needed.saturating_add(1024).min(MAX_WS_QUERY_ENTRIES);
    }
    None
}

/// Queries a process's **Private Working Set** in bytes — the exact metric Windows Task Manager
/// displays in its "Memory" column — so shared DLLs (`msedge.dll` ~150-200 MB) mapped across
/// 10+ `msedgewebview2.exe` child processes are NOT counted repeatedly.
///
/// Strategy:
/// 1. Fast O(1) kernel query via `K32GetProcessMemoryInfo` with `PROCESS_MEMORY_COUNTERS_EX2`
///    (`PrivateWorkingSetSize`, supported on Windows 10 2004+ & Windows 11).
/// 2. Exact `K32QueryWorkingSet` non-shared page count on older Windows 10 builds.
/// 3. Last-resort fallback to `PROCESS_MEMORY_COUNTERS.WorkingSetSize`.
unsafe fn query_process_private_ws_bytes(handle: HANDLE) -> Option<u64> {
    let mut pmc_ex2: PROCESS_MEMORY_COUNTERS_EX2 = zeroed();
    pmc_ex2.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    if K32GetProcessMemoryInfo(
        handle,
        (&mut pmc_ex2 as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(),
        pmc_ex2.cb,
    ) != FALSE
        && pmc_ex2.PrivateWorkingSetSize > 0
    {
        return Some(pmc_ex2.PrivateWorkingSetSize as u64);
    }

    if let Some(private_ws) = query_private_ws_via_working_set_blocks(handle) {
        return Some(private_ws);
    }

    let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
    pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    if K32GetProcessMemoryInfo(handle, &mut pmc, pmc.cb) != FALSE {
        return Some(pmc.WorkingSetSize as u64);
    }
    None
}

/// Returns `(self_mb, total_mb)` measured as **Private Working Set** (matching Windows Task
/// Manager's "Memory" column) across the Rust host process and all descendant `msedgewebview2.exe`
/// processes.
pub fn get_total_ram_mb() -> (f64, f64) {
    unsafe {
        let self_bytes = query_process_private_ws_bytes(GetCurrentProcess()).unwrap_or(0);
        let mut total_bytes: u64 = self_bytes;

        let root_pid = GetCurrentProcessId();
        for pid in get_child_pids(root_pid) {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pid);
            if !h.is_null() {
                if let Some(child_bytes) = query_process_private_ws_bytes(h) {
                    total_bytes = total_bytes.saturating_add(child_bytes);
                }
                CloseHandle(h);
            }
        }

        let self_mb = (self_bytes as f64) / (1024.0 * 1024.0);
        let total_mb = (total_bytes as f64) / (1024.0 * 1024.0);
        (self_mb, total_mb)
    }
}

pub fn is_startup_enabled(registry_value_name: &str) -> bool {
    unsafe {
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = to_wide(registry_value_name);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) == 0 {
            let res = RegQueryValueExW(
                hkey,
                val_name.as_ptr(),
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            RegCloseKey(hkey);
            return res == 0;
        }
        false
    }
}

pub fn toggle_startup(registry_value_name: &str, legacy_remove_name: Option<&str>) -> bool {
    unsafe {
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = to_wide(registry_value_name);
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ | KEY_WRITE,
            &mut hkey,
        ) == 0
        {
            let enabled = is_startup_enabled(registry_value_name);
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
                    if let Some(legacy_name) = legacy_remove_name {
                        let legacy_wide = to_wide(legacy_name);
                        RegDeleteValueW(hkey, legacy_wide.as_ptr());
                    }
                }
                RegCloseKey(hkey);
                return true;
            }
        }
        false
    }
}

pub fn acquire_single_instance_mutex(
    mutex_name: &str,
    wake_msg: u32,
    wait_for_previous: bool,
) -> Option<HANDLE> {
    let wide_name = to_wide(mutex_name);
    let max_attempts = if wait_for_previous { 30 } else { 1 };

    for _ in 0..max_attempts {
        unsafe {
            let h = CreateMutexW(null(), FALSE, wide_name.as_ptr());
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

/// # Safety
/// `hwnd` must be a valid window handle owned by the current thread.
pub unsafe fn setup_tray_icon(hwnd: HWND, uid: u32, callback_msg: u32, tooltip: &str) {
    let hicon = load_app_icon();

    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = uid;
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = callback_msg;
    nid.hIcon = hicon;
    copy_wide_fixed(&mut nid.szTip, tooltip);

    Shell_NotifyIconW(NIM_ADD, &nid);
}

/// # Safety
/// `hwnd` must be a valid window handle with an existing tray icon `uid`.
pub unsafe fn show_tray_balloon(hwnd: HWND, uid: u32, title: &str, msg: &str) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = uid;
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    copy_wide_fixed(&mut nid.szInfoTitle, title);
    copy_wide_fixed(&mut nid.szInfo, msg);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

/// # Safety
/// `hwnd` must be a valid window handle with an existing tray icon `uid`.
pub unsafe fn update_tray_tooltip(hwnd: HWND, uid: u32, tip: &str) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = uid;
    nid.uFlags = NIF_TIP;
    copy_wide_fixed(&mut nid.szTip, tip);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

/// # Safety
/// `hwnd` must be a valid window handle with an existing tray icon `uid`.
pub unsafe fn remove_tray_icon(hwnd: HWND, uid: u32) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = uid;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

pub fn show_webview2_missing_dialog(app_name: &str, err: &dyn std::fmt::Display) {
    let title = to_wide(&format!(
        "{} - Thiếu Microsoft Edge WebView2 Runtime",
        app_name
    ));
    let body = to_wide(&format!(
        "Không thể khởi tạo WebView2 ({}).\n\n{} cần Microsoft Edge WebView2 Runtime (có sẵn trên Windows 11 và Windows 10 mới).\n\nBạn có muốn mở trang tải WebView2 Runtime chính thức từ Microsoft không?",
        err, app_name
    ));
    unsafe {
        let choice = MessageBoxW(
            null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONERROR,
        );
        if choice == IDYES {
            open_in_default_browser("https://go.microsoft.com/fwlink/p/?LinkId=2124703");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_url_host_and_matching() {
        assert_eq!(
            extract_url_host("https://Chat.Zalo.me:443/index?a=1"),
            Some("chat.zalo.me".to_string())
        );
        assert_eq!(
            extract_url_host("http://l.facebook.com/l.php?u=https://example.com"),
            Some("l.facebook.com".to_string())
        );
        assert_eq!(extract_url_host("about:blank"), None);

        assert!(host_matches_any("chat.zalo.me", &["zalo.me"]));
        assert!(host_matches_any("zalo.me", &["zalo.me"]));
        assert!(!host_matches_any("evilzalo.me", &["zalo.me"]));
    }

    #[test]
    fn test_parse_unread_count() {
        assert_eq!(parse_unread_count("(3) Zalo"), 3);
        assert_eq!(parse_unread_count("(99+) Messenger"), 99);
        assert_eq!(parse_unread_count("Zalo"), 0);
        assert_eq!(parse_unread_count("(abc) YouTube"), 0);
    }

    #[test]
    fn test_startup_cleanup_ignores_indexeddb_size_and_removes_service_worker_atomically() {
        let root = env::temp_dir().join("lite_core_sw_cleanup_test");
        let _ = fs::remove_dir_all(&root);
        let default_dir = root.join("EBWebView").join("Default");
        let zalo_idb = default_dir
            .join("IndexedDB")
            .join("https_chat.zalo.me_0.indexeddb.leveldb");
        let cache_dir = default_dir.join("Cache");
        let sw_db = default_dir.join("Service Worker").join("Database");
        let sw_cs = default_dir.join("Service Worker").join("CacheStorage");

        fs::create_dir_all(&zalo_idb).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();
        fs::create_dir_all(&sw_db).unwrap();
        fs::create_dir_all(&sw_cs).unwrap();

        // Simulate huge Zalo IndexedDB (4096 bytes) vs tiny cache (64 bytes) with threshold = 512 bytes
        fs::write(zalo_idb.join("data.ldb"), vec![1u8; 4096]).unwrap();
        fs::write(cache_dir.join("item"), vec![2u8; 32]).unwrap();
        fs::write(sw_db.join("000003.log"), vec![3u8; 16]).unwrap();
        fs::write(sw_cs.join("entry"), vec![4u8; 16]).unwrap();

        // StartupJunkOnly MUST NOT purge Cache or Service Worker when only IndexedDB exceeds threshold
        cleanup_user_data(&root, CleanupMode::StartupJunkOnly, &["zalo.me"], Some(512));
        assert!(cache_dir.join("item").exists());
        assert!(sw_db.join("000003.log").exists());
        assert!(sw_cs.join("entry").exists());
        assert!(zalo_idb.join("data.ldb").exists());

        // SafeClean MUST remove the ENTIRE Service Worker directory atomically (including Database!)
        cleanup_user_data(&root, CleanupMode::SafeClean, &["zalo.me"], Some(512));
        assert!(!default_dir.join("Service Worker").exists());
        assert!(!cache_dir.exists());
        assert!(zalo_idb.join("data.ldb").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_private_working_set_measurement_excludes_shared_dlls() {
        let (self_mb, total_mb) = get_total_ram_mb();
        assert!(self_mb > 0.0, "expected positive self Private Working Set, got {self_mb}");
        assert!(
            total_mb >= self_mb,
            "expected total RAM ({total_mb}) >= self RAM ({self_mb})"
        );

        unsafe {
            let handle = GetCurrentProcess();
            let private_ws = query_process_private_ws_bytes(handle)
                .expect("query_process_private_ws_bytes should succeed for current process");

            let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
            pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            assert_ne!(K32GetProcessMemoryInfo(handle, &mut pmc, pmc.cb), FALSE);
            assert!(
                private_ws > 0 && private_ws < pmc.WorkingSetSize as u64,
                "Private Working Set ({private_ws}) must be strictly smaller than total WorkingSetSize ({}) because shared OS DLLs are excluded",
                pmc.WorkingSetSize
            );

            // Also verify the K32QueryWorkingSet fallback returns a matching Private Working Set
            let fallback_ws = query_private_ws_via_working_set_blocks(handle)
                .expect("K32QueryWorkingSet fallback should succeed on current process");
            let diff = private_ws.abs_diff(fallback_ws);
            let tolerance = (private_ws / 5).max(2 * 1024 * 1024);
            assert!(
                diff <= tolerance,
                "EX2 PrivateWorkingSetSize ({private_ws}) and K32QueryWorkingSet fallback ({fallback_ws}) diverged by {diff} bytes"
            );
        }
    }
}
