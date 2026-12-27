# Zalo Lite & Social Lite (Rust Edition) — Siêu Tiết Kiệm RAM cho Windows

[![CI](https://github.com/Longdev1701/Zalo_lite_save_ram/actions/workflows/ci.yml/badge.svg)](https://github.com/Longdev1701/Zalo_lite_save_ram/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Longdev1701/Zalo_lite_save_ram?display_name=tag)](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6)](#yêu-cầu-hệ-thống)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)

Bộ ứng dụng desktop siêu nhẹ cho Windows được viết bằng **Rust (`tao` + `wry` + Win32 / GDI+ / WebView2 COM API)** sử dụng sẵn **Microsoft Edge WebView2** trên Windows thay vì đóng gói nhân Chromium/Electron nặng nề.

Từ bản **`v2.0.0`**, dự án cung cấp **2 file `.exe` độc lập** trên cùng trang Releases (có thể cài 1 bản hoặc chạy song song cả 2 bản mà không xung đột):

| Phiên bản | Tải nhanh (`.exe` chạy ngay) | Gói cài đặt Portable (`.zip`) | Phím tắt | Nền tảng tích hợp |
| --- | --- | --- | --- | --- |
| **Zalo Lite** *(giữ nguyên)* | [`zalo-lite.exe`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/zalo-lite.exe) (~700 KB) | [`ZaloLite-Windows-x64-Portable.zip`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/ZaloLite-Windows-x64-Portable.zip) | `Alt + Z` | Chỉ **Zalo** |
| **Social Lite** *(Mới — All-in-One 8-in-1)* | [`social-lite.exe`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/social-lite.exe) (~950 KB) | [`SocialLite-Windows-x64-Portable.zip`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/SocialLite-Windows-x64-Portable.zip) | `Alt + X` & `Ctrl + 1..8` | **Zalo + YouTube + Messenger + Facebook + Telegram + Instagram + Chat Gemini + Google Sheets** |

---

## 🚀 Điểm nổi bật

### 1. Social Lite (`social-lite.exe`) — All-in-One 8-in-1 Siêu Tiết Kiệm RAM (Smart On-Demand)
- **Native Win32 + GDI+ Sidebar & Màn hình chào (0 MB WebView2 lúc mở app — Chế độ Tối & Sáng kiểu Airbnb):**
  - Giao diện thanh Sidebar dọc mỏng gọn (58px, hỗ trợ cuộn chuột dọc khi cửa sổ nhỏ) và màn hình chào lưới đáp ứng 4×2 / 2×4 được vẽ thuần bằng **Win32 + GDI+** (khử răng cưa, double-buffering chống nháy, hỗ trợ DPI 100%–200%, đóng/mở gọn ngăn kéo app bằng logo quạt góc trên) — **loại bỏ hoàn toàn tiến trình `WebView2: about:blank` (~22 MB)**.
  - **Chuyển đổi tức thì Tối / Sáng (`.surface-tactile` kiểu Airbnb):** Bấm nút `☀️` / `🌙` ngay trên Sidebar (hoặc chuột phải khay hệ thống) để đổi chế độ không cần khởi động lại; chế độ Sáng dùng bảng màu `#FFFFFF` / `#F7F7F7` / `#E5E5E5` với gradient dọc `#F7F7F7 → #FFFFFF`, viền sáng trắng mép trên, bóng đổ mềm đa lớp khi bình thường/hover và hiệu ứng nhấn lún `scale(0.98)` + bóng chìm `inset`, đồng bộ luôn thanh tiêu đề Windows 10/11 qua DWM và tự lưu vào `config.ini`.
  - **Khởi chạy 0/8 tab (Smart On-Demand):** Lúc mới mở app **chưa nạp sẵn bất kỳ nền tảng hay tiến trình WebView2 nào** — chỉ có duy nhất 1 tiến trình `social-lite.exe` cực nhẹ. Bạn nhấn vào nền tảng nào thì chỉ đúng nền tảng đó mới khởi chạy!
- **Vòng đời tab thông minh 3 tầng (3-Tier Lifecycle):**
  - **Tầng 1 — Nhắn tin Realtime (Zalo, Messenger, Telegram Web K):** Chưa nhấn = `0 MB`. Một khi đã bật lên sẽ **giữ nguyên đoạn chat đang mở & kết nối thông báo tin nhắn mới** (chỉ hạ `MemoryUsageLevel::Low` khi ẩn). Tự động giữ nguyên IndexedDB (lịch sử chat Zalo, khóa E2EE Messenger, cache Telegram Web) khi khởi động & dọn an toàn. Muốn xả hẳn về `0 MB` chỉ cần **chuột phải vào icon** trên Sidebar.
  - **Tầng 2 — Giải trí / Mạng xã hội nặng (YouTube, Facebook, Instagram):** Chưa nhấn = `0 MB`. **YouTube** tự nhận diện âm thanh qua COM (`IsDocumentPlayingAudio`) để giữ nhạc nền; **Facebook & Instagram** tự tạm dừng video/Reels ngay khi rời tab hoặc ẩn cửa sổ. Tự ngủ (`TrySuspend`) sau **2 phút**, tự đóng hẳn về **0 MB** sau **5 phút** kèm lưu lại URL đang xem.
  - **Tầng 3 — AI & Làm việc (Chat Gemini, Google Sheets):** Chưa nhấn = `0 MB`. Dùng chung phiên đăng nhập Google với YouTube trong cùng `WebContext`. **Tuyệt đối không tự đóng (auto-unload)** để bảo vệ bản nháp prompt, luồng trả lời dài và dữ liệu bảng tính chưa đồng bộ (chỉ tự ngủ chậm sau 15–20 phút). **Google Sheets** tự động mở file bảng tính **ngay trong cùng tab** (không bung cửa sổ popup rời rạc), hỗ trợ chuột phải nút Reload để quay lại danh sách Sheets và nút **Mở bằng trình duyệt ngoài** ngay trên Sidebar & khay hệ thống.
  - **Dọn ổ đĩa an toàn 1 click:** Nhấn nút thùng rác trên Sidebar để dọn ngay cache tạm & rác trình duyệt (`--clean-safe`), **giữ nguyên đăng nhập, lịch sử Zalo, khóa E2EE Messenger & cache Telegram/Workspace**, không hiện hộp thoại hỏi rườm rà.
- **Chặn quảng cáo & tracker gốc tích hợp sẵn (Native AdBlock Engine):**
  - Chặn ngay từ tầng mạng WebView2 COM (`WebResourceRequested` lọc mục tiêu, không gây trễ ảnh/video và không bao giờ chặn domain Google Auth/Workspace, Telegram hay CDN ảnh) các tên miền quảng cáo & telemetry (`doubleclick`, `googlesyndication`, `youtube/pagead`, `facebook/tr`, `facebook/ajax/bz`, `adtima`, `admicro`, `criteo`, `taboola`...).
  - **YouTube:** Gỡ sạch `adPlacements`/`playerAds`/`adSlots` từ payload JSON, ẩn toàn bộ banner/feed/sidebar ads, tự bỏ qua quảng cáo dự phòng và tắt thông báo chống chặn quảng cáo.
  - **Facebook, Messenger & Instagram:** Tự động phát hiện và ẩn bài viết **Được tài trợ / Sponsored** + quảng cáo cột phải, đồng thời **ngắt ngay `<video>` decoder của bài quảng cáo** để giảm mạnh RAM & CPU khi cuộn newsfeed/Reels.
  - **Zalo:** Chặn mạng quảng cáo/log (`ads.zalo.me`, `adtima.vn`, `admicro.vn`) & ẩn banner tải app. Có nút **Khiên (`🛡️`)** ngay trên Sidebar và menu khay hệ thống để bật/tắt 1 click và xem số quảng cáo đã chặn.
- **Tương thích thay đổi mới của Meta, Telegram & Google:**
  - Messenger trỏ thẳng tới `facebook.com/messages/t/` và dùng chung `WebContext` với Facebook & Instagram → thuận tiện đăng nhập Meta Accounts Center, bảo toàn khóa mã hóa đầu cuối (E2EE) trong chế độ dọn an toàn.
  - Hỗ trợ **Fullscreen toàn màn hình thật** cho YouTube/Facebook/Instagram (tự ẩn Native Sidebar và thanh tiêu đề Windows khi xem toàn màn hình), cấp quyền Micro/Camera/Clipboard cho Zalo, Messenger, Telegram, Gemini & Google Sheets, chặn link chuyển hướng ngoài (`l.facebook.com`, `l.instagram.com`, `youtube.com/redirect`, `google.com/url`) mở bằng trình duyệt mặc định.

### 2. Zalo Lite (`zalo-lite.exe`) — Giữ nguyên bản cũ & nâng cấp tốc độ load ảnh + AdBlock
- **Tải ảnh/avatar/sticker nhanh mượt hơn hẳn (v2.0.0):** Nâng giới hạn disk cache lên 40 MB, giữ lại cache ảnh giữa các lần mở app (chỉ tự dọn rác crash/telemetry và chỉ xả cache khi vượt 200 MB hoặc khi bạn chủ động bấm Dọn dung lượng), và chỉ chạy `EmptyWorkingSet` định kỳ khi cửa sổ đang ẩn để tránh làm khựng khi đang xem ảnh.
- **Tích hợp sẵn bộ chặn quảng cáo Zalo (`adtima`, `ads.zalo.me`, banner tải PC)** kèm công tắc bật/tắt dưới khay hệ thống.
- **Tối ưu nhân hệ thống & CPU/Pin sâu (Áp dụng cho cả Zalo Lite & Social Lite):**
  - **Windows Efficiency Mode (EcoQoS):** Khi ẩn xuống khay hệ thống và không phát âm thanh (tự bảo vệ nhạc nền YouTube & cuộc gọi Zalo/Messenger qua `IsDocumentPlayingAudio`), tự động đưa tiến trình Rust và toàn bộ `msedgewebview2.exe` vào chế độ tiết kiệm điện (`EXECUTION_SPEED + IGNORE_TIMER_RESOLUTION + IDLE_PRIORITY_CLASS`, tự fallback an toàn trên Windows 10) giúp giảm 30–70% CPU/điện năng nền, và khôi phục tức thì về mức thường ngay khi hiện lại cửa sổ.
  - **Tối ưu tầng COM WebView2 & Cờ Chromium hợp nhất:** Khôi phục đầy đủ các cờ mặc định của `wry` (`msWebOOUI`, `msPdfOOUI`, `msSmartScreenProtection`, `--autoplay-policy=no-user-gesture-required`), tắt `BackForwardCache`, `Prerender2`, `AutofillServerCommunication` trong 1 cờ `--disable-features=...` duy nhất; đồng thời tắt SmartScreen, Autofill, Password Autosave và Host Objects ngay ở tầng COM (`ICoreWebView2Settings4/8`, `ICoreWebView2Profile3/6`).
  - **Kiểm soát trần V8 Heap & Tùy chọn nâng cao (`config.ini` + CLI):** Đặt trần an toàn `--max-old-space-size=384` (Zalo Lite) / `512` (Social Lite) chống rò rỉ bộ nhớ dài hạn; kèm submenu **⚙ Tối ưu nâng cao** dưới khay hệ thống và cờ CLI (`--no-gpu`, `--low-ram`, `--strict-tracking`, `--webview2-dir <path>`) để bật/tắt GPU, chế độ Low-RAM (`--optimize-for-size`), mức Tracking Prevention và trỏ WebView2 Fixed Version Runtime.
- **Tự động cập nhật 1 click từ GitHub Releases:** Mỗi bản (`zalo-lite.exe` và `social-lite.exe`) tự kiểm tra và chỉ tải đúng file thực thi của chính mình, thay thế nóng không mất đăng nhập.
- **Tách biệt hoàn toàn khi chạy song song:** Riêng biệt `UserData` (`%LOCALAPPDATA%\ZaloLite` vs `%LOCALAPPDATA%\SocialLite`), Mutex Single Instance, phím tắt (`Alt + Z` vs `Alt + X`), mục tự khởi động Windows và script cài/gỡ.

---

## 📥 Cách cài đặt & sử dụng

### Cách 1: Tải bản dựng sẵn (Nhanh nhất — Không cần cài Rust)

1. Vào trang [**Releases mới nhất**](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest) (hoặc bấm trực tiếp link tải ở bảng đầu trang).
2. Chọn phiên bản bạn muốn:
   - **Chỉ dùng Zalo:** Tải `zalo-lite.exe` (chạy ngay) hoặc `ZaloLite-Windows-x64-Portable.zip` (giải nén → chạy `install.bat`).
   - **Dùng All-in-One 8-in-1 (Zalo + YouTube + Messenger + Facebook + Telegram + Instagram + Chat Gemini + Google Sheets):** Tải `social-lite.exe` (chạy ngay) hoặc `SocialLite-Windows-x64-Portable.zip` (giải nén → chạy `install-social.bat`).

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
| `Ctrl + 1 .. 8` | Social Lite | Mở / chuyển nhanh giữa Zalo, YouTube, Messenger, Facebook, Telegram, Instagram, Chat Gemini, Google Sheets |
| Logo quạt góc trên Sidebar | Social Lite | Đóng / mở ngăn kéo danh sách 8 ứng dụng (cuộn chuột trên Sidebar nếu cửa sổ nhỏ) |
| Chuột phải tab trên Sidebar | Social Lite | Đóng hoàn toàn tab đó về 0 MB RAM ngay lập tức |
| Chuột phải nút `↻` trên Sidebar | Social Lite | Quay lại trang trước (`Alt + ←`) — hữu ích khi quay về danh sách file Google Sheets |
| Nút `↗` trên Sidebar | Social Lite | Mở trang của tab hiện tại bằng trình duyệt mặc định (dự phòng cho Google Sheets Add-on / Auth) |
| Nút `🛡️` trên Sidebar | Social Lite | Bật / tắt nhanh chặn quảng cáo & xem số quảng cáo đã chặn |
| Nút `☀️` / `🌙` trên Sidebar | Social Lite | Chuyển tức thì giữa giao diện **Tối** và **Sáng kiểu Airbnb (`.surface-tactile`)** — tự lưu `config.ini` & đồng bộ thanh tiêu đề Windows |
| Nút `Zz` trên Sidebar | Social Lite | Cho các tab đang ẩn đi ngủ & giải phóng RAM ngay |
| Nút `🗑️` trên Sidebar | Social Lite | Dọn an toàn dung lượng ổ đĩa 1 click (giữ nguyên đăng nhập & chat) |
| Bấm nút đóng (`X`) | Cả 2 bản | Ẩn xuống khay hệ thống, bật **Windows Efficiency Mode (EcoQoS)** & tối ưu RAM (tự giữ nhạc nền YouTube / cuộc gọi đang phát) |
| Chuột phải icon khay hệ thống | Cả 2 bản | Chuyển nhanh 8 app, đóng hết tab ẩn về 0 MB, bật/tắt nhạc nền YouTube, bật/tắt AdBlock, chuyển giao diện Sáng/Tối, quay lại trang trước, mở tab bằng trình duyệt ngoài, submenu **⚙ Tối ưu nâng cao** (GPU / Low-RAM / Tracking / `config.ini`), dọn RAM/ổ đĩa, tự cập nhật GitHub, tự khởi động cùng Windows |

---

## ⚙️ Tùy chọn nâng cao (`config.ini` & Tham số CLI)

Cả hai bản tự động tạo file cấu hình tại `%LOCALAPPDATA%\SocialLite\config.ini` và `%LOCALAPPDATA%\ZaloLite\config.ini` (có thể bật/tắt trực tiếp qua menu khay hệ thống **⚙ Tối ưu nâng cao** hoặc truyền tham số dòng lệnh):

| Tham số CLI | Khóa trong `config.ini` | Tác dụng |
| --- | --- | --- |
| `--no-gpu` / `--gpu` | `disable_gpu=true\|false` | Tắt tiến trình GPU (`--disable-gpu`) để giảm thêm 40–100 MB RAM (phù hợp máy RAM 4 GB chỉ chat hoặc gặp lỗi driver GPU) |
| `--low-ram` | `low_ram_mode=true\|false` | Siết trần V8 Heap xuống `256 MB` (Zalo Lite) / `384 MB` (Social Lite) kèm `--optimize-for-size` |
| `--strict-tracking` / `--balanced-tracking` | `tracking_prevention=balanced\|strict` | Đổi mức Tracking Prevention của WebView2 (mặc định `balanced` để đảm bảo Google/Meta OAuth ổn định) |
| `--light` / `--dark` | `theme=dark\|light` | Chọn giao diện Sáng kiểu Airbnb (`.surface-tactile`) hoặc Tối cho Social Lite (áp dụng tức thì) |
| `--webview2-dir "<đường_dẫn>"` | `fixed_webview2_dir=...` | Trỏ sang thư mục **WebView2 Fixed Version Runtime** cố định qua `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER` |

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
├── Icon/                              # Logo nguồn của các nền tảng
├── crates/
│   ├── lite-core/                     # Lõi dùng chung: Win32 tray, EcoQoS, RAM/Disk clean, NTFS, COM lean settings, config.ini, AdBlock, WinHTTP updater
│   ├── zalo-lite/                     # Binary #1 -> zalo-lite.exe (chỉ Zalo)
│   └── social-lite/                   # Binary #2 -> social-lite.exe (Native Win32/GDI+ Dark/Light UI + 8 nền tảng)
│       └── assets/                    # 8 logo PNG trong suốt + quạt 4 cánh nhúng sẵn cho Native Sidebar & Welcome Launcher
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

- **`Unreleased` (nhánh `mthanh/social-lite-8in1-eco-theme`)**:
  - **Mở rộng Social Lite lên 8-in-1:** Bổ sung **Telegram Web K** (Tầng 1 Messaging giữ thông báo & IndexedDB), **Instagram** (Tầng 2 Heavy Media kèm chặn bài tài trợ & tự dừng Reels), **Chat Gemini** và **Google Sheets** (Tầng 3 AI & Workspace ngủ chậm 15–20p, không tự hủy tab, tự mở file bảng tính ngay trong cùng tab + nút Quay lại & Mở trình duyệt ngoài).
  - **Nâng cấp Native Win32 + GDI+ UI:** Hỗ trợ cuộn dọc Sidebar trên cửa sổ nhỏ, màn hình chào lưới đáp ứng 4×2 / 2×4, thêm **nút chuyển giao diện Tối / Sáng tức thì** với chế độ Sáng theo chuẩn **`.surface-tactile` kiểu Airbnb** (`#FFFFFF` / `#F7F7F7` / `#E5E5E5`, bóng đổ mềm đa lớp, viền sáng mép trên & nhấn lún `scale(0.98)`) đồng bộ thanh tiêu đề Windows DWM.
  - **Tối ưu sâu 3 pha cho cả `zalo-lite` và `social-lite`:**
    - Vá lỗi ghi đè cờ mặc định của `wry` (`msWebOOUI`, `msPdfOOUI`, `msSmartScreenProtection`, `--autoplay-policy`) và gộp 1 cờ `--disable-features=...` duy nhất kèm tắt `BackForwardCache`, `Prerender2`, `AutofillServerCommunication`.
    - Cấu hình COM WebView2 (`ICoreWebView2Settings4/8`, `ICoreWebView2Profile3/6`) tắt SmartScreen, Autofill, Password Autosave, Host Objects và kiểm soát Tracking Prevention.
    - Bổ sung **Windows Efficiency Mode (EcoQoS)** có bảo vệ âm thanh (`IsDocumentPlayingAudio`), khôi phục đồng bộ khi hiện cửa sổ và fallback Windows 10.
    - Áp trần V8 Heap an toàn (`384 MB` / `512 MB`), thêm `config.ini`, cờ CLI (`--no-gpu`, `--low-ram`, `--strict-tracking`, `--light`/`--dark`, `--webview2-dir`) và submenu **⚙ Tối ưu nâng cao** trong khay hệ thống.
- **`v2.0.0`**:
  - Chuyển sang Cargo Workspace, ra mắt bản All-in-One **`social-lite.exe`** (Zalo + YouTube + Messenger + Facebook) độc lập hoàn toàn với `zalo-lite.exe`.
  - **Native Win32 + GDI+ Sidebar & Màn hình chào:** Loại bỏ tiến trình `WebView2: about:blank` (~22 MB), mở app ở trạng thái **0/4 tab (0 MB WebView2)** và chỉ nạp nền tảng khi người dùng nhấn vào.
  - **Vòng đời tab Smart On-Demand:** Bảo vệ nhạc nền YouTube (`IsDocumentPlayingAudio`), giữ nguyên đoạn chat & thông báo Zalo/Messenger khi đã bật, tự ngủ sau 2 phút & tự hủy về 0 MB sau 5 phút kèm lưu URL cho Facebook và YouTube đã dừng nhạc, dọn ổ đĩa an toàn 1 click không hộp thoại.
  - **Chặn quảng cáo gốc (Native AdBlock Engine):** Chặn quảng cáo tầng mạng WebView2 + lọc quảng cáo YouTube, bài tài trợ Facebook/Messenger, banner Zalo kèm nút Khiên bật/tắt 1 click.
  - **Tối ưu Zalo Lite & độ ổn định:** Nâng tốc độ tải ảnh Zalo (cache 40 MB, giữ cache giữa các lần mở, chỉ xả RAM khi ẩn), chống re-entrancy khi đổi tab nhanh và vá triệt để lỗi crash khi thu nhỏ cửa sổ xuống taskbar.
- **`v1.2.1`**: Hoàn thiện tài liệu hướng dẫn cập nhật tự động & xác minh tự nâng cấp từ `v1.2.0`.
- **`v1.2.0`**: Tích hợp tự kiểm tra & tự cập nhật 1 click từ GitHub Releases (WinHTTP + thay thế nóng) và `update.bat`.
- **`v1.1.0`**: Tối ưu dung lượng ổ đĩa, dọn dung lượng 2 chế độ, nén NTFS, chặn link ngoài, click 1 lần khay hệ thống.
- **`v1.0.0`**: Bản phát hành đầu tiên (Native Rust + WebView2, dọn RAM, Single Instance, `Alt + Z`).

---

## 🔒 Quyền riêng tư & Dữ liệu

- Ứng dụng chỉ tải trực tiếp các trang web chính thức (`chat.zalo.me`, `youtube.com`, `facebook.com`, `facebook.com/messages`, `web.telegram.org`, `instagram.com`, `gemini.google.com`, `docs.google.com/spreadsheets`) thông qua Microsoft Edge WebView2.
- Dữ liệu phiên đăng nhập và cache lưu hoàn toàn cục bộ tại `%LOCALAPPDATA%\ZaloLite\UserData` và `%LOCALAPPDATA%\SocialLite\UserData`, không gửi bất kỳ dữ liệu nào về máy chủ bên thứ ba.
- Mã nguồn công khai 100%, biên dịch tự động minh bạch bằng GitHub Actions kèm `SHA256SUMS.txt` để đối chiếu toàn vẹn (nếu Windows SmartScreen hiện cảnh báo cho bản mới chưa ký số, chọn **More info → Run anyway** sau khi kiểm tra SHA-256).

---

## 📄 Giấy phép

Phát hành theo giấy phép [MIT License](LICENSE). Dự án độc lập phục vụ mục đích học tập & tối ưu tài nguyên, không liên kết chính thức với Zalo/VNG, Google/YouTube, Meta/Facebook/Instagram hay Telegram.
