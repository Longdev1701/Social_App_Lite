use std::env;
use std::fs;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::FALSE;
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, INTERNET_DEFAULT_HTTPS_PORT, INTERNET_DEFAULT_HTTP_PORT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

use crate::to_wide;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE_URL: &str =
    "https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest";
const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/Longdev1701/Zalo_lite_save_ram/releases/latest";
const MAX_DOWNLOAD_BYTES: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct UpdateConfig {
    pub asset_name: &'static str,
    pub user_agent_prefix: &'static str,
    pub current_version: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub download_url: String,
}

fn parse_url(url: &str) -> Result<(bool, String, u16, String), String> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("Unsupported URL scheme".to_string());
    };

    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    let default_port = if https {
        INTERNET_DEFAULT_HTTPS_PORT
    } else {
        INTERNET_DEFAULT_HTTP_PORT
    };

    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(default_port)),
        None => (host_port.to_string(), default_port),
    };

    Ok((https, host, port, path.to_string()))
}

/// Performs an HTTPS GET request using Windows native WinHTTP (zero extra TLS/HTTP crate overhead).
fn winhttp_get(
    url: &str,
    user_agent: &str,
    accept_json: bool,
) -> Result<Vec<u8>, String> {
    let (https, host, port, path) = parse_url(url)?;

    let agent = to_wide(user_agent);
    let wide_host = to_wide(&host);
    let wide_path = to_wide(&path);
    let method = to_wide("GET");
    let headers = if accept_json {
        to_wide("Accept: application/vnd.github+json\r\n")
    } else {
        to_wide("Accept: application/octet-stream\r\n")
    };

    unsafe {
        let session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }

        let mut redirect_policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(
            session,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&mut redirect_policy as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );

        let connect = WinHttpConnect(session, wide_host.as_ptr(), port, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".to_string());
        }

        let flags = if https { WINHTTP_FLAG_SECURE } else { 0 };
        let request = WinHttpOpenRequest(
            connect,
            method.as_ptr(),
            wide_path.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".to_string());
        }

        let sent = WinHttpSendRequest(
            request,
            headers.as_ptr(),
            u32::MAX,
            null(),
            0,
            0,
            0,
        );
        if sent == FALSE || WinHttpReceiveResponse(request, null_mut()) == FALSE {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("Không kết nối được tới GitHub".to_string());
        }

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        let ok_status = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            null_mut(),
        );
        if ok_status == FALSE || status_code != 200 {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err(format!("GitHub trả về mã HTTP {}", status_code));
        }

        let mut body = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut avail) == FALSE || avail == 0 {
                break;
            }
            if body.len().saturating_add(avail as usize) > MAX_DOWNLOAD_BYTES {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(connect);
                WinHttpCloseHandle(session);
                return Err("File tải về vượt quá giới hạn an toàn".to_string());
            }

            let mut chunk = vec![0u8; avail as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(request, chunk.as_mut_ptr().cast(), avail, &mut read) == FALSE
                || read == 0
            {
                break;
            }
            chunk.truncate(read as usize);
            body.extend_from_slice(&chunk);
        }

        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        Ok(body)
    }
}

pub fn parse_semver(version: &str) -> Option<(u32, u32, u32)> {
    let clean = version
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest_tag: &str, current: &str) -> bool {
    match (parse_semver(latest_tag), parse_semver(current)) {
        (Some(latest), Some(curr)) => latest > curr,
        _ => false,
    }
}

fn extract_json_strings(json: &str, key: &str) -> Vec<String> {
    let pattern = format!("\"{}\"", key);
    let mut results = Vec::new();
    let mut rest = json;

    while let Some(pos) = rest.find(&pattern) {
        rest = &rest[pos + pattern.len()..];
        let trimmed = rest.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let after_ws = after_colon.trim_start();
        let Some(after_quote) = after_ws.strip_prefix('"') else {
            continue;
        };

        let mut val = String::new();
        let mut chars = after_quote.chars();
        let mut escaped = false;
        for c in chars.by_ref() {
            if escaped {
                match c {
                    '\\' => val.push('\\'),
                    '"' => val.push('"'),
                    '/' => val.push('/'),
                    'n' => val.push('\n'),
                    'r' => val.push('\r'),
                    't' => val.push('\t'),
                    other => val.push(other),
                }
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                results.push(val);
                break;
            } else {
                val.push(c);
            }
        }
        rest = chars.as_str();
    }

    results
}

