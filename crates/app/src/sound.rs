//! Sonidos del aviso. `MessageBeep` respeta el volumen del sistema.

use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_OK};

/// Aviso al aparecer el descanso.
pub fn start() {
    unsafe {
        let _ = MessageBeep(MB_ICONASTERISK);
    }
}

/// Aviso al terminar la cuenta.
pub fn end() {
    unsafe {
        let _ = MessageBeep(MB_OK);
    }
}
