//! Módulo `identidad`: cuentas globales, sesiones en el servidor, contraseñas (Argon2id), enlaces de
//! activación y restablecimiento, y superadministradores (IDN-01 a IDN-09).
//!
//! Reglas en `docs/diseno/acceso-y-empresas.md` §1 y §2 y en el ADR 0012. Hacia afuera publica
//! [`api`] (cuentas para otros módulos), [`ModuloIdentidad`] y [`MIGRACIONES`].

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloIdentidad;

/// Migraciones del esquema `identidad`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
