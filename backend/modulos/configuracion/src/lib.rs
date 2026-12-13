//! Módulo `configuracion`: ajustes de cada empresa (CFG-01): horario de día, anticipo, espera de la
//! marca y alertas. Hacia afuera publica [`ModuloConfiguracion`] y [`MIGRACIONES`].

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloConfiguracion;

/// Migraciones del esquema `configuracion`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
