//! Módulo `empresas`: empresas (alta, aprobación, suspensión y cierre), miembros, roles, permisos,
//! perfiles, invitaciones y el selector de empresa (EMP-01 a EMP-18, IDN-07).
//!
//! Reglas en `docs/diseno/acceso-y-empresas.md` §3 y §4 y en el ADR 0012. Hacia afuera publica
//! [`api`], [`ModuloEmpresas`] (también resuelve el actor de cada petición) y [`MIGRACIONES`].

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloEmpresas;

/// Migraciones del esquema `empresas`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
