use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use lite_core::to_wide;
use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, IntersectClipRect, InvalidateRect, RestoreDC, SaveDC,
    SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_SWISS, FW_BOLD,
    FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    ColorAdjustTypeBitmap, ColorMatrix, ColorMatrixFlagsDefault, CombineModeIntersect,
    CombineModeReplace, FillModeWinding, GdipAddPathArc, GdipAddPathLine, GdipClosePathFigure,
    GdipCreateBitmapFromStream, GdipCreateFromHDC, GdipCreateImageAttributes,
    GdipCreateLineBrushFromRect, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill,
    GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDisposeImageAttributes,
    GdipDrawArc, GdipDrawImageRectRect, GdipDrawLine, GdipDrawLines, GdipDrawPath, GdipFillEllipse,
    GdipFillPath, GdipFillRectangle, GdipResetClip, GdipResetWorldTransform, GdipRestoreGraphics,
    GdipRotateWorldTransform, GdipSaveGraphics, GdipSetClipPath, GdipSetClipRectI,
    GdipSetImageAttributesColorMatrix, GdipSetInterpolationMode, GdipSetPenEndCap,
    GdipSetPenLineJoin, GdipSetPenStartCap, GdipSetSmoothingMode, GdipTranslateWorldTransform,
    GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBitmap, GpBrush, GpGraphics, GpImage,
    GpImageAttributes, GpPath, GpPen, InterpolationModeHighQualityBicubic, LineCapRound,
    LineJoinRound, LinearGradientModeVertical, MatrixOrderPrepend, PointF, RectF,
    SmoothingModeAntiAlias, UnitPixel, WrapModeTileFlipXY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_POP, TTM_SETMAXTIPWIDTH,
    TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_F5, VK_MENU, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::SHCreateMemStream;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, KillTimer, LoadCursorW, MoveWindow,
    RegisterClassExW, SendMessageW, SetCursor, SetTimer, ShowWindow, SystemParametersInfoW,
    CS_HREDRAW, CS_VREDRAW, IDC_ARROW, IDC_HAND, SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_SHOW,
    WM_CAPTURECHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_CHILD,
    WS_CLIPSIBLINGS, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::apps::AppId;
use crate::UserEvent;

pub const SIDEBAR_LOGICAL_WIDTH: f64 = 58.0;

// ============================================================================
// Embedded Exact Logos (pre-converted from Icon/ + circular 4-blade rotor)
// ============================================================================

const ICON_ZALO_PNG: &[u8] = include_bytes!("../assets/zalo.png");
const ICON_YOUTUBE_PNG: &[u8] = include_bytes!("../assets/youtube.png");
const ICON_MESSENGER_PNG: &[u8] = include_bytes!("../assets/messenger.png");
const ICON_FACEBOOK_PNG: &[u8] = include_bytes!("../assets/facebook.png");
const ICON_TELEGRAM_PNG: &[u8] = include_bytes!("../assets/telegram.png");
const ICON_INSTAGRAM_PNG: &[u8] = include_bytes!("../assets/instagram.png");
const ICON_GEMINI_PNG: &[u8] = include_bytes!("../assets/gemini.png");
const ICON_SHEETS_PNG: &[u8] = include_bytes!("../assets/sheets.png");
const ICON_HUB_BLADES_PNG: &[u8] = include_bytes!("../assets/hub_blades.png");

const ASSET_PIXEL_SIZE: f32 = 128.0;

// ============================================================================
// Rules 1-4: Unfold & Stagger Animation Engine (cubic-bezier(0.22, 1, 0.36, 1))
// ============================================================================

pub const UNFOLD_ITEM_DURATION_MS: f32 = 280.0;
pub const UNFOLD_PANEL_DURATION_MS: f32 = 240.0;
pub const UNFOLD_STAGGER_STEP_MS: f32 = 32.0;
pub const UNFOLD_STAGGER_MAX_INDEX: usize = 8;
pub const UNFOLD_OFFSET_Y_PX: f32 = -10.0;
pub const UNFOLD_ITEM_START_SCALE: f32 = 0.985;
pub const UNFOLD_PANEL_START_SCALE_Y: f32 = 0.98;

const TIMER_SIDEBAR_ANIM: usize = 101;
const TIMER_WELCOME_ANIM: usize = 102;
const ANIM_FRAME_MS: u32 = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnfoldItemSample {
    pub opacity: f32,
    pub offset_y: f32,
    pub scale: f32,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnfoldPanelSample {
    pub opacity: f32,
    pub offset_y: f32,
    pub scale_y: f32,
    pub done: bool,
}

/// Exact CSS `cubic-bezier(0.22, 1, 0.36, 1)` easing curve evaluator.
/// Solves `B_x(u) = t` via Newton-Raphson with bisection fallback and returns `B_y(u)`.
pub fn eval_unfold_cubic_bezier(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }

    const X1: f32 = 0.22;
    const Y1: f32 = 1.0;
    const X2: f32 = 0.36;
    const Y2: f32 = 1.0;

    #[inline]
    fn sample_curve(a: f32, b: f32, u: f32) -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * a + 3.0 * inv * u * u * b + u * u * u
    }

    #[inline]
    fn sample_deriv(a: f32, b: f32, u: f32) -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * a + 6.0 * inv * u * (b - a) + 3.0 * u * u * (1.0 - b)
    }

    let mut u = x;
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let err = sample_curve(X1, X2, u) - x;
        if err.abs() < 1e-5 {
            break;
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let d = sample_deriv(X1, X2, u);
        if d.abs() > 1e-5 {
            let next = u - err / d;
            u = if next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        } else {
            u = 0.5 * (lo + hi);
        }
    }

    sample_curve(Y1, Y2, u).clamp(0.0, 1.0)
}

/// Rule 2: Stagger delay `min(idx, 8) * 32ms` (capped at `256ms`).
#[inline]
pub fn unfold_stagger_delay_ms(idx: usize) -> f32 {
    (idx.min(UNFOLD_STAGGER_MAX_INDEX) as f32) * UNFOLD_STAGGER_STEP_MS
}

/// Rule 1 & 2: Samples `unfoldItem` (`280ms`, `opacity 0->1`, `y -10->0`, `scale 0.985->1`)
/// with stagger delay `min(idx, 8) * 32ms` and reduced-motion bypass.
pub fn sample_unfold_item(elapsed_ms: f32, idx: usize, reduced_motion: bool) -> UnfoldItemSample {
    if reduced_motion {
        return UnfoldItemSample {
            opacity: 1.0,
            offset_y: 0.0,
            scale: 1.0,
            done: true,
        };
    }

    let delay = unfold_stagger_delay_ms(idx);
    if elapsed_ms <= delay {
        return UnfoldItemSample {
            opacity: 0.0,
            offset_y: UNFOLD_OFFSET_Y_PX,
            scale: UNFOLD_ITEM_START_SCALE,
            done: false,
        };
    }

    let raw = ((elapsed_ms - delay) / UNFOLD_ITEM_DURATION_MS).clamp(0.0, 1.0);
    let eased = eval_unfold_cubic_bezier(raw);
    UnfoldItemSample {
        opacity: eased,
        offset_y: UNFOLD_OFFSET_Y_PX * (1.0 - eased),
        scale: UNFOLD_ITEM_START_SCALE + (1.0 - UNFOLD_ITEM_START_SCALE) * eased,
        done: raw >= 1.0,
    }
}

/// Rule 1: Samples `unfoldPanel` (`240ms`, `opacity 0->1`, `y -10->0`, `scaleY 0.98->1`)
/// with reduced-motion bypass.
pub fn sample_unfold_panel(elapsed_ms: f32, reduced_motion: bool) -> UnfoldPanelSample {
    if reduced_motion {
        return UnfoldPanelSample {
            opacity: 1.0,
            offset_y: 0.0,
            scale_y: 1.0,
            done: true,
        };
    }

    let raw = (elapsed_ms.max(0.0) / UNFOLD_PANEL_DURATION_MS).clamp(0.0, 1.0);
    let eased = eval_unfold_cubic_bezier(raw);
    UnfoldPanelSample {
        opacity: eased,
        offset_y: UNFOLD_OFFSET_Y_PX * (1.0 - eased),
        scale_y: UNFOLD_PANEL_START_SCALE_Y + (1.0 - UNFOLD_PANEL_START_SCALE_Y) * eased,
        done: raw >= 1.0,
    }
}

/// Native Windows equivalent of CSS `@media (prefers-reduced-motion: reduce)`.
pub fn prefers_reduced_motion() -> bool {
    let mut anim_enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut anim_enabled as *mut i32).cast::<c_void>(),
            0,
        )
    };
    ok != 0 && anim_enabled == 0
}

/// Rule 3: Stateful unfold & 4-blade fan rotor controller.
/// Increments `open_key` on every `false -> true` transition or explicit replay so the
/// panel and staggered items always replay from the top (`t = 0`).
struct SidebarAnimState {
    drawer_open: bool,
    open_key: u64,
    unfold_started_at: Instant,
    fan_angle_deg: f32,
    fan_speed_deg_per_frame: f32,
    last_tick: Instant,
}

impl SidebarAnimState {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            drawer_open: true,
            open_key: 1,
            unfold_started_at: now,
            fan_angle_deg: 0.0,
            fan_speed_deg_per_frame: 0.0,
            last_tick: now,
        }
    }

    fn toggle_drawer(&mut self) -> bool {
        self.drawer_open = !self.drawer_open;
        if self.drawer_open {
            self.open_key = self.open_key.wrapping_add(1);
            self.unfold_started_at = Instant::now();
        }
        // Subtle spin impulse on the 4-blade hub when clicked
        self.fan_speed_deg_per_frame = (self.fan_speed_deg_per_frame + 11.0).min(18.0);
        self.last_tick = Instant::now();
        self.drawer_open
    }

    fn ensure_open(&mut self) -> bool {
        if !self.drawer_open {
            self.drawer_open = true;
            self.open_key = self.open_key.wrapping_add(1);
            self.unfold_started_at = Instant::now();
            self.last_tick = Instant::now();
            return true;
        }
        false
    }

    fn replay_unfold(&mut self) {
        self.drawer_open = true;
        self.open_key = self.open_key.wrapping_add(1);
        self.unfold_started_at = Instant::now();
        self.fan_speed_deg_per_frame = self.fan_speed_deg_per_frame.max(8.5);
        self.last_tick = Instant::now();
    }

    fn elapsed_ms(&self) -> f32 {
        self.unfold_started_at.elapsed().as_secs_f32() * 1000.0
    }

    fn unfold_active(&self, reduced_motion: bool) -> bool {
        if reduced_motion || !self.drawer_open {
            return false;
        }
        let max_ms = unfold_stagger_delay_ms(AppId::COUNT - 1) + UNFOLD_ITEM_DURATION_MS;
        self.elapsed_ms() < max_ms
    }

    fn step_fan(&mut self, fan_hovered: bool, reduced_motion: bool) -> bool {
        let now = Instant::now();
        let dt = (now.duration_since(self.last_tick).as_secs_f32() * 60.0).clamp(0.2, 2.5);
        self.last_tick = now;

        if reduced_motion {
            self.fan_speed_deg_per_frame = 0.0;
            return false;
        }

        let target = if fan_hovered { 7.5 } else { 0.0 };
        let accel = if target > self.fan_speed_deg_per_frame {
            0.12
        } else {
            0.055
        };
        self.fan_speed_deg_per_frame += (target - self.fan_speed_deg_per_frame) * accel * dt;

        if self.fan_speed_deg_per_frame.abs() < 0.06 && !fan_hovered {
            self.fan_speed_deg_per_frame = 0.0;
            return false;
        }

        self.fan_angle_deg = (self.fan_angle_deg + self.fan_speed_deg_per_frame * dt) % 360.0;
        true
    }
}

struct WelcomeAnimState {
    replay_seq: u64,
    started_at: Instant,
}

impl WelcomeAnimState {
    fn new() -> Self {
        Self {
            replay_seq: 1,
            started_at: Instant::now(),
        }
    }

    fn replay(&mut self) {
        self.replay_seq = self.replay_seq.wrapping_add(1);
        self.started_at = Instant::now();
    }

    fn elapsed_ms(&self) -> f32 {
        self.started_at.elapsed().as_secs_f32() * 1000.0
    }

    fn is_active(&self, reduced_motion: bool) -> bool {
        if reduced_motion {
            return false;
        }
        let max_ms = unfold_stagger_delay_ms(AppId::COUNT) + UNFOLD_ITEM_DURATION_MS;
        self.elapsed_ms() < max_ms
    }
}

// ============================================================================
// Cached GDI+ Brand Bitmaps (loaded once from embedded PNGs -> 0 disk I/O)
// ============================================================================

struct BrandBitmaps {
    apps: [usize; AppId::COUNT],
    hub_blades: usize,
    // Keep memory streams alive for the lifetime of GDI+ GpBitmap handles (per Win32 GDI+ contract)
    _streams: [usize; AppId::COUNT + 1],
}

impl BrandBitmaps {
    unsafe fn load_from_bytes(bytes: &[u8]) -> (usize, usize) {
        let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
        if stream.is_null() {
            return (0, 0);
        }
        let mut bmp: *mut GpBitmap = null_mut();
        let status = GdipCreateBitmapFromStream(stream, &mut bmp);
        if status == 0 && !bmp.is_null() {
            (bmp as usize, stream as usize)
        } else {
            (0, stream as usize)
        }
    }

    unsafe fn init() -> Self {
        let (zalo, s0) = Self::load_from_bytes(ICON_ZALO_PNG);
        let (yt, s1) = Self::load_from_bytes(ICON_YOUTUBE_PNG);
        let (msg, s2) = Self::load_from_bytes(ICON_MESSENGER_PNG);
        let (fb, s3) = Self::load_from_bytes(ICON_FACEBOOK_PNG);
        let (tg, s4) = Self::load_from_bytes(ICON_TELEGRAM_PNG);
        let (ig, s5) = Self::load_from_bytes(ICON_INSTAGRAM_PNG);
        let (gem, s6) = Self::load_from_bytes(ICON_GEMINI_PNG);
        let (sheets, s7) = Self::load_from_bytes(ICON_SHEETS_PNG);
        let (hub, s8) = Self::load_from_bytes(ICON_HUB_BLADES_PNG);
        Self {
            apps: [zalo, yt, msg, fb, tg, ig, gem, sheets],
            hub_blades: hub,
            _streams: [s0, s1, s2, s3, s4, s5, s6, s7, s8],
        }
    }

    fn app_bmp(&self, app: AppId) -> *mut GpBitmap {
        self.apps[app.index()] as *mut GpBitmap
    }

    fn hub_blades_bmp(&self) -> *mut GpBitmap {
        self.hub_blades as *mut GpBitmap
    }
}

static BRAND_BITMAPS: OnceLock<BrandBitmaps> = OnceLock::new();

