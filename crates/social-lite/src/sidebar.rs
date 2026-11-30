use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use lite_core::to_wide;
use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, InvalidateRect, SelectObject, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HDC,
    HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    ColorAdjustTypeBitmap, ColorMatrix, ColorMatrixFlagsDefault, FillModeWinding, GdipAddPathArc,
    GdipAddPathLine, GdipClosePathFigure, GdipCreateBitmapFromStream, GdipCreateFromHDC,
    GdipCreateImageAttributes, GdipCreateLineBrushFromRect, GdipCreatePath, GdipCreatePen1,
    GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen,
    GdipDisposeImageAttributes, GdipDrawArc, GdipDrawImageRectRect, GdipDrawLine, GdipDrawLines,
    GdipDrawPath, GdipFillEllipse, GdipFillPath, GdipFillRectangle, GdipResetWorldTransform,
    GdipRotateWorldTransform, GdipSetImageAttributesColorMatrix, GdipSetInterpolationMode,
    GdipSetPenEndCap, GdipSetPenLineJoin, GdipSetPenStartCap, GdipSetSmoothingMode,
    GdipTranslateWorldTransform, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBitmap, GpBrush, GpGraphics, GpImage, GpImageAttributes, GpPath, GpPen,
    InterpolationModeHighQualityBicubic, LineCapRound, LineJoinRound, LinearGradientModeVertical,
    MatrixOrderPrepend, PointF, RectF, SmoothingModeAntiAlias, UnitPixel, WrapModeTileFlipXY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_POP, TTM_SETMAXTIPWIDTH,
    TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_F5,
};
use windows_sys::Win32::UI::Shell::SHCreateMemStream;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, KillTimer, LoadCursorW, MoveWindow,
    RegisterClassExW, SendMessageW, SetCursor, SetTimer, ShowWindow, SystemParametersInfoW,
    CS_HREDRAW, CS_VREDRAW, IDC_ARROW, IDC_HAND, SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_SHOW,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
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
        let max_ms = unfold_stagger_delay_ms(AppId::COUNT - 1) + UNFOLD_ITEM_DURATION_MS;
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
        let (hub, s4) = Self::load_from_bytes(ICON_HUB_BLADES_PNG);
        Self {
            apps: [zalo, yt, msg, fb],
            hub_blades: hub,
            _streams: [s0, s1, s2, s3, s4],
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
    Mute,
    AdBlock,
    Sleep,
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
pub struct WelcomeCard {
    pub app: AppId,
    pub rect: HitRect,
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
static SIDEBAR_HOVER: Mutex<Option<SidebarAction>> = Mutex::new(None);
static WELCOME_HOVER: Mutex<Option<AppId>> = Mutex::new(None);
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
    }
}

