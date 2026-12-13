//! Módulo `auditoria`: registro de solo inserción de las acciones sensibles (AUD-01) y su consulta
//! por empresa y de plataforma (AUD-02). Reglas en `docs/diseno/acceso-y-empresas.md` §5.
//!
//! Los demás módulos registran por [`api::Auditar`], dentro de su propia transacción: si la acción
//! se revierte, su registro también.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloAuditoria;

/// Migraciones del esquema `auditoria`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
