//! Módulo `archivos`: comprobantes de anticipo de cada empresa (imagen o PDF), en una carpeta por empresa y
//! con URL firmadas que incluyen la empresa.
//!
//! Sigue la plantilla de los módulos (`modulos/envios/README.md`). Hacia afuera publica
//! únicamente [`api`] (lo que otros módulos pueden usar), [`ModuloArchivos`] (lo que usa la raíz
//! de composición) y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloArchivos;

/// Migraciones del esquema `archivos`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