fn brand_bitmaps() -> Option<&'static BrandBitmaps> {
    BRAND_BITMAPS.get()
}

// ============================================================================
// Public Sidebar Types & Layout
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarAction {
    AppLauncher,
    App(AppId),
    Reload,
    OpenExternal,
    Mute,
    AdBlock,
    Sleep,
    ThemeToggle,
    DiskClean,
    TrimRam,
}

#[derive(Debug, Clone, Copy)]
pub struct HitRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl HitRect {
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn intersect_vertical(self, min_y: i32, max_y: i32) -> Option<Self> {
        let top = self.y.max(min_y);
        let bottom = (self.y + self.h).min(max_y);
        if bottom > top {
            Some(Self {
                x: self.x,
                y: top,
                w: self.w,
                h: bottom - top,
            })
        } else {
            None
        }
    }

    fn to_win_rect(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SidebarItem {
    pub action: SidebarAction,
    pub rect: HitRect,
}

#[derive(Debug, Clone, Copy)]
pub struct SidebarViewport {
    pub top: i32,
    pub bottom: i32,
    pub content_h: i32,
    pub max_scroll: i32,
    pub scroll_y: i32,
}

#[derive(Debug, Clone)]
pub struct SidebarLayout {
    pub items: Vec<SidebarItem>,
    pub apps_viewport: SidebarViewport,
}

#[derive(Debug, Clone, Copy)]
pub struct WelcomeCard {
    pub app: AppId,
    pub rect: HitRect,
    pub vertical_layout: bool,
}

/// Snapshot of live Hub state painted by the Native Win32 Sidebar & Welcome Launcher.
#[derive(Clone)]
pub struct NativeUiSnapshot {
    pub active: Option<AppId>,
    pub loaded: [bool; AppId::COUNT],
    pub sleeping: [bool; AppId::COUNT],
    pub audio: [bool; AppId::COUNT],
    pub unread: [u32; AppId::COUNT],
    pub active_muted: bool,
    pub adblock_enabled: bool,
    pub blocked_count: u64,
    pub ram_mb: f64,
    pub scale: f32,
    pub light_theme: bool,
}

impl Default for NativeUiSnapshot {
    fn default() -> Self {
        Self {
            active: None,
            loaded: [false; AppId::COUNT],
            sleeping: [false; AppId::COUNT],
            audio: [false; AppId::COUNT],
            unread: [0; AppId::COUNT],
            active_muted: false,
            adblock_enabled: true,
            blocked_count: 0,
            ram_mb: 0.0,
            scale: 1.0,
            light_theme: false,
        }
    }
}

/// RAII guard for Win32 GDI+ startup/shutdown.
pub struct GdiPlusGuard {
    token: usize,
}

impl GdiPlusGuard {
    pub fn init() -> Self {
        let mut token: usize = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        unsafe {
            let _ = GdiplusStartup(&mut token, &input, null_mut());
        }
        Self { token }
    }
}

impl Drop for GdiPlusGuard {
    fn drop(&mut self) {
        if self.token != 0 {
            unsafe {
                GdiplusShutdown(self.token);
            }
        }
    }
}

pub struct NativeChrome {
    pub sidebar_hwnd: HWND,
    pub welcome_hwnd: HWND,
    _gdip: GdiPlusGuard,
}

static UI_SNAPSHOT: OnceLock<Mutex<NativeUiSnapshot>> = OnceLock::new();
static UI_PROXY: OnceLock<EventLoopProxy<UserEvent>> = OnceLock::new();
static SIDEBAR_TOOLTIP_HWND: AtomicIsize = AtomicIsize::new(0);
static SIDEBAR_SCROLL_Y: AtomicI32 = AtomicI32::new(0);
static SIDEBAR_HOVER: Mutex<Option<SidebarAction>> = Mutex::new(None);
static SIDEBAR_PRESSED: Mutex<Option<SidebarAction>> = Mutex::new(None);
static WELCOME_HOVER: Mutex<Option<AppId>> = Mutex::new(None);
static WELCOME_PRESSED: Mutex<Option<AppId>> = Mutex::new(None);
static SIDEBAR_ANIM: OnceLock<Mutex<SidebarAnimState>> = OnceLock::new();
static WELCOME_ANIM: OnceLock<Mutex<WelcomeAnimState>> = OnceLock::new();

fn snapshot_store() -> &'static Mutex<NativeUiSnapshot> {
    UI_SNAPSHOT.get_or_init(|| Mutex::new(NativeUiSnapshot::default()))
}

fn current_snapshot() -> NativeUiSnapshot {
    snapshot_store()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

fn sidebar_anim_store() -> &'static Mutex<SidebarAnimState> {
    SIDEBAR_ANIM.get_or_init(|| Mutex::new(SidebarAnimState::new()))
}

fn welcome_anim_store() -> &'static Mutex<WelcomeAnimState> {
    WELCOME_ANIM.get_or_init(|| Mutex::new(WelcomeAnimState::new()))
}

#[inline]
const fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
const fn gdi_rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn app_accent_rgb(app: AppId) -> (u8, u8, u8) {
    match app {
        AppId::Zalo => (0, 104, 255),
        AppId::YouTube => (255, 23, 68),
        AppId::Messenger => (157, 78, 221),
        AppId::Facebook => (24, 119, 242),
        AppId::Telegram => (42, 171, 238),
        AppId::Instagram => (225, 48, 108),
        AppId::Gemini => (71, 150, 227),
        AppId::Sheets => (15, 157, 88),
    }
}

/// Computes exact physical pixel rectangles for all sidebar items plus the clipped scrollable
/// viewport for the 8 platform icons.
///
/// Guarantees ZERO overlap between app icons and bottom utility buttons at any window height
/// (down to 520px at 200% DPI): when the 8 icons exceed the available height, the app region
/// smoothly scrolls via mouse wheel and clips cleanly above the utility divider.
pub fn compute_sidebar_layout(
    width: i32,
    height: i32,
    scale: f32,
    drawer_open: bool,
    raw_scroll_y: i32,
) -> SidebarLayout {
    let s = scale.clamp(0.75, 3.0);
    let top_pad = (8.0 * s).round() as i32;
    let bottom_pad = (6.0 * s).round() as i32;

    let hub_w = (38.0 * s).round() as i32;
    let hub_h = hub_w;
    let hub_x = (width - hub_w) / 2;

    let ram_w = (46.0 * s).round() as i32;
    let ram_h = (20.0 * s).round() as i32;
    let ram_x = (width - ram_w) / 2;
    let ram_y = (height - bottom_pad - ram_h).max(top_pad + hub_h + (16.0 * s).round() as i32);

    let util_w = (36.0 * s).round() as i32;
    let util_h = (24.0 * s).round() as i32;
    let util_x = (width - util_w) / 2;
    let util_gap = (2.0 * s).round() as i32;
    let util_actions = [
        SidebarAction::DiskClean,
        SidebarAction::ThemeToggle,
        SidebarAction::Sleep,
        SidebarAction::AdBlock,
        SidebarAction::Mute,
        SidebarAction::OpenExternal,
        SidebarAction::Reload,
    ];

    let mut util_items = Vec::with_capacity(util_actions.len());
    let mut y = ram_y - util_gap - util_h;
    for action in util_actions {
        util_items.push(SidebarItem {
            action,
            rect: HitRect {
                x: util_x,
                y,
                w: util_w,
                h: util_h,
            },
        });
        y -= util_h + util_gap;
    }

    let top_util_y = util_items.last().map(|it| it.rect.y).unwrap_or(ram_y);
    let viewport_top = top_pad + hub_h + (6.0 * s).round() as i32;
    let viewport_bottom = (top_util_y - (12.0 * s).round() as i32).max(viewport_top);
    let viewport_h = (viewport_bottom - viewport_top).max(0);

    let tab_w = (36.0 * s).round() as i32;
    let tab_h = tab_w;
    let tab_x = (width - tab_w) / 2;
    let tab_gap = (5.0 * s).round() as i32;
    let inner_pad = (3.0 * s).round() as i32;

    let content_h = if drawer_open {
        inner_pad * 2 + (AppId::COUNT as i32) * tab_h + ((AppId::COUNT as i32) - 1) * tab_gap
    } else {
        0
    };
    let max_scroll = (content_h - viewport_h).max(0);
    let scroll_y = raw_scroll_y.clamp(0, max_scroll);

    let mut items = Vec::with_capacity(if drawer_open {
        AppId::COUNT + util_actions.len() + 2
    } else {
        util_actions.len() + 2
    });

    items.push(SidebarItem {
        action: SidebarAction::AppLauncher,
        rect: HitRect {
            x: hub_x,
            y: top_pad,
            w: hub_w,
            h: hub_h,
        },
    });

    if drawer_open {
        let apps_start_y = viewport_top + inner_pad - scroll_y;
        for (i, app) in AppId::ALL.into_iter().enumerate() {
            let item_y = apps_start_y + (i as i32) * (tab_h + tab_gap);
            items.push(SidebarItem {
                action: SidebarAction::App(app),
                rect: HitRect {
                    x: tab_x,
                    y: item_y,
                    w: tab_w,
                    h: tab_h,
                },
            });
        }
    }

    items.extend(util_items);
    items.push(SidebarItem {
        action: SidebarAction::TrimRam,
        rect: HitRect {
            x: ram_x,
            y: ram_y,
            w: ram_w,
            h: ram_h,
        },
    });

    SidebarLayout {
        items,
        apps_viewport: SidebarViewport {
            top: viewport_top,
            bottom: viewport_bottom,
            content_h,
            max_scroll,
            scroll_y,
        },
    }
}

fn hit_test_sidebar(layout: &SidebarLayout, px: i32, py: i32) -> Option<SidebarAction> {
    let vp = layout.apps_viewport;
    for item in &layout.items {
        let hit_rc = match item.action {
            SidebarAction::App(_) => match item.rect.intersect_vertical(vp.top, vp.bottom) {
                Some(clipped) => clipped,
                None => continue,
            },
            _ => item.rect,
        };
        if hit_rc.contains(px, py) {
            return Some(item.action);
        }
    }
    None
}

/// Computes exact physical pixel rectangles for the responsive 8-platform Welcome Launcher grid:
/// - Wide windows (>= 840 logical px): 4 columns x 2 rows (vertical Bento card layout)
/// - Narrow windows (< 840 logical px): 2 columns x 4 rows (compact horizontal card layout)
pub fn compute_welcome_cards(width: i32, height: i32, scale: f32) -> [WelcomeCard; AppId::COUNT] {
    let s = scale.clamp(0.75, 3.0);
    let pad_x = (24.0 * s).round() as i32;
    let avail_w = (width - pad_x * 2).max((260.0 * s).round() as i32);

    let wide_4x2 = avail_w >= (820.0 * s).round() as i32;
    let (cols, rows, vertical_layout) = if wide_4x2 { (4, 2, true) } else { (2, 4, false) };

    let gap = (if wide_4x2 { 14.0 } else { 10.0 } * s).round() as i32;
    let max_grid_w = (if wide_4x2 { 1060.0 } else { 680.0 } * s).round() as i32;
    let grid_w = avail_w.min(max_grid_w);
    let card_w = ((grid_w - gap * (cols - 1)) / cols).max((120.0 * s).round() as i32);

    let min_top = (if wide_4x2 { 92.0 } else { 64.0 } * s).round() as i32;
    let footer_reserve = (if wide_4x2 { 56.0 } else { 42.0 } * s).round() as i32;
    let avail_h = (height - min_top - footer_reserve).max((240.0 * s).round() as i32);

    let desired_card_h = (if wide_4x2 { 134.0 } else { 96.0 } * s).round() as i32;
    let max_fit_h = ((avail_h - gap * (rows - 1)) / rows).max((68.0 * s).round() as i32);
    let card_h = desired_card_h.min(max_fit_h);

    let total_grid_w = card_w * cols + gap * (cols - 1);
    let total_grid_h = card_h * rows + gap * (rows - 1);
    let start_x = (width - total_grid_w) / 2;
    let centered_top = (height - total_grid_h) / 2 + (8.0 * s).round() as i32;
    let start_y = centered_top.max(min_top);

    std::array::from_fn(|idx| {
        let col = (idx as i32) % cols;
        let row = (idx as i32) / cols;
        WelcomeCard {
            app: AppId::ALL[idx],
            rect: HitRect {
                x: start_x + col * (card_w + gap),
                y: start_y + row * (card_h + gap),
                w: card_w,
                h: card_h,
            },
            vertical_layout,
        }
    })
}

fn tooltip_for_action(action: SidebarAction, state: &NativeUiSnapshot, drawer_open: bool) -> String {
    match action {
        SidebarAction::AppLauncher => {
            if drawer_open {
                "Social Lite (8 nền tảng) • Bấm để thu gọn danh sách app".to_string()
            } else {
                "Social Lite (8 nền tảng) • Bấm để mở sổ danh sách app".to_string()
            }
        }
        SidebarAction::App(app) => {
            let idx = app.index();
            let loaded = state.loaded[idx];
            let sleeping = state.sleeping[idx];
            let audio = state.audio[idx];
            let shortcut = idx + 1;
            let status = if !loaded {
                "Bấm để khởi chạy (0 MB)"
            } else if audio {
                "Đang phát âm thanh nền • Chuột phải để đóng (0 MB)"
            } else if sleeping {
                "Đang ngủ tiết kiệm RAM • Bấm để đánh thức • Chuột phải để đóng (0 MB)"
            } else {
                match app {
                    AppId::Zalo | AppId::Messenger | AppId::Telegram => {
                        "Đang giữ đoạn chat & thông báo • Chuột phải để đóng (0 MB)"
                    }
                    AppId::YouTube => {
                        "Đang mở • Tự giữ khi phát nhạc • Chuột phải để đóng (0 MB)"
                    }
                    AppId::Facebook | AppId::Instagram => {
                        "Đang mở • Chặn bài tài trợ • Tự ngủ 2p, tự đóng 5p • Chuột phải đóng ngay"
                    }
                    AppId::Gemini => {
                        "Đang mở • Tự ngủ chậm 15p, không tự hủy để giữ bản nháp • Chuột phải đóng"
                    }
                    AppId::Sheets => {
                        "Đang mở • Không tự hủy để tránh mất dữ liệu • Chuột phải để đóng (0 MB)"
                    }
                }
            };
            format!("{} (Ctrl+{}) • {}", app.name(), shortcut, status)
        }
        SidebarAction::Reload => {
            "Tải lại tab hiện tại (F5) • Chuột phải: Quay lại trang trước (Alt+←)".to_string()
        }
        SidebarAction::OpenExternal => {
            "Mở trang của tab hiện tại bằng trình duyệt mặc định (hữu ích cho Google Sheets / Auth)"
                .to_string()
        }
        SidebarAction::Mute => {
            if state.active_muted {
                "Đang tắt tiếng tab hiện tại • Bấm để bật lại".to_string()
            } else {
                "Tắt / Bật tiếng tab hiện tại".to_string()
            }
        }
        SidebarAction::AdBlock => {
            if state.adblock_enabled {
                format!(
                    "Chặn quảng cáo: ĐANG BẬT (Đã chặn {}) • Bấm để tắt",
                    state.blocked_count
                )
            } else {
                "Chặn quảng cáo: ĐANG TẮT • Bấm để bật lại".to_string()
            }
        }
        SidebarAction::Sleep => "Cho các tab đang ẩn đi ngủ & giải phóng RAM ngay".to_string(),
        SidebarAction::ThemeToggle => {
            if state.light_theme {
                "Giao diện: SÁNG (Airbnb Tactile) • Bấm để chuyển sang TỐI".to_string()
            } else {
                "Giao diện: TỐI • Bấm để chuyển sang SÁNG (Airbnb Tactile)".to_string()
            }
        }
        SidebarAction::DiskClean => "Dọn dung lượng ổ đĩa (Giữ nguyên đăng nhập & chat)".to_string(),
        SidebarAction::TrimRam => format!(
            "Tổng RAM hiện tại: {:.1} MB • Bấm để giải phóng RAM ngay",
            state.ram_mb
        ),
    }
}

