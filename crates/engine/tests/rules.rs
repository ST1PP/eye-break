use std::time::Duration;

use eyebreak_engine::{Action, BreakKind, Config, Engine, Event, Status};

const SEC: Duration = Duration::from_secs(1);
const ZERO: Duration = Duration::ZERO;

/// Reloj simulado: avanza el tiempo y recoge las acciones con su instante.
struct Sim {
    engine: Engine,
    now: Duration,
    log: Vec<(Duration, Action)>,
}

impl Sim {
    fn new() -> Self {
        Self {
            engine: Engine::new(Config::default()),
            now: ZERO,
            log: Vec::new(),
        }
    }

    fn send(&mut self, event: Event) {
        let now = event.now();
        self.now = now;
        let actions = self.engine.handle(event);
        self.log
            .extend(actions.into_iter().map(|action| (now, action)));
    }

    fn tick(&mut self) {
        self.now += SEC;
        self.send(Event::Tick { now: self.now });
    }

    fn ticks(&mut self, secs: u64) {
        for _ in 0..secs {
            self.tick();
        }
    }

    /// Un segundo con actividad de teclado/mouse.
    fn active(&mut self, secs: u64) {
        for _ in 0..secs {
            self.now += SEC;
            self.send(Event::InputActivity { now: self.now });
        }
    }

    fn status(&self) -> Status {
        self.engine.status(self.now)
    }

    fn pending(&self) -> u32 {
        self.status().pending_count
    }

    fn pending_slots(&self) -> u32 {
        self.status().pending_slots
    }

    fn breaks(&self) -> Vec<(Duration, BreakKind, bool)> {
        self.log
            .iter()
            .filter_map(|(at, action)| match action {
                Action::ShowBreak { kind, can_postpone } => Some((*at, *kind, *can_postpone)),
                _ => None,
            })
            .collect()
    }

    fn credits(&self) -> Vec<(Duration, BreakKind)> {
        self.log
            .iter()
            .filter_map(|(at, action)| match action {
                Action::Credited { kind } => Some((*at, *kind)),
                _ => None,
            })
            .collect()
    }

    fn summaries(&self) -> Vec<(Duration, u32, u32, u32, BreakKind)> {
        self.log
            .iter()
            .filter_map(|(at, action)| match action {
                Action::ShowPendingSummary {
                    pending,
                    short,
                    long,
                    suggested,
                } => Some((*at, *pending, *short, *long, *suggested)),
                _ => None,
            })
            .collect()
    }

    fn count(&self, wanted: Action) -> usize {
        self.log.iter().filter(|(_, a)| *a == wanted).count()
    }
}

#[track_caller]
fn assert_close(actual: Duration, expected: Duration) {
    let diff = actual.abs_diff(expected);
    assert!(
        diff <= Duration::from_secs(2),
        "esperaba ~{expected:?}, obtuve {actual:?}"
    );
}

// T1 · R1, R2: 60 min de uso continuo → cortos a los 20 y 40, largo a los 60.
#[test]
fn t1_corto_corto_largo() {
    let mut s = Sim::new();
    s.active(61 * 60);

    let breaks = s.breaks();
    let kinds: Vec<BreakKind> = breaks.iter().map(|(_, k, _)| *k).collect();
    assert_eq!(
        kinds,
        vec![BreakKind::Short, BreakKind::Short, BreakKind::Long],
        "{breaks:?}"
    );
    assert_close(breaks[0].0, Duration::from_secs(20 * 60));
    assert_close(breaks[1].0, Duration::from_secs(20 * 60 + 20 + 20 * 60));
    assert_close(
        breaks[2].0,
        Duration::from_secs(20 * 60 + 20 + 20 * 60 + 20 + 20 * 60),
    );
    assert_eq!(s.pending(), 0);
}

