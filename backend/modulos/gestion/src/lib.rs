//! Módulo `gestion`: Mi día: gestiones, notas con etiquetas, atribución de cada salida de pendiente, anticipos y la bandeja Por pasar a Dropi.
//!
//! Sigue la plantilla de los módulos (`modulos/envios/README.md`). Hacia afuera publica
//! únicamente [`api`] (lo que otros módulos pueden usar), [`ModuloGestion`] (lo que usa la raíz
//! de composición) y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloGestion;

/// Migraciones del esquema `gestion`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
