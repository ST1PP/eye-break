//! Diálogo de descanso: ventana por capas sin foco, Direct2D y cuenta regresiva.
//!
//! Se dibuja en un DIB de 32 bits premultiplicado y se presenta con
//! `UpdateLayeredWindow`, que es lo que permite el alfa por píxel de las
//! esquinas redondeadas sin robar el foco.

use std::cell::Cell;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use eyebreak_engine::BreakKind;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, HBITMAP, HBRUSH, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, ReleaseDC, ScreenToClient, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapLockRead,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW,
    HICON, HWND_TOPMOST, IDC_ARROW, IDC_HAND, KillTimer, LoadCursorW, MA_NOACTIVATE, PostMessageW,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SetCursor,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SETCURSOR, WM_TIMER,
    WNDCLASS_STYLES, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::{Error, PCWSTR, Result, w};

use crate::app::WM_DIALOG_EVENT;
use crate::log;
use crate::ui;

/// Códigos que el diálogo envía a la ventana oculta.
pub const EVENT_SKIP: u32 = 1;
pub const EVENT_POSTPONE: u32 = 2;
pub const EVENT_CLOSED: u32 = 3;
/// R11: canje de los pendientes desde el aviso de resumen.
pub const EVENT_REDEEM: u32 = 4;

// Geometría en DIPs (se escala con el DPI del monitor).
const CARD_W: f32 = 380.0;
const CARD_H: f32 = 204.0;
const PAD: f32 = 20.0;
const INNER_W: f32 = CARD_W - PAD * 2.0;
const RADIUS: f32 = 12.0;
const HEADER_Y: f32 = 20.0;
const BODY_Y: f32 = 57.0;
const HINT_Y: f32 = 92.0;
const BAR_Y: f32 = 125.0;
const BAR_H: f32 = 5.0;
const ROW_Y: f32 = 147.0;
const ROW_H: f32 = 34.0;
const PILL_W: f32 = 104.0;
const PILL_X: f32 = CARD_W - PAD - 44.0 - 12.0 - PILL_W;
const SKIP_W: f32 = 44.0;
const SKIP_X: f32 = CARD_W - PAD - SKIP_W;
const BADGE_W: f32 = 78.0;
const BADGE_H: f32 = 22.0;
const MARGIN: f32 = 16.0;

const ANIM_TIMER: usize = 1;
const FRAME_MS: u32 = 16;
const FADE_MS: f32 = 150.0;

/// Ancho del botón del aviso de pendientes.
const REDEEM_W: f32 = 156.0;
const REDEEM_X: f32 = CARD_W - PAD - REDEEM_W;

const WM_MOUSELEAVE: u32 = 0x02A3;

/// R11: resumen de pendientes al salir de pantalla completa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub slots: u32,
    pub suggested: BreakKind,
}

/// Datos para abrir el aviso.
pub struct Spec {
    pub kind: BreakKind,
    pub can_postpone: bool,
    pub postponed: bool,
    pub total: Duration,
    /// Tip que se muestra en el aviso.
    pub tip: String,
    /// Si está presente, el aviso es el resumen de pendientes (R11).
    pub summary: Option<Summary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Postpone,
    Skip,
    Redeem,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Fade {
    None,
    In(f32),
    Out(f32),
}

/// Ventana del aviso.
pub struct Dialog {
    hwnd: HWND,
    owner: HWND,
    kind: BreakKind,
    can_postpone: bool,
    postponed: bool,
    total: Duration,
    tip: String,
    summary: Option<Summary>,
    remaining: Duration,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f32,
    alpha: f32,
    fade: Fade,
    hovered: Option<Hit>,
    pressed: Option<Hit>,
    tracking: bool,
    closing: bool,
    closed: bool,
    hand: windows::Win32::UI::WindowsAndMessaging::HCURSOR,
    renderer: Option<Renderer>,
    graphics_error: Cell<bool>,
}

impl Dialog {
    /// Crea la ventana y sus recursos gráficos. Aún no la muestra.
    pub fn new(owner: HWND, spec: Spec) -> Result<Box<Self>> {
        ensure_class()?;

        let hinstance = HINSTANCE(unsafe { GetModuleHandleW(None)?.0 });
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                w!("EyeBreakDialog"),
                w!("Eye Break"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinstance),
                None,
            )?
        };