unsafe fn start_sidebar_anim_timer(hwnd: HWND) {
    if !hwnd.is_null() {
        SetTimer(hwnd, TIMER_SIDEBAR_ANIM, ANIM_FRAME_MS, None);
    }
}

unsafe fn start_welcome_anim_timer(hwnd: HWND) {
    if !hwnd.is_null() {
        SetTimer(hwnd, TIMER_WELCOME_ANIM, ANIM_FRAME_MS, None);
    }
}

impl NativeChrome {
    pub fn create(parent: HWND, proxy: EventLoopProxy<UserEvent>) -> Self {
        let gdip = GdiPlusGuard::init();
        let _ = BRAND_BITMAPS.get_or_init(|| unsafe { BrandBitmaps::init() });
        let _ = UI_PROXY.set(proxy);

        unsafe {
            let hinst = GetModuleHandleW(null());
            let arrow = LoadCursorW(null_mut(), IDC_ARROW);

            let sidebar_cls_name = to_wide("SocialLiteNativeSidebar");
            let mut sidebar_wc: WNDCLASSEXW = zeroed();
            sidebar_wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
            sidebar_wc.style = CS_HREDRAW | CS_VREDRAW;
            sidebar_wc.lpfnWndProc = Some(sidebar_wndproc);
            sidebar_wc.hInstance = hinst;
            sidebar_wc.hCursor = arrow;
            sidebar_wc.lpszClassName = sidebar_cls_name.as_ptr();
            RegisterClassExW(&sidebar_wc);

            let welcome_cls_name = to_wide("SocialLiteNativeWelcome");
            let mut welcome_wc: WNDCLASSEXW = zeroed();
            welcome_wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
            welcome_wc.style = CS_HREDRAW | CS_VREDRAW;
            welcome_wc.lpfnWndProc = Some(welcome_wndproc);
            welcome_wc.hInstance = hinst;
            welcome_wc.hCursor = arrow;
            welcome_wc.lpszClassName = welcome_cls_name.as_ptr();
            RegisterClassExW(&welcome_wc);

            let sidebar_hwnd = CreateWindowExW(
                0,
                sidebar_cls_name.as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                58,
                600,
                parent,
                null_mut(),
                hinst,
                null(),
            );

            let welcome_hwnd = CreateWindowExW(
                0,
                welcome_cls_name.as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                58,
                0,
                800,
                600,
                parent,
                null_mut(),
                hinst,
                null(),
            );

            if !sidebar_hwnd.is_null() {
                let tip_hwnd = CreateWindowExW(
                    WS_EX_TOPMOST,
                    TOOLTIPS_CLASSW,
                    null(),
                    WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
                    0,
                    0,
                    0,
                    0,
                    sidebar_hwnd,
                    null_mut(),
                    hinst,
                    null(),
                );
                if !tip_hwnd.is_null() {
                    SIDEBAR_TOOLTIP_HWND.store(tip_hwnd as isize, Ordering::Relaxed);
                    SendMessageW(tip_hwnd, TTM_SETMAXTIPWIDTH, 0, 360);
                    let mut empty_tip = to_wide("");
                    let mut ti: TTTOOLINFOW = zeroed();
                    ti.cbSize = (size_of::<TTTOOLINFOW>() - size_of::<*mut c_void>()) as u32;
                    ti.uFlags = TTF_SUBCLASS | TTF_IDISHWND;
                    ti.hwnd = sidebar_hwnd;
                    ti.uId = sidebar_hwnd as usize;
                    ti.lpszText = empty_tip.as_mut_ptr();
                    SendMessageW(
                        tip_hwnd,
                        TTM_ADDTOOLW,
                        0,
                        &ti as *const TTTOOLINFOW as LPARAM,
                    );
                }
            }

            Self {
                sidebar_hwnd,
                welcome_hwnd,
                _gdip: gdip,
            }
        }
    }

    /// Replays the top-down staggered unfold animation (`openKey++`) on both the Sidebar app list
    /// and Welcome Launcher cards (called when opening Social Lite or restoring from tray).
    pub fn trigger_unfold_replay(&self) {
        if let Ok(mut anim) = sidebar_anim_store().lock() {
            anim.replay_unfold();
        }
        if let Ok(mut w_anim) = welcome_anim_store().lock() {
            w_anim.replay();
        }
        unsafe {
            start_sidebar_anim_timer(self.sidebar_hwnd);
            start_welcome_anim_timer(self.welcome_hwnd);
            if !self.sidebar_hwnd.is_null() {
                InvalidateRect(self.sidebar_hwnd, null(), 0);
            }
            if !self.welcome_hwnd.is_null() {
                InvalidateRect(self.welcome_hwnd, null(), 0);
            }
        }
    }

    /// Ensures the sidebar app drawer is unfolded and scrolled so `target` is visible when
    /// switching tabs via keyboard (`Ctrl+1..8`) or tray menu.
    pub fn ensure_drawer_open_for(&self, target: AppId) {
        let reopened = sidebar_anim_store()
            .lock()
            .map(|mut anim| anim.ensure_open())
            .unwrap_or(false);

        if !self.sidebar_hwnd.is_null() {
            let mut rc: RECT = unsafe { zeroed() };
            unsafe {
                let _ = GetClientRect(self.sidebar_hwnd, &mut rc);
            }
            let state = current_snapshot();
            let cur_scroll = SIDEBAR_SCROLL_Y.load(Ordering::Relaxed);
            let layout = compute_sidebar_layout(
                (rc.right - rc.left).max(1),
                (rc.bottom - rc.top).max(1),
                state.scale,
                true,
                cur_scroll,
            );
            let vp = layout.apps_viewport;
            if let Some(it) = layout
                .items
                .iter()
                .find(|it| it.action == SidebarAction::App(target))
            {
                let mut next_scroll = vp.scroll_y;
                if it.rect.y < vp.top {
                    next_scroll = (next_scroll - (vp.top - it.rect.y)).clamp(0, vp.max_scroll);
                } else if it.rect.y + it.rect.h > vp.bottom {
                    next_scroll = (next_scroll + (it.rect.y + it.rect.h - vp.bottom))
                        .clamp(0, vp.max_scroll);
                }
                if next_scroll != cur_scroll {
                    SIDEBAR_SCROLL_Y.store(next_scroll, Ordering::Relaxed);
                }
            }
        }

        if reopened {
            unsafe {
                start_sidebar_anim_timer(self.sidebar_hwnd);
                if !self.sidebar_hwnd.is_null() {
                    InvalidateRect(self.sidebar_hwnd, null(), 0);
                }
            }
        }
    }

    pub fn update_state(&self, snapshot: NativeUiSnapshot) {
        if let Ok(mut guard) = snapshot_store().lock() {
            *guard = snapshot;
        }
        unsafe {
            if !self.sidebar_hwnd.is_null() {
                InvalidateRect(self.sidebar_hwnd, null(), 0);
            }
            if !self.welcome_hwnd.is_null() {
                InvalidateRect(self.welcome_hwnd, null(), 0);
            }
        }
    }

    pub fn apply_layout(
        &self,
        sidebar_w: i32,
        total_w: i32,
        total_h: i32,
        fullscreen: bool,
        show_welcome: bool,
    ) {
        unsafe {
            if !self.sidebar_hwnd.is_null() {
                if fullscreen {
                    ShowWindow(self.sidebar_hwnd, SW_HIDE);
                } else {
                    MoveWindow(self.sidebar_hwnd, 0, 0, sidebar_w, total_h, 1);
                    ShowWindow(self.sidebar_hwnd, SW_SHOW);
                    InvalidateRect(self.sidebar_hwnd, null(), 0);
                }
            }

            if !self.welcome_hwnd.is_null() {
                if fullscreen || !show_welcome {
                    ShowWindow(self.welcome_hwnd, SW_HIDE);
                } else {
                    let content_w = (total_w - sidebar_w).max(1);
                    MoveWindow(self.welcome_hwnd, sidebar_w, 0, content_w, total_h, 1);
                    ShowWindow(self.welcome_hwnd, SW_SHOW);
                    InvalidateRect(self.welcome_hwnd, null(), 0);
                }
            }
        }
    }
}

fn update_sidebar_tooltip(sidebar_hwnd: HWND, text: &str) {
    let tip_hwnd = SIDEBAR_TOOLTIP_HWND.load(Ordering::Relaxed) as HWND;
    if tip_hwnd.is_null() {
        return;
    }
    unsafe {
        if text.is_empty() {
            SendMessageW(tip_hwnd, TTM_POP, 0, 0);
        }
        let mut wide = to_wide(text);
        let mut ti: TTTOOLINFOW = zeroed();
        ti.cbSize = (size_of::<TTTOOLINFOW>() - size_of::<*mut c_void>()) as u32;
        ti.hwnd = sidebar_hwnd;
        ti.uId = sidebar_hwnd as usize;
        ti.lpszText = wide.as_mut_ptr();
        SendMessageW(
            tip_hwnd,
            TTM_UPDATETIPTEXTW,
            0,
            &ti as *const TTTOOLINFOW as LPARAM,
        );
    }
}

fn handle_common_keydown(wparam: WPARAM) -> bool {
    let vk = wparam as u32;
    let ctrl_down = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
    let shift_down = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
    let alt_down = unsafe { GetKeyState(VK_MENU as i32) } < 0;
    if ctrl_down && !shift_down && !alt_down && (0x31..=0x38).contains(&vk) {
        if let Some(&target) = AppId::ALL.get((vk - 0x31) as usize) {
            crate::request_tab_switch(target);
            return true;
        }
    }
    if vk == VK_F5 as u32 {
        if let Some(proxy) = UI_PROXY.get() {
            let _ = proxy.send_event(UserEvent::ReloadActiveTab);
            return true;
        }
    }
    false
}

