//! Inactividad de teclado y mouse (`GetLastInputInfo`).

use std::mem::size_of;
use std::time::Duration;

use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Milisegundos sin entrada a partir de los cuales se considera inactividad.
/// Coincide con el margen del motor (`input_grace`).
const ACTIVE_WINDOW: Duration = Duration::from_secs(1);

/// ¿Hubo entrada de teclado o mouse en el último segundo?
pub fn is_active() -> bool {
    idle().is_some_and(|idle| idle < ACTIVE_WINDOW)
}

fn idle() -> Option<Duration> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // `GetTickCount` y `dwTime` dan la vuelta cada ~49 días; la resta con
    // desbordamiento da el resultado correcto igualmente.
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        let now = unsafe { GetTickCount() };
        Some(Duration::from_millis(u64::from(
            now.wrapping_sub(info.dwTime),
        )))
    } else {
        None
    }
}
