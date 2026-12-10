//! Audio activo (Core Audio: `IAudioMeterInformation`).
//!
//! Se consulta el pico del dispositivo de salida predeterminado. El
//! dispositivo se reconsulta cada cierto tiempo para cubrir el cambio de
//! salida (por ejemplo, al enchufar audífonos) y también si la consulta falla.

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

/// Pico por encima del cual se considera que hay sonido audible.
const THRESHOLD: f32 = 0.0005;
/// Consultas entre reconsultas del dispositivo (cada ~30 s a 2 s por consulta).
const REFRESH_EVERY: u32 = 15;

pub struct Monitor {
    meter: Option<IAudioMeterInformation>,
    age: u32,
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Monitor {
    pub fn new() -> Self {
        Self {
            meter: None,
            age: 0,
        }
    }

    /// ¿Hay sonido audible ahora mismo?
    pub fn is_active(&mut self) -> bool {
        if self.age >= REFRESH_EVERY {
            self.meter = None;
            self.age = 0;
        }
        self.age = self.age.saturating_add(1);

        if self.meter.is_none() {
            self.meter = create_meter();
        }
        let Some(meter) = self.meter.as_ref() else {
            return false;
        };
        match unsafe { meter.GetPeakValue() } {
            Ok(peak) => peak > THRESHOLD,
            Err(_) => {
                // Dispositivo retirado o cambiado: se reintenta en la próxima.
                self.meter = None;
                false
            }
        }
    }
}

fn create_meter() -> Option<IAudioMeterInformation> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let meter: IAudioMeterInformation = device.Activate(CLSCTX_ALL, None).ok()?;
        Some(meter)
    }
}
