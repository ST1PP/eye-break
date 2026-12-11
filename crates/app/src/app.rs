//! Estado de la aplicación: motor, temporizador, bandeja y aviso.

use std::time::Duration;

use eyebreak_engine::{Action, BreakKind, Config, Engine, Event};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, PostMessageW, RegisterWindowMessageW, SetTimer, WM_APP, WM_CLOSE,
};
use windows::core::w;

use crate::dialog::{self, Dialog};
use crate::icons::TrayIcons;
use crate::log;
use crate::signals::Poller;
use crate::sound;
use crate::tips;
use crate::tray::{self, MenuCommand};

/// Identificador del `SetTimer` de 1 s.
pub const TIMER_ID: usize = 1;
/// Mensaje de callback del icono de la bandeja.
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
/// Mensaje con los eventos del diálogo (saltar, posponer, cerrado).
pub const WM_DIALOG_EVENT: u32 = WM_APP + 2;

/// Estado vivo mientras corre el bucle de mensajes.
pub struct App {
    hwnd: HWND,
    config: Config,
    engine: Engine,
    start_tick: u64,
    icons: TrayIcons,
    taskbar_created: u32,
    tray_added: bool,
    last_tip: String,
    last_paused: bool,
    dialog: Option<Box<Dialog>>,
    /// Señales del sistema consultadas en cada tick.
    signals: Poller,
    /// Elige el tip que se muestra en cada descanso.
    tips: tips::Picker,
    /// El próximo `ShowBreak` es la reaparición de un descanso pospuesto (R8).
    postponed: bool,
}

