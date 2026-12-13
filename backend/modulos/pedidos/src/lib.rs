//! Módulo `pedidos`: Pedidos de cada empresa: estados y su grupo, historial, líneas y búsqueda.
//!
//! Sigue la plantilla de los módulos (`modulos/envios/README.md`). Hacia afuera publica
//! únicamente [`api`] (lo que otros módulos pueden usar), [`ModuloPedidos`] (lo que usa la raíz
//! de composición) y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloPedidos;

/// Migraciones del esquema `pedidos`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
