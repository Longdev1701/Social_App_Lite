# ⚡ Zalo Lite & Social Lite (Rust Edition) — Siêu Tiết Kiệm RAM cho Windows

[![CI](https://github.com/Longdev1701/Zalo_lite_save_ram/actions/workflows/ci.yml/badge.svg)](https://github.com/Longdev1701/Zalo_lite_save_ram/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Longdev1701/Zalo_lite_save_ram?display_name=tag)](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6)](#yêu-cầu-hệ-thống)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)

Bộ ứng dụng desktop siêu nhẹ cho Windows được viết bằng **Rust (`tao` + `wry` + Win32 / GDI+ / WebView2 COM API)** sử dụng sẵn **Microsoft Edge WebView2** trên Windows thay vì đóng gói nhân Chromium/Electron nặng nề.

Từ bản **`v2.0.0`**, dự án cung cấp **2 file `.exe` độc lập** trên cùng trang Releases (có thể cài 1 bản hoặc chạy song song cả 2 bản mà không xung đột):

| Phiên bản | Tải nhanh (`.exe` chạy ngay) | Gói cài đặt Portable (`.zip`) | Phím tắt | Nền tảng tích hợp |
| --- | --- | --- | --- | --- |
| **Zalo Lite** *(giữ nguyên)* | [`zalo-lite.exe`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/zalo-lite.exe) (~700 KB) | [`ZaloLite-Windows-x64-Portable.zip`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/ZaloLite-Windows-x64-Portable.zip) | `Alt + Z` | Chỉ **Zalo** |
| **Social Lite** *(Mới — All-in-One)* | [`social-lite.exe`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/social-lite.exe) (~880 KB) | [`SocialLite-Windows-x64-Portable.zip`](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest/download/SocialLite-Windows-x64-Portable.zip) | `Alt + X` & `Ctrl + 1..4` | **Zalo + YouTube + Messenger + Facebook** |

---

## 🚀 Điểm nổi bật

### 1. Social Lite (`social-lite.exe`) — All-in-One 4-in-1 Siêu Tiết Kiệm RAM (Smart On-Demand)
- **Native Win32 + GDI+ Sidebar & Màn hình chào (0 MB WebView2 lúc mở app):**
  - Giao diện thanh Sidebar dọc mỏng gọn (58px) và màn hình chọn nền tảng được vẽ thuần bằng **Win32 + GDI+** (khử răng cưa, double-buffering chống nháy, hỗ trợ DPI 100%–200%, đóng/mở gọn ngăn kéo app bằng logo quạt góc trên) — **loại bỏ hoàn toàn tiến trình `WebView2: about:blank` (~22 MB)**.
  - **Khởi chạy 0/4 tab (Smart On-Demand):** Lúc mới mở app **chưa nạp sẵn bất kỳ nền tảng hay tiến trình WebView2 nào** — chỉ có duy nhất 1 tiến trình `social-lite.exe` cực nhẹ. Bạn nhấn vào nền tảng nào thì chỉ đúng nền tảng đó mới khởi chạy!
- **Vòng đời tab thông minh theo từng loại nền tảng:**
  - **YouTube:** Chưa nhấn = `0 MB`. Tự nhận diện âm thanh qua COM (`IsDocumentPlayingAudio`) — **tuyệt đối không ngắt nhạc nền** khi bạn chuyển qua Facebook/Zalo hay ẩn cửa sổ xuống khay hệ thống (có công tắc bật/tắt nhạc nền ở khay hệ thống). Khi đã dừng nhạc và rời tab: tự ngủ (`TrySuspend`) sau **2 phút**, tự đóng hẳn về **0 MB** sau **5 phút** kèm lưu lại URL video đang xem.
  - **Zalo & Messenger:** Chưa nhấn = `0 MB`. Một khi bạn đã chủ động bật lên sẽ **giữ nguyên đúng đoạn chat đang mở** & giữ kết nối nhận thông báo tin nhắn mới khi bạn chuyển qua tab khác. Messenger chạy chế độ **text-only**: bỏ call, camera/mic, video, Stories/Reels, Meta AI, sticker/GIF và media autoplay; chỉ giữ chat chữ realtime với `MemoryUsageLevel::Low`. Zalo hạ về mức này khi chạy nền. Muốn xả hẳn về `0 MB` chỉ cần **chuột phải vào icon** trên Sidebar.
  - **Facebook:** Chưa nhấn = `0 MB`. Tự tạm dừng video/Reels ngay khi rời tab hoặc ẩn cửa sổ; tự ngủ sau **2 phút** để giảm RAM nhưng giữ nguyên feed, vị trí cuộn và phiên đăng nhập. Muốn giải phóng hoàn toàn về **0 MB**, chuột phải icon tab hoặc chọn **Đóng hết tab đang ẩn** ở khay hệ thống.
  - **Dọn ổ đĩa an toàn 1 click:** Nhấn nút thùng rác trên Sidebar để dọn ngay cache tạm & rác trình duyệt (`--clean-safe`), **giữ nguyên đăng nhập, lịch sử Zalo & khóa mã hóa đầu cuối Messenger**, không hiện hộp thoại hỏi rườm rà.
- **Chặn quảng cáo & tracker gốc tích hợp sẵn (Native AdBlock Engine):**
  - Chặn ngay từ tầng mạng WebView2 COM (`WebResourceRequested` lọc mục tiêu, không gây trễ ảnh/video) các tên miền quảng cáo & telemetry (`doubleclick`, `googlesyndication`, `youtube/pagead`, `facebook/tr`, `facebook/ajax/bz`, `adtima`, `admicro`, `criteo`, `taboola`...).
  - **YouTube:** Gỡ sạch `adPlacements`/`playerAds`/`adSlots` từ payload JSON, ẩn toàn bộ banner/feed/sidebar ads, tự bỏ qua quảng cáo dự phòng và tắt thông báo chống chặn quảng cáo.
  - **Facebook & Messenger:** Tự động phát hiện và ẩn bài viết **Được tài trợ / Sponsored** + quảng cáo cột phải, đồng thời **ngắt ngay `<video>` decoder của bài quảng cáo** để giảm mạnh RAM & CPU khi cuộn newsfeed.
  - **Zalo:** Chặn mạng quảng cáo/log (`ads.zalo.me`, `adtima.vn`, `admicro.vn`) & ẩn banner tải app. Có nút **Khiên (`🛡️`)** ngay trên Sidebar và menu khay hệ thống để bật/tắt 1 click và xem số quảng cáo đã chặn.
- **Tương thích thay đổi mới của Meta & YouTube:**
  - Messenger dùng giao diện riêng `messenger.com`; Facebook chỉ được dùng cho luồng đăng nhập SSO khi Meta yêu cầu. Hai tab dùng chung `WebContext` để giữ phiên và bảo toàn khóa mã hóa đầu cuối (E2EE) trong chế độ dọn an toàn.
  - Hỗ trợ **Fullscreen toàn màn hình thật** cho YouTube/Facebook (tự ẩn Native Sidebar và thanh tiêu đề Windows khi xem toàn màn hình), cấp quyền Micro/Camera cho cuộc gọi Zalo & Messenger, chặn link chuyển hướng ngoài (`l.facebook.com`, `youtube.com/redirect`) mở bằng trình duyệt mặc định.

### 2. Zalo Lite (`zalo-lite.exe`) — Giữ nguyên bản cũ & nâng cấp tốc độ load ảnh + AdBlock
- **Tải ảnh/avatar/sticker nhanh mượt hơn hẳn (v2.0.0):** Nâng giới hạn disk cache lên 40 MB, giữ lại cache ảnh giữa các lần mở app (chỉ tự dọn rác crash/telemetry và chỉ xả cache khi vượt 200 MB hoặc khi bạn chủ động bấm Dọn dung lượng), và chỉ chạy `EmptyWorkingSet` định kỳ khi cửa sổ đang ẩn để tránh làm khựng khi đang xem ảnh.
- **Tích hợp sẵn bộ chặn quảng cáo Zalo (`adtima`, `ads.zalo.me`, banner tải PC)** kèm công tắc bật/tắt dưới khay hệ thống.
- **Tự động cập nhật 1 click từ GitHub Releases:** Mỗi bản (`zalo-lite.exe` và `social-lite.exe`) tự kiểm tra và chỉ tải đúng file thực thi của chính mình, thay thế nóng không mất đăng nhập.
- **Tách biệt hoàn toàn khi chạy song song:** Riêng biệt `UserData` (`%LOCALAPPDATA%\ZaloLite` vs `%LOCALAPPDATA%\SocialLite`), Mutex Single Instance, phím tắt (`Alt + Z` vs `Alt + X`), mục tự khởi động Windows và script cài/gỡ.

---

## 📥 Cách cài đặt & sử dụng

### Cách 1: Tải bản dựng sẵn (Nhanh nhất — Không cần cài Rust)

1. Vào trang [**Releases mới nhất**](https://github.com/Longdev1701/Zalo_lite_save_ram/releases/latest) (hoặc bấm trực tiếp link tải ở bảng đầu trang).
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
| `Ctrl + 1 / 2 / 3 / 4` | Social Lite | Mở / chuyển nhanh giữa Zalo / YouTube / Messenger / Facebook |
| `Ctrl + Shift + M` | Social Lite | Mở Messenger ở chế độ cửa sổ chat gọn nhẹ; dùng lại tab hiện tại, không tải lại cuộc trò chuyện |
| Logo quạt góc trên Sidebar | Social Lite | Đóng / mở ngăn kéo danh sách 4 ứng dụng |
| Chuột phải tab trên Sidebar | Social Lite | Đóng hoàn toàn tab đó về 0 MB RAM ngay lập tức |
| Nút `🛡️` trên Sidebar | Social Lite | Bật / tắt nhanh chặn quảng cáo & xem số quảng cáo đã chặn |
| Nút `⟳` trên Sidebar hoặc `F5` | Social Lite | Tải lại tab hiện tại; với YouTube/Facebook sẽ lấy nội dung mới |
| Nút `🌙` / `RAM` trên Sidebar | Social Lite | Cho các tab đang ẩn đi ngủ & giải phóng RAM ngay |
| Nút `🗑️` trên Sidebar | Social Lite | Dọn an toàn dung lượng ổ đĩa 1 click (giữ nguyên đăng nhập & chat) |
| Bấm nút đóng (`X`) | Cả 2 bản | Ẩn xuống khay hệ thống & tối ưu RAM (giữ nhạc nền YouTube nếu bật) |
| Chuột phải icon khay hệ thống | Cả 2 bản | Chuyển nhanh app, đóng hết tab ẩn về 0 MB, bật/tắt nhạc nền YouTube, bật/tắt AdBlock, tắt tiếng, dọn RAM/ổ đĩa, tự cập nhật GitHub, tự khởi động cùng Windows |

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
│   ├── lite-core/                     # Lõi dùng chung: Win32 tray, RAM/Disk clean, NTFS, AdBlock, WinHTTP updater
│   ├── zalo-lite/                     # Binary #1 -> zalo-lite.exe (chỉ Zalo)
│   └── social-lite/                   # Binary #2 -> social-lite.exe (Native Win32/GDI+ UI + 4 nền tảng)
│       └── assets/                    # Icon PNG nhúng sẵn cho Native Sidebar & Welcome Launcher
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
  - Chuyển sang Cargo Workspace, ra mắt bản All-in-One **`social-lite.exe`** (Zalo + YouTube + Messenger + Facebook) độc lập hoàn toàn với `zalo-lite.exe`.
  - **Native Win32 + GDI+ Sidebar & Màn hình chào:** Loại bỏ tiến trình `WebView2: about:blank` (~22 MB), mở app ở trạng thái **0/4 tab (0 MB WebView2)** và chỉ nạp nền tảng khi người dùng nhấn vào.
  - **Vòng đời tab Smart On-Demand:** Bảo vệ nhạc nền YouTube (`IsDocumentPlayingAudio`), giữ nguyên đoạn chat & thông báo Zalo/Messenger khi đã bật; Facebook tự ngủ sau 2 phút để giảm RAM nhưng không tải lại toàn bộ trang khi quay lại. YouTube đã dừng nhạc tự hủy về 0 MB sau 5 phút; các tab khác có thể đóng thủ công, dọn ổ đĩa an toàn 1 click không hộp thoại.
  - **Chặn quảng cáo gốc (Native AdBlock Engine):** Chặn quảng cáo tầng mạng WebView2 + lọc quảng cáo YouTube, bài tài trợ Facebook/Messenger, banner Zalo kèm nút Khiên bật/tắt 1 click.
  - **Tối ưu Zalo Lite & độ ổn định:** Nâng tốc độ tải ảnh Zalo (cache 40 MB, giữ cache giữa các lần mở, chỉ xả RAM khi ẩn), chống re-entrancy khi đổi tab nhanh và vá triệt để lỗi crash khi thu nhỏ cửa sổ xuống taskbar.
- **`v1.2.1`**: Hoàn thiện tài liệu hướng dẫn cập nhật tự động & xác minh tự nâng cấp từ `v1.2.0`.
- **`v1.2.0`**: Tích hợp tự kiểm tra & tự cập nhật 1 click từ GitHub Releases (WinHTTP + thay thế nóng) và `update.bat`.
- **`v1.1.0`**: Tối ưu dung lượng ổ đĩa, dọn dung lượng 2 chế độ, nén NTFS, chặn link ngoài, click 1 lần khay hệ thống.
- **`v1.0.0`**: Bản phát hành đầu tiên (Native Rust + WebView2, dọn RAM, Single Instance, `Alt + Z`).

---

## 🔒 Quyền riêng tư & Dữ liệu

- Ứng dụng chỉ tải trực tiếp các trang web chính thức (`chat.zalo.me`, `youtube.com`, `messenger.com`, `facebook.com`) thông qua Microsoft Edge WebView2.
- Dữ liệu phiên đăng nhập và cache lưu hoàn toàn cục bộ tại `%LOCALAPPDATA%\ZaloLite\UserData` và `%LOCALAPPDATA%\SocialLite\UserData`, không gửi bất kỳ dữ liệu nào về máy chủ bên thứ ba.
- Mã nguồn công khai 100%, biên dịch tự động minh bạch bằng GitHub Actions kèm `SHA256SUMS.txt` để đối chiếu toàn vẹn (nếu Windows SmartScreen hiện cảnh báo cho bản mới chưa ký số, chọn **More info → Run anyway** sau khi kiểm tra SHA-256).

---

## 📄 Giấy phép

Phát hành theo giấy phép [MIT License](LICENSE). Dự án độc lập phục vụ mục đích học tập & tối ưu tài nguyên, không liên kết chính thức với Zalo/VNG, Google/YouTube hay Meta/Facebook.
