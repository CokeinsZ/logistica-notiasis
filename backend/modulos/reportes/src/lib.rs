//! Módulo `reportes`: tablero de pedidos por grupo, transportadora, ciudad y estado, duplicados y desempeño del
//! equipo (REP-01 a REP-05, CLI-03).
//!
//! Lee las vistas publicadas de `pedidos` y `gestion` (`v_…`), que no traen datos personales y respetan el
//! aislamiento por empresa. Su esquema solo guarda los totales de los pedidos que ya se borraron (retención de 3
//! meses), que suma a lo de las vistas. Hacia afuera publica únicamente [`api`], [`ModuloReportes`] y
//! [`MIGRACIONES`].

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::ModuloReportes;

/// Migraciones del esquema `reportes`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
