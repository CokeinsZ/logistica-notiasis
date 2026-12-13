//! Módulo `envios`: transportadoras, municipios, recomendación por ciudad y oficinas.
//!
//! Es el **módulo de referencia** de la plataforma: muestra las capas que siguen todos los
//! módulos (ver README.md). Los catálogos (transportadoras, departamentos y municipios) son
//! compartidos por país; las recomendaciones y las oficinas son de cada empresa.
//!
//! Hacia afuera publica únicamente [`api`] (lo que otros módulos pueden usar), [`ModuloEnvios`]
//! (lo que usa la raíz de composición) y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;
#[cfg(test)]
mod pruebas;

pub use modulo::ModuloEnvios;

/// Migraciones del esquema `envios`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
