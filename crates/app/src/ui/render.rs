//! Superficie de dibujo por capas compartida por el aviso y el panel.
//!
//! Direct2D dibuja sobre un bitmap de WIC (alfa premultiplicado) y el
//! resultado se copia a un DIB que presenta `UpdateLayeredWindow`.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1Factory, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapLockRead,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{Error, Result};

/// Superficie Direct2D + DIB lista para `UpdateLayeredWindow`.
pub struct Renderer {
    pub dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    bitmap: IWICBitmap,
    pub rt: Option<ID2D1RenderTarget>,
    pub width: i32,
    pub height: i32,
}

impl Renderer {
    /// Crea el DIB y el bitmap de WIC; el render target se crea aparte para
    /// poder construir antes los formatos y pinceles del primer fotograma.
    pub fn new(width: i32, height: i32) -> Result<Self> {
        let wic: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };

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
            rt: None,
            width,
            height,
        })
    }

    /// Crea el render target de Direct2D sobre el bitmap de WIC.
    pub fn create_target(&mut self, dpi: f32) -> Result<ID2D1RenderTarget> {
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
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
        let rt = unsafe { factory.CreateWicBitmapRenderTarget(&self.bitmap, &properties)? };
        unsafe {
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        self.rt = Some(rt.clone());
        Ok(rt)
    }

    /// Copia el bitmap de WIC (BGRA premultiplicado) al DIB que presenta ULW.
    pub fn copy_to_dib(&self) -> Result<()> {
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
        self.rt = None;
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.dib.0));
            let _ = DeleteDC(self.dc);
        }
    }
}
