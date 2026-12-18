//! Registro de depuración. En la Fase 7 pasará también a un archivo.

use eyebreak_engine::Action;
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::core::HSTRING;

/// Escribe una línea en el depurador (`OutputDebugStringW`).
pub fn debug(message: &str) {
    let text = HSTRING::from(message);
    unsafe { OutputDebugStringW(&text) };
}

/// Registra una acción del motor.
pub fn action(action: &Action) {
    let text = match action {
        Action::ShowBreak { kind, can_postpone } => {
            format!("ShowBreak({:?}, posponer={can_postpone})", kind)
        }
        Action::HideBreak => "HideBreak".to_string(),
        Action::PlayStartSound => "PlayStartSound".to_string(),
        Action::PlayEndSound => "PlayEndSound".to_string(),
        Action::PlayAlertSound => "PlayAlertSound".to_string(),
        Action::ShowPendingSummary {
            pending,
            short,
            long,
            suggested,
        } => format!("ShowPendingSummary({pending}: {short} cortos, {long} largos, {suggested:?})"),
        Action::Credited { kind } => format!("Credited({kind:?})"),
    };
    debug(&format!("[eye-break] {text}"));
}
