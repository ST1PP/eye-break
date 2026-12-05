//! Motor de reglas de Eye Break.
//!
//! Este crate no conoce Windows: recibe eventos con el tiempo inyectado
//! (`now: Duration`) y devuelve acciones. Toda la lógica de R1–R14 vive aquí
//! y se prueba con un reloj simulado.

#![forbid(unsafe_code)]

mod engine;
mod types;

pub use engine::Engine;
pub use types::{Action, BreakKind, BreakProgress, Config, Event, Status};

/// Nombre visible de la aplicación.
pub const NAME: &str = "Eye Break";
