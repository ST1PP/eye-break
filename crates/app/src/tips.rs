//! Tips de descanso. En la Fase 6 se cargarán de `tips.txt`.

use windows::Win32::System::SystemInformation::GetTickCount64;

/// Lista por defecto (estiramientos, hidratación, postura y vista).
pub const DEFAULT_TIPS: &[&str] = &[
    "Parpadea varias veces con calma.",
    "Mira por la ventana al punto más lejano.",
    "Gira el cuello despacio, 5 veces por lado.",
    "Suelta los hombros y respira hondo.",
    "Estira los brazos por encima de la cabeza.",
    "Toma un sorbo de agua.",
    "Relaja la mandíbula y la frente.",
    "Ponte de pie y camina un poco.",
    "Ajusta la espalda contra el respaldo.",
    "Enfoca un objeto lejano durante 20 segundos.",
];

/// Elige un tip al azar, evitando repetir el anterior.
pub struct Picker {
    state: u64,
    last: usize,
}

impl Default for Picker {
    fn default() -> Self {
        Self::new()
    }
}

impl Picker {
    pub fn new() -> Self {
        let seed = unsafe { GetTickCount64() };
        Self {
            state: seed | 1,
            last: usize::MAX,
        }
    }

    pub fn next(&mut self) -> &'static str {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;

        let mut index = (self.state as usize) % DEFAULT_TIPS.len();
        if index == self.last {
            index = (index + 1) % DEFAULT_TIPS.len();
        }
        self.last = index;
        DEFAULT_TIPS[index]
    }
}