// T2 · R4: 2 min de ausencia a los 50 min reinician el reloj de 20;
// el largo sigue tocando a los 60 min de uso.
#[test]
fn t2_ausencia_corta_reinicia_veinte() {
    let mut s = Sim::new();
    s.active(50 * 60);
    s.ticks(130); // sin entrada ni audio

    let credits = s.credits();
    assert_eq!(credits.len(), 1, "{credits:?}");
    assert_eq!(credits[0].1, BreakKind::Short);
    assert_close(credits[0].0, Duration::from_secs(50 * 60 + 2 * 60 + 1));

    s.active(11 * 60);
    let breaks = s.breaks();
    let last = breaks.last().expect("debería haber un descanso");
    assert_eq!(last.1, BreakKind::Long);
}

// T3 · R5: 5 min de ausencia acreditan un largo y reinician ambos relojes.
#[test]
fn t3_ausencia_larga_acredita_largo() {
    let mut s = Sim::new();
    s.active(10 * 60);
    s.ticks(6 * 60);

    let credits = s.credits();
    assert_eq!(credits.len(), 2, "{credits:?}");
    assert_eq!(credits[0].1, BreakKind::Short);
    assert_close(credits[0].0, Duration::from_secs(10 * 60 + 2 * 60 + 1));
    assert_eq!(credits[1].1, BreakKind::Long);
    assert_close(credits[1].0, Duration::from_secs(10 * 60 + 5 * 60 + 1));

    let status = s.status();
    assert_eq!(status.next_short_in, Duration::from_secs(20 * 60));
    assert_eq!(status.next_long_in, Duration::from_secs(60 * 60));
}

// T4 · R6, R7: el bloqueo acredita largo; con audio sonando gana el bloqueo.
#[test]
fn t4_bloqueo_gana_al_audio() {
    let mut s = Sim::new();
    s.active(10 * 60);

    s.send(Event::SessionLocked { now: s.now });
    for _ in 0..6 * 60 {
        s.now += SEC;
        s.send(Event::Audio {
            now: s.now,
            active: true,
        });
    }

    let credits = s.credits();
    assert_eq!(credits.last().map(|(_, k)| *k), Some(BreakKind::Long));
    assert_eq!(
        credits.last().map(|(at, _)| *at),
        Some(Duration::from_secs(15 * 60))
    );

    // El audio sonando no sumó uso mientras estaba bloqueado.
    s.send(Event::SessionUnlocked { now: s.now });
    let status = s.status();
    assert_eq!(status.next_short_in, Duration::from_secs(20 * 60));
    assert_eq!(status.next_long_in, Duration::from_secs(60 * 60));
}

// T5 · R3: el audio mantiene el uso con silencios de 20 s; a partir de 30 s
// de silencio empieza a contar la inactividad.
#[test]
fn t5_tolerancia_de_silencio() {
    let mut s = Sim::new();

    for sec in 1..=4 * 60 {
        s.now += SEC;
        if sec % 20 == 0 {
            s.send(Event::Audio {
                now: s.now,
                active: true,
            });
        } else {
            s.send(Event::Tick { now: s.now });
        }
    }

    assert!(
        s.credits().is_empty(),
        "no debería haber inactividad todavía"
    );
    // El audio mantuvo el uso (se toleran los silencios de 20 s).
    assert!(s.status().next_short_in < Duration::from_secs(20 * 60));

    // Silencio largo: la inactividad empieza a los 30 s, no antes.
    s.ticks(40);
    assert!(s.credits().is_empty(), "40 s de silencio aún no acreditan");

    s.ticks(2 * 60);
    let credits = s.credits();
    assert_eq!(credits.len(), 1, "{credits:?}");
    assert_eq!(credits[0].1, BreakKind::Short);
}

// T6 · R8: posponer una vez, reaparece a los 5 min con el reloj de 20
// detenido y sin botón de posponer.
#[test]
fn t6_posponer_una_sola_vez() {
    let mut s = Sim::new();
    s.active(20 * 60);

    let breaks = s.breaks();
    assert_eq!(breaks.len(), 1);
    assert!(breaks[0].2, "la primera aparición permite posponer");

    let at = s.now;
    s.send(Event::PressPostpone { now: at });
    assert_eq!(s.breaks().len(), 1, "no reaparece de inmediato");

    s.active(5 * 60);
    let breaks = s.breaks();
    assert_eq!(breaks.len(), 2, "{breaks:?}");
    assert_eq!(breaks[1].1, BreakKind::Short);
    assert!(!breaks[1].2, "la segunda aparición no permite posponer");
    assert_close(breaks[1].0, at + Duration::from_secs(5 * 60));

    // El reloj de 20 no avanzó durante la posposición.
    assert_eq!(s.status().next_short_in, Duration::from_secs(20 * 60));

    // Posponer otra vez no hace nada.
    s.send(Event::PressPostpone { now: s.now });
    assert!(
        s.status().active_break.is_some(),
        "el descanso sigue en curso"
    );
}

