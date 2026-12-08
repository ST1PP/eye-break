//! Iconos de la bandeja, incrustados en el binario.
//!
//! Los `.ico` traen una sola imagen de 256×256; Windows la escala para la
//! bandeja. En la Fase 7 se generarán 16/32/48/256 px.

use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, HICON, IDI_APPLICATION, LR_DEFAULTCOLOR, LoadIconW,
};

const ACTIVE: &[u8] = include_bytes!("../assets/active.ico");
const PAUSED: &[u8] = include_bytes!("../assets/paused.ico");

/// Iconos activo y en pausa.
pub struct TrayIcons {
    pub active: HICON,
    pub paused: HICON,
    owned: bool,
}

impl TrayIcons {
    /// Carga los iconos incrustados; si falla, usa el icono del sistema.
    pub fn load() -> Self {
        match (from_ico(ACTIVE), from_ico(PAUSED)) {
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

/// Extrae la imagen DIB del primer icono del contenedor `.ico`.
fn from_ico(bytes: &'static [u8]) -> Option<HICON> {
    if bytes.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if count == 0 || bytes.len() < 6 + count * 16 {
        return None;
    }

    let entry = &bytes[6..22];
    let size = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    let dib = bytes.get(offset..offset.checked_add(size)?)?;

    unsafe { CreateIconFromResourceEx(dib, true, 0x0003_0000, 0, 0, LR_DEFAULTCOLOR).ok() }
}
