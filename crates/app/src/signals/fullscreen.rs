//! Pantalla completa (`SHQueryUserNotificationState`).
//!
//! Windows considera "no molestar" los estados *busy*, juego en pantalla
//! completa y modo presentación; los tres cuentan como pantalla completa (R10).

use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};

/// Estado actual, o `None` si Windows no lo puede consultar.
pub fn is_fullscreen() -> Option<bool> {
    let state = unsafe { SHQueryUserNotificationState().ok()? };
    Some(
        state == QUNS_BUSY
            || state == QUNS_RUNNING_D3D_FULL_SCREEN
            || state == QUNS_PRESENTATION_MODE,
    )
}
