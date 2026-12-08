//! Estado de la aplicación: motor, temporizador y bandeja.

use std::time::Duration;

use eyebreak_engine::{Action, Config, Engine, Event};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, PostMessageW, RegisterWindowMessageW, SetTimer, WM_APP, WM_CLOSE,
};
use windows::core::w;

use crate::icons::TrayIcons;
use crate::log;
use crate::tray::{self, MenuCommand};

/// Identificador del `SetTimer` de 1 s.
pub const TIMER_ID: usize = 1;
/// Mensaje de callback del icono de la bandeja.
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;

/// Estado vivo mientras corre el bucle de mensajes.
pub struct App {
    hwnd: HWND,
    engine: Engine,
    start_tick: u64,
    icons: TrayIcons,
    taskbar_created: u32,
    tray_added: bool,
    last_tip: String,
    last_paused: bool,
}

impl App {
    /// Crea el estado y arranca el tick de 1 s.
    pub fn new(hwnd: HWND) -> windows::core::Result<Self> {
        let start_tick = unsafe { GetTickCount64() };
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

        if unsafe { SetTimer(Some(hwnd), TIMER_ID, 1_000, None) } == 0 {
            return Err(windows::core::Error::from_thread());
        }

        Ok(Self {
            hwnd,
            engine: Engine::new(Config::default()),
            start_tick,
            icons: TrayIcons::load(),
            taskbar_created,
            tray_added: false,
            last_tip: String::new(),
            last_paused: false,
        })
    }

    /// Mensaje que Windows difunde cuando el Explorador arranca o se reinicia.
    pub fn taskbar_created(&self) -> u32 {
        self.taskbar_created
    }

    /// Tiempo desde el arranque de la app (incluye suspensión).
    pub fn now(&self) -> Duration {
        let millis = unsafe { GetTickCount64() };
        Duration::from_millis(millis.saturating_sub(self.start_tick))
    }

    pub fn is_paused(&self) -> bool {
        self.engine.status(self.now()).paused
    }

    /// Tick de 1 s: alimenta al motor y refresca la bandeja.
    pub fn on_tick(&mut self) {
        let now = self.now();
        let mut show_break = false;
        for action in self.engine.handle(Event::Tick { now }) {
            if matches!(action, Action::ShowBreak { .. }) {
                show_break = true;
            }
            log::action(&action);
        }

        // Fase 2: todavía no existe el diálogo. Se cierra al instante para que
        // el motor no se quede en `Break`; la Fase 3 lo sustituye por la ventana.
        if show_break {
            for action in self.engine.handle(Event::DialogFinished { now }) {
                log::action(&action);
            }
        }

        self.update_tray();
    }

    /// Aplica la acción elegida en el menú.
    pub fn on_menu(&mut self, command: Option<MenuCommand>) {
        match command {
            Some(MenuCommand::TogglePause) => {
                let now = self.now();
                let event = if self.engine.status(now).paused {
                    Event::Resume { now }
                } else {
                    Event::Pause { now }
                };
                for action in self.engine.handle(event) {
                    log::action(&action);
                }
                self.update_tray();
            }
            Some(MenuCommand::Exit) => {
                // Se cierra en WM_CLOSE, fuera de este préstamo mutable.
                unsafe {
                    let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            None => {}
        }
    }

    /// Añade (o vuelve a añadir) el icono a la bandeja.
    pub fn add_tray(&mut self) {
        let paused = self.engine.status(self.now()).paused;
        let icon = if paused {
            self.icons.paused
        } else {
            self.icons.active
        };
        let tip = self.tooltip();
        self.tray_added = tray::add(self.hwnd, icon, &tip);
        if self.tray_added {
            self.last_tip = tip;
            self.last_paused = paused;
        }
    }

    /// Quita la bandeja y el temporizador. Idempotente.
    pub fn shutdown(&mut self) {
        if self.tray_added {
            tray::remove(self.hwnd);
            self.tray_added = false;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
        }
    }

    fn tooltip(&self) -> String {
        let status = self.engine.status(self.now());
        if status.paused {
            return "Eye Break · En pausa".to_string();
        }
        if let Some(progress) = status.active_break {
            let seconds = progress.remaining.as_secs();
            return format!("Eye Break · Descanso en curso · {seconds} s");
        }

        let minutes = status.next_break_in().as_secs().div_ceil(60);
        if status.pending_slots > 0 {
            format!(
                "Eye Break · {} pendientes · Próximo en {} min",
                status.pending_slots, minutes
            )
        } else {
            format!("Eye Break · Próximo descanso en {minutes} min")
        }
    }

    fn update_tray(&mut self) {
        let paused = self.engine.status(self.now()).paused;
        let tip = self.tooltip();
        if tip == self.last_tip && paused == self.last_paused {
            return;
        }

        let icon = if paused {
            self.icons.paused
        } else {
            self.icons.active
        };
        tray::update(self.hwnd, icon, &tip);
        self.last_tip = tip;
        self.last_paused = paused;
    }
}
