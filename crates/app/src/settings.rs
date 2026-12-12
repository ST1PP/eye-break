//! Ajustes persistentes (`%APPDATA%\EyeBreak\settings.ini`) y validación.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eyebreak_engine::Config;
use windows::Win32::System::WindowsProgramming::{
    GetPrivateProfileIntW, GetPrivateProfileStringW, WritePrivateProfileStringW,
};
use windows::core::HSTRING;

/// Esquina del monitor donde aparece el aviso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Corner {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopRight,
        Self::TopLeft,
        Self::BottomRight,
        Self::BottomLeft,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::TopRight => "Arriba a la derecha",
            Self::TopLeft => "Arriba a la izquierda",
            Self::BottomRight => "Abajo a la derecha",
            Self::BottomLeft => "Abajo a la izquierda",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::TopRight => "arriba-derecha",
            Self::TopLeft => "arriba-izquierda",
            Self::BottomRight => "abajo-derecha",
            Self::BottomLeft => "abajo-izquierda",
        }
    }

    fn from_key(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|corner| corner.key() == value)
            .unwrap_or_default()
    }
}

/// Todo lo configurable por el usuario (R15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub short_every: Duration,
    pub short_duration: Duration,
    pub long_every: Duration,
    pub long_duration: Duration,
    pub intermediate_duration: Duration,
    pub idle_short: Duration,
    pub idle_long: Duration,
    pub postpone_for: Duration,

    pub sound_enabled: bool,
    pub alert_in_fullscreen: bool,
    pub volume: u8,

    pub corner: Corner,
    /// Opacidad del fondo del aviso, en porcentaje (D-016).
    pub opacity: u8,
}

impl Default for Settings {
    fn default() -> Self {
        let config = Config::default();
        Self {
            short_every: config.short_every,
            short_duration: config.short_duration,
            long_every: config.long_every,
            long_duration: config.long_duration,
            intermediate_duration: config.intermediate_duration,
            idle_short: config.idle_short,
            idle_long: config.idle_long,
            postpone_for: config.postpone_for,
            sound_enabled: config.sound_enabled,
            alert_in_fullscreen: config.alert_in_fullscreen,
            volume: 60,
            corner: Corner::TopRight,
            opacity: 100,
        }
    }
}

impl Settings {
    /// Carga el `.ini`; cualquier valor inválido cae a un rango seguro.
    pub fn load() -> Self {
        let mut settings = Self {
            short_every: read_minutes("Tiempos", "corto_cada", 20, 1, 180),
            short_duration: read_seconds("Tiempos", "corto_dura", 20, 5, 600),
            long_every: read_minutes("Tiempos", "largo_cada", 60, 10, 480),
            long_duration: read_minutes("Tiempos", "largo_dura", 5, 1, 60),
            intermediate_duration: read_minutes("Tiempos", "intermedio_dura", 2, 1, 30),
            idle_short: read_minutes("Tiempos", "inactivo_corto", 2, 1, 60),
            idle_long: read_minutes("Tiempos", "inactivo_largo", 5, 2, 120),
            postpone_for: read_minutes("Tiempos", "posponer", 5, 1, 60),
            sound_enabled: read_bool("General", "sonido", true),
            alert_in_fullscreen: read_bool("General", "alerta_pantalla_completa", true),
            volume: read_int("General", "volumen", 60, 0, 100) as u8,
            corner: Corner::from_key(&read_text("General", "esquina", "arriba-derecha")),
            opacity: read_int("General", "opacidad", 100, 10, 100) as u8,
        };
        settings.normalize();
        settings
    }

    /// Escribe el `.ini` con los valores actuales.
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        let path = ini_path();

        write(
            &path,
            "Tiempos",
            "corto_cada",
            &minutes(self.short_every).to_string(),
        );
        write(
            &path,
            "Tiempos",
            "corto_dura",
            &self.short_duration.as_secs().to_string(),
        );
        write(
            &path,
            "Tiempos",
            "largo_cada",
            &minutes(self.long_every).to_string(),
        );
        write(
            &path,
            "Tiempos",
            "largo_dura",
            &minutes(self.long_duration).to_string(),
        );
        write(
            &path,
            "Tiempos",
            "intermedio_dura",
            &minutes(self.intermediate_duration).to_string(),
        );
        write(
            &path,
            "Tiempos",
            "inactivo_corto",
            &minutes(self.idle_short).to_string(),
        );
        write(
            &path,
            "Tiempos",
            "inactivo_largo",
            &minutes(self.idle_long).to_string(),
        );
        write(
            &path,
            "Tiempos",
            "posponer",
            &minutes(self.postpone_for).to_string(),
        );