        let (x, y, width, height, dpi) = place();
        let renderer = match Renderer::new(width, height, dpi) {
            Ok(renderer) => renderer,
            Err(error) => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(error);
            }
        };
        let hand = unsafe { LoadCursorW(None, IDC_HAND) }.unwrap_or_default();

        let mut dialog = Box::new(Self {
            hwnd,
            owner,
            kind: spec.kind,
            can_postpone: spec.can_postpone,
            postponed: spec.postponed,
            total: spec.total,
            tip: spec.tip,
            summary: spec.summary,
            remaining: spec.total,
            x,
            y,
            width,
            height,
            scale: dpi / 96.0,
            alpha: 0.0,
            fade: Fade::None,
            hovered: None,
            pressed: None,
            tracking: false,
            closing: false,
            closed: false,
            hand,
            renderer: Some(renderer),
            graphics_error: Cell::new(false),
        });

        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *dialog) as *mut Self as isize);
        }

        Ok(dialog)
    }

    /// Coloca, muestra y arranca el fundido de entrada.
    pub fn show(&mut self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                self.x,
                self.y,
                self.width,
                self.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }

        self.alpha = 0.0;
        self.fade = Fade::In(0.0);
        self.paint();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        if !self.start_timer() {
            // Sin temporizador no hay fundido: se muestra directamente.
            self.alpha = 1.0;
            self.fade = Fade::None;
            self.paint();
        }
    }

    /// Actualiza la cuenta regresiva (solo repinta si cambia el segundo).
    pub fn set_remaining(&mut self, remaining: Duration) {
        if remaining.as_secs() != self.remaining.as_secs() {
            self.remaining = remaining;
            self.paint();
        }
    }

    /// ¿Es el aviso de pendientes (R11)?
    pub fn is_summary(&self) -> bool {
        self.summary.is_some()
    }

    /// Actualiza el resumen si cambió el número de pendientes.
    pub fn set_summary(&mut self, slots: u32, suggested: BreakKind) {
        if self.summary != Some(Summary { slots, suggested }) {
            self.summary = Some(Summary { slots, suggested });
            self.paint();
        }
    }

    /// Inicia el fundido de salida. Idempotente.
    pub fn begin_close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.hovered = None;
        self.pressed = None;
        if self.alpha <= 0.0 {
            self.finish_close();
            return;
        }
        self.fade = Fade::Out(self.alpha);
        if !self.start_timer() {
            self.finish_close();
        }
    }

    fn start_timer(&self) -> bool {
        unsafe { SetTimer(Some(self.hwnd), ANIM_TIMER, FRAME_MS, None) != 0 }
    }

    fn on_timer(&mut self) {
        let step = FRAME_MS as f32 / FADE_MS;
        match self.fade {
            Fade::In(progress) => {
                let progress = (progress + step).min(1.0);
                self.alpha = progress;
                self.fade = Fade::In(progress);
                if progress >= 1.0 {
                    self.fade = Fade::None;
                    unsafe {
                        let _ = KillTimer(Some(self.hwnd), ANIM_TIMER);
                    }
                }
                self.paint();
            }
            Fade::Out(progress) => {
                let progress = (progress - step).max(0.0);
                self.alpha = progress;
                self.fade = Fade::Out(progress);
                self.paint();
                if progress <= 0.0 {
                    self.finish_close();
                }
            }
            Fade::None => {}
        }
    }

    fn finish_close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.fade = Fade::None;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), ANIM_TIMER);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = PostMessageW(
                Some(self.owner),
                WM_DIALOG_EVENT,
                WPARAM(EVENT_CLOSED as usize),
                LPARAM(0),
            );
        }
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<Hit> {
        let x = x as f32 / self.scale;
        let y = y as f32 / self.scale;
        if (ROW_Y..=ROW_Y + ROW_H).contains(&y) {
            if self.summary.is_some() {
                if (REDEEM_X..=REDEEM_X + REDEEM_W).contains(&x) {
                    return Some(Hit::Redeem);
                }
                return None;
            }
            if self.can_postpone && (PILL_X..=PILL_X + PILL_W).contains(&x) {
                return Some(Hit::Postpone);
            }
            if (SKIP_X..=SKIP_X + SKIP_W).contains(&x) {
                return Some(Hit::Skip);
            }
        }
        None
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        self.hit_test(x, y)
    }

    fn on_mouse_move(&mut self, x: i32, y: i32) {
        if !self.closing {
            let hit = self.hit_test(x, y);
            if hit != self.hovered {
                self.hovered = hit;
                self.paint();
            }
        }

        if !self.tracking {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            self.tracking = true;
        }
    }

    fn on_mouse_leave(&mut self) {
        self.tracking = false;
        if self.hovered.take().is_some() {
            self.paint();
        }
    }

    fn on_button_down(&mut self, x: i32, y: i32) {
        if self.closing {
            return;
        }
        if let Some(hit) = self.hit_test(x, y) {
            self.pressed = Some(hit);
            unsafe {
                SetCapture(self.hwnd);
            }
            self.paint();
        }
    }

    fn on_button_up(&mut self, x: i32, y: i32) {
        unsafe {
            let _ = ReleaseCapture();
        }
        let pressed = self.pressed.take();
        if self.closing {
            return;
        }

        let hit = self.hit_test(x, y);
        if pressed.is_some() && pressed == hit {
            let code = match hit {
                Some(Hit::Postpone) => EVENT_POSTPONE,
                Some(Hit::Skip) => EVENT_SKIP,
                Some(Hit::Redeem) => EVENT_REDEEM,
                None => return,
            };
            unsafe {
                let _ = PostMessageW(
                    Some(self.owner),
                    WM_DIALOG_EVENT,
                    WPARAM(code as usize),
                    LPARAM(0),
                );
            }
        }
        self.paint();
    }

    fn paint(&self) {
        let Some(renderer) = self.renderer.as_ref() else {
            return;
        };
        let (Some(rt), Some(formats), Some(brushes)) = (
            renderer.rt.as_ref(),
            renderer.formats.as_ref(),
            renderer.brushes.as_ref(),
        ) else {
            return;
        };

        let (title, body) = match self.summary {
            Some(summary) => (
                "Descansos pendientes".to_string(),
                format!(
                    "Tienes {} pendiente{}",
                    summary.slots,
                    if summary.slots == 1 { "" } else { "s" }
                ),
            ),
            None => copy(self.kind, self.total),
        };
        let hint = match self.summary {
            Some(_) => "Descansa ahora para recuperarlos.",
            None => self.tip.as_str(),
        };
        let seconds = self.remaining.as_secs();
        let countdown = format!("{}:{:02}", seconds / 60, seconds % 60);
        let total = self.total.as_secs_f32().max(1.0);
        let progress = (1.0 - self.remaining.as_secs_f32() / total).clamp(0.0, 1.0);
        let fill = INNER_W * progress;

        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            ui::fill_rounded(rt, &brushes.card, 0.0, 0.0, CARD_W, CARD_H, RADIUS);
            ui::stroke_rounded(
                rt,
                &brushes.border,
                0.5,
                0.5,
                CARD_W - 1.0,
                CARD_H - 1.0,
                RADIUS,
                1.0,
            );

            let eye_x = PAD + 10.0;
            let eye_y = HEADER_Y + 10.0;
            ui::ring(rt, eye_x, eye_y, 9.5, 7.0, 2.6, &brushes.amber);
            ui::ring(rt, eye_x, eye_y, 3.6, 3.6, 2.2, &brushes.amber);

            ui::text(
                rt,
                &title,
                &formats.title,
                PAD + 28.0,
                HEADER_Y - 2.0,
                INNER_W - 28.0,
                28.0,
                &brushes.strong,
            );
            ui::text(
                rt,
                &body,
                &formats.body,
                PAD,
                BODY_Y,
                INNER_W,
                22.0,
                &brushes.body,
            );
            ui::text(
                rt,
                hint,
                &formats.hint,
                PAD,
                HINT_Y,
                INNER_W,
                18.0,
                &brushes.muted,
            );

            if let Some(summary) = self.summary {
                if self.hovered == Some(Hit::Redeem) {
                    ui::fill_rounded(
                        rt,
                        &brushes.track,
                        REDEEM_X,
                        ROW_Y,
                        REDEEM_W,
                        ROW_H,
                        ROW_H / 2.0,
                    );
                }
                ui::stroke_rounded(
                    rt,
                    &brushes.button_border,
                    REDEEM_X + 0.5,
                    ROW_Y + 0.5,
                    REDEEM_W - 1.0,
                    ROW_H - 1.0,
                    ROW_H / 2.0,
                    1.0,
                );
                ui::text(
                    rt,
                    redeem_label(summary.suggested),
                    &formats.button,
                    REDEEM_X,
                    ROW_Y,
                    REDEEM_W,
                    ROW_H,
                    &brushes.body,
                );
            } else {
                if self.postponed {
                    let badge_x = CARD_W - PAD - BADGE_W;
                    ui::fill_rounded(
                        rt,
                        &brushes.track,
                        badge_x,
                        14.0,
                        BADGE_W,
                        BADGE_H,
                        BADGE_H / 2.0,
                    );
                    ui::text(
                        rt,
                        "Pospuesto",
                        &formats.badge,
                        badge_x,
                        14.0,
                        BADGE_W,
                        BADGE_H,
                        &brushes.muted,
                    );
                }

                ui::fill_rounded(rt, &brushes.track, PAD, BAR_Y, INNER_W, BAR_H, BAR_H / 2.0);
                ui::fill_rounded(rt, &brushes.amber, PAD, BAR_Y, fill, BAR_H, BAR_H / 2.0);

                ui::text(
                    rt,
                    &countdown,
                    &formats.countdown,
                    PAD,
                    ROW_Y,
                    150.0,
                    ROW_H,
                    &brushes.amber,
                );

                if self.can_postpone {
                    if self.hovered == Some(Hit::Postpone) {
                        ui::fill_rounded(
                            rt,
                            &brushes.track,
                            PILL_X,
                            ROW_Y,
                            PILL_W,
                            ROW_H,
                            ROW_H / 2.0,
                        );
                    }
                    ui::stroke_rounded(
                        rt,
                        &brushes.button_border,
                        PILL_X + 0.5,
                        ROW_Y + 0.5,
                        PILL_W - 1.0,
                        ROW_H - 1.0,
                        ROW_H / 2.0,
                        1.0,
                    );
                    ui::text(
                        rt,
                        "Posponer",
                        &formats.button,
                        PILL_X,
                        ROW_Y,
                        PILL_W,
                        ROW_H,
                        &brushes.body,
                    );
                }

                let skip_brush = if self.hovered == Some(Hit::Skip) {
                    &brushes.body
                } else {
                    &brushes.muted
                };
                ui::text(
                    rt,
                    "Saltar",
                    &formats.button,
                    SKIP_X,
                    ROW_Y,
                    SKIP_W,
                    ROW_H,
                    skip_brush,
                );
            }

            let _ = rt.EndDraw(None, None);
        }

        self.update_layered();
    }

    fn update_layered(&self) {
        let Some(renderer) = self.renderer.as_ref() else {
            return;
        };
        if let Err(error) = renderer.copy_to_dib() {
            if !self.graphics_error.replace(true) {
                log::debug(&format!("[eye-break] no se pudo copiar el aviso: {error}"));
            }
            return;
        }
        let alpha = (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;

        unsafe {
            let screen = GetDC(None);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE {
                cx: renderer.width,
                cy: renderer.height,
            };
            let source = POINT { x: 0, y: 0 };
            if let Err(error) = UpdateLayeredWindow(
                self.hwnd,
                Some(screen),
                None,
                Some(&size),
                Some(renderer.dc),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            ) && !self.graphics_error.replace(true)
            {
                log::debug(&format!("[eye-break] UpdateLayeredWindow falló: {error}"));
            }
            ReleaseDC(None, screen);
        }
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), ANIM_TIMER);
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
        self.renderer = None;
    }
}

