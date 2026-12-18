//! Registro de depuración y log mínimo en archivo (Fase 7).
//!
//! El archivo vive en `%LOCALAPPDATA%\EyeBreak\eyebreak.log` y rota al
//! alcanzar 256 KB, conservando una copia anterior (`eyebreak.old.log`).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use eyebreak_engine::Action;
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::HSTRING;

const LOG_FILE: &str = "eyebreak.log";
const OLD_LOG_FILE: &str = "eyebreak.old.log";
const MAX_LOG_BYTES: u64 = 256 * 1024;

static FILE_LOCK: Mutex<()> = Mutex::new(());

/// Escribe la línea de arranque con la versión del binario.
pub fn init() {
    debug(&format!(
        "[eye-break] inicio v{}",
        env!("CARGO_PKG_VERSION")
    ));
}

/// Escribe en el depurador y en el archivo de log.
pub fn debug(message: &str) {
    output_debug(message);
    write_file(message);
}

/// Solo depurador: para trazas de alta frecuencia que no van al archivo.
pub fn trace(message: &str) {
    output_debug(message);
}

fn output_debug(message: &str) {
    let text = HSTRING::from(message);
    unsafe { OutputDebugStringW(&text) };
}

fn write_file(message: &str) {
    let Some(dir) = log_dir() else {
        return;
    };
    // Un fallo de E/S nunca debe tumbar la app ni bloquear el hilo de UI.
    let guard = FILE_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(LOG_FILE);
    let old = dir.join(OLD_LOG_FILE);

    if fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0) >= MAX_LOG_BYTES {
        let _ = fs::remove_file(&old);
        let _ = fs::rename(&path, &old);
    }

    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let line = format!("{} {message}\r\n", timestamp());
    let _ = file.write_all(line.as_bytes());
    drop(guard);
}

fn log_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("EyeBreak"))
}

fn timestamp() -> String {
    let time = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds
    )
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
