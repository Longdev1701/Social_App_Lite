# ⚡ Zalo Lite & Social Lite (Rust Edition) — Siêu Tiết Kiệm RAM cho Windows

[![CI](https://github.com/Longdev1701/Zalo_lite_save_ram/actions/workflows/ci.yml/badge.svg)](https://github.com/Longdev1701/Zalo_lite_save_ram/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Longdev1701/Zalo_lite_save_ram?display_name=tag)](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6)](#yêu-cầu-hệ-thống)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)

Bộ ứng dụng desktop siêu nhẹ cho Windows được viết bằng **Rust (`tao` + `wry` + Win32 / WebView2 COM API)** sử dụng sẵn **Microsoft Edge WebView2** trên Windows thay vì đóng gói nhân Chromium/Electron nặng nề.

Từ bản **`v2.0.0`**, dự án cung cấp **2 file `.exe` độc lập** trên cùng trang Releases (có thể cài 1 bản hoặc chạy song song cả 2 bản mà không xung đột):

| Phiên bản | File `.exe` | Phím tắt | Nền tảng tích hợp | Phù hợp với |
| --- | --- | --- | --- | --- |
| **Zalo Lite** *(giữ nguyên)* | `zalo-lite.exe` (~650 KB) | `Alt + Z` | Chỉ **Zalo** | Người chỉ cần Zalo nhẹ nhất có thể |
| **Social Lite** *(Mới — All-in-One)* | `social-lite.exe` (~800 KB) | `Alt + X` & `Ctrl + 1..4` | **Zalo + YouTube + Messenger + Facebook** | Người muốn gom cả 4 app vào 1 cửa sổ tiết kiệm RAM |

---

## 🚀 Điểm nổi bật

### 1. Social Lite (`social-lite.exe`) — All-in-One 4-in-1 tiết kiệm RAM thông minh
- **4 nền tảng trong 1 cửa sổ duy nhất:** Thanh Sidebar dọc mỏng gọn (58px) với biểu tượng Zalo, YouTube, Messenger, Facebook, hiển thị chấm đỏ số tin nhắn chưa đọc tách biệt từng app và đèn trạng thái (đang mở / đang ngủ / đang phát âm thanh).
- **Chặn quảng cáo & tracker gốc tích hợp sẵn (Native AdBlock Engine):**
  - Chặn ngay từ tầng mạng WebView2 COM (`WebResourceRequested` lọc mục tiêu không gây trễ ảnh/video) các tên miền quảng cáo & telemetry (`doubleclick`, `googlesyndication`, `youtube/pagead`, `facebook/tr`, `facebook/ajax/bz`, `adtima`, `admicro`, `criteo`, `taboola`...).
  - **YouTube:** Gỡ sạch `adPlacements`/`playerAds`/`adSlots` từ payload JSON, ẩn toàn bộ banner/feed/sidebar ads, tự bỏ qua quảng cáo dự phòng và tắt thông báo chống chặn quảng cáo.
  - **Facebook & Messenger:** Tự động phát hiện và ẩn bài viết **Được tài trợ / Sponsored** + quảng cáo cột phải, đồng thời **ngắt ngay `<video>` decoder của bài quảng cáo** để giảm mạnh RAM & CPU khi cuộn newsfeed.
  - **Zalo:** Chặn mạng quảng cáo/log (`ads.zalo.me`, `adtima.vn`, `admicro.vn`) & ẩn banner tải app. Có nút **Khiên (`🛡️`)** ngay trên Sidebar và menu khay hệ thống để bật/tắt 1 click và xem số quảng cáo đã chặn.
- **Tải lười (Lazy Loading):** Lúc mới mở chỉ nạp **Zalo**; YouTube, Messenger và Facebook giữ ở mức **0 MB RAM** cho tới khi bạn bấm tới (hoặc bấm `Ctrl + 2/3/4`).
- **Tự ngủ thông minh (`ICoreWebView2_3::TrySuspend`) & bảo vệ nhạc nền YouTube:**
  - **Facebook:** Tự tạm dừng video/Reels ngay khi chuyển tab hoặc ẩn cửa sổ; tự ngủ sau 3 phút không dùng để giảm mạnh RAM.
  - **YouTube:** Tự nhận diện âm thanh đang phát qua COM (`IsDocumentPlayingAudio`) — **tuyệt đối không ngắt nhạc nền** khi bạn chuyển qua Zalo hay ẩn cửa sổ (có công tắc bật/tắt nhạc nền ngay trong menu khay hệ thống). Chỉ tự ngủ khi video đã tạm dừng quá 4 phút.
  - **Zalo & Messenger:** Luôn giữ kết nối nhận tin nhắn & hiện thông báo góc màn hình riêng từng app (tắt spam popup cho YouTube/Facebook).
  - **Chuột phải vào bất kỳ tab nào trên Sidebar:** Đóng hoàn toàn tab đó về **0 MB RAM** ngay lập tức.
- **Tương thích thay đổi mới của Meta & YouTube:**
  - Messenger trỏ thẳng tới `facebook.com/messages/t/` và dùng chung `WebContext` với Facebook → **đăng nhập 1 lần ăn cả Facebook lẫn Messenger**, bảo toàn khóa mã hóa đầu cuối (E2EE) trong chế độ dọn an toàn.
  - Hỗ trợ **Fullscreen toàn màn hình thật** cho YouTube/Facebook (tự ẩn Sidebar và thanh tiêu đề Windows khi xem toàn màn hình), cấp quyền Micro/Camera cho cuộc gọi Zalo & Messenger, chặn link chuyển hướng ngoài (`l.facebook.com`, `youtube.com/redirect`) mở bằng trình duyệt mặc định.

### 2. Zalo Lite (`zalo-lite.exe`) — Giữ nguyên bản cũ & nâng cấp tốc độ load ảnh
- **Tải ảnh/avatar/sticker nhanh mượt hơn hẳn (v2.0.0):** Nâng giới hạn disk cache lên 40 MB, giữ lại cache ảnh giữa các lần mở app (chỉ tự dọn rác crash/telemetry và chỉ xả cache khi vượt 200 MB hoặc khi bạn chủ động bấm Dọn dung lượng), và chỉ chạy `EmptyWorkingSet` định kỳ khi cửa sổ đang ẩn để tránh làm khựng khi đang xem ảnh.
- **Tự động cập nhật 1 click từ GitHub Releases:** Mỗi bản (`zalo-lite.exe` và `social-lite.exe`) tự kiểm tra và chỉ tải đúng file thực thi của chính mình, thay thế nóng không mất đăng nhập.
- **Tách biệt hoàn toàn khi chạy song song:** Riêng biệt `UserData` (`%LOCALAPPDATA%\ZaloLite` vs `%LOCALAPPDATA%\SocialLite`), Mutex Single Instance, phím tắt (`Alt + Z` vs `Alt + X`), mục tự khởi động Windows và script cài/gỡ.

---

## 📥 Cách cài đặt & sử dụng

### Cách 1: Tải bản dựng sẵn (Nhanh nhất — Không cần cài Rust)

1. Vào trang [**Releases mới nhất**](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest).
2. Chọn phiên bản bạn muốn:
   - **Chỉ dùng Zalo:** Tải `zalo-lite.exe` (chạy ngay) hoặc `ZaloLite-Windows-x64-Portable.zip` (giải nén → chạy `install.bat`).
   - **Dùng All-in-One (Zalo + YouTube + Messenger + Facebook):** Tải `social-lite.exe` (chạy ngay) hoặc `SocialLite-Windows-x64-Portable.zip` (giải nén → chạy `install-social.bat`).

### Cách 2: Pull / Clone repo về chạy ngay

```bash
git clone https://github.com/Longdev1701/Zalo_lite_save_ram.git
cd Zalo_lite_save_ram
```

- **Cho Zalo Lite:** `install.bat`, `run.bat`, `uninstall.bat`
- **Cho Social Lite (All-in-One):** `install-social.bat`, `run-social.bat`, `uninstall-social.bat`
- **Cập nhật nhanh bản đã cài:** `update.bat`

### Cách 3: Tự build từ mã nguồn (Dành cho Developer)

Yêu cầu đã cài [Rust toolchain](https://rustup.rs/).

```powershell
# Chạy unit tests & kiểm tra Clippy toàn workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# Build cả 2 file .exe bản release (zalo-lite.exe & social-lite.exe)
cargo build --release --workspace

# Đóng gói đầy đủ 2 .exe + 2 Portable ZIP + SHA256SUMS.txt vào dist/
.\scripts\build.ps1

# Cài đặt bản tùy chọn (-App zalo | social | all)
.\scripts\install.ps1 -App social -BuildFromSource
```

---

## ⌨️ Phím tắt & Điều khiển nhanh

| Phím tắt / Thao tác | Bản áp dụng | Chức năng |
| --- | --- | --- |
| `Alt + Z` | Zalo Lite | Mở / Ẩn nhanh cửa sổ Zalo Lite |
| `Alt + X` | Social Lite | Mở / Ẩn nhanh cửa sổ Social Lite |
| `Ctrl + 1 / 2 / 3 / 4` | Social Lite | Chuyển nhanh giữa Zalo / YouTube / Messenger / Facebook |
| Chuột phải tab trên Sidebar | Social Lite | Đóng hoàn toàn tab đó về 0 MB RAM |
| Nút `🌙` / `RAM` trên Sidebar | Social Lite | Cho các tab đang ẩn đi ngủ & giải phóng RAM ngay |
| Bấm nút đóng (`X`) | Cả 2 bản | Ẩn xuống khay hệ thống & tối ưu RAM (giữ nhạc nền YouTube nếu bật) |
| Chuột phải icon khay hệ thống | Cả 2 bản | Chuyển nhanh app, bật/tắt nhạc nền YouTube, tắt tiếng, dọn RAM/ổ đĩa, tự cập nhật GitHub, tự khởi động cùng Windows |

---

## 🔄 Tự động cập nhật & Phát hành phiên bản mới

- Cả `zalo-lite.exe` và `social-lite.exe` đều tự kiểm tra GitHub Releases sau 12 giây kể từ lúc mở và mỗi 6 giờ, tự khớp chính xác tên file `.exe` của bản đó để nâng cấp nóng không mất đăng nhập.
- **Với nhà phát triển (phát hành tag mới):**
  1. Tăng `version` trong `[workspace.package]` tại `Cargo.toml`.
  2. Commit & push lên nhánh `main`.
  3. Tạo và đẩy tag: `git tag -a v2.0.0 -m "Release v2.0.0" && git push origin v2.0.0`.
  4. GitHub Actions tự động build và đăng đủ cả `zalo-lite.exe`, `social-lite.exe`, 2 file Portable ZIP và `SHA256SUMS.txt`.

---

## 💻 Yêu cầu hệ thống

- **Hệ điều hành:** Windows 10 (64-bit) hoặc Windows 11 (64-bit).
- **Runtime:** [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/) (có sẵn trên Windows 11 và Windows 10 cập nhật mới).

---

## 📂 Cấu trúc dự án (Cargo Workspace)

```text
Zalo_lite_save_ram/
├── Cargo.toml                         # Cấu hình Cargo Workspace & profile tối ưu dung lượng
├── zalolite.ico / sociallite.ico      # Biểu tượng riêng cho từng bản .exe
├── crates/
│   ├── lite-core/                     # Lõi dùng chung: Win32 tray, RAM/Disk clean, NTFS, WinHTTP updater
│   ├── zalo-lite/                     # Binary #1 -> zalo-lite.exe (chỉ Zalo)
│   └── social-lite/                   # Binary #2 -> social-lite.exe (Zalo + YouTube + Messenger + Facebook)
├── install.bat / run.bat / uninstall.bat                 # Script 1-click cho Zalo Lite
├── install-social.bat / run-social.bat / uninstall-social.bat  # Script 1-click cho Social Lite
├── update.bat                         # Tự nhận diện và cập nhật bản đã cài từ GitHub
├── scripts/
│   ├── build.ps1                      # Build & đóng gói đồng thời cả 2 bản + SHA256SUMS.txt
│   ├── install.ps1                    # Cài đặt độc lập (-App zalo | social | all)
│   └── uninstall.ps1                  # Gỡ cài đặt độc lập (-App zalo | social | all)
└── .github/workflows/
    ├── ci.yml                         # Tự động Test, Clippy & Build cả 2 bản trên Windows
    └── release.yml                    # Tự động build & phát hành đủ cả 2 bản lên GitHub Releases
```

---

## 📝 Lịch sử phiên bản

- **`v2.0.0`**:
  - Chuyển sang Cargo Workspace, bổ sung bản All-in-One **`social-lite.exe`** (Zalo + YouTube + Messenger + Facebook) độc lập hoàn toàn với `zalo-lite.exe`.
  - Tích hợp Lazy Loading, Auto-Sleep thông minh (`TrySuspend`), bảo vệ nhạc nền YouTube (`IsDocumentPlayingAudio`), Fullscreen thật cho YouTube, quyền Micro/Camera cho cuộc gọi, tách biệt hoàn toàn dữ liệu/phím tắt/updater giữa 2 bản.
  - Vá triệt để lỗi load ảnh Zalo chậm (tăng cache hợp lý, giữ cache ảnh giữa các lần khởi động, chỉ xả RAM định kỳ khi ẩn cửa sổ, chỉ bật nén NTFS 1 lần).
- **`v1.2.1`**: Hoàn thiện tài liệu hướng dẫn cập nhật tự động & xác minh tự nâng cấp từ `v1.2.0`.
- **`v1.2.0`**: Tích hợp tự kiểm tra & tự cập nhật 1 click từ GitHub Releases (WinHTTP + thay thế nóng) và `update.bat`.
- **`v1.1.0`**: Tối ưu dung lượng ổ đĩa, dọn dung lượng 2 chế độ, nén NTFS, chặn link ngoài, click 1 lần khay hệ thống.
- **`v1.0.0`**: Bản phát hành đầu tiên (Native Rust + WebView2, dọn RAM, Single Instance, `Alt + Z`).

---

## 🔒 Quyền riêng tư & Dữ liệu

- Ứng dụng chỉ tải trực tiếp các trang web chính thức (`chat.zalo.me`, `youtube.com`, `facebook.com`, `facebook.com/messages`) thông qua Microsoft Edge WebView2.
- Dữ liệu phiên đăng nhập và cache lưu hoàn toàn cục bộ tại `%LOCALAPPDATA%\ZaloLite\UserData` và `%LOCALAPPDATA%\SocialLite\UserData`, không gửi bất kỳ dữ liệu nào về máy chủ bên thứ ba.
- Mã nguồn công khai 100%, biên dịch tự động minh bạch bằng GitHub Actions kèm `SHA256SUMS.txt` để đối chiếu toàn vẹn (nếu Windows SmartScreen hiện cảnh báo cho bản mới chưa ký số, chọn **More info → Run anyway** sau khi kiểm tra SHA-256).

---

## 📄 Giấy phép

Phát hành theo giấy phép [MIT License](LICENSE). Dự án độc lập phục vụ mục đích học tập & tối ưu tài nguyên, không liên kết chính thức với Zalo/VNG, Google/YouTube hay Meta/Facebook.
