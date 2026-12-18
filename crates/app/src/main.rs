#![cfg_attr(windows, windows_subsystem = "windows")]

//! Eye Break: recordatorios de descanso visual para Windows.
//!
//! Fase 2: ventana oculta, tick de 1 s, bandeja y menú.

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod dialog;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod log;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod signals;
#[cfg(windows)]
mod sound;
#[cfg(windows)]
mod tips;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    if let Err(error) = platform::run() {
        log::debug(&format!("[eye-break] error fatal: {error}"));
    }
}

/// El motor y la interfaz son de Windows; en otros sistemas el binario solo
/// existe para que el workspace compile y se pueda testear en cualquier host.
#[cfg(not(windows))]
fn main() {
    eprintln!("Eye Break es una aplicación de Windows.");
}
