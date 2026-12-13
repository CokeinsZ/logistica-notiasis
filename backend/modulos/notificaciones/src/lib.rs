//! Módulo `notificaciones`: avisos internos (NOT-05), cambios en vivo por SSE (NOT-04) y, desde la
//! fase 2, la cola de salida de correos. Reglas en `docs/diseno/acceso-y-empresas.md` §6.
//!
//! Hacia afuera publica [`api`] (avisar y publicar eventos dentro de la transacción de otro
//! módulo), [`ModuloNotificaciones`], [`CentralDeEventos`] y [`MIGRACIONES`].

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use infraestructura::oyente::{CentralDeEventos, EventoRecibido};
pub use modulo::ModuloNotificaciones;

/// Migraciones del esquema `notificaciones`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
