//! Tema y primitivas de dibujo compartidas por el aviso y el panel.

pub mod render;

use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1RenderTarget,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_MEASURING_MODE_NATURAL, IDWriteTextFormat};

/// Colores del mockup (`docs/1 · Aviso de descanso.png`).
pub const CARD_BG: u32 = 0x1F2329;
pub const CARD_BORDER: u32 = 0x3C434D;
pub const AMBER: u32 = 0xF5A524;
pub const STRONG: u32 = 0xF4F6F8;
pub const BODY: u32 = 0xDADCDE;
pub const MUTED: u32 = 0x8A919B;
pub const TRACK: u32 = 0x2A2F37;
pub const BUTTON_BORDER: u32 = 0x4A515B;

/// Convierte `0xRRGGBB` en color opaco de Direct2D.
pub fn color(hex: u32) -> D2D1_COLOR_F {
    color_alpha(hex, 1.0)
}

/// Convierte `0xRRGGBB` con la opacidad indicada (0..1).
pub fn color_alpha(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

/// Rectángulo en DIPs.
pub fn area(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT {
        rect: area(x, y, w, h),
        radiusX: radius,
        radiusY: radius,
    }
}

/// Rellena un rectángulo redondeado.
pub fn fill_rounded(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let shape = rounded(x, y, w, h, radius);
    unsafe { rt.FillRoundedRectangle(&shape, brush) };
}

/// Dibuja el borde de un rectángulo redondeado.
#[allow(clippy::too_many_arguments)]
pub fn stroke_rounded(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    width: f32,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let shape = rounded(x, y, w, h, radius);
    unsafe { rt.DrawRoundedRectangle(&shape, brush, width, None) };
}

/// Dibuja texto en un área con el formato dado.
#[allow(clippy::too_many_arguments)]
pub fn text(
    rt: &ID2D1RenderTarget,
    value: &str,
    format: &IDWriteTextFormat,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let wide: Vec<u16> = value.encode_utf16().collect();
    unsafe {
        rt.DrawText(
            &wide,
            format,
            &area(x, y, w, h),
            brush,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

/// Anillo elíptico (el ojo del encabezado).
pub fn ring(
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    width: f32,
    brush: &ID2D1SolidColorBrush,
) {
    let ellipse = D2D1_ELLIPSE {
        point: Vector2 { x: cx, y: cy },
        radiusX: rx,
        radiusY: ry,
    };
    unsafe { rt.DrawEllipse(&ellipse, brush, width, None) };
}