#[inline]
fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let raw = lparam as u32;
    let x = (raw & 0xFFFF) as i16 as i32;
    let y = ((raw >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

fn current_drawer_open() -> bool {
    sidebar_anim_store()
        .lock()
        .map(|g| g.drawer_open)
        .unwrap_or(true)
}

unsafe extern "system" fn sidebar_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let hovering = SIDEBAR_HOVER.lock().ok().and_then(|g| *g).is_some();
            let cursor = LoadCursorW(null_mut(), if hovering { IDC_HAND } else { IDC_ARROW });
            SetCursor(cursor);
            1
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as u16 as i16 as i32;
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let drawer_open = current_drawer_open();
            let cur = SIDEBAR_SCROLL_Y.load(Ordering::Relaxed);
            let layout = compute_sidebar_layout(
                rc.right - rc.left,
                rc.bottom - rc.top,
                state.scale,
                drawer_open,
                cur,
            );
            if layout.apps_viewport.max_scroll > 0 {
                let step = ((36.0 * state.scale.clamp(0.75, 3.0)).round() as i32).max(20);
                let next = if delta > 0 { cur - step } else { cur + step }
                    .clamp(0, layout.apps_viewport.max_scroll);
                if next != cur {
                    SIDEBAR_SCROLL_Y.store(next, Ordering::Relaxed);
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_SIDEBAR_ANIM {
                let reduced = prefers_reduced_motion();
                let fan_hovered = SIDEBAR_HOVER
                    .lock()
                    .ok()
                    .and_then(|g| *g)
                    == Some(SidebarAction::AppLauncher);

                let keep_running = sidebar_anim_store()
                    .lock()
                    .map(|mut anim| {
                        let spinning = anim.step_fan(fan_hovered, reduced);
                        let unfolding = anim.unfold_active(reduced);
                        spinning || unfolding
                    })
                    .unwrap_or(false);

                InvalidateRect(hwnd, null(), 0);
                if !keep_running {
                    KillTimer(hwnd, TIMER_SIDEBAR_ANIM);
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            let mut tme: TRACKMOUSEEVENT = zeroed();
            tme.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
            tme.dwFlags = TME_LEAVE;
            tme.hwndTrack = hwnd;
            TrackMouseEvent(&mut tme);

            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let drawer_open = current_drawer_open();
            let cur_scroll = SIDEBAR_SCROLL_Y.load(Ordering::Relaxed);
            let layout = compute_sidebar_layout(
                rc.right - rc.left,
                rc.bottom - rc.top,
                state.scale,
                drawer_open,
                cur_scroll,
            );
            let hit = hit_test_sidebar(&layout, px, py);

            let changed = if let Ok(mut guard) = SIDEBAR_HOVER.lock() {
                if *guard != hit {
                    *guard = hit;
                    true
                } else {
                    false
                }
            } else {
                false
            };

            if hit == Some(SidebarAction::AppLauncher) {
                if let Ok(mut anim) = sidebar_anim_store().lock() {
                    anim.last_tick = Instant::now();
                }
                start_sidebar_anim_timer(hwnd);
            }

            if changed {
                InvalidateRect(hwnd, null(), 0);
                if let Some(action) = hit {
                    update_sidebar_tooltip(hwnd, &tooltip_for_action(action, &state, drawer_open));
                } else {
                    update_sidebar_tooltip(hwnd, "");
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Ok(mut guard) = SIDEBAR_HOVER.lock() {
                if guard.take().is_some() {
                    InvalidateRect(hwnd, null(), 0);
                    update_sidebar_tooltip(hwnd, "");
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let drawer_open = current_drawer_open();
            let cur_scroll = SIDEBAR_SCROLL_Y.load(Ordering::Relaxed);
            let layout = compute_sidebar_layout(
                rc.right - rc.left,
                rc.bottom - rc.top,
                state.scale,
                drawer_open,
                cur_scroll,
            );
            let hit = hit_test_sidebar(&layout, px, py);
            if hit.is_some() {
                if let Ok(mut guard) = SIDEBAR_PRESSED.lock() {
                    *guard = hit;
                }
                SetCapture(hwnd);
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut guard) = SIDEBAR_PRESSED.lock() {
                if guard.take().is_some() {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let was_pressed = SIDEBAR_PRESSED
                .lock()
                .ok()
                .and_then(|mut g| g.take());
            if was_pressed.is_some() {
                ReleaseCapture();
                InvalidateRect(hwnd, null(), 0);
            }
            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let drawer_open = current_drawer_open();
            let cur_scroll = SIDEBAR_SCROLL_Y.load(Ordering::Relaxed);
            let layout = compute_sidebar_layout(
                rc.right - rc.left,
                rc.bottom - rc.top,
                state.scale,
                drawer_open,
                cur_scroll,
            );
            if let Some(action) = hit_test_sidebar(&layout, px, py) {
                match action {
                    SidebarAction::AppLauncher => {
                        let now_open = sidebar_anim_store()
                            .lock()
                            .map(|mut anim| anim.toggle_drawer())
                            .unwrap_or(true);
                        start_sidebar_anim_timer(hwnd);
                        InvalidateRect(hwnd, null(), 0);
                        update_sidebar_tooltip(
                            hwnd,
                            &tooltip_for_action(SidebarAction::AppLauncher, &state, now_open),
                        );
                    }
                    SidebarAction::App(app) => crate::request_tab_switch(app),
                    SidebarAction::Reload => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::ReloadActiveTab);
                        }
                    }
                    SidebarAction::OpenExternal => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::OpenActiveInBrowser);
                        }
                    }
                    SidebarAction::Mute => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::ToggleActiveMute);
                        }
                    }
                    SidebarAction::AdBlock => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::ToggleAdBlock);
                        }
                    }
                    SidebarAction::Sleep => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::SleepInactiveTabs);
                        }
                    }
                    SidebarAction::ThemeToggle => {
                        let mut preview_state = state.clone();
                        preview_state.light_theme = !preview_state.light_theme;
                        update_sidebar_tooltip(
                            hwnd,
                            &tooltip_for_action(
                                SidebarAction::ThemeToggle,
                                &preview_state,
                                drawer_open,
                            ),
                        );
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::ToggleUiTheme);
                        }
                    }
                    SidebarAction::DiskClean => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::CleanDiskStorage);
                        }
                    }
                    SidebarAction::TrimRam => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::TrimRamNow);
                        }
                    }
                }
            }
            0
        }
        WM_RBUTTONUP => {
            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let drawer_open = current_drawer_open();
            let cur_scroll = SIDEBAR_SCROLL_Y.load(Ordering::Relaxed);
            let layout = compute_sidebar_layout(
                rc.right - rc.left,
                rc.bottom - rc.top,
                state.scale,
                drawer_open,
                cur_scroll,
            );
            if let Some(action) = hit_test_sidebar(&layout, px, py) {
                match action {
                    SidebarAction::App(app) => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::UnloadTab(app));
                        }
                    }
                    SidebarAction::Reload => {
                        if let Some(p) = UI_PROXY.get() {
                            let _ = p.send_event(UserEvent::GoBackActiveTab);
                        }
                    }
                    _ => {}
                }
            }
            0
        }
        WM_KEYDOWN => {
            if handle_common_keydown(wparam) {
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let paint_dc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);

            let mem_dc = CreateCompatibleDC(paint_dc);
            let bmp = CreateCompatibleBitmap(paint_dc, w, h);
            let old_bmp = SelectObject(mem_dc, bmp);

            let state = current_snapshot();
            let hover = SIDEBAR_HOVER.lock().ok().and_then(|g| *g);
            let pressed = SIDEBAR_PRESSED.lock().ok().and_then(|g| *g);
            let reduced = prefers_reduced_motion();
            let (drawer_open, elapsed_ms, fan_angle) = sidebar_anim_store()
                .lock()
                .map(|a| (a.drawer_open, a.elapsed_ms(), a.fan_angle_deg))
                .unwrap_or((true, 9999.0, 0.0));
            let cur_scroll = SIDEBAR_SCROLL_Y.load(Ordering::Relaxed);

            let clamped_scroll = paint_sidebar(
                mem_dc,
                w,
                h,
                &state,
                hover,
                pressed,
                drawer_open,
                cur_scroll,
                elapsed_ms,
                fan_angle,
                reduced,
            );
            if clamped_scroll != cur_scroll {
                SIDEBAR_SCROLL_Y.store(clamped_scroll, Ordering::Relaxed);
            }

            BitBlt(paint_dc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn welcome_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let hovering = WELCOME_HOVER.lock().ok().and_then(|g| *g).is_some();
            let cursor = LoadCursorW(null_mut(), if hovering { IDC_HAND } else { IDC_ARROW });
            SetCursor(cursor);
            1
        }
        WM_TIMER => {
            if wparam == TIMER_WELCOME_ANIM {
                let reduced = prefers_reduced_motion();
                let active = welcome_anim_store()
                    .lock()
                    .map(|a| a.is_active(reduced))
                    .unwrap_or(false);
                InvalidateRect(hwnd, null(), 0);
                if !active {
                    KillTimer(hwnd, TIMER_WELCOME_ANIM);
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            let mut tme: TRACKMOUSEEVENT = zeroed();
            tme.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
            tme.dwFlags = TME_LEAVE;
            tme.hwndTrack = hwnd;
            TrackMouseEvent(&mut tme);

            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let cards = compute_welcome_cards(rc.right - rc.left, rc.bottom - rc.top, state.scale);
            let hit = cards
                .into_iter()
                .find(|c| c.rect.contains(px, py))
                .map(|c| c.app);

            if let Ok(mut guard) = WELCOME_HOVER.lock() {
                if *guard != hit {
                    *guard = hit;
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Ok(mut guard) = WELCOME_HOVER.lock() {
                if guard.take().is_some() {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let cards = compute_welcome_cards(rc.right - rc.left, rc.bottom - rc.top, state.scale);
            let hit = cards
                .into_iter()
                .find(|c| c.rect.contains(px, py))
                .map(|c| c.app);
            if hit.is_some() {
                if let Ok(mut guard) = WELCOME_PRESSED.lock() {
                    *guard = hit;
                }
                SetCapture(hwnd);
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut guard) = WELCOME_PRESSED.lock() {
                if guard.take().is_some() {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_LBUTTONUP => {
            let was_pressed = WELCOME_PRESSED
                .lock()
                .ok()
                .and_then(|mut g| g.take());
            if was_pressed.is_some() {
                ReleaseCapture();
                InvalidateRect(hwnd, null(), 0);
            }
            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let cards = compute_welcome_cards(rc.right - rc.left, rc.bottom - rc.top, state.scale);
            if let Some(card) = cards.into_iter().find(|c| c.rect.contains(px, py)) {
                crate::request_tab_switch(card.app);
            }
            0
        }
        WM_KEYDOWN => {
            if handle_common_keydown(wparam) {
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let paint_dc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);

            let mem_dc = CreateCompatibleDC(paint_dc);
            let bmp = CreateCompatibleBitmap(paint_dc, w, h);
            let old_bmp = SelectObject(mem_dc, bmp);

            let state = current_snapshot();
            let hover = WELCOME_HOVER.lock().ok().and_then(|g| *g);
            let pressed = WELCOME_PRESSED.lock().ok().and_then(|g| *g);
            let reduced = prefers_reduced_motion();
            let elapsed_ms = welcome_anim_store()
                .lock()
                .map(|a| a.elapsed_ms())
                .unwrap_or(9999.0);
            paint_welcome(mem_dc, w, h, &state, hover, pressed, elapsed_ms, reduced);

            BitBlt(paint_dc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ============================================================================
// GDI+ Anti-Aliased Vector & Bitmap Drawing Helpers
// ============================================================================

unsafe fn make_round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeWinding, &mut path);
    if path.is_null() {
        return path;
    }
    let radius = r.min(w * 0.5).min(h * 0.5).max(0.5);
    let d = radius * 2.0;
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn fill_round_rect(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: u32,
) {
    let path = make_round_rect_path(x, y, w, h, r);
    if path.is_null() {
        return;
    }
    let mut brush = null_mut();
    GdipCreateSolidFill(color, &mut brush);
    if !brush.is_null() {
        GdipFillPath(gfx, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);
    }
    GdipDeletePath(path);
}

unsafe fn stroke_round_rect(
    gfx: *mut GpGraphics,
    rect: RectF,
    r: f32,
    color: u32,
    stroke_w: f32,
) {
    let path = make_round_rect_path(rect.X, rect.Y, rect.Width, rect.Height, r);
    if path.is_null() {
        return;
    }
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(color, stroke_w, UnitPixel, &mut pen);
    if !pen.is_null() {
        GdipDrawPath(gfx, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
}

unsafe fn fill_circle(gfx: *mut GpGraphics, cx: f32, cy: f32, radius: f32, color: u32) {
    let mut brush = null_mut();
    GdipCreateSolidFill(color, &mut brush);
    if !brush.is_null() {
        GdipFillEllipse(
            gfx,
            brush as *mut GpBrush,
            cx - radius,
            cy - radius,
            radius * 2.0,
            radius * 2.0,
        );
        GdipDeleteBrush(brush as *mut GpBrush);
    }
}

unsafe fn stroke_circle(
    gfx: *mut GpGraphics,
    cx: f32,
    cy: f32,
    radius: f32,
    color: u32,
    stroke_w: f32,
) {
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(color, stroke_w, UnitPixel, &mut pen);
    if !pen.is_null() {
        GdipDrawArc(
            gfx,
            pen,
            cx - radius,
            cy - radius,
            radius * 2.0,
            radius * 2.0,
            0.0,
            360.0,
        );
        GdipDeletePen(pen);
    }
}

unsafe fn make_round_pen(color: u32, width: f32) -> *mut GpPen {
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(color, width, UnitPixel, &mut pen);
    if !pen.is_null() {
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        GdipSetPenLineJoin(pen, LineJoinRound);
    }
    pen
}

unsafe fn create_ui_font(height_px: i32, weight: u32) -> HFONT {
    let face = to_wide("Segoe UI");
    CreateFontW(
        -height_px.max(8),
        0,
        0,
        0,
        weight as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        0,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_SWISS) as u32,
        face.as_ptr(),
    )
}

unsafe fn draw_gdi_text(
    hdc: HDC,
    text: &str,
    rect: HitRect,
    font: HFONT,
    color_rgb: u32,
    flags: u32,
) {
    let old_font = SelectObject(hdc, font);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color_rgb);
    let wide = to_wide(text);
    let mut win_rc = rect.to_win_rect();
    DrawTextW(hdc, wide.as_ptr(), -1, &mut win_rc, flags | DT_NOPREFIX);
    SelectObject(hdc, old_font);
}

unsafe fn draw_bitmap_centered(
    gfx: *mut GpGraphics,
    bmp: *mut GpBitmap,
    cx: f32,
    cy: f32,
    size: f32,
    opacity: f32,
) {
    if bmp.is_null() || opacity <= 0.005 || size <= 1.0 {
        return;
    }
    let alpha = opacity.clamp(0.0, 1.0);
    GdipSetInterpolationMode(gfx, InterpolationModeHighQualityBicubic);

    let half = size * 0.5;
    if (alpha - 1.0).abs() < 0.005 {
        GdipDrawImageRectRect(
            gfx,
            bmp as *mut GpImage,
            cx - half,
            cy - half,
            size,
            size,
            0.0,
            0.0,
            ASSET_PIXEL_SIZE,
            ASSET_PIXEL_SIZE,
            UnitPixel,
            null(),
            0,
            null_mut(),
        );
    } else {
        let mut attrs: *mut GpImageAttributes = null_mut();
        GdipCreateImageAttributes(&mut attrs);
        if !attrs.is_null() {
            let mut cm = ColorMatrix { m: [0.0; 25] };
            cm.m[0] = 1.0;
            cm.m[6] = 1.0;
            cm.m[12] = 1.0;
            cm.m[18] = alpha;
            cm.m[24] = 1.0;
            GdipSetImageAttributesColorMatrix(
                attrs,
                ColorAdjustTypeBitmap,
                1,
                &cm,
                null(),
                ColorMatrixFlagsDefault,
            );
            GdipDrawImageRectRect(
                gfx,
                bmp as *mut GpImage,
                cx - half,
                cy - half,
                size,
                size,
                0.0,
                0.0,
                ASSET_PIXEL_SIZE,
                ASSET_PIXEL_SIZE,
                UnitPixel,
                attrs,
                0,
                null_mut(),
            );
            GdipDisposeImageAttributes(attrs);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TactileState {
    Normal,
    Hover,
    Pressed,
}

/// Renders an authentic Airbnb `.surface-tactile` light surface in native GDI+:
/// - `--color-bg-primary`: `#FFFFFF`, `--color-bg-secondary`: `#F7F7F7`, `--color-border`: `#E5E5E5`
/// - Vertical gradient `#F7F7F7` (top) -> `#FFFFFF` (bottom)
/// - Multi-layered soft outer drop shadow (`0 3px 8px rgba(0,0,0,0.08)` + `0 1px 2px rgba(0,0,0,0.05)`)
/// - Elevated hover shadow (`0 6px 14px rgba(0,0,0,0.11)` + `0 2px 4px rgba(0,0,0,0.06)`)
/// - Inner top white highlight (`inset 0 1px 0 rgba(255,255,255,0.9 / 0.95)`) & bottom soft recess
/// - `:active` pressed state: `scale(0.98)` + tight shadow (`0 1px 3px rgba(0,0,0,0.08)`) + inset top press shade
#[allow(clippy::too_many_arguments)]
unsafe fn draw_airbnb_tactile_surface(
    gfx: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    state: TactileState,
    s: f32,
    opacity: f32,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.005 || w <= 1.0 || h <= 1.0 {
        return;
    }

    let (px, py, pw, ph, pr) = if state == TactileState::Pressed {
        let sc = 0.98f32;
        let nw = w * sc;
        let nh = h * sc;
        (x + (w - nw) * 0.5, y + (h - nh) * 0.5, nw, nh, radius * sc)
    } else {
        (x, y, w, h, radius)
    };

    // 1. Multi-layer soft outer drop shadow
    match state {
        TactileState::Normal => {
            // Ambient: 0 3px 8px rgba(0, 0, 0, 0.08)
            for &(spread, dy, alpha) in &[
                (3.6 * s, 3.0 * s, 3.5f32),
                (2.4 * s, 2.5 * s, 4.5f32),
                (1.4 * s, 2.0 * s, 5.5f32),
                (0.5 * s, 1.5 * s, 6.5f32),
            ] {
                let a = (alpha * op).round() as u8;
                if a > 0 {
                    fill_round_rect(
                        gfx,
                        px - spread,
                        py - spread * 0.4 + dy,
                        pw + spread * 2.0,
                        ph + spread * 1.4,
                        pr + spread * 0.5,
                        argb(a, 0, 0, 0),
                    );
                }
            }
            // Contact: 0 1px 2px rgba(0, 0, 0, 0.05)
            let ca = (11.0 * op).round() as u8;
            if ca > 0 {
                fill_round_rect(
                    gfx,
                    px - 0.3 * s,
                    py + 1.0 * s,
                    pw + 0.6 * s,
                    ph + 0.4 * s,
                    pr,
                    argb(ca, 0, 0, 0),
                );
            }
        }
        TactileState::Hover => {
            // Elevated ambient: 0 6px 14px rgba(0, 0, 0, 0.11)
            for &(spread, dy, alpha) in &[
                (5.8 * s, 5.4 * s, 3.0f32),
                (4.2 * s, 4.6 * s, 4.0f32),
                (2.8 * s, 3.8 * s, 5.0f32),
                (1.6 * s, 3.0 * s, 6.0f32),
                (0.6 * s, 2.2 * s, 7.0f32),
            ] {
                let a = (alpha * op).round() as u8;
                if a > 0 {
                    fill_round_rect(
                        gfx,
                        px - spread,
                        py - spread * 0.35 + dy,
                        pw + spread * 2.0,
                        ph + spread * 1.35,
                        pr + spread * 0.5,
                        argb(a, 0, 0, 0),
                    );
                }
            }
            // Elevated contact: 0 2px 4px rgba(0, 0, 0, 0.06)
            let ca = (13.0 * op).round() as u8;
            if ca > 0 {
                fill_round_rect(
                    gfx,
                    px - 0.5 * s,
                    py + 1.8 * s,
                    pw + 1.0 * s,
                    ph + 0.6 * s,
                    pr,
                    argb(ca, 0, 0, 0),
                );
            }
        }
        TactileState::Pressed => {
            // Tight grounded shadow: 0 1px 3px rgba(0, 0, 0, 0.08)
            for &(spread, dy, alpha) in &[(1.6 * s, 1.0 * s, 7.0f32), (0.6 * s, 0.8 * s, 9.0f32)] {
                let a = (alpha * op).round() as u8;
                if a > 0 {
                    fill_round_rect(
                        gfx,
                        px - spread,
                        py - spread * 0.3 + dy,
                        pw + spread * 2.0,
                        ph + spread * 1.2,
                        pr + spread * 0.3,
                        argb(a, 0, 0, 0),
                    );
                }
            }
        }
    }

    // 2. Vertical linear gradient fill: #F7F7F7 (top) -> #FFFFFF (bottom)
    let path = make_round_rect_path(px, py, pw, ph, pr);
    if path.is_null() {
        return;
    }

    let surf_alpha = (255.0 * op).round() as u8;
    let (top_col, bot_col) = if state == TactileState::Pressed {
        (argb(surf_alpha, 242, 242, 242), argb(surf_alpha, 251, 251, 251))
    } else {
        (argb(surf_alpha, 247, 247, 247), argb(surf_alpha, 255, 255, 255))
    };
    let grad_rc = RectF {
        X: px,
        Y: py - 0.5,
        Width: pw.max(1.0),
        Height: (ph + 1.0).max(2.0),
    };
    let mut grad_brush = null_mut();
    GdipCreateLineBrushFromRect(
        &grad_rc,
        top_col,
        bot_col,
        LinearGradientModeVertical,
        WrapModeTileFlipXY,
        &mut grad_brush,
    );
    if !grad_brush.is_null() {
        GdipFillPath(gfx, grad_brush as *mut GpBrush, path);
        GdipDeleteBrush(grad_brush as *mut GpBrush);
    }

    // 3. Clipped inner highlights & recesses (preserves outer scroll clip via CombineModeIntersect!)
    let mut g_state: u32 = 0;
    GdipSaveGraphics(gfx, &mut g_state);
    GdipSetClipPath(gfx, path, CombineModeIntersect);

    if state == TactileState::Pressed {
        // inset 0 1px 2px rgba(0, 0, 0, 0.05)
        let inset_a = (15.0 * op).round() as u8;
        if inset_a > 0 {
            stroke_round_rect(
                gfx,
                RectF {
                    X: px + 0.5 * s,
                    Y: py + 1.0 * s,
                    Width: (pw - 1.0 * s).max(1.0),
                    Height: (ph - 0.5 * s).max(1.0),
                },
                (pr - 0.5 * s).max(1.0),
                argb(inset_a, 0, 0, 0),
                1.6 * s,
            );
            let top_rc = RectF {
                X: px,
                Y: py,
                Width: pw.max(1.0),
                Height: (3.2 * s).max(2.0),
            };
            let mut top_sh = null_mut();
            GdipCreateLineBrushFromRect(
                &top_rc,
                argb((13.0 * op).round() as u8, 0, 0, 0),
                argb(0, 0, 0, 0),
                LinearGradientModeVertical,
                WrapModeTileFlipXY,
                &mut top_sh,
            );
            if !top_sh.is_null() {
                GdipFillRectangle(gfx, top_sh as *mut GpBrush, top_rc.X, top_rc.Y, top_rc.Width, top_rc.Height);
                GdipDeleteBrush(top_sh as *mut GpBrush);
            }
        }
    } else {
        // inset 0 1px 0 rgba(255, 255, 255, 0.9 / 0.95)
        let hi_alpha = ((if state == TactileState::Hover { 242.0 } else { 230.0 }) * op).round() as u8;
        if hi_alpha > 0 {
            stroke_round_rect(
                gfx,
                RectF {
                    X: px + 0.5 * s,
                    Y: py + 1.0 * s,
                    Width: (pw - 1.0 * s).max(1.0),
                    Height: (ph - 0.5 * s).max(1.0),
                },
                (pr - 0.5 * s).max(1.0),
                argb(hi_alpha, 255, 255, 255),
                1.15 * s,
            );
        }

        // inset 0 -2px 3px rgba(0, 0, 0, 0.035)
        let bot_h = (3.2 * s).max(2.0);
        let bot_rc = RectF {
            X: px,
            Y: py + ph - bot_h,
            Width: pw.max(1.0),
            Height: bot_h,
        };
        let mut bot_sh = null_mut();
        GdipCreateLineBrushFromRect(
            &bot_rc,
            argb(0, 0, 0, 0),
            argb((10.0 * op).round() as u8, 0, 0, 0),
            LinearGradientModeVertical,
            WrapModeTileFlipXY,
            &mut bot_sh,
        );
        if !bot_sh.is_null() {
            GdipFillRectangle(gfx, bot_sh as *mut GpBrush, bot_rc.X, bot_rc.Y, bot_rc.Width, bot_rc.Height);
            GdipDeleteBrush(bot_sh as *mut GpBrush);
        }
    }

    GdipRestoreGraphics(gfx, g_state);
    GdipDeletePath(path);

    // 4. Crisp 1px #E5E5E5 outer border (--color-border)
    stroke_round_rect(
        gfx,
        RectF {
            X: px,
            Y: py,
            Width: pw,
            Height: ph,
        },
        pr,
        argb((255.0 * op).round() as u8, 229, 229, 229),
        (1.0 * s).max(1.0),
    );
}

/// Draws the circular 4-blade turbine Social Lite hub logo with smooth rotational spin on hover/click.
#[allow(clippy::too_many_arguments)]
unsafe fn draw_hub_fan_icon(
    gfx: *mut GpGraphics,
    cx: f32,
    cy: f32,
    sz: f32,
    angle_deg: f32,
    is_hover: bool,
    is_pressed: bool,
    light_theme: bool,
    s: f32,
) {
    let r = sz * 0.5;
    if light_theme {
        let t_state = if is_pressed {
            TactileState::Pressed
        } else if is_hover {
            TactileState::Hover
        } else {
            TactileState::Normal
        };
        draw_airbnb_tactile_surface(gfx, cx - r, cy - r, sz, sz, r, t_state, s, 1.0);
    } else {
        fill_circle(gfx, cx, cy, r, argb(255, 16, 23, 38));
        stroke_circle(
            gfx,
            cx,
            cy,
            r - 0.6,
            argb(if is_hover { 95 } else { 42 }, 255, 255, 255),
            1.1,
        );
    }

    let blade_scale = if is_pressed { 0.98 } else { 1.0 };
    if let Some(bmps) = brand_bitmaps() {
        let blades = bmps.hub_blades_bmp();
        if !blades.is_null() {
            GdipTranslateWorldTransform(gfx, cx, cy, MatrixOrderPrepend);
            GdipRotateWorldTransform(gfx, angle_deg, MatrixOrderPrepend);
            draw_bitmap_centered(gfx, blades, 0.0, 0.0, sz * 0.90 * blade_scale, 1.0);
            GdipResetWorldTransform(gfx);
        }
    }

    // Center hub cap
    if light_theme {
        fill_circle(gfx, cx, cy, sz * 0.145 * blade_scale, argb(255, 229, 229, 229));
        fill_circle(gfx, cx, cy, sz * 0.11 * blade_scale, argb(255, 255, 255, 255));
    } else {
        fill_circle(gfx, cx, cy, sz * 0.135, argb(255, 15, 21, 34));
        fill_circle(gfx, cx, cy, sz * 0.084, argb(255, 248, 250, 252));
    }
}

/// Draws the exact embedded brand logo from `Icon/` centered at `(cx, cy)`.
unsafe fn draw_brand_icon(
    gfx: *mut GpGraphics,
    app: AppId,
    cx: f32,
    cy: f32,
    sz: f32,
    opacity: f32,
) {
    if let Some(bmps) = brand_bitmaps() {
        let bmp = bmps.app_bmp(app);
        if !bmp.is_null() {
            // Horizontal logos (YouTube & Google Sheets) get slight +10-12% optical balance
            let draw_sz = match app {
                AppId::YouTube => sz * 1.12,
                AppId::Sheets => sz * 1.10,
                _ => sz,
            };
            draw_bitmap_centered(gfx, bmp, cx, cy, draw_sz, opacity);
            return;
        }
    }
    // Safe fallback if bitmap failed to load
    let (ar, ag, ab) = app_accent_rgb(app);
    let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    fill_circle(gfx, cx, cy, sz * 0.45, argb(a, ar, ag, ab));
}

unsafe fn draw_util_icon(
    gfx: *mut GpGraphics,
    action: SidebarAction,
    cx: f32,
    cy: f32,
    s: f32,
    color: u32,
    state: &NativeUiSnapshot,
) {
    let muted = state.active_muted;
    let adblock_on = state.adblock_enabled;
    let pen = make_round_pen(color, (1.75 * s).max(1.4));
    if pen.is_null() {
        return;
    }

    match action {
        SidebarAction::Reload => {
            let r = 5.8 * s;
            GdipDrawArc(gfx, pen, cx - r, cy - r, r * 2.0, r * 2.0, 35.0, 290.0);
            let ax = cx + r * 0.82;
            let ay = cy - r * 0.56;
            GdipDrawLine(gfx, pen, ax, ay - 3.3 * s, ax, ay);
            GdipDrawLine(gfx, pen, ax - 3.3 * s, ay, ax, ay);
        }
        SidebarAction::OpenExternal => {
            // Open-corner box + top-right arrow ("Open in external browser")
            let box_pts = [
                PointF {
                    X: cx + 0.4 * s,
                    Y: cy - 5.4 * s,
                },
                PointF {
                    X: cx - 5.4 * s,
                    Y: cy - 5.4 * s,
                },
                PointF {
                    X: cx - 5.4 * s,
                    Y: cy + 5.4 * s,
                },
                PointF {
                    X: cx + 5.4 * s,
                    Y: cy + 5.4 * s,
                },
                PointF {
                    X: cx + 5.4 * s,
                    Y: cy - 0.4 * s,
                },
            ];
            GdipDrawLines(gfx, pen, box_pts.as_ptr(), box_pts.len() as i32);
            // Diagonal arrow to top-right
            GdipDrawLine(
                gfx,
                pen,
                cx - 0.6 * s,
                cy + 0.6 * s,
                cx + 5.6 * s,
                cy - 5.6 * s,
            );
            let head = [
                PointF {
                    X: cx + 2.0 * s,
                    Y: cy - 5.6 * s,
                },
                PointF {
                    X: cx + 5.6 * s,
                    Y: cy - 5.6 * s,
                },
                PointF {
                    X: cx + 5.6 * s,
                    Y: cy - 2.0 * s,
                },
            ];
            GdipDrawLines(gfx, pen, head.as_ptr(), head.len() as i32);
        }
        SidebarAction::Mute => {
            let pts = [
                PointF {
                    X: cx - 5.6 * s,
                    Y: cy - 2.1 * s,
                },
                PointF {
                    X: cx - 2.8 * s,
                    Y: cy - 2.1 * s,
                },
                PointF {
                    X: cx + 0.4 * s,
                    Y: cy - 5.0 * s,
                },
                PointF {
                    X: cx + 0.4 * s,
                    Y: cy + 5.0 * s,
                },
                PointF {
                    X: cx - 2.8 * s,
                    Y: cy + 2.1 * s,
                },
                PointF {
                    X: cx - 5.6 * s,
                    Y: cy + 2.1 * s,
                },
                PointF {
                    X: cx - 5.6 * s,
                    Y: cy - 2.1 * s,
                },
            ];
            GdipDrawLines(gfx, pen, pts.as_ptr(), pts.len() as i32);
            if muted {
                GdipDrawLine(
                    gfx,
                    pen,
                    cx + 3.0 * s,
                    cy - 2.4 * s,
                    cx + 6.6 * s,
                    cy + 2.4 * s,
                );
                GdipDrawLine(
                    gfx,
                    pen,
                    cx + 6.6 * s,
                    cy - 2.4 * s,
                    cx + 3.0 * s,
                    cy + 2.4 * s,
                );
            } else {
                GdipDrawArc(
                    gfx,
                    pen,
                    cx - 0.5 * s,
                    cy - 3.6 * s,
                    5.0 * s,
                    7.2 * s,
                    -50.0,
                    100.0,
                );
                GdipDrawArc(
                    gfx,
                    pen,
                    cx + 0.4 * s,
                    cy - 5.6 * s,
                    6.8 * s,
                    11.2 * s,
                    -50.0,
                    100.0,
                );
            }
        }
        SidebarAction::AdBlock => {
            let mut path: *mut GpPath = null_mut();
            GdipCreatePath(FillModeWinding, &mut path);
            if !path.is_null() {
                let top = PointF {
                    X: cx,
                    Y: cy - 6.8 * s,
                };
                let tr = PointF {
                    X: cx + 5.6 * s,
                    Y: cy - 4.7 * s,
                };
                let br = PointF {
                    X: cx + 4.9 * s,
                    Y: cy + 1.4 * s,
                };
                let bot = PointF {
                    X: cx,
                    Y: cy + 6.8 * s,
                };
                let bl = PointF {
                    X: cx - 4.9 * s,
                    Y: cy + 1.4 * s,
                };
                let tl = PointF {
                    X: cx - 5.6 * s,
                    Y: cy - 4.7 * s,
                };
                GdipAddPathLine(path, top.X, top.Y, tr.X, tr.Y);
                GdipAddPathLine(path, tr.X, tr.Y, br.X, br.Y);
                GdipAddPathLine(path, br.X, br.Y, bot.X, bot.Y);
                GdipAddPathLine(path, bot.X, bot.Y, bl.X, bl.Y);
                GdipAddPathLine(path, bl.X, bl.Y, tl.X, tl.Y);
                GdipClosePathFigure(path);
                GdipDrawPath(gfx, pen, path);
                GdipDeletePath(path);
            }
            if adblock_on {
                let chk = [
                    PointF {
                        X: cx - 2.3 * s,
                        Y: cy + 0.2 * s,
                    },
                    PointF {
                        X: cx - 0.4 * s,
                        Y: cy + 2.2 * s,
                    },
                    PointF {
                        X: cx + 2.9 * s,
                        Y: cy - 2.0 * s,
                    },
                ];
                GdipDrawLines(gfx, pen, chk.as_ptr(), chk.len() as i32);
            } else {
                GdipDrawLine(
                    gfx,
                    pen,
                    cx - 2.3 * s,
                    cy - 2.3 * s,
                    cx + 2.3 * s,
                    cy + 2.3 * s,
                );
            }
        }
        SidebarAction::Sleep => {
            // Crisp "Zz" snooze glyph (distinct from the Light/Dark theme Moon icon)
            let big_z = [
                PointF {
                    X: cx - 5.2 * s,
                    Y: cy - 4.8 * s,
                },
                PointF {
                    X: cx + 0.4 * s,
                    Y: cy - 4.8 * s,
                },
                PointF {
                    X: cx - 5.2 * s,
                    Y: cy + 1.8 * s,
                },
                PointF {
                    X: cx + 0.4 * s,
                    Y: cy + 1.8 * s,
                },
            ];
            GdipDrawLines(gfx, pen, big_z.as_ptr(), big_z.len() as i32);

            let small_z = [
                PointF {
                    X: cx + 1.8 * s,
                    Y: cy + 0.4 * s,
                },
                PointF {
                    X: cx + 5.6 * s,
                    Y: cy + 0.4 * s,
                },
                PointF {
                    X: cx + 1.8 * s,
                    Y: cy + 5.2 * s,
                },
                PointF {
                    X: cx + 5.6 * s,
                    Y: cy + 5.2 * s,
                },
            ];
            GdipDrawLines(gfx, pen, small_z.as_ptr(), small_z.len() as i32);
        }
        SidebarAction::ThemeToggle => {
            if state.light_theme {
                // In Light mode -> show Crescent Moon to switch to Dark
                let r = 5.5 * s;
                GdipDrawArc(gfx, pen, cx - r, cy - r, r * 2.0, r * 2.0, 20.0, 240.0);
                GdipDrawArc(
                    gfx,
                    pen,
                    cx - 1.3 * s,
                    cy - 5.0 * s,
                    8.0 * s,
                    8.0 * s,
                    115.0,
                    140.0,
                );
            } else {
                // In Dark mode -> show Sun (circle + 8 crisp rays) to switch to Light
                let r = 3.0 * s;
                GdipDrawArc(gfx, pen, cx - r, cy - r, r * 2.0, r * 2.0, 0.0, 360.0);
                let inner = 5.0 * s;
                let outer = 6.7 * s;
                for i in 0..8 {
                    let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                    let (sin_a, cos_a) = ang.sin_cos();
                    GdipDrawLine(
                        gfx,
                        pen,
                        cx + cos_a * inner,
                        cy + sin_a * inner,
                        cx + cos_a * outer,
                        cy + sin_a * outer,
                    );
                }
            }
        }
        SidebarAction::DiskClean => {
            GdipDrawLine(
                gfx,
                pen,
                cx - 5.6 * s,
                cy - 4.0 * s,
                cx + 5.6 * s,
                cy - 4.0 * s,
            );
            GdipDrawLine(
                gfx,
                pen,
                cx - 2.2 * s,
                cy - 5.9 * s,
                cx + 2.2 * s,
                cy - 5.9 * s,
            );
            let body = [
                PointF {
                    X: cx - 4.4 * s,
                    Y: cy - 4.0 * s,
                },
                PointF {
                    X: cx - 3.4 * s,
                    Y: cy + 5.8 * s,
                },
                PointF {
                    X: cx + 3.4 * s,
                    Y: cy + 5.8 * s,
                },
                PointF {
                    X: cx + 4.4 * s,
                    Y: cy - 4.0 * s,
                },
            ];
            GdipDrawLines(gfx, pen, body.as_ptr(), body.len() as i32);
            GdipDrawLine(
                gfx,
                pen,
                cx - 1.4 * s,
                cy - 1.0 * s,
                cx - 1.4 * s,
                cy + 3.3 * s,
            );
            GdipDrawLine(
                gfx,
                pen,
                cx + 1.4 * s,
                cy - 1.0 * s,
                cx + 1.4 * s,
                cy + 3.3 * s,
            );
        }
        _ => {}
    }

    GdipDeletePen(pen);
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_sidebar(
    hdc: HDC,
    w: i32,
    h: i32,
    state: &NativeUiSnapshot,
    hover: Option<SidebarAction>,
    pressed: Option<SidebarAction>,
    drawer_open: bool,
    raw_scroll_y: i32,
    elapsed_ms: f32,
    fan_angle_deg: f32,
    reduced_motion: bool,
) -> i32 {
    let s = state.scale.clamp(0.75, 3.0);
    let light = state.light_theme;
    let layout = compute_sidebar_layout(w, h, s, drawer_open, raw_scroll_y);
    let vp = layout.apps_viewport;
    let items = &layout.items;
    let panel_sample = sample_unfold_panel(elapsed_ms, reduced_motion);

    // Phase 1: GDI+ anti-aliased vector & exact logo layer
    let mut gfx: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(hdc, &mut gfx);
    if !gfx.is_null() {
        GdipSetSmoothingMode(gfx, SmoothingModeAntiAlias);

        // Background: pure #FFFFFF in Light mode, deep slate gradient in Dark mode
        if light {
            let mut bg_brush = null_mut();
            GdipCreateSolidFill(argb(255, 255, 255, 255), &mut bg_brush);
            if !bg_brush.is_null() {
                GdipFillRectangle(gfx, bg_brush as *mut GpBrush, 0.0, 0.0, w as f32, h as f32);
                GdipDeleteBrush(bg_brush as *mut GpBrush);
            }
        } else {
            let bg_rc = RectF {
                X: 0.0,
                Y: 0.0,
                Width: w as f32,
                Height: h as f32,
            };
            let mut bg_brush = null_mut();
            GdipCreateLineBrushFromRect(
                &bg_rc,
                argb(255, 19, 26, 41),
                argb(255, 13, 18, 29),
                LinearGradientModeVertical,
                WrapModeTileFlipXY,
                &mut bg_brush,
            );
            if !bg_brush.is_null() {
                GdipFillRectangle(gfx, bg_brush as *mut GpBrush, 0.0, 0.0, w as f32, h as f32);
                GdipDeleteBrush(bg_brush as *mut GpBrush);
            }
        }

        // Right 1px divider line (#E5E5E5 in Light mode, subtle white hairline in Dark mode)
        let mut border_pen: *mut GpPen = null_mut();
        let right_border_col = if light {
            argb(255, 229, 229, 229)
        } else {
            argb(24, 255, 255, 255)
        };
        GdipCreatePen1(right_border_col, 1.0, UnitPixel, &mut border_pen);
        if !border_pen.is_null() {
            GdipDrawLine(gfx, border_pen, (w - 1) as f32, 0.0, (w - 1) as f32, h as f32);
            GdipDeletePen(border_pen);
        }

        // Subtle separator line above utility group
        if let Some(reload_item) = items.iter().find(|it| it.action == SidebarAction::Reload) {
            let div_y = reload_item.rect.y as f32 - 6.0 * s;
            let div_w = 26.0 * s;
            let mut div_pen: *mut GpPen = null_mut();
            let div_col = if light {
                argb(255, 229, 229, 229)
            } else {
                argb(26, 255, 255, 255)
            };
            GdipCreatePen1(div_col, 1.0, UnitPixel, &mut div_pen);
            if !div_pen.is_null() {
                GdipDrawLine(
                    gfx,
                    div_pen,
                    (w as f32 - div_w) * 0.5,
                    div_y,
                    (w as f32 + div_w) * 0.5,
                    div_y,
                );
                GdipDeletePen(div_pen);
            }
        }

        // Draw top hub fan + bottom utility buttons (unclipped)
        for item in items {
            if matches!(item.action, SidebarAction::App(_)) {
                continue;
            }
            let is_hover = hover == Some(item.action);
            let is_pressed = pressed == Some(item.action);
            let rx = item.rect.x as f32;
            let ry = item.rect.y as f32;
            let rw = item.rect.w as f32;
            let rh = item.rect.h as f32;
            let cx = rx + rw * 0.5;
            let cy = ry + rh * 0.5;

            match item.action {
                SidebarAction::AppLauncher => {
                    let hub_sz = if is_hover && !light { 31.5 * s } else { 32.0 * s };
                    draw_hub_fan_icon(
                        gfx,
                        cx,
                        cy,
                        hub_sz,
                        fan_angle_deg,
                        is_hover,
                        is_pressed,
                        light,
                        s,
                    );

                    if !drawer_open && state.loaded.iter().any(|&v| v) {
                        let dot_r = 3.6 * s;
                        let dx = cx + hub_sz * 0.36;
                        let dy = cy + hub_sz * 0.36;
                        let cutout = if light {
                            argb(255, 255, 255, 255)
                        } else {
                            argb(255, 17, 22, 34)
                        };
                        fill_circle(gfx, dx, dy, dot_r + 1.3 * s, cutout);
                        fill_circle(gfx, dx, dy, dot_r, argb(255, 34, 197, 94));
                    }
                }
                SidebarAction::TrimRam => {
                    if light {
                        let t_state = if is_pressed {
                            TactileState::Pressed
                        } else if is_hover {
                            TactileState::Hover
                        } else {
                            TactileState::Normal
                        };
                        draw_airbnb_tactile_surface(
                            gfx,
                            rx,
                            ry,
                            rw,
                            rh,
                            rh * 0.5,
                            t_state,
                            s,
                            1.0,
                        );
                    }
                }
                _ => {
                    if light {
                        // Light Airbnb utility button: hover -> #F7F7F7 pill, ThemeToggle/pressed -> .surface-tactile
                        let pill_w = 34.0 * s;
                        let pill_h = rh.min(23.0 * s);
                        let px = cx - pill_w * 0.5;
                        let py = cy - pill_h * 0.5;
                        if is_pressed {
                            draw_airbnb_tactile_surface(
                                gfx,
                                px,
                                py,
                                pill_w,
                                pill_h,
                                pill_h * 0.5,
                                TactileState::Pressed,
                                s,
                                1.0,
                            );
                        } else if item.action == SidebarAction::ThemeToggle {
                            draw_airbnb_tactile_surface(
                                gfx,
                                px,
                                py,
                                pill_w,
                                pill_h,
                                pill_h * 0.5,
                                if is_hover {
                                    TactileState::Hover
                                } else {
                                    TactileState::Normal
                                },
                                s,
                                1.0,
                            );
                        } else if is_hover {
                            fill_round_rect(
                                gfx,
                                px,
                                py,
                                pill_w,
                                pill_h,
                                pill_h * 0.5,
                                argb(255, 247, 247, 247),
                            );
                        }
                    }

                    let icon_col = if light {
                        match item.action {
                            SidebarAction::AdBlock if state.adblock_enabled => {
                                if is_hover {
                                    argb(255, 21, 128, 61)
                                } else {
                                    argb(255, 22, 163, 74)
                                }
                            }
                            SidebarAction::Mute if state.active_muted => {
                                if is_hover {
                                    argb(255, 185, 28, 28)
                                } else {
                                    argb(255, 220, 38, 38)
                                }
                            }
                            SidebarAction::ThemeToggle => {
                                if is_hover {
                                    argb(255, 17, 24, 39)
                                } else {
                                    argb(255, 55, 65, 81)
                                }
                            }
                            _ => {
                                if is_hover {
                                    argb(255, 34, 34, 34)
                                } else {
                                    argb(255, 100, 100, 100)
                                }
                            }
                        }
                    } else {
                        match item.action {
                            SidebarAction::AdBlock if state.adblock_enabled => {
                                if is_hover {
                                    argb(255, 134, 239, 172)
                                } else {
                                    argb(255, 34, 197, 94)
                                }
                            }
                            SidebarAction::Mute if state.active_muted => {
                                if is_hover {
                                    argb(255, 252, 165, 165)
                                } else {
                                    argb(255, 248, 113, 113)
                                }
                            }
                            SidebarAction::ThemeToggle => {
                                if is_hover {
                                    argb(255, 253, 224, 71)
                                } else {
                                    argb(255, 250, 204, 21)
                                }
                            }
                            _ => {
                                if is_hover {
                                    argb(255, 74, 222, 128)
                                } else {
                                    argb(255, 148, 163, 184)
                                }
                            }
                        }
                    };
                    let lift = if is_pressed {
                        0.4 * s
                    } else if is_hover && !light {
                        -s
                    } else {
                        0.0
                    };
                    draw_util_icon(gfx, item.action, cx, cy + lift, s, icon_col, state);
                }
            }
        }

        // Draw scrollable 8-app drawer strictly clipped inside `[vp.top, vp.bottom]`
        if drawer_open && vp.bottom > vp.top {
            GdipSetClipRectI(gfx, 0, vp.top, w, vp.bottom - vp.top, CombineModeReplace);

            // Subtle unfolding panel backdrop behind apps
            if panel_sample.opacity > 0.01 {
                let panel_w = 44.0 * s;
                let panel_x = (w as f32 - panel_w) * 0.5;
                let visible_h = vp.content_h.min(vp.bottom - vp.top) as f32;
                let panel_y = vp.top as f32 + panel_sample.offset_y * s;
                let panel_h = visible_h * panel_sample.scale_y;
                if panel_h > 2.0 {
                    if light {
                        let a = (255.0 * panel_sample.opacity).round() as u8;
                        fill_round_rect(
                            gfx,
                            panel_x,
                            panel_y,
                            panel_w,
                            panel_h,
                            16.0 * s,
                            argb(a, 247, 247, 247),
                        );
                        stroke_round_rect(
                            gfx,
                            RectF {
                                X: panel_x,
                                Y: panel_y,
                                Width: panel_w,
                                Height: panel_h,
                            },
                            16.0 * s,
                            argb((180.0 * panel_sample.opacity).round() as u8, 229, 229, 229),
                            1.0,
                        );
                    } else {
                        let panel_alpha = (10.0 * panel_sample.opacity).round() as u8;
                        if panel_alpha > 0 {
                            fill_round_rect(
                                gfx,
                                panel_x,
                                panel_y,
                                panel_w,
                                panel_h,
                                14.0 * s,
                                argb(panel_alpha, 255, 255, 255),
                            );
                        }
                    }
                }
            }

            for item in items {
                let SidebarAction::App(app) = item.action else {
                    continue;
                };
                if item.rect.y + item.rect.h < vp.top || item.rect.y > vp.bottom {
                    continue;
                }

                let idx = app.index();
                let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
                if sample.opacity <= 0.005 {
                    continue;
                }

                let is_hover = hover == Some(item.action);
                let is_pressed = pressed == Some(item.action);
                let rx = item.rect.x as f32;
                let ry = item.rect.y as f32;
                let rw = item.rect.w as f32;
                let rh = item.rect.h as f32;
                let cx = rx + rw * 0.5;

                let active = state.active == Some(app);
                let loaded = state.loaded[idx];
                let sleeping = state.sleeping[idx];
                let audio = state.audio[idx];

                let press_scale = if is_pressed { 0.98 } else { 1.0 };
                let hover_lift = if is_pressed {
                    0.0
                } else if is_hover {
                    -s
                } else {
                    0.0
                };
                let top_anchor_y = ry + sample.offset_y * s + hover_lift;
                let draw_cy = top_anchor_y + (rh * 0.5) * sample.scale;

                if light {
                    // Airbnb SiteHeader pattern:
                    // - Unselected hover: flat #F7F7F7 (or white subtle contrast inside #F7F7F7 rail)
                    // - Active or Pressed: full .surface-tactile (#F7F7F7 -> #FFFFFF, #E5E5E5, multi-layer shadows)
                    let pill_sz = (36.0 * s) * sample.scale;
                    let pill_x = cx - pill_sz * 0.5;
                    let pill_y = draw_cy - pill_sz * 0.5;
                    if active || is_pressed {
                        let t_state = if is_pressed {
                            TactileState::Pressed
                        } else if is_hover {
                            TactileState::Hover
                        } else {
                            TactileState::Normal
                        };
                        draw_airbnb_tactile_surface(
                            gfx,
                            pill_x,
                            pill_y,
                            pill_sz,
                            pill_sz,
                            pill_sz * 0.5,
                            t_state,
                            s,
                            sample.opacity,
                        );
                    } else if is_hover {
                        // Subtle off-white hover lift against the #F7F7F7 app rail
                        fill_round_rect(
                            gfx,
                            pill_x,
                            pill_y,
                            pill_sz,
                            pill_sz,
                            pill_sz * 0.5,
                            argb((220.0 * sample.opacity).round() as u8, 255, 255, 255),
                        );
                    }
                }

                let base_sz = if light {
                    if active || is_hover {
                        23.5 * s
                    } else {
                        22.5 * s
                    }
                } else if is_hover {
                    26.5 * s
                } else {
                    25.0 * s
                };
                let icon_sz = base_sz * sample.scale * press_scale;

                if active {
                    let bar_alpha = (255.0 * sample.opacity).round() as u8;
                    let bar_col = if light {
                        argb(bar_alpha, 22, 163, 74)
                    } else {
                        argb(bar_alpha, 34, 197, 94)
                    };
                    fill_round_rect(
                        gfx,
                        0.0,
                        draw_cy - 8.5 * s,
                        3.0 * s,
                        17.0 * s,
                        1.5 * s,
                        bar_col,
                    );
                }

                let base_alpha = if active || loaded {
                    if sleeping && !active {
                        0.78
                    } else {
                        1.0
                    }
                } else if is_hover {
                    0.98
                } else if light {
                    0.78
                } else {
                    0.64
                };
                draw_brand_icon(gfx, app, cx, draw_cy, icon_sz, base_alpha * sample.opacity);

                let dot_rgb = if audio {
                    Some((56, 189, 248))
                } else if loaded && sleeping {
                    Some((167, 139, 250))
                } else if loaded || active {
                    Some((34, 197, 94))
                } else {
                    None
                };
                if let Some((dr, dg, db)) = dot_rgb {
                    let da = (255.0 * sample.opacity).round() as u8;
                    let dot_r = 3.6 * s * sample.scale * press_scale;
                    let dx = cx + icon_sz * 0.40;
                    let dy = draw_cy + icon_sz * 0.40;
                    let cutout = if light {
                        argb(da, 255, 255, 255)
                    } else {
                        argb(da, 17, 22, 34)
                    };
                    fill_circle(gfx, dx, dy, dot_r + 1.3 * s, cutout);
                    fill_circle(gfx, dx, dy, dot_r, argb(da, dr, dg, db));
                }

                if state.unread[idx] > 0 {
                    let ba = (255.0 * sample.opacity).round() as u8;
                    let bh = 14.0 * s;
                    let bw = if state.unread[idx] > 9 {
                        20.0 * s
                    } else {
                        14.0 * s
                    };
                    let bx = rx + rw - bw + 3.0 * s;
                    let by = top_anchor_y - 1.5 * s;
                    fill_round_rect(gfx, bx, by, bw, bh, bh * 0.5, argb(ba, 239, 68, 68));
                }
            }

            // Thin subtle scrollbar indicator on right edge when compact window needs scrolling
            if vp.max_scroll > 0 && vp.content_h > 0 {
                let vp_h = (vp.bottom - vp.top) as f32;
                let thumb_h = ((vp_h * vp_h) / vp.content_h as f32).clamp(18.0 * s, vp_h);
                let scroll_ratio = vp.scroll_y as f32 / vp.max_scroll as f32;
                let thumb_y = vp.top as f32 + (vp_h - thumb_h) * scroll_ratio;
                let thumb_w = (2.2 * s).max(2.0);
                let thumb_col = if light {
                    argb(120, 180, 180, 180)
                } else {
                    argb(72, 148, 163, 184)
                };
                fill_round_rect(
                    gfx,
                    w as f32 - thumb_w - 2.0 * s,
                    thumb_y,
                    thumb_w,
                    thumb_h,
                    thumb_w * 0.5,
                    thumb_col,
                );
            }

            GdipResetClip(gfx);
        }

        GdipDeleteGraphics(gfx);
    }

    // Phase 2: Crisp ClearType GDI text (clipped unread badges + unclipped RAM readout)
    let badge_font = create_ui_font((9.8 * s).round() as i32, FW_BOLD);
    let ram_font = create_ui_font((9.8 * s).round() as i32, FW_BOLD);

    if drawer_open && vp.bottom > vp.top {
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, 0, vp.top, w, vp.bottom);
        for item in items {
            let SidebarAction::App(app) = item.action else {
                continue;
            };
            let idx = app.index();
            let count = state.unread[idx];
            if count == 0 || item.rect.y + item.rect.h < vp.top || item.rect.y > vp.bottom {
                continue;
            }
            let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
            if sample.opacity < 0.35 {
                continue;
            }
            let label = if count > 99 {
                "99+".to_string()
            } else {
                count.to_string()
            };
            let bh = (14.0 * s).round() as i32;
            let bw = if count > 9 {
                (20.0 * s).round() as i32
            } else {
                (14.0 * s).round() as i32
            };
            let badge_rc = HitRect {
                x: item.rect.x + item.rect.w - bw + (3.0 * s).round() as i32,
                y: item.rect.y
                    + (sample.offset_y * s).round() as i32
                    - (1.5 * s).round() as i32,
                w: bw,
                h: bh,
            };
            draw_gdi_text(
                hdc,
                &label,
                badge_rc,
                badge_font,
                gdi_rgb(255, 255, 255),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        RestoreDC(hdc, saved);
    }

    if let Some(ram_item) = items.iter().find(|it| it.action == SidebarAction::TrimRam) {
        let ram_label = format!("{}M", state.ram_mb.round().max(1.0) as u64);
        let text_col = if light {
            if hover == Some(SidebarAction::TrimRam) {
                gdi_rgb(22, 163, 74)
            } else {
                gdi_rgb(34, 34, 34)
            }
        } else if hover == Some(SidebarAction::TrimRam) {
            gdi_rgb(74, 222, 128)
        } else {
            gdi_rgb(125, 211, 252)
        };
        draw_gdi_text(
            hdc,
            &ram_label,
            ram_item.rect,
            ram_font,
            text_col,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    DeleteObject(badge_font);
    DeleteObject(ram_font);
    vp.scroll_y
}

fn welcome_card_description(app: AppId, loaded: bool, audio: bool) -> &'static str {
    match app {
        AppId::Zalo => {
            if loaded {
                "Đang chạy ngầm • Giữ đoạn chat & thông báo"
            } else {
                "Giữ nguyên đoạn chat & thông báo tin nhắn"
            }
        }
        AppId::YouTube => {
            if audio {
                "Đang phát nhạc nền • Đã chặn quảng cáo"
            } else if loaded {
                "Đang mở • Tự giữ nhạc nền khi chuyển tab"
            } else {
                "Giữ nhạc nền khi đổi tab • Chặn quảng cáo"
            }
        }
        AppId::Messenger => {
            if loaded {
                "Đang chạy ngầm • Chung phiên Facebook"
            } else {
                "Chung đăng nhập Facebook • Giữ đoạn chat"
            }
        }
        AppId::Facebook => {
            if loaded {
                "Đang mở • Chặn quảng cáo • Ngủ 2p / đóng 5p"
            } else {
                "Chặn bài tài trợ • Tự ngủ 2p & đóng 5p"
            }
        }
        AppId::Telegram => {
            if loaded {
                "Đang chạy ngầm • Web K siêu nhẹ & thông báo"
            } else {
                "Telegram Web K siêu nhẹ • Giữ thông báo"
            }
        }
        AppId::Instagram => {
            if loaded {
                "Đang mở • Tự dừng Reels • Ngủ 2p / đóng 5p"
            } else {
                "Chặn bài tài trợ • Dừng Reels khi rời tab"
            }
        }
        AppId::Gemini => {
            if loaded {
                "Đang mở • Chung Google • Giữ bản nháp AI"
            } else {
                "Chung tài khoản Google • Không tự hủy chat"
            }
        }
        AppId::Sheets => {
            if loaded {
                "Đang mở • Mở file tại chỗ • Bảo toàn dữ liệu"
            } else {
                "Mở file cùng tab • Không tự đóng mất ô sửa"
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_welcome(
    hdc: HDC,
    w: i32,
    h: i32,
    state: &NativeUiSnapshot,
    hover: Option<AppId>,
    pressed: Option<AppId>,
    elapsed_ms: f32,
    reduced_motion: bool,
) {
    let s = state.scale.clamp(0.75, 3.0);
    let light = state.light_theme;
    let cards = compute_welcome_cards(w, h, s);
    let grid_left = cards.iter().map(|c| c.rect.x).min().unwrap_or(0);
    let grid_right = cards
        .iter()
        .map(|c| c.rect.x + c.rect.w)
        .max()
        .unwrap_or(w);
    let grid_top = cards.iter().map(|c| c.rect.y).min().unwrap_or(0);
    let grid_bottom = cards
        .iter()
        .map(|c| c.rect.y + c.rect.h)
        .max()
        .unwrap_or(h);
    let grid_w = (grid_right - grid_left).max(1);
    let vertical_cards = cards[0].vertical_layout;

    // Phase 1: GDI+ vectors & exact logos from Icon/ with top-down staggered unfold
    let mut gfx: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(hdc, &mut gfx);
    if !gfx.is_null() {
        GdipSetSmoothingMode(gfx, SmoothingModeAntiAlias);

        if light {
            // Pure white Airbnb canvas (--color-bg-primary: #FFFFFF)
            let mut bg_brush = null_mut();
            GdipCreateSolidFill(argb(255, 255, 255, 255), &mut bg_brush);
            if !bg_brush.is_null() {
                GdipFillRectangle(gfx, bg_brush as *mut GpBrush, 0.0, 0.0, w as f32, h as f32);
                GdipDeleteBrush(bg_brush as *mut GpBrush);
            }
        } else {
            let bg_rc = RectF {
                X: 0.0,
                Y: 0.0,
                Width: w as f32,
                Height: h as f32,
            };
            let mut bg_brush = null_mut();
            GdipCreateLineBrushFromRect(
                &bg_rc,
                argb(255, 14, 20, 32),
                argb(255, 9, 13, 22),
                LinearGradientModeVertical,
                WrapModeTileFlipXY,
                &mut bg_brush,
            );
            if !bg_brush.is_null() {
                GdipFillRectangle(gfx, bg_brush as *mut GpBrush, 0.0, 0.0, w as f32, h as f32);
                GdipDeleteBrush(bg_brush as *mut GpBrush);
            }
        }

        // Draw 8 interactive platform cards using exact Icon/ logos + Rule 1-2 stagger unfold
        for (idx, card) in cards.iter().enumerate() {
            let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
            if sample.opacity <= 0.005 {
                continue;
            }

            let is_hover = hover == Some(card.app);
            let is_pressed = pressed == Some(card.app);
            let loaded = state.loaded[card.app.index()];
            let (ar, ag, ab) = app_accent_rgb(card.app);

            let base_w = card.rect.w as f32;
            let base_h = card.rect.h as f32;
            let rw = base_w * sample.scale;
            let rh = base_h * sample.scale;
            let rx = card.rect.x as f32 + (base_w - rw) * 0.5;
            let ry = card.rect.y as f32 + sample.offset_y * s;
            let press_scale = if is_pressed { 0.98 } else { 1.0 };

            if light {
                let t_state = if is_pressed {
                    TactileState::Pressed
                } else if is_hover {
                    TactileState::Hover
                } else {
                    TactileState::Normal
                };
                draw_airbnb_tactile_surface(
                    gfx,
                    rx,
                    ry,
                    rw,
                    rh,
                    16.0 * s,
                    t_state,
                    s,
                    sample.opacity,
                );
                if loaded {
                    let nw = rw * press_scale;
                    let nh = rh * press_scale;
                    let nx = rx + (rw - nw) * 0.5;
                    let ny = ry + (rh - nh) * 0.5;
                    stroke_round_rect(
                        gfx,
                        RectF {
                            X: nx,
                            Y: ny,
                            Width: nw,
                            Height: nh,
                        },
                        16.0 * s * press_scale,
                        argb((140.0 * sample.opacity).round() as u8, 22, 163, 74),
                        1.2 * s,
                    );
                }
            } else {
                let fill_alpha =
                    ((if is_hover { 34.0 } else { 11.0 }) * sample.opacity).round() as u8;
                let fill_col = if is_hover {
                    argb(fill_alpha, ar, ag, ab)
                } else {
                    argb(fill_alpha, 255, 255, 255)
                };
                let border_col = if is_hover {
                    argb((170.0 * sample.opacity).round() as u8, ar, ag, ab)
                } else if loaded {
                    argb((115.0 * sample.opacity).round() as u8, 34, 197, 94)
                } else {
                    argb((22.0 * sample.opacity).round() as u8, 255, 255, 255)
                };

                fill_round_rect(gfx, rx, ry, rw, rh, 15.0 * s, fill_col);
                stroke_round_rect(
                    gfx,
                    RectF {
                        X: rx,
                        Y: ry,
                        Width: rw,
                        Height: rh,
                    },
                    15.0 * s,
                    border_col,
                    if is_hover { 1.5 * s } else { 1.0 * s },
                );
            }

            let (icon_cx, icon_cy, icon_sz) = if card.vertical_layout {
                (
                    rx + 32.0 * s * sample.scale,
                    ry + 31.0 * s * sample.scale,
                    32.0 * s * sample.scale * press_scale,
                )
            } else {
                (
                    rx + 34.0 * s * sample.scale,
                    ry + rh * 0.5,
                    32.0 * s * sample.scale * press_scale,
                )
            };
            draw_brand_icon(gfx, card.app, icon_cx, icon_cy, icon_sz, sample.opacity);

            if loaded {
                let da = (255.0 * sample.opacity).round() as u8;
                let dot_r = 4.2 * s * sample.scale * press_scale;
                let dx = icon_cx + icon_sz * 0.38;
                let dy = icon_cy + icon_sz * 0.38;
                let cutout = if light {
                    argb(da, 255, 255, 255)
                } else {
                    argb(da, 14, 20, 32)
                };
                fill_circle(gfx, dx, dy, dot_r + 1.5 * s, cutout);
                fill_circle(gfx, dx, dy, dot_r, argb(da, 34, 197, 94));
            }

            let k_w = 44.0 * s * sample.scale * press_scale;
            let k_h = 19.0 * s * sample.scale * press_scale;
            let kx = rx + rw - k_w - 12.0 * s;
            let ky = ry + 12.0 * s;
            if light {
                fill_round_rect(
                    gfx,
                    kx,
                    ky,
                    k_w,
                    k_h,
                    k_h * 0.5,
                    argb((255.0 * sample.opacity).round() as u8, 247, 247, 247),
                );
                stroke_round_rect(
                    gfx,
                    RectF {
                        X: kx,
                        Y: ky,
                        Width: k_w,
                        Height: k_h,
                    },
                    k_h * 0.5,
                    argb((255.0 * sample.opacity).round() as u8, 229, 229, 229),
                    1.0,
                );
            } else {
                fill_round_rect(
                    gfx,
                    kx,
                    ky,
                    k_w,
                    k_h,
                    6.0 * s,
                    argb((18.0 * sample.opacity).round() as u8, 255, 255, 255),
                );
            }
        }

        GdipDeleteGraphics(gfx);
    }

    // Phase 2: Crisp ClearType Vietnamese Typography
    let title_font = create_ui_font(
        (if vertical_cards { 28.0 } else { 22.0 } * s).round() as i32,
        FW_BOLD,
    );
    let card_title_font = create_ui_font((15.5 * s).round() as i32, FW_BOLD);
    let card_desc_font = create_ui_font((11.8 * s).round() as i32, FW_NORMAL);
    let tag_font = create_ui_font((10.5 * s).round() as i32, FW_SEMIBOLD);
    let hint_font = create_ui_font((11.5 * s).round() as i32, FW_NORMAL);

    let title_col = if light {
        gdi_rgb(34, 34, 34)
    } else {
        gdi_rgb(241, 245, 249)
    };
    let card_title_col = if light {
        gdi_rgb(34, 34, 34)
    } else {
        gdi_rgb(248, 250, 252)
    };
    let card_desc_col = if light {
        gdi_rgb(113, 113, 113)
    } else {
        gdi_rgb(148, 163, 184)
    };
    let tag_col = if light {
        gdi_rgb(113, 113, 113)
    } else {
        gdi_rgb(148, 163, 184)
    };
    let hint_col = if light {
        gdi_rgb(113, 113, 113)
    } else {
        gdi_rgb(100, 116, 139)
    };

    let header_title_rc = HitRect {
        x: grid_left,
        y: (grid_top - (if vertical_cards { 62.0 } else { 44.0 } * s).round() as i32)
            .max((14.0 * s).round() as i32),
        w: grid_w,
        h: (36.0 * s).round() as i32,
    };
    draw_gdi_text(
        hdc,
        "Social Lite",
        header_title_rc,
        title_font,
        title_col,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    for (idx, card) in cards.iter().enumerate() {
        let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
        if sample.opacity < 0.2 {
            continue;
        }
        let dy = (sample.offset_y * s).round() as i32;
        let loaded = state.loaded[card.app.index()];
        let desc = welcome_card_description(card.app, loaded, state.audio[idx]);

        let key_rc = HitRect {
            x: card.rect.x + card.rect.w - (56.0 * s).round() as i32,
            y: card.rect.y + dy + (12.0 * s).round() as i32,
            w: (44.0 * s).round() as i32,
            h: (19.0 * s).round() as i32,
        };
        draw_gdi_text(
            hdc,
            &format!("Ctrl+{}", idx + 1),
            key_rc,
            tag_font,
            tag_col,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let (name_rc, desc_rc) = if card.vertical_layout {
            let pad = (16.0 * s).round() as i32;
            let text_w = (card.rect.w - pad * 2).max(40);
            (
                HitRect {
                    x: card.rect.x + pad,
                    y: card.rect.y + dy + (56.0 * s).round() as i32,
                    w: text_w,
                    h: (22.0 * s).round() as i32,
                },
                HitRect {
                    x: card.rect.x + pad,
                    y: card.rect.y + dy + (81.0 * s).round() as i32,
                    w: text_w,
                    h: (42.0 * s).round() as i32,
                },
            )
        } else {
            let text_left = card.rect.x + (64.0 * s).round() as i32;
            let text_w = (card.rect.w - (76.0 * s).round() as i32).max(40);
            (
                HitRect {
                    x: text_left,
                    y: card.rect.y + dy + (12.0 * s).round() as i32,
                    w: (text_w - (48.0 * s).round() as i32).max(32),
                    h: (22.0 * s).round() as i32,
                },
                HitRect {
                    x: text_left,
                    y: card.rect.y + dy + (37.0 * s).round() as i32,
                    w: text_w,
                    h: (card.rect.h - (44.0 * s).round() as i32).max(20),
                },
            )
        };

        draw_gdi_text(
            hdc,
            card.app.name(),
            name_rc,
            card_title_font,
            card_title_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_gdi_text(
            hdc,
            desc,
            desc_rc,
            card_desc_font,
            card_desc_col,
            DT_LEFT | DT_WORDBREAK,
        );
    }

    let hint_sample = sample_unfold_item(elapsed_ms, AppId::COUNT, reduced_motion);
    if hint_sample.opacity >= 0.2 {
        let pdy = (hint_sample.offset_y * s).round() as i32;
        let hint_rc = HitRect {
            x: grid_left,
            y: (grid_bottom + pdy + (16.0 * s).round() as i32)
                .min(h - (28.0 * s).round() as i32),
            w: grid_w,
            h: (22.0 * s).round() as i32,
        };
        draw_gdi_text(
            hdc,
            "Mẹo: Chuột phải icon để đóng về 0 MB  •  Bấm nút ☀/🌙 để đổi Sáng/Tối  •  Alt + X để ẩn/hiện",
            hint_rc,
            hint_font,
            hint_col,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    DeleteObject(title_font);
    DeleteObject(card_title_font);
    DeleteObject(card_desc_font);
    DeleteObject(tag_font);
    DeleteObject(hint_font);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sidebar_layout_non_overlapping_across_dpi_scales() {
        for drawer_open in [true, false] {
            for (logical_h, scale) in [
                (520.0f32, 1.0f32),
                (600.0, 1.0),
                (820.0, 1.0),
                (820.0, 1.25),
                (820.0, 1.5),
                (820.0, 2.0),
            ] {
                let w = (SIDEBAR_LOGICAL_WIDTH as f32 * scale).round() as i32;
                let h = (logical_h * scale).round() as i32;
                let layout = compute_sidebar_layout(w, h, scale, drawer_open, 0);
                let expected = if drawer_open {
                    AppId::COUNT + 9
                } else {
                    9
                };
                assert_eq!(layout.items.len(), expected);

                let vp = layout.apps_viewport;
                let hit_rects: Vec<(SidebarAction, HitRect)> = layout
                    .items
                    .iter()
                    .filter_map(|it| match it.action {
                        SidebarAction::App(_) => it
                            .rect
                            .intersect_vertical(vp.top, vp.bottom)
                            .map(|r| (it.action, r)),
                        _ => Some((it.action, it.rect)),
                    })
                    .collect();

                for (i, (_, a)) in hit_rects.iter().enumerate() {
                    assert!(a.x >= 0 && a.x + a.w <= w);
                    assert!(a.y >= 0 && a.y + a.h <= h);
                    for (_, b) in hit_rects.iter().skip(i + 1) {
                        let overlaps_x = a.x < b.x + b.w && b.x < a.x + a.w;
                        let overlaps_y = a.y < b.y + b.h && b.y < a.y + a.h;
                        assert!(
                            !(overlaps_x && overlaps_y),
                            "Sidebar items overlapped (open={drawer_open}) at height {logical_h}, scale {scale}"
                        );
                    }
                }

                // Default height (820) must display all 8 icons without needing scroll
                if drawer_open && logical_h >= 820.0 {
                    assert_eq!(vp.max_scroll, 0);
                }
            }
        }
    }

    #[test]
    fn test_welcome_cards_layout_and_hit_testing() {
        for (w, h, scale) in [
            (500, 520, 1.0f32),
            (760, 640, 1.0),
            (1222, 820, 1.0),
            (1800, 1100, 1.5),
        ] {
            let cards = compute_welcome_cards(w, h, scale);
            assert_eq!(cards.len(), AppId::COUNT);
            for (i, a) in cards.iter().enumerate() {
                let cx = a.rect.x + a.rect.w / 2;
                let cy = a.rect.y + a.rect.h / 2;
                assert!(a.rect.contains(cx, cy));
                assert!(a.rect.x >= 0 && a.rect.x + a.rect.w <= w);
                assert!(a.rect.y >= 0 && a.rect.y + a.rect.h <= h);
                for b in cards.iter().skip(i + 1) {
                    let overlaps_x =
                        a.rect.x < b.rect.x + b.rect.w && b.rect.x < a.rect.x + a.rect.w;
                    let overlaps_y =
                        a.rect.y < b.rect.y + b.rect.h && b.rect.y < a.rect.y + a.rect.h;
                    assert!(
                        !(overlaps_x && overlaps_y),
                        "Welcome cards overlapped for {w}x{h}@{scale}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_unfold_rules_stagger_curve_remount_and_reduced_motion() {
        // Rule 2: Stagger delay is min(idx, 8) * 32ms (capped at 256ms)
        assert_eq!(unfold_stagger_delay_ms(0), 0.0);
        assert_eq!(unfold_stagger_delay_ms(1), 32.0);
        assert_eq!(unfold_stagger_delay_ms(2), 64.0);
        assert_eq!(unfold_stagger_delay_ms(3), 96.0);
        assert_eq!(unfold_stagger_delay_ms(8), 256.0);
        assert_eq!(unfold_stagger_delay_ms(20), 256.0);

        // Rule 1: unfoldItem starts at opacity=0, offset_y=-10, scale=0.985 and settles to 1, 0, 1
        let start = sample_unfold_item(0.0, 0, false);
        assert_eq!(start.opacity, 0.0);
        assert_eq!(start.offset_y, -10.0);
        assert!((start.scale - 0.985).abs() < 1e-5);
        assert!(!start.done);

        // Item 2 stays at initial state until its 64ms stagger delay begins
        let before_delay = sample_unfold_item(60.0, 2, false);
        assert_eq!(before_delay.opacity, 0.0);
        assert_eq!(before_delay.offset_y, -10.0);

        // Mid-flight unfolds strictly top-to-bottom (-10 -> 0) and monotonically increases
        let mid_early = sample_unfold_item(80.0, 0, false);
        let mid_late = sample_unfold_item(180.0, 0, false);
        assert!(mid_early.opacity > 0.0 && mid_early.opacity < mid_late.opacity);
        assert!(mid_early.offset_y > -10.0 && mid_early.offset_y < mid_late.offset_y);
        assert!(mid_late.offset_y <= 0.0);

        let end = sample_unfold_item(UNFOLD_ITEM_DURATION_MS + 96.0, 3, false);
        assert_eq!(end.opacity, 1.0);
        assert_eq!(end.offset_y, 0.0);
        assert_eq!(end.scale, 1.0);
        assert!(end.done);

        // Rule 1: unfoldPanel (240ms, scaleY 0.98 -> 1, y -10 -> 0)
        let p0 = sample_unfold_panel(0.0, false);
        assert_eq!(p0.opacity, 0.0);
        assert_eq!(p0.offset_y, -10.0);
        assert!((p0.scale_y - 0.98).abs() < 1e-5);
        let p1 = sample_unfold_panel(UNFOLD_PANEL_DURATION_MS, false);
        assert_eq!(p1.opacity, 1.0);
        assert_eq!(p1.offset_y, 0.0);
        assert_eq!(p1.scale_y, 1.0);
        assert!(p1.done);

        // Rule 1: prefers-reduced-motion bypasses all animation immediately
        let rm_item = sample_unfold_item(0.0, 3, true);
        assert_eq!(rm_item.opacity, 1.0);
        assert_eq!(rm_item.offset_y, 0.0);
        assert_eq!(rm_item.scale, 1.0);
        assert!(rm_item.done);

        let rm_panel = sample_unfold_panel(0.0, true);
        assert_eq!(rm_panel.opacity, 1.0);
        assert_eq!(rm_panel.offset_y, 0.0);
        assert_eq!(rm_panel.scale_y, 1.0);
        assert!(rm_panel.done);

        // Rule 3: Closing and reopening increments open_key to replay from t=0
        let mut anim = SidebarAnimState::new();
        let initial_key = anim.open_key;
        assert!(!anim.toggle_drawer()); // closed
        assert_eq!(anim.open_key, initial_key);
        assert!(anim.toggle_drawer()); // reopened -> new open_key
        assert_eq!(anim.open_key, initial_key + 1);
    }

    #[test]
    fn test_embedded_icon_png_assets_present() {
        for bytes in [
            ICON_ZALO_PNG,
            ICON_YOUTUBE_PNG,
            ICON_MESSENGER_PNG,
            ICON_FACEBOOK_PNG,
            ICON_TELEGRAM_PNG,
            ICON_INSTAGRAM_PNG,
            ICON_GEMINI_PNG,
            ICON_SHEETS_PNG,
            ICON_HUB_BLADES_PNG,
        ] {
            assert!(bytes.len() > 256);
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        }
    }
}
