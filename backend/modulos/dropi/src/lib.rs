//! Módulo `dropi`: las cuentas de Dropi de cada empresa y la sincronización de sus pedidos (capa
//! anticorrupción). Lo que trae Dropi se traduce y se registra en `pedidos` (ADR 0006, 0009 y 0014).
//!
//! Hacia afuera publica [`api`] (lo que usan la raíz de composición y el worker), [`ModuloDropi`],
//! [`simulador`] (DRO-12) y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;
pub mod simulador;

pub use modulo::ModuloDropi;

/// Migraciones del esquema `dropi`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