// T7 · R9: saltar suma pendientes; no tocar nada cuenta como tomado.
#[test]
fn t7_saltar_suma_pendientes() {
    let mut s = Sim::new();

    s.active(20 * 60);
    s.send(Event::PressSkip { now: s.now });
    assert_eq!(s.pending(), 1);

    s.active(20 * 60);
    s.send(Event::PressSkip { now: s.now });
    assert_eq!(s.pending(), 2);

    s.active(20 * 60);
    assert_eq!(
        s.breaks().last().map(|b| b.1),
        Some(BreakKind::Long),
        "a los 60 min toca el largo"
    );
    s.send(Event::PressSkip { now: s.now });
    assert_eq!(s.pending(), 3, "saltar un largo suma un descanso, no tres");
    assert_eq!(s.pending_slots(), 5, "para el canje el largo pesa 3");
    assert_eq!(s.status().suggested, BreakKind::Long);

    // No tocar ningún botón: tomado y sin pendientes.
    let mut taken = Sim::new();
    taken.active(20 * 60);
    taken.ticks(20);
    assert_eq!(taken.pending(), 0);
    assert!(taken.status().active_break.is_none());
}

// T8 · R10, R11: 3 h en pantalla completa acumulan pendientes y al salir
// se ofrece el largo.
#[test]
fn t8_pantalla_completa_acumula() {
    let mut s = Sim::new();
    s.send(Event::Fullscreen {
        now: ZERO,
        active: true,
    });
    s.ticks(3 * 60 * 60);

    assert!(s.breaks().is_empty(), "en pantalla completa no hay diálogo");
    assert_eq!(s.pending(), 9, "6 cortos y 3 largos saltados");
    assert_eq!(s.pending_slots(), 15, "para el canje los largos pesan 3");
    assert_eq!(s.count(Action::PlayAlertSound), 9);

    s.send(Event::Fullscreen {
        now: s.now,
        active: false,
    });
    let summaries = s.summaries();
    assert_eq!(summaries.len(), 1, "{summaries:?}");
    assert_eq!(summaries[0].1, 9);
    assert_eq!(summaries[0].2, 6, "6 cortos");
    assert_eq!(summaries[0].3, 3, "3 largos");
    assert_eq!(summaries[0].4, BreakKind::Long);
}

// T9 · R11: 1 pendiente → corto; 2 → intermedio; 3 o más → largo.
#[test]
fn t9_canje_segun_pendientes() {
    fn after_fullscreen(minutes: u64) -> (u32, u32, u32, BreakKind) {
        let mut s = Sim::new();
        s.send(Event::Fullscreen {
            now: ZERO,
            active: true,
        });
        s.ticks(minutes * 60);
        s.send(Event::Fullscreen {
            now: s.now,
            active: false,
        });
        let summary = *s.summaries().last().expect("resumen");
        (summary.1, summary.2, summary.3, summary.4)
    }

    assert_eq!(after_fullscreen(20), (1, 1, 0, BreakKind::Short));
    assert_eq!(after_fullscreen(40), (2, 2, 0, BreakKind::Intermediate));
    assert_eq!(after_fullscreen(60), (3, 2, 1, BreakKind::Long));
    assert_eq!(after_fullscreen(120), (6, 4, 2, BreakKind::Long));
}

