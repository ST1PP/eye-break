//! Iconos de la bandeja, incrustados como recursos del ejecutable (Fase 7).
//!
//! Cada `.ico` trae 16, 32, 48 y 256 px; se carga el tamaño de icono pequeño
//! del sistema según su DPI para que la bandeja lo vea nítido.

use windows::Win32::Foundation::{HANDLE, HINSTANCE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LoadIconW, LoadImageW,
    SM_CXSMICON, SM_CYSMICON,
};
use windows::core::PCWSTR;

/// IDs de los recursos `ICON` definidos en `app.rc`.
const ACTIVE_ID: usize = 1;
const PAUSED_ID: usize = 2;

/// Iconos activo y en pausa.
pub struct TrayIcons {
    pub active: HICON,
    pub paused: HICON,
    owned: bool,
}

impl TrayIcons {
    /// Carga los iconos incrustados; si falla, usa el icono del sistema.
    pub fn load() -> Self {
        let module = unsafe { GetModuleHandleW(None) }
            .ok()
            .map(|module| HINSTANCE(module.0));
        let (cx, cy) = small_icon_size();
        match (
            load_icon(module, ACTIVE_ID, cx, cy),
            load_icon(module, PAUSED_ID, cx, cy),
        ) {
            (Some(active), Some(paused)) => Self {
                active,
                paused,
                owned: true,
            },
            (active, paused) => {
                if let Some(icon) = active {
                    unsafe {
                        let _ = DestroyIcon(icon);
                    }
                }
                if let Some(icon) = paused {
                    unsafe {
                        let _ = DestroyIcon(icon);
                    }
                }
                let fallback = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default();
                Self {
                    active: fallback,
                    paused: fallback,
                    owned: false,
                }
            }
        }
    }
}

impl Drop for TrayIcons {
    fn drop(&mut self) {
        if self.owned {
            unsafe {
                let _ = DestroyIcon(self.active);
                let _ = DestroyIcon(self.paused);
            }
        }
    }
}

fn small_icon_size() -> (i32, i32) {
    unsafe {
        let dpi = GetDpiForSystem();
        if dpi >= 48 {
            let cx = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
            let cy = GetSystemMetricsForDpi(SM_CYSMICON, dpi);
            if cx > 0 && cy > 0 {
                return (cx, cy);
            }
        }
    }
    (16, 16)
}

fn load_icon(module: Option<HINSTANCE>, id: usize, cx: i32, cy: i32) -> Option<HICON> {
    let handle: HANDLE = unsafe {
        LoadImageW(
            module,
            PCWSTR::from_raw(id as *const u16),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        )
    }
    .ok()?;
    Some(HICON(handle.0))
}
