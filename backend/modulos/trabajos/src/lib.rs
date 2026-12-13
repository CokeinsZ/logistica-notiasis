//! Módulo `trabajos`: la cola de tareas en segundo plano (`trabajos.trabajo`) que consume el worker
//! en modo plataforma. Reglas en `docs/diseno/acceso-y-empresas.md` §7.
//!
//! - [`api::Trabajos`]: encolar dentro de la transacción de otro módulo (idempotente por clave).
//! - [`Cola`]: tomar (`FOR UPDATE SKIP LOCKED`), ejecutar con su [`Manejador`], reintentar con espera
//!   exponencial, rescatar los abandonados, limpiar los viejos y resumir cómo va (OPS-03).
//!
//! No tiene rutas: los trabajos se piden desde los casos de uso de cada módulo.

pub mod api;
mod infraestructura;

pub use infraestructura::cola::{Cola, Manejador, ResumenDeLaCola, TrabajoTomado};

/// Migraciones del esquema `trabajos`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