// T10 · R12, R13: "Descansar ahora" corto limpia 1; largo limpia todo y
// reinicia los relojes.
#[test]
fn t10_descansar_ahora() {
    let mut s = Sim::new();
    s.send(Event::Fullscreen {
        now: ZERO,
        active: true,
    });
    s.ticks(40 * 60);
    s.send(Event::Fullscreen {
        now: s.now,
        active: false,
    });
    assert_eq!(s.pending(), 2);

    s.send(Event::TakeBreakNow {
        now: s.now,
        kind: BreakKind::Short,
    });
    assert_eq!(s.pending(), 1);
    assert_eq!(
        s.status().active_break.map(|b| b.kind),
        Some(BreakKind::Short)
    );
    s.ticks(20);

    s.send(Event::TakeBreakNow {
        now: s.now,
        kind: BreakKind::Long,
    });
    assert_eq!(s.pending(), 0);
    let status = s.status();
    assert_eq!(status.next_short_in, Duration::from_secs(20 * 60));
    assert_eq!(status.next_long_in, Duration::from_secs(60 * 60));
}

// T11 · R14: la pausa congela todos los contadores.
#[test]
fn t11_pausa_congela() {
    let mut s = Sim::new();
    s.active(10 * 60);
    s.send(Event::Pause { now: s.now });
    assert_eq!(s.status().next_short_in, Duration::from_secs(10 * 60));

    s.ticks(60 * 60);
    let status = s.status();
    assert_eq!(status.next_short_in, Duration::from_secs(10 * 60));
    assert_eq!(status.next_long_in, Duration::from_secs(50 * 60));
    assert!(status.paused);

    s.send(Event::Resume { now: s.now });
    s.active(10 * 60);
    let last = s.breaks().last().copied().expect("descanso tras reanudar");
    assert_eq!(last.1, BreakKind::Short);
    assert_close(last.0, Duration::from_secs(60 * 60 + 10 * 60 + 10 * 60));
}

// T12 · todas: 3 h con eventos mezclados.
#[test]
fn t12_jornada_mixta() {
    let mut s = Sim::new();

    s.active(15 * 60);
    s.ticks(6 * 60); // 5 min de inactividad → largo acreditado
    assert!(s.credits().iter().any(|(_, k)| *k == BreakKind::Long));

    s.send(Event::Fullscreen {
        now: s.now,
        active: true,
    });
    s.ticks(25 * 60); // 1 corto pendiente
    assert_eq!(s.pending(), 1);
    s.send(Event::Fullscreen {
        now: s.now,
        active: false,
    });

    s.active(900); // corto
    s.send(Event::PressSkip { now: s.now });
    assert_eq!(s.pending(), 2);

    s.send(Event::SessionLocked { now: s.now });
    s.ticks(6 * 60); // largo acreditado
    s.send(Event::SessionUnlocked { now: s.now });

    s.active(500);
    s.send(Event::Pause { now: s.now });
    s.ticks(30 * 60);
    s.send(Event::Resume { now: s.now });
    s.active(500);

    assert_eq!(s.pending(), 2);
    let status = s.status();
    assert!(status.active_break.is_none());
    assert!(status.next_short_in <= Duration::from_secs(20 * 60));
    assert!(status.next_long_in <= Duration::from_secs(60 * 60));
}

// T13 · R11, D-020: si los dos cortos ya se tomaron y solo queda un largo
// pendiente, el resumen lo anuncia como largo (no como 1 genérico).
#[test]
fn t13_solo_largo_pendiente() {
    let mut s = Sim::new();
    s.active(20 * 60);
    s.ticks(20); // primer corto tomado
    s.active(20 * 60);
    s.ticks(20); // segundo corto tomado
    assert_eq!(s.pending(), 0);

    s.send(Event::Fullscreen {
        now: s.now,
        active: true,
    });
    s.ticks(20 * 60); // a los 60 min de uso toca el largo
    s.send(Event::Fullscreen {
        now: s.now,
        active: false,
    });

    let status = s.status();
    assert_eq!(status.pending_count, 1);
    assert_eq!(status.pending_short, 0, "los dos cortos ya se tomaron");
    assert_eq!(status.pending_long, 1, "solo queda un largo");
    assert_eq!(status.suggested, BreakKind::Long);

    let summaries = s.summaries();
    assert_eq!(summaries.len(), 1, "{summaries:?}");
    assert_eq!((summaries[0].1, summaries[0].2, summaries[0].3), (1, 0, 1));
    assert_eq!(summaries[0].4, BreakKind::Long);
}
