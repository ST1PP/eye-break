use std::time::Duration;

use crate::types::{Action, BreakKind, BreakProgress, Config, Event, Status};

const ZERO: Duration = Duration::ZERO;

#[derive(Debug, Clone, Copy)]
enum Phase {
    Running,
    Break(BreakState),
    Postponed(PostponedState),
}

#[derive(Debug, Clone, Copy)]
struct BreakState {
    kind: BreakKind,
    started_at: Duration,
    can_postpone: bool,
}

#[derive(Debug, Clone, Copy)]
struct PostponedState {
    kind: BreakKind,
    until: Duration,
}

/// R9/R12: un descanso saltado. `remaining` son los espacios que aún pesan
/// para el canje (corto = 1, largo = 3), pero para el contador visible cada
/// descanso saltado cuenta como uno.
#[derive(Debug, Clone, Copy)]
struct PendingBreak {
    kind: BreakKind,
    remaining: u32,
}

/// Máquina de estados de Eye Break (R1–R14).
///
/// No conoce Windows ni lee el reloj: toda la noción de tiempo llega en cada
/// [`Event`] como `now: Duration`.
#[derive(Debug, Clone)]
pub struct Engine {
    cfg: Config,

    last_now: Duration,

    /// Tiempo de uso acumulado desde el último descanso corto (R1).
    usage_short: Duration,
    /// Tiempo de uso acumulado desde el último descanso largo (R2).
    usage_long: Duration,

    last_input: Duration,
    last_sound: Option<Duration>,

    locked_at: Option<Duration>,
    suspended_at: Option<Duration>,

    paused: bool,
    paused_at: Option<Duration>,

    fullscreen: bool,

    /// R9/R12: descansos saltados, con su peso para el canje.
    pending: Vec<PendingBreak>,

    /// Evita acreditar dos veces dentro del mismo episodio de inactividad.
    credited_short: bool,
    credited_long: bool,

    phase: Phase,
}

