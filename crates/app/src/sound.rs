//! Sonidos del aviso. Se generan tonos cortos en memoria para respetar el
//! volumen configurado sin tocar el volumen del sistema.

use std::sync::Mutex;

use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_PURGE};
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

/// Buffer vivo mientras `PlaySoundW` reproduce en segundo plano.
static BUFFER: Mutex<Vec<u8>> = Mutex::new(Vec::new());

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

    let mut buffer = BUFFER.lock().unwrap_or_else(|error| error.into_inner());
    unsafe {
        // Corta el sonido anterior antes de reutilizar el buffer.
        let _ = PlaySoundW(PCWSTR::null(), None, SND_PURGE);
    }
    *buffer = wav(&samples(sound, volume));
    let pointer = PCWSTR(buffer.as_ptr().cast::<u16>());
    unsafe {
        let _ = PlaySoundW(pointer, None, SND_ASYNC | SND_MEMORY | SND_NODEFAULT);
    }
}

/// Notas (frecuencia Hz, duración s) de cada aviso.
fn notes(sound: Sound) -> &'static [(f32, f32)] {
    match sound {
        Sound::Start => &[(660.0, 0.07), (880.0, 0.11)],
        Sound::End => &[(784.0, 0.13)],
        Sound::Alert => &[
            (988.0, 0.08),
            (0.0, 0.05),
            (988.0, 0.08),
            (0.0, 0.05),
            (988.0, 0.08),
        ],
    }
}

fn samples(sound: Sound, volume: u8) -> Vec<i16> {
    let amplitude = (volume.min(100) as f32 / 100.0) * 0.22 * i16::MAX as f32;
    let mut out = Vec::new();
    for &(frequency, seconds) in notes(sound) {
        let count = (seconds * SAMPLE_RATE as f32) as usize;
        let fade = (count / 20).max(1);
        for index in 0..count {
            let sample = if frequency <= 0.0 {
                0.0
            } else {
                let phase =
                    2.0 * std::f32::consts::PI * frequency * index as f32 / SAMPLE_RATE as f32;
                phase.sin()
            };
            // Rampas cortas al inicio y al final para evitar chasquidos.
            let envelope = (index.min(fade) as f32 / fade as f32)
                .min((count.saturating_sub(index)).min(fade) as f32 / fade as f32);
            out.push((sample * envelope * amplitude) as i16);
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
