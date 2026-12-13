//! Módulo `productos`: Productos de cada empresa: IDs de Dropi, precios por cantidad con vigencia y proveedores.
//!
//! Sigue la plantilla de los módulos (`modulos/envios/README.md`). Hacia afuera publica
//! únicamente [`api`] (lo que otros módulos pueden usar), [`ModuloProductos`] (lo que usa la raíz
//! de composición) y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloProductos;

/// Migraciones del esquema `productos`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