        write(&path, "General", "sonido", &bool_text(self.sound_enabled));
        write(
            &path,
            "General",
            "alerta_pantalla_completa",
            &bool_text(self.alert_in_fullscreen),
        );
        write(&path, "General", "volumen", &self.volume.to_string());
        write(&path, "General", "esquina", self.corner.key());
        write(&path, "General", "opacidad", &self.opacity.to_string());
    }

    /// Configuración equivalente para el motor.
    pub fn engine_config(&self) -> Config {
        Config {
            short_every: self.short_every,
            short_duration: self.short_duration,
            long_every: self.long_every,
            long_duration: self.long_duration,
            intermediate_duration: self.intermediate_duration,
            idle_short: self.idle_short,
            idle_long: self.idle_long,
            audio_tolerance: Duration::from_secs(30),
            postpone_for: self.postpone_for,
            input_grace: Duration::from_secs(1),
            sound_enabled: self.sound_enabled,
            alert_in_fullscreen: self.alert_in_fullscreen,
        }
    }

    /// Corrige combinaciones imposibles: nada de 0 y un descanso nunca más
    /// largo que su intervalo.
    pub fn normalize(&mut self) {
        self.short_every = clamp(self.short_every, 60, 180 * 60);
        self.short_duration = clamp(self.short_duration, 5, 600);
        self.long_every = clamp(self.long_every, 10 * 60, 480 * 60);
        self.long_duration = clamp(self.long_duration, 60, 60 * 60);
        self.intermediate_duration = clamp(self.intermediate_duration, 60, 30 * 60);
        self.idle_short = clamp(self.idle_short, 60, 60 * 60);
        self.idle_long = clamp(self.idle_long, 2 * 60, 120 * 60);
        self.postpone_for = clamp(self.postpone_for, 60, 60 * 60);

        self.short_duration = self.short_duration.min(self.short_every);
        self.long_duration = self.long_duration.min(self.long_every);
        self.intermediate_duration = self.intermediate_duration.min(self.short_every);
        self.idle_short = self.idle_short.min(self.idle_long);
        self.volume = self.volume.min(100);
        self.opacity = self.opacity.clamp(10, 100);
    }
}

/// Carpeta de datos de la app.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("EyeBreak")
}

pub fn ini_path() -> PathBuf {
    data_dir().join("settings.ini")
}

pub fn tips_path() -> PathBuf {
    data_dir().join("tips.txt")
}

fn clamp(value: Duration, min_secs: u64, max_secs: u64) -> Duration {
    Duration::from_secs(value.as_secs().clamp(min_secs, max_secs))
}

fn minutes(value: Duration) -> u64 {
    value.as_secs() / 60
}

fn bool_text(value: bool) -> String {
    if value { "1" } else { "0" }.to_string()
}

// --- perfil de Windows ----------------------------------------------------

fn read_int(section: &str, key: &str, default: i32, min: i32, max: i32) -> i32 {
    let path = HSTRING::from(ini_path().to_string_lossy().to_string());
    let value = unsafe {
        GetPrivateProfileIntW(&HSTRING::from(section), &HSTRING::from(key), default, &path)
    };
    value.clamp(min, max)
}

fn read_bool(section: &str, key: &str, default: bool) -> bool {
    read_int(section, key, i32::from(default), 0, 1) != 0
}

fn read_minutes(section: &str, key: &str, default: u32, min: u32, max: u32) -> Duration {
    Duration::from_secs(read_int(section, key, default as i32, min as i32, max as i32) as u64 * 60)
}

fn read_seconds(section: &str, key: &str, default: u32, min: u32, max: u32) -> Duration {
    Duration::from_secs(read_int(section, key, default as i32, min as i32, max as i32) as u64)
}

fn read_text(section: &str, key: &str, default: &str) -> String {
    let path = HSTRING::from(ini_path().to_string_lossy().to_string());
    let mut buffer = [0u16; 64];
    let length = unsafe {
        GetPrivateProfileStringW(
            &HSTRING::from(section),
            &HSTRING::from(key),
            &HSTRING::from(default),
            Some(&mut buffer),
            &path,
        )
    } as usize;
    String::from_utf16_lossy(&buffer[..length.min(buffer.len())])
}

fn write(path: &Path, section: &str, key: &str, value: &str) {
    let path = HSTRING::from(path.to_string_lossy().to_string());
    let _ = unsafe {
        WritePrivateProfileStringW(
            &HSTRING::from(section),
            &HSTRING::from(key),
            &HSTRING::from(value),
            &path,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let mut settings = Settings::default();
        settings.normalize();
        assert!(settings.short_duration <= settings.short_every);
        assert!(settings.long_duration <= settings.long_every);
        assert!(settings.idle_short <= settings.idle_long);
    }

    #[test]
    fn normalize_limits_impossible_values() {
        let mut settings = Settings {
            short_every: Duration::ZERO,
            short_duration: Duration::from_secs(9999),
            long_duration: Duration::from_secs(9999),
            ..Settings::default()
        };
        settings.normalize();
        assert_eq!(settings.short_every, Duration::from_secs(60));
        assert!(settings.short_duration <= settings.short_every);
        assert!(settings.long_duration <= settings.long_every);
    }

    #[test]
    fn corner_round_trips() {
        for corner in Corner::ALL {
            assert_eq!(Corner::from_key(corner.key()), corner);
        }
    }
}