/// Computes exact physical pixel rectangles for all sidebar items.
/// When `drawer_open` is false, the 4 platform icons collapse cleanly under the top 4-blade hub icon.
pub fn compute_sidebar_items(
    width: i32,
    height: i32,
    scale: f32,
    drawer_open: bool,
) -> Vec<SidebarItem> {
    let s = scale.clamp(0.75, 3.0);
    let top_pad = (10.0 * s).round() as i32;
    let bottom_pad = (8.0 * s).round() as i32;

    let hub_w = (38.0 * s).round() as i32;
    let hub_h = hub_w;
    let hub_x = (width - hub_w) / 2;

    let tab_w = (38.0 * s).round() as i32;
    let tab_h = tab_w;
    let tab_x = (width - tab_w) / 2;
    let tab_gap = (6.0 * s).round() as i32;
    let apps_start_y = top_pad + hub_h + (8.0 * s).round() as i32;

    let mut items = Vec::with_capacity(if drawer_open { 11 } else { 7 });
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
        for (i, app) in AppId::ALL.into_iter().enumerate() {
            let y = apps_start_y + (i as i32) * (tab_h + tab_gap);
            items.push(SidebarItem {
                action: SidebarAction::App(app),
                rect: HitRect {
                    x: tab_x,
                    y,
                    w: tab_w,
                    h: tab_h,
                },
            });
        }
    }

    let ram_w = (46.0 * s).round() as i32;
    let ram_h = (22.0 * s).round() as i32;
    let ram_x = (width - ram_w) / 2;

    let util_w = (36.0 * s).round() as i32;
    let util_h = (30.0 * s).round() as i32;
    let util_x = (width - util_w) / 2;
    let util_gap = (4.0 * s).round() as i32;

    let top_reserve = apps_start_y + 4 * (tab_h + tab_gap) + (8.0 * s).round() as i32;
    let ram_y = (height - bottom_pad - ram_h).max(top_reserve);
    let util_actions = [
        SidebarAction::DiskClean,
        SidebarAction::Sleep,
        SidebarAction::AdBlock,
        SidebarAction::Mute,
        SidebarAction::Reload,
    ];

    let mut y = ram_y - util_gap - util_h;
    for action in util_actions {
        items.push(SidebarItem {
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

    items.push(SidebarItem {
        action: SidebarAction::TrimRam,
        rect: HitRect {
            x: ram_x,
            y: ram_y,
            w: ram_w,
            h: ram_h,
        },
    });

    items
}

/// Computes exact physical pixel rectangles for the 2x2 platform cards on the Welcome Launcher.
pub fn compute_welcome_cards(width: i32, height: i32, scale: f32) -> [WelcomeCard; AppId::COUNT] {
    let s = scale.clamp(0.75, 3.0);
    let pad_x = (28.0 * s).round() as i32;
    let gap = (16.0 * s).round() as i32;

    let avail_w = (width - pad_x * 2).max((260.0 * s).round() as i32);
    let grid_w = avail_w.min((680.0 * s).round() as i32);
    let card_w = ((grid_w - gap) / 2).max((120.0 * s).round() as i32);
    let card_h = (118.0 * s).round() as i32;

    let total_grid_h = card_h * 2 + gap;
    let start_x = (width - (card_w * 2 + gap)) / 2;
    let min_top = (92.0 * s).round() as i32;
    let centered_top = (height - total_grid_h) / 2 + (8.0 * s).round() as i32;
    let start_y = centered_top.max(min_top);

    [
        WelcomeCard {
            app: AppId::Zalo,
            rect: HitRect {
                x: start_x,
                y: start_y,
                w: card_w,
                h: card_h,
            },
        },
        WelcomeCard {
            app: AppId::YouTube,
            rect: HitRect {
                x: start_x + card_w + gap,
                y: start_y,
                w: card_w,
                h: card_h,
            },
        },
        WelcomeCard {
            app: AppId::Messenger,
            rect: HitRect {
                x: start_x,
                y: start_y + card_h + gap,
                w: card_w,
                h: card_h,
            },
        },
        WelcomeCard {
            app: AppId::Facebook,
            rect: HitRect {
                x: start_x + card_w + gap,
                y: start_y + card_h + gap,
                w: card_w,
                h: card_h,
            },
        },
    ]
}

fn tooltip_for_action(action: SidebarAction, state: &NativeUiSnapshot, drawer_open: bool) -> String {
    match action {
        SidebarAction::AppLauncher => {
            if drawer_open {
                "Social Lite • Bấm để thu gọn danh sách app".to_string()
            } else {
                "Social Lite • Bấm để mở sổ danh sách app".to_string()
            }
        }
        SidebarAction::App(app) => {
            let idx = app.index();
            let loaded = state.loaded[idx];
            let sleeping = state.sleeping[idx];
            let audio = state.audio[idx];
            let shortcut = idx + 1;
            let status = if !loaded {
                "Bấm để khởi chạy"
            } else if audio {
                "Đang phát âm thanh nền • Chuột phải để đóng (0 MB)"
            } else if sleeping {
                "Đang ngủ tiết kiệm RAM • Bấm để đánh thức • Chuột phải để đóng (0 MB)"
            } else {
                match app {
                    AppId::Zalo => {
                        "Đang giữ đoạn chat & thông báo • Chuột phải để đóng (0 MB)"
                    }
                    AppId::Messenger => {
                        "Chỉ nhắn tin chữ • Realtime RAM thấp • Chuột phải để đóng (0 MB)"
                    }
                    AppId::YouTube => {
                        "Đang mở • Tự giữ khi phát nhạc • Chuột phải để đóng (0 MB)"
                    }
                    AppId::Facebook => {
                        "Đang mở • Tự ngủ sau 2p, giữ nguyên feed • Chuột phải để đóng (0 MB)"
                    }
                }
            };
            format!("{} (Ctrl+{}) • {}", app.name(), shortcut, status)
        }
        SidebarAction::Reload => match state.active {
            Some(AppId::YouTube) => "Tải lại YouTube để lấy nội dung mới (F5)".to_string(),
            Some(AppId::Facebook) => "Tải lại Facebook để lấy bảng tin mới (F5)".to_string(),
            Some(app) => format!("Tải lại {} (F5)", app.name()),
            None => "Mở một ứng dụng rồi bấm để tải lại (F5)".to_string(),
        },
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
        SidebarAction::DiskClean => "Dọn dung lượng ổ đĩa (Giữ nguyên đăng nhập)".to_string(),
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
                    SendMessageW(tip_hwnd, TTM_ADDTOOLW, 0, &ti as *const TTTOOLINFOW as LPARAM);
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

    /// Ensures the sidebar app drawer is unfolded when switching tabs via keyboard or tray menu.
    pub fn ensure_drawer_open(&self) {
        let reopened = sidebar_anim_store()
            .lock()
            .map(|mut anim| anim.ensure_open())
            .unwrap_or(false);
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
    if ctrl_down {
        let app = match vk {
            0x31 => Some(AppId::Zalo),
            0x32 => Some(AppId::YouTube),
            0x33 => Some(AppId::Messenger),
            0x34 => Some(AppId::Facebook),
            _ => None,
        };
        if let Some(target) = app {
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
            let items =
                compute_sidebar_items(rc.right - rc.left, rc.bottom - rc.top, state.scale, drawer_open);
            let hit = items
                .into_iter()
                .find(|it| it.rect.contains(px, py))
                .map(|it| it.action);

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
        WM_LBUTTONUP => {
            let (px, py) = lparam_xy(lparam);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let state = current_snapshot();
            let drawer_open = current_drawer_open();
            let items =
                compute_sidebar_items(rc.right - rc.left, rc.bottom - rc.top, state.scale, drawer_open);
            if let Some(item) = items.into_iter().find(|it| it.rect.contains(px, py)) {
                match item.action {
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
            let items =
                compute_sidebar_items(rc.right - rc.left, rc.bottom - rc.top, state.scale, drawer_open);
            if let Some(item) = items.into_iter().find(|it| it.rect.contains(px, py)) {
                if let SidebarAction::App(app) = item.action {
                    if let Some(p) = UI_PROXY.get() {
                        let _ = p.send_event(UserEvent::UnloadTab(app));
                    }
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
            let reduced = prefers_reduced_motion();
            let (drawer_open, elapsed_ms, fan_angle) = sidebar_anim_store()
                .lock()
                .map(|a| (a.drawer_open, a.elapsed_ms(), a.fan_angle_deg))
                .unwrap_or((true, 9999.0, 0.0));

            paint_sidebar(
                mem_dc,
                w,
                h,
                &state,
                hover,
                drawer_open,
                elapsed_ms,
                fan_angle,
                reduced,
            );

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
            let hit = cards.into_iter().find(|c| c.rect.contains(px, py)).map(|c| c.app);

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
        WM_LBUTTONUP => {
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
            let reduced = prefers_reduced_motion();
            let elapsed_ms = welcome_anim_store()
                .lock()
                .map(|a| a.elapsed_ms())
                .unwrap_or(9999.0);
            paint_welcome(mem_dc, w, h, &state, hover, elapsed_ms, reduced);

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

unsafe fn fill_round_rect(gfx: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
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

/// Draws the circular 4-blade turbine Social Lite hub logo with smooth rotational spin on hover/click.
unsafe fn draw_hub_fan_icon(
    gfx: *mut GpGraphics,
    cx: f32,
    cy: f32,
    sz: f32,
    angle_deg: f32,
    is_hover: bool,
) {
    let r = sz * 0.5;
    fill_circle(gfx, cx, cy, r, argb(255, 16, 23, 38));
    stroke_circle(
        gfx,
        cx,
        cy,
        r - 0.6,
        argb(if is_hover { 95 } else { 42 }, 255, 255, 255),
        1.1,
    );

    if let Some(bmps) = brand_bitmaps() {
        let blades = bmps.hub_blades_bmp();
        if !blades.is_null() {
            GdipTranslateWorldTransform(gfx, cx, cy, MatrixOrderPrepend);
            GdipRotateWorldTransform(gfx, angle_deg, MatrixOrderPrepend);
            draw_bitmap_centered(gfx, blades, 0.0, 0.0, sz * 0.96, 1.0);
            GdipResetWorldTransform(gfx);
        }
    }

    // Center hub cap
    fill_circle(gfx, cx, cy, sz * 0.135, argb(255, 15, 21, 34));
    fill_circle(gfx, cx, cy, sz * 0.084, argb(255, 248, 250, 252));
}

/// Draws the exact embedded brand logo from `Icon/` centered at `(cx, cy)`.
unsafe fn draw_brand_icon(gfx: *mut GpGraphics, app: AppId, cx: f32, cy: f32, sz: f32, opacity: f32) {
    if let Some(bmps) = brand_bitmaps() {
        let bmp = bmps.app_bmp(app);
        if !bmp.is_null() {
            // YouTube horizontal pill benefits from a slight +10% visual width balance next to square/circle logos
            let draw_sz = match app {
                AppId::YouTube => sz * 1.12,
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
    let pen = make_round_pen(color, (1.85 * s).max(1.5));
    if pen.is_null() {
        return;
    }

    match action {
        SidebarAction::Reload => {
            let r = 6.4 * s;
            GdipDrawArc(gfx, pen, cx - r, cy - r, r * 2.0, r * 2.0, 35.0, 290.0);
            let ax = cx + r * 0.82;
            let ay = cy - r * 0.56;
            GdipDrawLine(gfx, pen, ax, ay - 3.6 * s, ax, ay);
            GdipDrawLine(gfx, pen, ax - 3.6 * s, ay, ax, ay);
        }
        SidebarAction::Mute => {
            let pts = [
                PointF {
                    X: cx - 6.0 * s,
                    Y: cy - 2.3 * s,
                },
                PointF {
                    X: cx - 3.0 * s,
                    Y: cy - 2.3 * s,
                },
                PointF {
                    X: cx + 0.5 * s,
                    Y: cy - 5.5 * s,
                },
                PointF {
                    X: cx + 0.5 * s,
                    Y: cy + 5.5 * s,
                },
                PointF {
                    X: cx - 3.0 * s,
                    Y: cy + 2.3 * s,
                },
                PointF {
                    X: cx - 6.0 * s,
                    Y: cy + 2.3 * s,
                },
                PointF {
                    X: cx - 6.0 * s,
                    Y: cy - 2.3 * s,
                },
            ];
            GdipDrawLines(gfx, pen, pts.as_ptr(), pts.len() as i32);
            if muted {
                GdipDrawLine(
                    gfx,
                    pen,
                    cx + 3.2 * s,
                    cy - 2.6 * s,
                    cx + 7.2 * s,
                    cy + 2.6 * s,
                );
                GdipDrawLine(
                    gfx,
                    pen,
                    cx + 7.2 * s,
                    cy - 2.6 * s,
                    cx + 3.2 * s,
                    cy + 2.6 * s,
                );
            } else {
                GdipDrawArc(
                    gfx,
                    pen,
                    cx - 0.5 * s,
                    cy - 4.0 * s,
                    5.5 * s,
                    8.0 * s,
                    -50.0,
                    100.0,
                );
                GdipDrawArc(
                    gfx,
                    pen,
                    cx + 0.5 * s,
                    cy - 6.2 * s,
                    7.5 * s,
                    12.4 * s,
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
                    Y: cy - 7.6 * s,
                };
                let tr = PointF {
                    X: cx + 6.2 * s,
                    Y: cy - 5.2 * s,
                };
                let br = PointF {
                    X: cx + 5.4 * s,
                    Y: cy + 1.5 * s,
                };
                let bot = PointF {
                    X: cx,
                    Y: cy + 7.6 * s,
                };
                let bl = PointF {
                    X: cx - 5.4 * s,
                    Y: cy + 1.5 * s,
                };
                let tl = PointF {
                    X: cx - 6.2 * s,
                    Y: cy - 5.2 * s,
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
                        X: cx - 2.6 * s,
                        Y: cy + 0.2 * s,
                    },
                    PointF {
                        X: cx - 0.5 * s,
                        Y: cy + 2.4 * s,
                    },
                    PointF {
                        X: cx + 3.2 * s,
                        Y: cy - 2.2 * s,
                    },
                ];
                GdipDrawLines(gfx, pen, chk.as_ptr(), chk.len() as i32);
            } else {
                GdipDrawLine(
                    gfx,
                    pen,
                    cx - 2.5 * s,
                    cy - 2.5 * s,
                    cx + 2.5 * s,
                    cy + 2.5 * s,
                );
            }
        }
        SidebarAction::Sleep => {
            let r = 6.3 * s;
            GdipDrawArc(gfx, pen, cx - r, cy - r, r * 2.0, r * 2.0, 20.0, 240.0);
            GdipDrawArc(
                gfx,
                pen,
                cx - 1.5 * s,
                cy - 5.8 * s,
                9.2 * s,
                9.2 * s,
                115.0,
                140.0,
            );
        }
        SidebarAction::DiskClean => {
            GdipDrawLine(
                gfx,
                pen,
                cx - 6.2 * s,
                cy - 4.4 * s,
                cx + 6.2 * s,
                cy - 4.4 * s,
            );
            GdipDrawLine(
                gfx,
                pen,
                cx - 2.4 * s,
                cy - 6.5 * s,
                cx + 2.4 * s,
                cy - 6.5 * s,
            );
            let body = [
                PointF {
                    X: cx - 4.8 * s,
                    Y: cy - 4.4 * s,
                },
                PointF {
                    X: cx - 3.8 * s,
                    Y: cy + 6.4 * s,
                },
                PointF {
                    X: cx + 3.8 * s,
                    Y: cy + 6.4 * s,
                },
                PointF {
                    X: cx + 4.8 * s,
                    Y: cy - 4.4 * s,
                },
            ];
            GdipDrawLines(gfx, pen, body.as_ptr(), body.len() as i32);
            GdipDrawLine(
                gfx,
                pen,
                cx - 1.5 * s,
                cy - 1.2 * s,
                cx - 1.5 * s,
                cy + 3.6 * s,
            );
            GdipDrawLine(
                gfx,
                pen,
                cx + 1.5 * s,
                cy - 1.2 * s,
                cx + 1.5 * s,
                cy + 3.6 * s,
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
    drawer_open: bool,
    elapsed_ms: f32,
    fan_angle_deg: f32,
    reduced_motion: bool,
) {
    let s = state.scale.clamp(0.75, 3.0);
    let items = compute_sidebar_items(w, h, s, drawer_open);
    let panel_sample = sample_unfold_panel(elapsed_ms, reduced_motion);

    // Phase 1: GDI+ anti-aliased vector & exact logo layer
    let mut gfx: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(hdc, &mut gfx);
    if !gfx.is_null() {
        GdipSetSmoothingMode(gfx, SmoothingModeAntiAlias);

        // Background gradient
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

        // Right 1px divider line
        let mut border_pen: *mut GpPen = null_mut();
        GdipCreatePen1(argb(24, 255, 255, 255), 1.0, UnitPixel, &mut border_pen);
        if !border_pen.is_null() {
            GdipDrawLine(gfx, border_pen, (w - 1) as f32, 0.0, (w - 1) as f32, h as f32);
            GdipDeletePen(border_pen);
        }

        // Rule 1 & 3: Subtle unfolding panel backdrop behind the 4 apps (animate-unfold-panel: 240ms)
        if drawer_open && panel_sample.opacity > 0.01 {
            let app_rects: Vec<HitRect> = items
                .iter()
                .filter_map(|it| match it.action {
                    SidebarAction::App(_) => Some(it.rect),
                    _ => None,
                })
                .collect();
            if let (Some(first), Some(last)) = (app_rects.first(), app_rects.last()) {
                let top_y = first.y as f32 - 3.0 * s;
                let base_h = (last.y + last.h - first.y) as f32 + 6.0 * s;
                let panel_w = 42.0 * s;
                let panel_x = (w as f32 - panel_w) * 0.5;
                let panel_y = top_y + panel_sample.offset_y * s;
                let panel_h = base_h * panel_sample.scale_y;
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

        // Subtle separator line above utility group
        if let Some(reload_item) = items.iter().find(|it| it.action == SidebarAction::Reload) {
            let div_y = reload_item.rect.y as f32 - 8.0 * s;
            let div_w = 24.0 * s;
            let mut div_pen: *mut GpPen = null_mut();
            GdipCreatePen1(argb(26, 255, 255, 255), 1.0, UnitPixel, &mut div_pen);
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

        // Draw every borderless icon item
        for item in &items {
            let is_hover = hover == Some(item.action);
            let rx = item.rect.x as f32;
            let ry = item.rect.y as f32;
            let rw = item.rect.w as f32;
            let rh = item.rect.h as f32;
            let cx = rx + rw * 0.5;
            let cy = ry + rh * 0.5;

            match item.action {
                SidebarAction::AppLauncher => {
                    // Top circular 4-blade spinning fan logo (borderless)
                    let hub_sz = if is_hover { 31.5 * s } else { 30.0 * s };
                    draw_hub_fan_icon(gfx, cx, cy, hub_sz, fan_angle_deg, is_hover);

                    // When app list is folded, show green dot if any app is active/loaded
                    if !drawer_open && state.loaded.iter().any(|&v| v) {
                        let dot_r = 3.6 * s;
                        let dx = cx + hub_sz * 0.36;
                        let dy = cy + hub_sz * 0.36;
                        fill_circle(gfx, dx, dy, dot_r + 1.3 * s, argb(255, 17, 22, 34));
                        fill_circle(gfx, dx, dy, dot_r, argb(255, 34, 197, 94));
                    }
                }
                SidebarAction::App(app) => {
                    let idx = app.index();
                    let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
                    if sample.opacity <= 0.005 {
                        continue;
                    }

                    let active = state.active == Some(app);
                    let loaded = state.loaded[idx];
                    let sleeping = state.sleeping[idx];
                    let audio = state.audio[idx];

                    // Borderless icon-only presentation: NO box, NO outer border!
                    // Transform origin: top center -> apply offset_y (-10px -> 0) and scale (0.985 -> 1)
                    let hover_lift = if is_hover { -1.2 * s } else { 0.0 };
                    let top_anchor_y = ry + sample.offset_y * s + hover_lift;
                    let draw_cy = top_anchor_y + (rh * 0.5) * sample.scale;
                    let base_sz = if is_hover { 27.5 * s } else { 26.0 * s };
                    let icon_sz = base_sz * sample.scale;

                    // Subtle left green indicator bar on the currently focused app (no box around icon)
                    if active {
                        let bar_alpha = (255.0 * sample.opacity).round() as u8;
                        fill_round_rect(
                            gfx,
                            0.0,
                            draw_cy - 9.0 * s,
                            3.0 * s,
                            18.0 * s,
                            1.5 * s,
                            argb(bar_alpha, 34, 197, 94),
                        );
                    }

                    // Exact logo from Icon/ (slightly dimmed when unloaded = 0 MB, vivid when loaded/hovered)
                    let base_alpha = if active || loaded {
                        if sleeping && !active { 0.78 } else { 1.0 }
                    } else if is_hover {
                        0.96
                    } else {
                        0.64
                    };
                    draw_brand_icon(gfx, app, cx, draw_cy, icon_sz, base_alpha * sample.opacity);

                    // Green status dot when clicked/loaded (Cyan=Audio, Violet=Sleeping, Green=Loaded/Active)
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
                        let dot_r = 4.0 * s * sample.scale;
                        let dx = cx + icon_sz * 0.39;
                        let dy = draw_cy + icon_sz * 0.39;
                        fill_circle(gfx, dx, dy, dot_r + 1.4 * s, argb(da, 17, 22, 34));
                        fill_circle(gfx, dx, dy, dot_r, argb(da, dr, dg, db));
                    }

                    // Unread red pill background (text drawn in Phase 2)
                    if state.unread[idx] > 0 {
                        let ba = (255.0 * sample.opacity).round() as u8;
                        let bh = 14.5 * s;
                        let bw = if state.unread[idx] > 9 { 20.5 * s } else { 14.5 * s };
                        let bx = rx + rw - bw + 3.0 * s;
                        let by = top_anchor_y - 2.0 * s;
                        fill_round_rect(gfx, bx, by, bw, bh, bh * 0.5, argb(ba, 239, 68, 68));
                    }
                }
                SidebarAction::TrimRam => {
                    // Clean borderless RAM readout (no box border)
                }
                _ => {
                    // Borderless utility icons: no box, no outer border — color icon directly!
                    let icon_col = match item.action {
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
                        _ => {
                            if is_hover {
                                argb(255, 74, 222, 128)
                            } else {
                                argb(255, 148, 163, 184)
                            }
                        }
                    };
                    let lift = if is_hover { -s } else { 0.0 };
                    draw_util_icon(gfx, item.action, cx, cy + lift, s, icon_col, state);
                }
            }
        }

        GdipDeleteGraphics(gfx);
    }

    // Phase 2: Crisp ClearType GDI text (badges + borderless RAM readout)
    let badge_font = create_ui_font((10.0 * s).round() as i32, FW_BOLD);
    let ram_font = create_ui_font((10.5 * s).round() as i32, FW_BOLD);

    for item in &items {
        match item.action {
            SidebarAction::App(app) => {
                let idx = app.index();
                let count = state.unread[idx];
                if count > 0 {
                    let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
                    if sample.opacity < 0.35 {
                        continue;
                    }
                    let label = if count > 99 {
                        "99+".to_string()
                    } else {
                        count.to_string()
                    };
                    let bh = (14.5 * s).round() as i32;
                    let bw = if count > 9 {
                        (20.5 * s).round() as i32
                    } else {
                        (14.5 * s).round() as i32
                    };
                    let badge_rc = HitRect {
                        x: item.rect.x + item.rect.w - bw + (3.0 * s).round() as i32,
                        y: item.rect.y
                            + (sample.offset_y * s).round() as i32
                            - (2.0 * s).round() as i32,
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
            }
            SidebarAction::TrimRam => {
                let ram_label = format!("{}M", state.ram_mb.round().max(1.0) as u64);
                let text_col = if hover == Some(SidebarAction::TrimRam) {
                    gdi_rgb(74, 222, 128)
                } else {
                    gdi_rgb(125, 211, 252)
                };
                draw_gdi_text(
                    hdc,
                    &ram_label,
                    item.rect,
                    ram_font,
                    text_col,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
            _ => {}
        }
    }

    DeleteObject(badge_font);
    DeleteObject(ram_font);
}

unsafe fn paint_welcome(
    hdc: HDC,
    w: i32,
    h: i32,
    state: &NativeUiSnapshot,
    hover: Option<AppId>,
    elapsed_ms: f32,
    reduced_motion: bool,
) {
    let s = state.scale.clamp(0.75, 3.0);
    let cards = compute_welcome_cards(w, h, s);
    let grid_top = cards[0].rect.y;
    let grid_bottom = cards[2].rect.y + cards[2].rect.h;
    let grid_left = cards[0].rect.x;
    let grid_w = (cards[1].rect.x + cards[1].rect.w) - grid_left;

    // Phase 1: GDI+ vectors & exact logos from Icon/ with top-down staggered unfold
    let mut gfx: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(hdc, &mut gfx);
    if !gfx.is_null() {
        GdipSetSmoothingMode(gfx, SmoothingModeAntiAlias);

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

        // Draw 4 interactive platform cards using exact Icon/ logos + Rule 1-2 stagger unfold
        for (idx, card) in cards.iter().enumerate() {
            let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
            if sample.opacity <= 0.005 {
                continue;
            }

            let is_hover = hover == Some(card.app);
            let loaded = state.loaded[card.app.index()];
            let (ar, ag, ab) = app_accent_rgb(card.app);

            let fill_alpha = ((if is_hover { 34.0 } else { 11.0 }) * sample.opacity).round() as u8;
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

            let base_w = card.rect.w as f32;
            let base_h = card.rect.h as f32;
            let rw = base_w * sample.scale;
            let rh = base_h * sample.scale;
            let rx = card.rect.x as f32 + (base_w - rw) * 0.5;
            let ry = card.rect.y as f32 + sample.offset_y * s;

            fill_round_rect(gfx, rx, ry, rw, rh, 16.0 * s, fill_col);
            stroke_round_rect(
                gfx,
                RectF {
                    X: rx,
                    Y: ry,
                    Width: rw,
                    Height: rh,
                },
                16.0 * s,
                border_col,
                if is_hover { 1.5 * s } else { 1.0 * s },
            );

            // Exact logo from Icon/ directly on card (borderless — no clunky colored square behind it!)
            let icon_cx = rx + 42.0 * s * sample.scale;
            let icon_cy = ry + rh * 0.5;
            let icon_sz = 38.0 * s * sample.scale;
            draw_brand_icon(gfx, card.app, icon_cx, icon_cy, icon_sz, sample.opacity);

            // Green status dot when loaded
            if loaded {
                let da = (255.0 * sample.opacity).round() as u8;
                let dot_r = 4.6 * s * sample.scale;
                let dx = icon_cx + icon_sz * 0.38;
                let dy = icon_cy + icon_sz * 0.38;
                fill_circle(gfx, dx, dy, dot_r + 1.6 * s, argb(da, 14, 20, 32));
                fill_circle(gfx, dx, dy, dot_r, argb(da, 34, 197, 94));
            }

            // Shortcut tag top-right of card
            let k_w = 46.0 * s * sample.scale;
            let k_h = 20.0 * s * sample.scale;
            fill_round_rect(
                gfx,
                rx + rw - k_w - 14.0 * s,
                ry + 14.0 * s,
                k_w,
                k_h,
                6.0 * s,
                argb((18.0 * sample.opacity).round() as u8, 255, 255, 255),
            );
        }

        GdipDeleteGraphics(gfx);
    }

    // Phase 2: Crisp ClearType Vietnamese Typography
    let title_font = create_ui_font((28.0 * s).round() as i32, FW_BOLD);
    let card_title_font = create_ui_font((17.0 * s).round() as i32, FW_BOLD);
    let card_desc_font = create_ui_font((12.5 * s).round() as i32, FW_NORMAL);
    let tag_font = create_ui_font((11.0 * s).round() as i32, FW_SEMIBOLD);
    let hint_font = create_ui_font((12.0 * s).round() as i32, FW_NORMAL);

    let header_title_rc = HitRect {
        x: grid_left,
        y: (grid_top - (64.0 * s).round() as i32).max((20.0 * s).round() as i32),
        w: grid_w,
        h: (38.0 * s).round() as i32,
    };
    draw_gdi_text(
        hdc,
        "Social Lite",
        header_title_rc,
        title_font,
        gdi_rgb(241, 245, 249),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    for (idx, card) in cards.iter().enumerate() {
        let sample = sample_unfold_item(elapsed_ms, idx, reduced_motion);
        if sample.opacity < 0.2 {
            continue;
        }
        let dy = (sample.offset_y * s).round() as i32;
        let loaded = state.loaded[card.app.index()];
        let text_left = card.rect.x + (80.0 * s).round() as i32;
        let text_w = (card.rect.w - (96.0 * s).round() as i32).max(40);

        let name_rc = HitRect {
            x: text_left,
            y: card.rect.y + dy + (18.0 * s).round() as i32,
            w: text_w - (52.0 * s).round() as i32,
            h: (24.0 * s).round() as i32,
        };
        draw_gdi_text(
            hdc,
            card.app.name(),
            name_rc,
            card_title_font,
            gdi_rgb(248, 250, 252),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let key_rc = HitRect {
            x: card.rect.x + card.rect.w - (60.0 * s).round() as i32,
            y: card.rect.y + dy + (14.0 * s).round() as i32,
            w: (46.0 * s).round() as i32,
            h: (20.0 * s).round() as i32,
        };
        draw_gdi_text(
            hdc,
            &format!("Ctrl+{}", idx + 1),
            key_rc,
            tag_font,
            gdi_rgb(148, 163, 184),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let desc = match card.app {
            AppId::Zalo => {
                if loaded {
                    "Đang chạy ngầm • Giữ nguyên đoạn chat & thông báo"
                } else {
                    "Bật lên sẽ giữ nguyên đoạn chat & thông báo"
                }
            }
            AppId::YouTube => {
                if state.audio[idx] {
                    "Đang phát nhạc nền • Đã bật chặn quảng cáo YouTube"
                } else if loaded {
                    "Đang mở • Tự giữ nhạc nền khi chuyển sang Facebook/Zalo"
                } else {
                    "Giữ nhạc nền khi đổi tab • Chặn quảng cáo"
                }
            }
            AppId::Messenger => {
                if loaded {
                    "Chỉ nhắn tin chữ • Đã tắt call/video/GIF/Stories"
                } else {
                    "Chat chữ realtime • Không nạp call/video/GIF/Stories"
                }
            }
            AppId::Facebook => {
                if loaded {
                    "Đang mở • Chặn bài tài trợ • Tự ngủ 2p, giữ nguyên feed"
                } else {
                    "Chặn bài tài trợ • Tự ngủ 2p, giữ nguyên feed"
                }
            }
        };

        let desc_rc = HitRect {
            x: text_left,
            y: card.rect.y + dy + (48.0 * s).round() as i32,
            w: text_w,
            h: (54.0 * s).round() as i32,
        };
        draw_gdi_text(
            hdc,
            desc,
            desc_rc,
            card_desc_font,
            gdi_rgb(148, 163, 184),
            DT_LEFT | DT_WORDBREAK,
        );
    }

    let hint_sample = sample_unfold_item(elapsed_ms, AppId::COUNT, reduced_motion);
    if hint_sample.opacity >= 0.2 {
        let pdy = (hint_sample.offset_y * s).round() as i32;
        let hint_rc = HitRect {
            x: grid_left,
            y: grid_bottom + pdy + (22.0 * s).round() as i32,
            w: grid_w,
            h: (24.0 * s).round() as i32,
        };
        draw_gdi_text(
            hdc,
            "Mẹo: Bấm logo quạt góc trên để đóng/mở sổ app  •  Chuột phải icon để đóng về 0 MB  •  Alt + X để ẩn/hiện",
            hint_rc,
            hint_font,
            gdi_rgb(100, 116, 139),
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
                (820.0, 1.0),
                (820.0, 1.25),
                (820.0, 1.5),
                (820.0, 2.0),
            ] {
                let w = (SIDEBAR_LOGICAL_WIDTH as f32 * scale).round() as i32;
                let h = (logical_h * scale).round() as i32;
                let items = compute_sidebar_items(w, h, scale, drawer_open);
                assert_eq!(items.len(), if drawer_open { 11 } else { 7 });

                for (i, a) in items.iter().enumerate() {
                    assert!(a.rect.x >= 0 && a.rect.x + a.rect.w <= w);
                    assert!(a.rect.y >= 0 && a.rect.y + a.rect.h <= h);
                    for b in items.iter().skip(i + 1) {
                        let overlaps_x =
                            a.rect.x < b.rect.x + b.rect.w && b.rect.x < a.rect.x + a.rect.w;
                        let overlaps_y =
                            a.rect.y < b.rect.y + b.rect.h && b.rect.y < a.rect.y + a.rect.h;
                        assert!(
                            !(overlaps_x && overlaps_y),
                            "Sidebar items overlapped (open={drawer_open}) at height {logical_h}, scale {scale}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn test_welcome_cards_layout_and_hit_testing() {
        for (w, h, scale) in [(500, 520, 1.0f32), (1222, 820, 1.0), (1800, 1100, 1.5)] {
            let cards = compute_welcome_cards(w, h, scale);
            for (i, a) in cards.iter().enumerate() {
                let cx = a.rect.x + a.rect.w / 2;
                let cy = a.rect.y + a.rect.h / 2;
                assert!(a.rect.contains(cx, cy));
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
            ICON_HUB_BLADES_PNG,
        ] {
            assert!(bytes.len() > 256);
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        }
    }
}
