//! Sonidos del aviso. Se generan tonos cortos en memoria para respetar el
//! volumen configurado sin tocar el volumen del sistema.
//!
//! La reproducción corre en un hilo propio con `SND_SYNC`: así el búfer sigue
//! vivo mientras suena y una llamada nueva no puede cortar la anterior a
//! mitad (el clásico problema de `SND_ASYNC | SND_MEMORY` con `SND_PURGE`).

use std::sync::{OnceLock, mpsc};

use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

const SAMPLE_RATE: u32 = 22_050;
const CHANNELS: u16 = 1;
const BITS: u16 = 16;

#[derive(Debug, Clone, Copy)]
pub enum Sound {
    Start,
    End,
    Alert,
}

/// Cola de WAV hacia el hilo que reproduce. Mantiene cada búfer vivo hasta que
/// `PlaySoundW` termina.
static SENDER: OnceLock<mpsc::Sender<Vec<u8>>> = OnceLock::new();

/// Aviso al aparecer el descanso.
pub fn start(volume: u8) {
    play(Sound::Start, volume);
}

/// Aviso al terminar la cuenta.
pub fn end(volume: u8) {
    play(Sound::End, volume);
}

/// R10: alerta de un descanso perdido en pantalla completa.
pub fn alert(volume: u8) {
    play(Sound::Alert, volume);
}

fn play(sound: Sound, volume: u8) {
    if volume == 0 {
        return;
    }
    let sender = SENDER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Vec<u8>>();
        // Si el hilo no se puede crear, los envíos fallan y la app sigue.
        let _ = std::thread::Builder::new()
            .name("eye-break-sound".to_string())
            .spawn(move || {
                while let Ok(data) = receiver.recv() {
                    let pointer = PCWSTR(data.as_ptr().cast::<u16>());
                    let played =
                        unsafe { PlaySoundW(pointer, None, SND_MEMORY | SND_NODEFAULT) }.as_bool();
                    if !played {
                        crate::log::debug("[eye-break] no se pudo reproducir el aviso sonoro");
                    }
                }
            });
        sender
    });
    if sender.send(wav(&samples(sound, volume))).is_err() {
        crate::log::debug("[eye-break] hilo de sonido no disponible");
    }
}

/// Notas (frecuencia Hz, duración s) de cada aviso.
fn notes(sound: Sound) -> &'static [(f32, f32)] {
    match sound {
        Sound::Start => &[(659.25, 0.16), (987.77, 0.24)],
        Sound::End => &[(880.0, 0.20), (659.25, 0.30)],
        Sound::Alert => &[
            (1046.5, 0.12),
            (0.0, 0.06),
            (1046.5, 0.12),
            (0.0, 0.06),
            (1046.5, 0.12),
        ],
    }
}

fn samples(sound: Sound, volume: u8) -> Vec<i16> {
    let amplitude = (volume.min(100) as f32 / 100.0) * 0.22 * i16::MAX as f32;
    let mut out = Vec::new();
    for &(frequency, seconds) in notes(sound) {
        let count = (seconds * SAMPLE_RATE as f32) as usize;
        if count == 0 {
            continue;
        }
        if frequency <= 0.0 {
            out.extend(std::iter::repeat_n(0, count));
            continue;
        }

        let attack = (0.006 * SAMPLE_RATE as f32) as usize;
        let release = (count / 20).max(1);
        let decay = seconds / 2.2;
        for index in 0..count {
            let t = index as f32 / SAMPLE_RATE as f32;
            let phase = 2.0 * std::f32::consts::PI * frequency * t;
            // Armónicos suaves: más parecido a una campana que a un pitido.
            let wave =
                (phase.sin() + 0.32 * (2.0 * phase).sin() + 0.10 * (3.0 * phase).sin()) / 1.42;
            let attack_gain = (index as f32 / attack.max(1) as f32).min(1.0);
            let decay_gain = (-t / decay).exp();
            // Rampa final a cero para no chasquear.
            let release_gain = (count.saturating_sub(index) as f32 / release as f32).min(1.0);
            let envelope = attack_gain * decay_gain * release_gain;
            out.push((wave * envelope * amplitude) as i16);
        }
    }
    out
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let byte_rate = SAMPLE_RATE * u32::from(CHANNELS) * u32::from(BITS) / 8;
    let block_align = CHANNELS * BITS / 8;

    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&CHANNELS.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&BITS.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}
