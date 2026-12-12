//! Bandeja del sistema: icono, tooltip y menú contextual.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, PostMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_NULL,
};
use windows::core::{PCWSTR, w};

const TRAY_ID: u32 = 1;
const CMD_SHORT: usize = 1;
const CMD_LONG: usize = 2;
const CMD_TOGGLE: usize = 3;
const CMD_EXIT: usize = 4;
const CMD_INFO: usize = 5;
const CMD_SETTINGS: usize = 6;

/// Acción elegida en el menú contextual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    TogglePause,
    /// R12: descanso corto (limpia 1 pendiente).
    TakeShort,
    /// R12: descanso largo (limpia todos).
    TakeLong,
    /// Abre el panel de configuración.
    Settings,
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
pub fn show_menu(
    hwnd: HWND,
    paused: bool,
    pending: u32,
    can_break: bool,
    short: std::time::Duration,
    long: std::time::Duration,
) -> Option<MenuCommand> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;

        if pending > 0 {
            let label = if pending == 1 {
                "1 pendiente".to_string()
            } else {
                format!("{pending} pendientes")
            };
            let wide: Vec<u16> = label.encode_utf16().chain([0]).collect();
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, CMD_INFO, PCWSTR(wide.as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }

        let break_flags = if can_break {
            MF_STRING
        } else {
            MF_STRING | MF_GRAYED
        };
        let short_label = duration_label(short);
        let long_label = duration_label(long);
        let short_wide: Vec<u16> = short_label.encode_utf16().chain([0]).collect();
        let long_wide: Vec<u16> = long_label.encode_utf16().chain([0]).collect();
        let _ = AppendMenuW(menu, break_flags, CMD_SHORT, PCWSTR(short_wide.as_ptr()));
        let _ = AppendMenuW(menu, break_flags, CMD_LONG, PCWSTR(long_wide.as_ptr()));

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_SETTINGS, w!("Configuración..."));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let toggle = if paused { w!("Reanudar") } else { w!("Pausar") };
        let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE, toggle);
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
            CMD_SHORT => Some(MenuCommand::TakeShort),
            CMD_LONG => Some(MenuCommand::TakeLong),
            CMD_TOGGLE => Some(MenuCommand::TogglePause),
            CMD_SETTINGS => Some(MenuCommand::Settings),
            CMD_EXIT => Some(MenuCommand::Exit),
            _ => None,
        }
    }
}

fn duration_label(duration: std::time::Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("Descansar {seconds} s")
    } else {
        format!("Descansar {} min", seconds.div_ceil(60))
    }
}