impl Engine {
    /// Crea el motor con la configuración dada.
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            last_now: ZERO,
            usage_short: ZERO,
            usage_long: ZERO,
            last_input: ZERO,
            last_sound: None,
            locked_at: None,
            suspended_at: None,
            paused: false,
            paused_at: None,
            fullscreen: false,
            pending: Vec::new(),
            credited_short: false,
            credited_long: false,
            phase: Phase::Running,
        }
    }

    /// Configuración activa.
    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Sustituye la configuración en caliente (Fase 6).
    pub fn set_config(&mut self, cfg: Config) {
        self.cfg = cfg;
    }

    /// Peso total de los pendientes para elegir el canje (corto = 1, largo = 3).
    fn pending_slots(&self) -> u32 {
        self.pending.iter().map(|item| item.remaining).sum()
    }

    /// Descansos saltados que se muestran en la bandeja y el resumen.
    fn pending_count(&self) -> u32 {
        self.pending.len() as u32
    }

    /// Descansos cortos saltados (para el resumen de R11).
    fn pending_short(&self) -> u32 {
        self.pending
            .iter()
            .filter(|item| item.kind == BreakKind::Short)
            .count() as u32
    }

    /// Descansos largos saltados (para el resumen de R11).
    fn pending_long(&self) -> u32 {
        self.pending
            .iter()
            .filter(|item| item.kind == BreakKind::Long)
            .count() as u32
    }

    /// R11: descanso que compensa los pendientes actuales.
    fn suggested(&self) -> BreakKind {
        BreakKind::for_slots(self.pending_slots())
    }

    fn add_pending(&mut self, kind: BreakKind) {
        self.pending.push(PendingBreak {
            kind,
            remaining: kind.slots(),
        });
    }

    /// R12: el corto y el intermedio descuentan espacios; el largo limpia todo.
    fn redeem(&mut self, kind: BreakKind) {
        match kind {
            BreakKind::Long => self.pending.clear(),
            BreakKind::Short => self.redeem_units(1),
            BreakKind::Intermediate => self.redeem_units(2),
        }
    }

    fn redeem_units(&mut self, units: u32) {
        for _ in 0..units {
            // Primero se saldan los cortos; si solo quedan largos, se descuenta
            // parte de uno de ellos sin que desaparezca del contador.
            let index = self
                .pending
                .iter()
                .position(|item| item.kind == BreakKind::Short)
                .or_else(|| self.pending.iter().position(|item| item.remaining > 0));
            let Some(index) = index else {
                break;
            };
            self.pending[index].remaining = self.pending[index].remaining.saturating_sub(1);
            if self.pending[index].remaining == 0 {
                self.pending.remove(index);
            }
        }
    }

    /// Estado para la bandeja, el panel y los tests.
    pub fn status(&self, now: Duration) -> Status {
        let active_break = match self.phase {
            Phase::Break(b) => Some(BreakProgress {
                kind: b.kind,
                remaining: self
                    .cfg
                    .duration(b.kind)
                    .saturating_sub(now.saturating_sub(b.started_at)),
            }),
            _ => None,
        };

        Status {
            paused: self.paused,
            locked: self.locked_at.is_some(),
            suspended: self.suspended_at.is_some(),
            fullscreen: self.fullscreen,
            pending_count: self.pending_count(),
            pending_short: self.pending_short(),
            pending_long: self.pending_long(),
            pending_slots: self.pending_slots(),
            suggested: self.suggested(),
            next_short_in: self.cfg.short_every.saturating_sub(self.usage_short),
            next_long_in: self.cfg.long_every.saturating_sub(self.usage_long),
            active_break,
        }
    }

    /// Procesa un evento y devuelve las acciones a ejecutar.
    pub fn handle(&mut self, event: Event) -> Vec<Action> {
        let now = event.now();
        let mut out = Vec::new();

        self.advance(now, &mut out);

        match event {
            Event::Tick { .. } => {}

            Event::InputActivity { .. } => {
                self.last_input = now;
                self.note_activity();
            }

            Event::Audio { active: true, .. } => {
                self.last_sound = Some(now);
                self.note_activity();
            }
            Event::Audio { active: false, .. } => {}

            Event::Fullscreen { active, .. } => {
                if active {
                    self.abort_break(&mut out);
                    self.fullscreen = true;
                    self.note_activity();
                } else {
                    self.fullscreen = false;
                    // Reanuda el margen de entrada para no quedar inactivo de golpe.
                    self.last_input = now;
                    self.note_activity();
                    if self.pending_count() > 0 {
                        out.push(Action::ShowPendingSummary {
                            pending: self.pending_count(),
                            short: self.pending_short(),
                            long: self.pending_long(),
                            suggested: self.suggested(),
                        });
                    }
                }
            }

            Event::SessionLocked { .. } => {
                self.abort_break(&mut out);
                self.locked_at = Some(now);
                self.reset_credit_flags();
            }

            Event::SessionUnlocked { .. } => {
                let idle = self.idle_elapsed(now);
                self.apply_idle_credits(idle, &mut out);
                self.locked_at = None;
                self.last_input = now;
                self.reset_credit_flags();
            }

            Event::Suspended { .. } => {
                self.abort_break(&mut out);
                self.suspended_at = Some(now);
                self.reset_credit_flags();
            }

            Event::Resumed { .. } => {
                let idle = self.idle_elapsed(now);
                self.apply_idle_credits(idle, &mut out);
                let slept = now.saturating_sub(self.suspended_at.unwrap_or(now));
                self.suspended_at = None;
                if let Phase::Postponed(p) = self.phase {
                    self.phase = Phase::Postponed(PostponedState {
                        kind: p.kind,
                        until: p.until.saturating_add(slept),
                    });
                }
                self.last_input = now;
                self.note_activity();
            }

            Event::PressSkip { .. } => {
                if let Phase::Break(b) = self.phase {
                    self.add_pending(b.kind);
                    self.phase = Phase::Running;
                    out.push(Action::HideBreak);
                }
            }

            Event::PressPostpone { .. } => {
                if let Phase::Break(b) = self.phase
                    && b.can_postpone
                {
                    self.phase = Phase::Postponed(PostponedState {
                        kind: b.kind,
                        until: now.saturating_add(self.cfg.postpone_for),
                    });
                    out.push(Action::HideBreak);
                }
            }

            Event::DialogFinished { .. } => {
                self.finish_break(&mut out);
            }

            Event::TakeBreakNow { kind, .. } => {
                if matches!(self.phase, Phase::Running) {
                    self.redeem(kind);
                    self.start_break(kind, false, now, &mut out);
                }
            }

            Event::Pause { .. } => {
                if !self.paused {
                    self.paused = true;
                    self.paused_at = Some(now);
                }
            }

            Event::Resume { .. } => {
                if self.paused {
                    let paused_for = now.saturating_sub(self.paused_at.unwrap_or(now));
                    self.shift_deadlines(paused_for);
                    self.paused = false;
                    self.paused_at = None;
                    // Reanudar no debe disparar inactividad instantánea.
                    self.last_input = now;
                    self.note_activity();
                }
            }
        }

        out
    }

    // --- avance del tiempo -------------------------------------------------

    fn advance(&mut self, now: Duration, out: &mut Vec<Action>) {
        if self.paused {
            self.last_now = now;
            return;
        }

        let elapsed = now.saturating_sub(self.last_now);
        if elapsed.is_zero() {
            self.last_now = now;
            return;
        }

        // R1/R2: solo el uso suma a los relojes.
        if self.usage_active_at(self.last_now) {
            self.usage_long = self.usage_long.saturating_add(elapsed);
            // R8: el reloj de 20 min queda detenido mientras está pospuesto.
            if !matches!(self.phase, Phase::Postponed(_)) {
                self.usage_short = self.usage_short.saturating_add(elapsed);
            }
            self.note_activity();
        }

        // R3–R7: inactividad (con audio y bloqueo/suspensión).
        let idle = self.idle_elapsed(now);
        self.apply_idle_credits(idle, out);

        // Fin de la cuenta regresiva del diálogo.
        if let Phase::Break(b) = self.phase
            && now.saturating_sub(b.started_at) >= self.cfg.duration(b.kind)
        {
            self.finish_break(out);
        }

        // Reaparición del descanso pospuesto (R8). Si el largo ya toca,
        // sustituye al corto (R2).
        if let Phase::Postponed(p) = self.phase
            && now >= p.until
        {
            let kind = if self.usage_long >= self.cfg.long_every {
                BreakKind::Long
            } else {
                p.kind
            };
            self.start_break(kind, false, now, out);
        }

        if matches!(self.phase, Phase::Running) {
            self.maybe_trigger(now, out);
        }

        self.last_now = now;
    }

    /// R7: bloqueo/suspensión > pantalla completa/audio > inactividad.
    fn usage_active_at(&self, at: Duration) -> bool {
        if self.paused || self.locked_at.is_some() || self.suspended_at.is_some() {
            return false;
        }
        if matches!(self.phase, Phase::Break(_)) {
            return false;
        }
        if self.fullscreen {
            return true;
        }
        self.audio_effective(at) || at.saturating_sub(self.last_input) < self.cfg.input_grace
    }

    fn audio_effective(&self, at: Duration) -> bool {
        self.last_sound
            .is_some_and(|sound| at.saturating_sub(sound) < self.cfg.audio_tolerance)
    }

    fn idle_elapsed(&self, now: Duration) -> Duration {
        if self.paused {
            return ZERO;
        }
        if let Some(locked_at) = self.locked_at {
            return now.saturating_sub(locked_at);
        }
        if let Some(suspended_at) = self.suspended_at {
            return now.saturating_sub(suspended_at);
        }
        // R10: en pantalla completa la inactividad no aplica.
        if self.fullscreen {
            return ZERO;
        }

        let input_until = self.last_input.saturating_add(self.cfg.input_grace);
        let audio_until = self
            .last_sound
            .map(|sound| sound.saturating_add(self.cfg.audio_tolerance))
            .unwrap_or(ZERO);
        now.saturating_sub(input_until.max(audio_until))
    }

    fn apply_idle_credits(&mut self, idle: Duration, out: &mut Vec<Action>) {
        if matches!(self.phase, Phase::Break(_)) {
            return;
        }

        if idle >= self.cfg.idle_long && !self.credited_long {
            self.credited_long = true;
            self.credited_short = true;
            self.usage_short = ZERO;
            self.usage_long = ZERO;
            self.phase = Phase::Running;
            out.push(Action::Credited {
                kind: BreakKind::Long,
            });
        } else if idle >= self.cfg.idle_short && !self.credited_short {
            self.credited_short = true;
            self.usage_short = ZERO;
            self.phase = Phase::Running;
            out.push(Action::Credited {
                kind: BreakKind::Short,
            });
        }
    }

    fn maybe_trigger(&mut self, now: Duration, out: &mut Vec<Action>) {
        if self.fullscreen {
            // R10: sin diálogo; solo alerta y pendientes.
            if self.usage_long >= self.cfg.long_every {
                self.usage_short = ZERO;
                self.usage_long = ZERO;
                self.add_pending(BreakKind::Long);
                if self.cfg.sound_enabled && self.cfg.alert_in_fullscreen {
                    out.push(Action::PlayAlertSound);
                }
            } else if self.usage_short >= self.cfg.short_every {
                self.usage_short = ZERO;
                self.add_pending(BreakKind::Short);
                if self.cfg.sound_enabled && self.cfg.alert_in_fullscreen {
                    out.push(Action::PlayAlertSound);
                }
            }
        } else if self.usage_long >= self.cfg.long_every {
            self.start_break(BreakKind::Long, true, now, out);
        } else if self.usage_short >= self.cfg.short_every {
            self.start_break(BreakKind::Short, true, now, out);
        }
    }

    // --- descansos ---------------------------------------------------------

    fn start_break(
        &mut self,
        kind: BreakKind,
        can_postpone: bool,
        now: Duration,
        out: &mut Vec<Action>,
    ) {
        match kind {
            BreakKind::Short | BreakKind::Intermediate => self.usage_short = ZERO,
            BreakKind::Long => {
                self.usage_short = ZERO;
                self.usage_long = ZERO;
            }
        }

        self.phase = Phase::Break(BreakState {
            kind,
            started_at: now,
            can_postpone,
        });
        out.push(Action::ShowBreak { kind, can_postpone });
        if self.cfg.sound_enabled {
            out.push(Action::PlayStartSound);
        }
    }

    fn finish_break(&mut self, out: &mut Vec<Action>) {
        if let Phase::Break(_) = self.phase {
            self.phase = Phase::Running;
            out.push(Action::HideBreak);
            if self.cfg.sound_enabled {
                out.push(Action::PlayEndSound);
            }
        }
    }

    /// Cierra un descanso en curso sin sonido (bloqueo, suspensión, pantalla
    /// completa). Un pospuesto se descarta.
    fn abort_break(&mut self, out: &mut Vec<Action>) {
        match self.phase {
            Phase::Break(_) => {
                self.phase = Phase::Running;
                out.push(Action::HideBreak);
            }
            Phase::Postponed(_) => self.phase = Phase::Running,
            Phase::Running => {}
        }
    }

    // --- utilidades --------------------------------------------------------

    fn note_activity(&mut self) {
        // R7: con la sesión bloqueada o suspendida, el teclado y el audio no
        // cuentan; no deben reiniciar el episodio de inactividad.
        if self.locked_at.is_none() && self.suspended_at.is_none() && !self.paused {
            self.reset_credit_flags();
        }
    }

    fn reset_credit_flags(&mut self) {
        self.credited_short = false;
        self.credited_long = false;
    }

    fn shift_deadlines(&mut self, delta: Duration) {
        match &mut self.phase {
            Phase::Break(b) => b.started_at = b.started_at.saturating_add(delta),
            Phase::Postponed(p) => p.until = p.until.saturating_add(delta),
            Phase::Running => {}
        }
    }
}