impl App {
    /// Crea el estado y arranca el tick de 1 s.
    pub fn new(hwnd: HWND) -> windows::core::Result<Self> {
        let start_tick = unsafe { GetTickCount64() };
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let config = Config::default();

        if unsafe { SetTimer(Some(hwnd), TIMER_ID, 1_000, None) } == 0 {
            return Err(windows::core::Error::from_thread());
        }

        Ok(Self {
            hwnd,
            engine: Engine::new(config.clone()),
            config,
            start_tick,
            icons: TrayIcons::load(),
            taskbar_created,
            tray_added: false,
            last_tip: String::new(),
            last_paused: false,
            dialog: None,
            signals: Poller::new(),
            tips: tips::Picker::new(),
            postponed: false,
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

    /// Pendientes actuales (para el menú y la bandeja).
    pub fn pending_slots(&self) -> u32 {
        self.engine.status(self.now()).pending_slots
    }

    /// ¿Se puede iniciar un descanso ahora (ni pausa ni descanso en curso)?
    pub fn can_take_break(&self) -> bool {
        let status = self.engine.status(self.now());
        !status.paused && status.active_break.is_none()
    }

    /// Tick de 1 s: alimenta al motor, actualiza el aviso y la bandeja.
    pub fn on_tick(&mut self) {
        let now = self.now();
        let mut actions = Vec::new();
        for event in self.signals.poll(now) {
            actions.extend(self.engine.handle(event));
        }
        actions.extend(self.engine.handle(Event::Tick { now }));
        self.apply(actions);
        self.sync_dialog(now);
        self.update_tray();
    }

    /// La sesión de Windows se bloqueó (`WM_WTSSESSION_CHANGE`).
    pub fn on_session_change(&mut self, locked: bool) {
        let now = self.now();
        log::debug(&format!(
            "[eye-break] señal: sesión {}",
            if locked { "bloqueada" } else { "desbloqueada" }
        ));
        let event = if locked {
            Event::SessionLocked { now }
        } else {
            Event::SessionUnlocked { now }
        };
        let actions = self.engine.handle(event);
        self.apply(actions);
        self.sync_dialog(now);
        self.update_tray();
    }

    /// Suspensión o reanudación del equipo (`WM_POWERBROADCAST`).
    pub fn on_power(&mut self, suspended: bool) {
        let now = self.now();
        log::debug(&format!(
            "[eye-break] señal: equipo {}",
            if suspended { "suspendido" } else { "reanudado" }
        ));
        let event = if suspended {
            Event::Suspended { now }
        } else {
            Event::Resumed { now }
        };
        let actions = self.engine.handle(event);
        self.apply(actions);
        self.sync_dialog(now);
        self.update_tray();
    }

    /// Aplica la acción elegida en el menú.
    pub fn on_menu(&mut self, command: Option<MenuCommand>) {
        match command {
            Some(MenuCommand::TogglePause) => {
                let now = self.now();
                let was_paused = self.engine.status(now).paused;
                let event = if was_paused {
                    Event::Resume { now }
                } else {
                    Event::Pause { now }
                };
                let actions = self.engine.handle(event);
                self.apply(actions);

                if was_paused {
                    // Al reanudar vuelve el resumen de pendientes, si lo había.
                    let status = self.engine.status(now);
                    if status.pending_slots > 0 && status.active_break.is_none() {
                        self.show_summary(
                            status.pending_slots,
                            BreakKind::for_slots(status.pending_slots),
                        );
                    }
                } else if self
                    .dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.is_summary())
                {
                    // En pausa el aviso de pendientes se oculta para no quedar
                    // bloqueado con el canje deshabilitado.
                    self.close_dialog();
                }
                self.update_tray();
            }
            Some(MenuCommand::TakeShort) => self.take_break_now(BreakKind::Short),
            Some(MenuCommand::TakeLong) => self.take_break_now(BreakKind::Long),
            Some(MenuCommand::Exit) => {
                // Se cierra en WM_CLOSE, fuera de este préstamo mutable.
                unsafe {
                    let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            None => {}
        }
    }

    /// R12/R13: "Descansar ahora" desde la bandeja.
    fn take_break_now(&mut self, kind: BreakKind) {
        let now = self.now();
        let status = self.engine.status(now);
        if status.paused || status.active_break.is_some() {
            return;
        }
        let actions = self.engine.handle(Event::TakeBreakNow { now, kind });
        self.apply(actions);
        self.update_tray();
    }

    /// Eventos que llegan de la ventana del aviso.
    pub fn on_dialog_event(&mut self, code: u32) {
        match code {
            dialog::EVENT_SKIP | dialog::EVENT_POSTPONE => {
                if self.dialog.is_none() {
                    return;
                }
                let now = self.now();
                let active = self.engine.status(now).active_break.is_some();
                let event = if code == dialog::EVENT_POSTPONE {
                    if !active {
                        return;
                    }
                    self.postponed = true;
                    Event::PressPostpone { now }
                } else {
                    Event::PressSkip { now }
                };
                let actions = self.engine.handle(event);
                self.apply(actions);
            }
            dialog::EVENT_REDEEM => {
                let now = self.now();
                let status = self.engine.status(now);
                if status.paused || status.active_break.is_some() || status.pending_slots == 0 {
                    return;
                }
                let kind = BreakKind::for_slots(status.pending_slots);
                let actions = self.engine.handle(Event::TakeBreakNow { now, kind });
                self.apply(actions);
            }
            dialog::EVENT_CLOSED => {
                self.dialog = None;
                self.update_tray();
            }
            _ => {}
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

    fn apply(&mut self, actions: Vec<Action>) {
        for action in &actions {
            log::action(action);
            match action {
                Action::ShowBreak { kind, can_postpone } => self.show_dialog(*kind, *can_postpone),
                Action::HideBreak => self.close_dialog(),
                Action::PlayStartSound => sound::start(),
                Action::PlayEndSound => sound::end(),
                Action::PlayAlertSound => sound::alert(),
                Action::ShowPendingSummary { slots, suggested } => {
                    self.show_summary(*slots, *suggested)
                }
                _ => {}
            }
        }
    }

    fn show_dialog(&mut self, kind: BreakKind, can_postpone: bool) {
        let postponed = self.postponed && !can_postpone;
        self.postponed = false;

        let spec = dialog::Spec {
            kind,
            can_postpone,
            postponed,
            total: self.config.duration(kind),
            tip: self.tips.next().to_string(),
            summary: None,
        };
        self.open_dialog(spec);
    }

    /// R11: resumen de pendientes al salir de pantalla completa.
    fn show_summary(&mut self, slots: u32, suggested: BreakKind) {
        if let Some(dialog) = self.dialog.as_mut()
            && dialog.is_summary()
        {
            dialog.set_summary(slots, suggested);
            return;
        }

        let spec = dialog::Spec {
            kind: suggested,
            can_postpone: false,
            postponed: false,
            total: Duration::ZERO,
            tip: self.tips.next().to_string(),
            summary: Some(dialog::Summary { slots, suggested }),
        };
        self.open_dialog(spec);
    }

    fn open_dialog(&mut self, spec: dialog::Spec) {
        // Si quedara uno abierto (no debería), se descarta sin animación.
        self.dialog = None;
        match Dialog::new(self.hwnd, spec) {
            Ok(mut dialog) => {
                dialog.show();
                self.dialog = Some(dialog);
            }
            Err(error) => {
                log::debug(&format!("[eye-break] no se pudo abrir el aviso: {error}"));
            }
        }
    }

    fn close_dialog(&mut self) {
        if let Some(dialog) = self.dialog.as_mut() {
            dialog.begin_close();
        }
    }

    fn sync_dialog(&mut self, now: Duration) {
        let status = self.engine.status(now);
        if status.paused {
            return;
        }

        match status.active_break {
            Some(progress) => {
                if let Some(dialog) = self.dialog.as_mut()
                    && !dialog.is_summary()
                {
                    dialog.set_remaining(progress.remaining);
                }
            }
            None => {
                let summary = self
                    .dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.is_summary());
                if summary {
                    if status.pending_slots == 0 {
                        self.close_dialog();
                    } else if let Some(dialog) = self.dialog.as_mut() {
                        dialog.set_summary(
                            status.pending_slots,
                            BreakKind::for_slots(status.pending_slots),
                        );
                    }
                } else if self.dialog.is_some() {
                    self.close_dialog();
                }
            }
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
            let pending = if status.pending_slots == 1 {
                "1 pendiente".to_string()
            } else {
                format!("{} pendientes", status.pending_slots)
            };
            format!("Eye Break · {pending} · Próximo en {minutes} min")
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
