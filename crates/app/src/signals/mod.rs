//! Señales del sistema que alimentan al motor (Fase 4).
//!
//! Cada señal vive en su módulo y se traduce a `Event`; aquí se consultan en
//! cada tick y se registran solo las transiciones.

pub mod audio;
pub mod fullscreen;
pub mod input;

use std::time::Duration;

use eyebreak_engine::Event;

use crate::log;

/// Consulta periódica de las señales que no llegan por mensajes de Windows.
pub struct Poller {
    input_active: bool,
    fullscreen: Option<bool>,
    audio: audio::Monitor,
    audio_active: bool,
    ticks: u32,
}

impl Default for Poller {
    fn default() -> Self {
        Self::new()
    }
}

impl Poller {
    pub fn new() -> Self {
        Self {
            input_active: false,
            fullscreen: None,
            audio: audio::Monitor::new(),
            audio_active: false,
            ticks: 0,
        }
    }

    /// Eventos del tick actual. El audio se consulta cada 2 s.
    pub fn poll(&mut self, now: Duration) -> Vec<Event> {
        let mut events = Vec::new();

        let active = input::is_active();
        if active != self.input_active {
            self.input_active = active;
            log::debug(&format!("[eye-break] señal: entrada {}", on_off(active)));
        }
        if active {
            events.push(Event::InputActivity { now });
        }

        if let Some(fullscreen) = fullscreen::is_fullscreen()
            && self.fullscreen != Some(fullscreen)
        {
            self.fullscreen = Some(fullscreen);
            log::debug(&format!(
                "[eye-break] señal: pantalla completa {}",
                on_off(fullscreen)
            ));
            events.push(Event::Fullscreen {
                now,
                active: fullscreen,
            });
        }

        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks.is_multiple_of(2) {
            let active = self.audio.is_active();
            // Mientras hay sonido se refresca cada consulta; en silencio solo
            // se avisa del cambio.
            if active || active != self.audio_active {
                if active != self.audio_active {
                    log::debug(&format!("[eye-break] señal: audio {}", on_off(active)));
                }
                events.push(Event::Audio { now, active });
            }
            self.audio_active = active;
        }

        events
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "activa" } else { "inactiva" }
}