fn copy(kind: BreakKind, total: Duration) -> (String, String) {
    let seconds = total.as_secs();
    let minutes = seconds.div_ceil(60);
    match kind {
        BreakKind::Short => (
            "Descanso corto".to_string(),
            format!("Mira algo a lo lejos por {seconds} seg"),
        ),
        BreakKind::Long => (
            "Descanso largo".to_string(),
            format!("Levántate, estira y toma agua · {minutes} min"),
        ),
        BreakKind::Intermediate => (
            "Descanso intermedio".to_string(),
            format!("Mira algo a lo lejos durante {minutes} min"),
        ),
    }
}

/// Texto del botón de canje según el descanso sugerido (R11).
fn redeem_label(kind: BreakKind) -> &'static str {
    match kind {
        BreakKind::Short => "Descansar 20 s",
        BreakKind::Intermediate => "Descansar 2 min",
        BreakKind::Long => "Descansar 5 min",
    }
}

/// Calcula tamaño y posición en la esquina superior derecha del monitor del
/// cursor. Devuelve también el DPI efectivo.
fn place() -> (i32, i32, i32, i32, f32) {
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);

        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let dpi = if dpi_x >= 48 { dpi_x as f32 } else { 96.0 };

        let scale = dpi / 96.0;
        let width = (CARD_W * scale).round() as i32;
        let height = (CARD_H * scale).round() as i32;
        let margin = (MARGIN * scale).round() as i32;

        let right = if info.rcWork.right > info.rcWork.left {
            info.rcWork.right
        } else {
            width + margin
        };
        let top = if info.rcWork.bottom > info.rcWork.top {
            info.rcWork.top
        } else {
            0
        };

        (right - width - margin, top + margin, width, height, dpi)
    }
}

