//! Arranque en Windows: ventana oculta, bucle de mensajes y ventana principal.
//!
//! Toda la parte `unsafe` de Win32 vive en los módulos de este crate.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, IDC_ARROW, LoadCursorW, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND,
    PostQuitMessage, RegisterClassW, SetWindowLongPtrW, TranslateMessage, WINDOW_EX_STYLE,
    WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASS_STYLES, WNDCLASSW, WS_OVERLAPPED, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};
use windows::core::{PCWSTR, Result, w};

use crate::app::{App, TIMER_ID, WM_DIALOG_EVENT, WM_PANEL_EVENT, WM_TRAY_CALLBACK};
use crate::log;
use crate::tray;

/// Crea la ventana oculta y corre el bucle de mensajes hasta salir.
pub fn run() -> Result<()> {
    // Instancia única: el mutex se mantiene vivo mientras corre la app.
    let mutex = unsafe { CreateMutexW(None, false, w!("Local\\EyeBreak")) }?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(mutex);
        }
        log::debug("[eye-break] ya hay otra instancia en ejecución");
        return Ok(());
    }
    log::init();

    unsafe {
        // WIC (el bitmap del aviso) necesita COM en este hilo.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinstance = HINSTANCE(GetModuleHandleW(None)?.0);
        let class_name = w!("EyeBreakHiddenWindow");

        let window_class = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: Default::default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class_name,
        };
        if RegisterClassW(&window_class) == 0 {
            return Err(windows::core::Error::from_thread());
        }

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("Eye Break"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )?;

        let app = Box::new(App::new(hwnd)?);
        let raw = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        (*raw).add_tray();
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);

        let mut message = MSG::default();
        loop {
            let result = GetMessageW(&mut message, None, 0, 0);
            if result.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        (*raw).shutdown();
        drop(Box::from_raw(raw));
        log::debug("[eye-break] cierre");
        let _ = CloseHandle(mutex);
    }

    Ok(())
}

/// Procedimiento de la ventana oculta.
///
/// No se mantiene un `&mut App` vivo durante llamadas que pueden reentrar
/// (menú, destrucción de la ventana): se accede al estado con préstamos cortos.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;

    if !ptr.is_null() {
        let taskbar_created = unsafe { (*ptr).taskbar_created() };

        match msg {
            WM_TIMER if wparam.0 == TIMER_ID => {
                unsafe { (*ptr).on_tick() };
                return LRESULT(0);
            }

            WM_TRAY_CALLBACK => {
                let event = lparam.0 as u32;
                if event == WM_LBUTTONUP {
                    // El clic izquierdo abre la configuración (Fase 6).
                    unsafe { (*ptr).open_panel() };
                } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                    let (paused, pending, can_break, short, long) = unsafe {
                        let app = &*ptr;
                        let (short, long) = app.break_durations();
                        (
                            app.is_paused(),
                            app.pending_count(),
                            app.can_take_break(),
                            short,
                            long,
                        )
                    };
                    let command = tray::show_menu(hwnd, paused, pending, can_break, short, long);
                    unsafe { (*ptr).on_menu(command) };
                }
                return LRESULT(0);
            }

            WM_DIALOG_EVENT => {
                unsafe { (*ptr).on_dialog_event(wparam.0 as u32) };
                return LRESULT(0);
            }

            WM_PANEL_EVENT => {
                unsafe { (*ptr).on_panel_event(wparam.0 as u32) };
                return LRESULT(0);
            }

            WM_WTSSESSION_CHANGE => {
                let code = wparam.0 as u32;
                match code {
                    WTS_SESSION_LOCK => unsafe { (*ptr).on_session_change(true) },
                    WTS_SESSION_UNLOCK => unsafe { (*ptr).on_session_change(false) },
                    _ => {}
                }
                return LRESULT(0);
            }

            WM_POWERBROADCAST => {
                let code = wparam.0 as u32;
                match code {
                    PBT_APMSUSPEND => {
                        unsafe { (*ptr).on_power(true) };
                        return LRESULT(1);
                    }
                    PBT_APMRESUMEAUTOMATIC => {
                        unsafe { (*ptr).on_power(false) };
                        return LRESULT(1);
                    }
                    _ => {}
                }
                return LRESULT(0);
            }

            WM_CLOSE => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }

            WM_DESTROY => {
                unsafe {
                    (*ptr).shutdown();
                    let _ = WTSUnRegisterSessionNotification(hwnd);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }

            _ if msg == taskbar_created => {
                unsafe { (*ptr).add_tray() };
                return LRESULT(0);
            }

            _ => {}
        }
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
