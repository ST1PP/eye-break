//! Tips de descanso, con categoría (`tips.txt`: `Categoría|texto`).

use std::fs;
use std::path::PathBuf;

use windows::Win32::System::SystemInformation::GetTickCount64;

use crate::settings;

/// Lista por defecto (vista, estiramientos, hidratación y postura).
pub const DEFAULT_TIPS: &[(&str, &str)] = &[
    ("Vista", "Parpadea varias veces con calma."),
    ("Vista", "Mira por la ventana al punto más lejano."),
    ("Vista", "Enfoca un objeto lejano durante 20 segundos."),
    ("Estiramiento", "Gira el cuello despacio, 5 veces por lado."),
    ("Estiramiento", "Estira los brazos por encima de la cabeza."),
    ("Estiramiento", "Suelta los hombros y respira hondo."),
    ("Hidratación", "Toma un sorbo de agua."),
    ("Hidratación", "Bebe un vaso de agua entero."),
    ("Postura", "Ajusta la espalda contra el respaldo."),
    (
        "Postura",
        "Apoya los pies en el suelo y relaja la mandíbula.",
    ),
    ("Postura", "Revisa la distancia a la pantalla (50 a 70 cm)."),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tip {
    pub category: String,
    pub text: String,
}

/// Lista editable de tips y selector aleatorio para cada descanso.
pub struct Tips {
    items: Vec<Tip>,
    state: u64,
    last: usize,
}

impl Default for Tips {
    fn default() -> Self {
        Self::defaults()
    }
}

impl Tips {
    pub fn load() -> Self {
        let mut tips = Self {
            items: read_file(&settings::tips_path()),
            state: unsafe { GetTickCount64() } | 1,
            last: usize::MAX,
        };
        if tips.items.is_empty() {
            tips.items = default_items();
        }
        tips
    }

    pub fn defaults() -> Self {
        Self {
            items: default_items(),
            state: unsafe { GetTickCount64() } | 1,
            last: usize::MAX,
        }
    }

    pub fn items(&self) -> &[Tip] {
        &self.items
    }

    pub fn add(&mut self, text: &str) {
        // El `|` separa categoría y texto en el archivo.
        let text = text.trim().replace('|', "·");
        if text.is_empty() {
            return;
        }
        self.items.push(Tip {
            category: "General".to_string(),
            text,
        });
        self.save();
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
            if self.items.is_empty() {
                self.items = default_items();
            }
            self.save();
        }
    }

    pub fn restore(&mut self) {
        self.items = default_items();
        self.last = usize::MAX;
        self.save();
    }

    /// Elige un tip al azar, evitando repetir el anterior.
    pub fn pick(&mut self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;

        let mut index = (self.state as usize) % self.items.len();
        if index == self.last && self.items.len() > 1 {
            index = (index + 1) % self.items.len();
        }
        self.last = index;
        self.items[index].text.clone()
    }

    pub fn save(&self) {
        let path = settings::tips_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut contents = String::new();
        for tip in &self.items {
            contents.push_str(&format!("{}|{}\n", tip.category, tip.text));
        }
        let _ = fs::write(path, contents);
    }
}

fn default_items() -> Vec<Tip> {
    DEFAULT_TIPS
        .iter()
        .map(|(category, text)| Tip {
            category: (*category).to_string(),
            text: (*text).to_string(),
        })
        .collect()
}

fn read_file(path: &PathBuf) -> Vec<Tip> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                crate::log::debug(&format!(
                    "[eye-break] no se pudo leer {}: {error}",
                    path.display()
                ));
            }
            return Vec::new();
        }
    };
    contents
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let (category, text) = match line.split_once('|') {
                Some((category, text)) => (category.trim(), text.trim()),
                None => ("General", line),
            };
            if text.is_empty() {
                return None;
            }
            Some(Tip {
                category: if category.is_empty() {
                    "General".to_string()
                } else {
                    category.to_string()
                },
                text: text.to_string(),
            })
        })
        .collect()
}
