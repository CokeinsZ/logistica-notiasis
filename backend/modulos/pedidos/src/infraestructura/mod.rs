//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
//!
//! - `registro`: lo que registra la sincronización, por lotes (lo usa `api.rs`).
//! - `postgres`: las consultas de las pantallas (búsqueda, ficha, estados, productos sin catálogo).
//! - `para_gestion`: lo que `gestion` lee por `api.rs` (pendientes, pedidos por ID, historial).
//! - `retencion`: el borrado de los pedidos de más de 3 meses y la fecha hasta la que ya se borró.
//! - `direcciones`: las direcciones con la frase de reclamo en oficina, para `envios` (ENV-09).

pub(crate) mod direcciones;
pub(crate) mod para_gestion;
pub(crate) mod postgres;
pub(crate) mod registro;
pub(crate) mod retencion;
