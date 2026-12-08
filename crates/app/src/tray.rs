//! Bandeja del sistema: icono, tooltip y menú contextual.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_SEPARATOR, MF_STRING,
    PostMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_NULL,
};
use windows::core::{PCWSTR, w};

const TRAY_ID: u32 = 1;
const CMD_TOGGLE: usize = 1;
const CMD_EXIT: usize = 2;
const CMD_TEST: usize = 3;

/// Acción elegida en el menú contextual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    TogglePause,
    /// Temporal (Fase 3): muestra el aviso sin esperar al motor.
    TestBreak,
    Exit,
}

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        ..Default::default()
    }
}

fn set_tip(data: &mut NOTIFYICONDATAW, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().take(data.szTip.len() - 1).collect();
    data.szTip[..wide.len()].copy_from_slice(&wide);
}

/// Añade el icono a la bandeja.
pub fn add(hwnd: HWND, icon: HICON, tip: &str) -> bool {
    let mut data = base(hwnd);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = crate::app::WM_TRAY_CALLBACK;
    data.hIcon = icon;
    set_tip(&mut data, tip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() }
}

/// Actualiza icono y tooltip sin volver a crear el icono de la bandeja.
pub fn update(hwnd: HWND, icon: HICON, tip: &str) {
    let mut data = base(hwnd);
    data.uFlags = NIF_ICON | NIF_TIP;
    data.hIcon = icon;
    set_tip(&mut data, tip);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

/// Quita el icono de la bandeja.
pub fn remove(hwnd: HWND) {
    let data = base(hwnd);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

/// Muestra el menú contextual y devuelve la acción elegida.
///
/// No recibe `&mut App` a propósito: `TrackPopupMenu` ejecuta su propio bucle
/// de mensajes y puede reentrar en el procedimiento de ventana.
pub fn show_menu(hwnd: HWND, paused: bool) -> Option<MenuCommand> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;

        let toggle = if paused { w!("Reanudar") } else { w!("Pausar") };
        let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE, toggle);
        let _ = AppendMenuW(menu, MF_STRING, CMD_TEST, w!("Probar aviso"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Salir"));

        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);

        // Truco clásico para que el menú se cierre al hacer clic fuera.
        let _ = SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        match command.0 as usize {
            CMD_TOGGLE => Some(MenuCommand::TogglePause),
            CMD_TEST => Some(MenuCommand::TestBreak),
            CMD_EXIT => Some(MenuCommand::Exit),
            _ => None,
        }
    }
}
