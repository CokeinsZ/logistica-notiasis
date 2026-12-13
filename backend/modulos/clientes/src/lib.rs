//! Módulo `clientes`: Clientes de cada empresa, identificados por su celular.
//!
//! Sigue la plantilla de los módulos (`modulos/envios/README.md`). Hacia afuera publica
//! únicamente [`api`] (lo que otros módulos pueden usar), [`ModuloClientes`] (lo que usa la raíz
//! de composición) y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloClientes;

/// Migraciones del esquema `clientes`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