/// Parses GitHub release JSON and strictly matches `/{asset_name}` so one edition
/// can never overwrite itself with a different binary or hit a blind 404 fallback.
pub fn parse_release_json(json: &str, asset_name: &str) -> Result<Option<ReleaseInfo>, String> {
    let tag = extract_json_strings(json, "tag_name")
        .into_iter()
        .next()
        .ok_or_else(|| "Không đọc được tag_name từ GitHub API".to_string())?;

    let suffix = format!("/{}", asset_name.to_ascii_lowercase());
    let Some(download_url) = extract_json_strings(json, "browser_download_url")
        .into_iter()
        .find(|u| u.to_ascii_lowercase().ends_with(&suffix))
    else {
        return Ok(None);
    };

    Ok(Some(ReleaseInfo { tag, download_url }))
}

/// Checks GitHub Releases API. Returns `Ok(Some(info))` if a newer version with a matching
/// binary asset exists, or `Ok(None)` if up-to-date (or if the release does not contain this asset).
pub fn check_latest_release(cfg: &UpdateConfig) -> Result<Option<ReleaseInfo>, String> {
    let ua = format!("{}/{}", cfg.user_agent_prefix, cfg.current_version);
    let bytes = winhttp_get(LATEST_RELEASE_API_URL, &ua, true)?;
    let json =
        String::from_utf8(bytes).map_err(|_| "Phản hồi GitHub không hợp lệ".to_string())?;
    let Some(info) = parse_release_json(&json, cfg.asset_name)? else {
        return Ok(None);
    };
    if is_newer_version(&info.tag, cfg.current_version) {
        Ok(Some(info))
    } else {
        Ok(None)
    }
}

/// Downloads the new standalone executable and atomically hot-swaps the running binary on Windows.
pub fn download_and_apply_update(
    cfg: &UpdateConfig,
    info: &ReleaseInfo,
) -> Result<PathBuf, String> {
    let ua = format!("{}/{}", cfg.user_agent_prefix, cfg.current_version);
    let bytes = winhttp_get(&info.download_url, &ua, false)?;
    if bytes.len() < 100_000 || !bytes.starts_with(b"MZ") {
        return Err("File tải về không phải file thực thi Windows hợp lệ".to_string());
    }

    let current_exe =
        env::current_exe().map_err(|e| format!("Không xác định được đường dẫn app: {}", e))?;
    let new_exe = current_exe.with_extension("exe.new");
    let old_exe = current_exe.with_extension("exe.old");

    fs::write(&new_exe, &bytes)
        .map_err(|e| format!("Không thể ghi file tạm cập nhật: {}", e))?;
    let _ = fs::remove_file(&old_exe);

    if let Err(e) = fs::rename(&current_exe, &old_exe) {
        let _ = fs::remove_file(&new_exe);
        return Err(format!(
            "Không thể đổi tên file cũ (thiếu quyền ghi thư mục?): {}",
            e
        ));
    }

    if let Err(e) = fs::rename(&new_exe, &current_exe) {
        let _ = fs::rename(&old_exe, &current_exe);
        let _ = fs::remove_file(&new_exe);
        return Err(format!("Không thể thay thế file mới: {}", e));
    }

    Ok(current_exe)
}

/// Cleans up leftover `.exe.old` / `.exe.new` files from a previous self-update.
pub fn cleanup_old_update_files() {
    if let Ok(current_exe) = env::current_exe() {
        let _ = fs::remove_file(current_exe.with_extension("exe.old"));
        let _ = fs::remove_file(current_exe.with_extension("exe.new"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("v2.0.0", "1.2.1"));
        assert!(is_newer_version("v1.10.0", "1.2.0"));
        assert!(!is_newer_version("v2.0.0", "2.0.0"));
        assert!(!is_newer_version("v1.2.1", "2.0.0"));
    }

    #[test]
    fn test_dual_asset_release_matching() {
        let sample = r#"{
            "tag_name": "v2.0.0",
            "assets": [
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/a/b/releases/download/v2.0.0/SHA256SUMS.txt"},
                {"name": "zalo-lite.exe", "browser_download_url": "https://github.com/a/b/releases/download/v2.0.0/zalo-lite.exe"},
                {"name": "social-lite.exe", "browser_download_url": "https://github.com/a/b/releases/download/v2.0.0/social-lite.exe"}
            ]
        }"#;

        let zalo = parse_release_json(sample, "zalo-lite.exe").unwrap().unwrap();
        assert_eq!(zalo.tag, "v2.0.0");
        assert!(zalo.download_url.ends_with("/zalo-lite.exe"));

        let social = parse_release_json(sample, "social-lite.exe").unwrap().unwrap();
        assert_eq!(social.tag, "v2.0.0");
        assert!(social.download_url.ends_with("/social-lite.exe"));

        // Missing asset must return Ok(None) rather than a blind fallback URL
        assert_eq!(parse_release_json(sample, "nonexistent.exe").unwrap(), None);
    }
}