fn ensure_class() -> Result<()> {
    static REGISTER: Once = Once::new();
    static OK: AtomicBool = AtomicBool::new(false);

    REGISTER.call_once(|| {
        let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
            return;
        };
        let class = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: HINSTANCE(module.0),
            hIcon: HICON::default(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: w!("EyeBreakDialog"),
        };
        OK.store(unsafe { RegisterClassW(&class) } != 0, Ordering::Relaxed);
    });

    if OK.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(Error::from_thread())
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Dialog;

    if !ptr.is_null() {
        let dialog = unsafe { &mut *ptr };
        match msg {
            WM_TIMER => {
                dialog.on_timer();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = point(lparam);
                dialog.on_mouse_move(x, y);
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                dialog.on_mouse_leave();
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point(lparam);
                dialog.on_button_down(x, y);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = point(lparam);
                dialog.on_button_up(x, y);
                return LRESULT(0);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR => {
                let mut cursor = POINT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok()
                    && unsafe { ScreenToClient(hwnd, &mut cursor) }.as_bool()
                    && dialog.hit_at(cursor.x, cursor.y).is_some()
                {
                    unsafe {
                        SetCursor(Some(dialog.hand));
                    }
                    return LRESULT(1);
                }
            }
            _ => {}
        }
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    let value = lparam.0 as u32;
    ((value & 0xFFFF) as i32, ((value >> 16) & 0xFFFF) as i32)
}

struct Renderer {
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    bitmap: IWICBitmap,
    rt: Option<ID2D1RenderTarget>,
    formats: Option<Formats>,
    brushes: Option<Brushes>,
    width: i32,
    height: i32,
}

impl Renderer {
    fn new(width: i32, height: i32, dpi: f32) -> Result<Self> {
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let wic: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };

        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };

        // WIC conserva el alfa premultiplicado; el render target sobre un DC
        // de GDI lo pierde y el panel sale translúcido.
        let bitmap = unsafe {
            wic.CreateBitmap(
                width as u32,
                height as u32,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )
        }?;
        let rt = unsafe { factory.CreateWicBitmapRenderTarget(&bitmap, &properties)? };
        unsafe {
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        let formats = Formats::new(&dwrite)?;
        let brushes = Brushes::new(&rt)?;

        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return Err(Error::from_thread());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib =
            match unsafe { CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) } {
                Ok(dib) => dib,
                Err(error) => {
                    unsafe {
                        let _ = DeleteDC(dc);
                    }
                    return Err(error);
                }
            };
        let old = unsafe { SelectObject(dc, HGDIOBJ(dib.0)) };

        Ok(Self {
            dc,
            dib,
            old,
            bits: bits.cast::<u8>(),
            bitmap,
            rt: Some(rt),
            formats: Some(formats),
            brushes: Some(brushes),
            width,
            height,
        })
    }

    /// Copia el bitmap de WIC (BGRA premultiplicado) al DIB que presenta ULW.
    fn copy_to_dib(&self) -> Result<()> {
        let lock = unsafe {
            self.bitmap
                .Lock(std::ptr::null(), WICBitmapLockRead.0 as u32)
        }?;
        let stride = unsafe { lock.GetStride()? } as usize;
        let mut buffer = 0u32;
        let mut data = std::ptr::null_mut();
        unsafe {
            lock.GetDataPointer(&mut buffer, &mut data)?;
        }

        let row_bytes = self.width as usize * 4;
        if data.is_null() || stride < row_bytes {
            return Err(Error::from_thread());
        }
        for row in 0..self.height as usize {
            let src = unsafe { data.add(row * stride) };
            let dst = unsafe { self.bits.add(row * row_bytes) };
            unsafe { std::ptr::copy_nonoverlapping(src, dst, row_bytes) };
        }
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.brushes = None;
        self.formats = None;
        self.rt = None;
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.dib.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Formats {
    title: IDWriteTextFormat,
    body: IDWriteTextFormat,
    hint: IDWriteTextFormat,
    countdown: IDWriteTextFormat,
    button: IDWriteTextFormat,
    badge: IDWriteTextFormat,
}

impl Formats {
    fn new(dwrite: &IDWriteFactory) -> Result<Self> {
        Ok(Self {
            title: format(dwrite, 17.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
            body: format(dwrite, 14.5, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            hint: format(dwrite, 12.5, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            countdown: {
                let countdown = format(dwrite, 26.0, DWRITE_FONT_WEIGHT_BOLD, true)?;
                // Centrado vertical, pero pegado a la izquierda como el resto.
                let _ = unsafe { countdown.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING) };
                countdown
            },
            button: format(dwrite, 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?,
            badge: format(dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL, true)?,
        })
    }
}

fn format(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    centered: bool,
) -> Result<IDWriteTextFormat> {
    let format = unsafe {
        dwrite.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("es-ES"),
        )?
    };
    unsafe {
        let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if centered {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        } else {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
    }
    Ok(format)
}

struct Brushes {
    card: ID2D1SolidColorBrush,
    border: ID2D1SolidColorBrush,
    amber: ID2D1SolidColorBrush,
    strong: ID2D1SolidColorBrush,
    body: ID2D1SolidColorBrush,
    muted: ID2D1SolidColorBrush,
    track: ID2D1SolidColorBrush,
    button_border: ID2D1SolidColorBrush,
}

impl Brushes {
    fn new(rt: &ID2D1RenderTarget) -> Result<Self> {
        Ok(Self {
            card: brush(rt, ui::CARD_BG)?,
            border: brush(rt, ui::CARD_BORDER)?,
            amber: brush(rt, ui::AMBER)?,
            strong: brush(rt, ui::STRONG)?,
            body: brush(rt, ui::BODY)?,
            muted: brush(rt, ui::MUTED)?,
            track: brush(rt, ui::TRACK)?,
            button_border: brush(rt, ui::BUTTON_BORDER)?,
        })
    }
}

fn brush(rt: &ID2D1RenderTarget, hex: u32) -> Result<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&ui::color(hex), None) }
}
