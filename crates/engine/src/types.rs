use std::time::Duration;

/// Tipo de descanso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BreakKind {
    /// 20 segundos (R1).
    Short,
    /// 2 minutos, solo por canje de 2 pendientes (R11).
    Intermediate,
    /// 5 minutos (R2).
    Long,
}

impl BreakKind {
    /// Espacios de pendiente que ocupa este descanso.
    pub const fn slots(self) -> u32 {
        match self {
            Self::Short => 1,
            Self::Intermediate => 2,
            Self::Long => 3,
        }
    }

    /// Descanso que corresponde a una cantidad de espacios pendientes (R11).
    pub const fn for_slots(slots: u32) -> Self {
        match slots {
            0 | 1 => Self::Short,
            2 => Self::Intermediate,
            _ => Self::Long,
        }
    }

    /// Texto para la interfaz.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Short => "descanso corto",
            Self::Intermediate => "descanso de 2 min",
            Self::Long => "descanso largo",
        }
    }
}

/// Valores de la especificación v1.
#[derive(Debug, Clone)]
pub struct Config {
    /// R1: cada cuánto toca un corto.
    pub short_every: Duration,
    /// R1: duración del corto.
    pub short_duration: Duration,
    /// R2: cada cuánto toca un largo (tiempo de uso desde el último largo).
    pub long_every: Duration,
    /// R2: duración del largo.
    pub long_duration: Duration,
    /// R11: duración del descanso intermedio.
    pub intermediate_duration: Duration,
    /// R4: inactividad que acredita un corto.
    pub idle_short: Duration,
    /// R5: inactividad que acredita un largo.
    pub idle_long: Duration,
    /// R3: silencio de audio tolerado antes de considerar inactividad.
    pub audio_tolerance: Duration,
    /// R8: cuánto se pospone un descanso.
    pub postpone_for: Duration,
    /// Margen tras la última entrada de teclado/mouse en el que se sigue
    /// contando uso (absorbe el desfase del tick de 1 s).
    pub input_grace: Duration,
    /// Sonidos de inicio, fin y alerta.
    pub sound_enabled: bool,
    /// R10: alerta sonora al perder un descanso en pantalla completa.
    pub alert_in_fullscreen: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            short_every: Duration::from_secs(20 * 60),
            short_duration: Duration::from_secs(20),
            long_every: Duration::from_secs(60 * 60),
            long_duration: Duration::from_secs(5 * 60),
            intermediate_duration: Duration::from_secs(2 * 60),
            idle_short: Duration::from_secs(2 * 60),
            idle_long: Duration::from_secs(5 * 60),
            audio_tolerance: Duration::from_secs(30),
            postpone_for: Duration::from_secs(5 * 60),
            input_grace: Duration::from_secs(1),
            sound_enabled: true,
            alert_in_fullscreen: true,
        }
    }
}

impl Config {
    /// Duración de un descanso.
    pub fn duration(&self, kind: BreakKind) -> Duration {
        match kind {
            BreakKind::Short => self.short_duration,
            BreakKind::Intermediate => self.intermediate_duration,
            BreakKind::Long => self.long_duration,
        }
    }
}

/// Entradas del motor. El tiempo entra siempre como parámetro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Latido periódico (1 s en la app).
    Tick { now: Duration },
    /// Hubo teclado o mouse desde el último tick.
    InputActivity { now: Duration },
    /// Estado del audio de salida (sonido audible o silencio).
    Audio { now: Duration, active: bool },
    /// Entrada o salida de pantalla completa.
    Fullscreen { now: Duration, active: bool },
    /// La sesión de Windows se bloqueó.
    SessionLocked { now: Duration },
    /// La sesión se desbloqueó.
    SessionUnlocked { now: Duration },
    /// El equipo entró en suspensión.
    Suspended { now: Duration },
    /// El equipo se reanudó.
    Resumed { now: Duration },
    /// El usuario pulsó "Saltar".
    PressSkip { now: Duration },
    /// El usuario pulsó "Posponer".
    PressPostpone { now: Duration },
    /// El diálogo terminó su cuenta regresiva.
    DialogFinished { now: Duration },
    /// "Descansar ahora" o canje de pendientes.
    TakeBreakNow { now: Duration, kind: BreakKind },
    /// R14: pausar.
    Pause { now: Duration },
    /// R14: reanudar.
    Resume { now: Duration },
}

impl Event {
    /// Instante del evento.
    pub fn now(self) -> Duration {
        match self {
            Self::Tick { now }
            | Self::InputActivity { now }
            | Self::Audio { now, .. }
            | Self::Fullscreen { now, .. }
            | Self::SessionLocked { now }
            | Self::SessionUnlocked { now }
            | Self::Suspended { now }
            | Self::Resumed { now }
            | Self::PressSkip { now }
            | Self::PressPostpone { now }
            | Self::DialogFinished { now }
            | Self::TakeBreakNow { now, .. }
            | Self::Pause { now }
            | Self::Resume { now } => now,
        }
    }
}

/// Salidas del motor; la app las traduce a ventanas, sonidos y notificaciones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ShowBreak {
        kind: BreakKind,
        can_postpone: bool,
    },
    HideBreak,
    PlayStartSound,
    PlayEndSound,
    /// R10: alerta sonora de un descanso perdido en pantalla completa.
    PlayAlertSound,
    /// R11: resumen de pendientes al salir de pantalla completa.
    ShowPendingSummary {
        /// Descansos saltados en total (corto o largo = 1).
        pending: u32,
        /// Descansos cortos saltados que se muestran al usuario.
        short: u32,
        /// Descansos largos saltados que se muestran al usuario.
        long: u32,
        suggested: BreakKind,
    },
    /// Solo para el log: inactividad que acredita un descanso.
    Credited {
        kind: BreakKind,
    },
}

/// Descanso en curso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BreakProgress {
    pub kind: BreakKind,
    pub remaining: Duration,
}

/// Foto del estado para tooltip, panel y tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub paused: bool,
    pub locked: bool,
    pub suspended: bool,
    pub fullscreen: bool,
    /// Descansos saltados (para el badge, el menú y el tooltip).
    pub pending_count: u32,
    /// Descansos cortos saltados (para el resumen de R11).
    pub pending_short: u32,
    /// Descansos largos saltados (para el resumen de R11).
    pub pending_long: u32,
    /// Peso de esos descansos para elegir el canje (corto = 1, largo = 3).
    pub pending_slots: u32,
    /// Descanso sugerido para el canje (R11).
    pub suggested: BreakKind,
    pub next_short_in: Duration,
    pub next_long_in: Duration,
    pub active_break: Option<BreakProgress>,
}

impl Status {
    /// Próximo descanso (el que llegue antes).
    pub fn next_break_in(&self) -> Duration {
        self.next_short_in.min(self.next_long_in)
    }
}
