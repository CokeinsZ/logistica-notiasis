//! Módulo `cortes`: las horas programadas de cada empresa y las fotos de sus números (COR-01 a COR-03, CFG-02):
//! los pendientes con su semáforo, la plataforma y la gestión por persona.
//!
//! Escribe solo en su esquema; para la foto lee las vistas publicadas de `pedidos` y `gestion` (`v_…`), sin datos
//! personales. Hacia afuera publica únicamente [`api`] (lo que usan la raíz de composición y el worker),
//! [`ModuloCortes`] y [`MIGRACIONES`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloCortes;

/// Migraciones del esquema `cortes`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
