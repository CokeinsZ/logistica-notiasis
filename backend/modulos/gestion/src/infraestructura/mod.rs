//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
//!
//! - `postgres`: las tablas de `gestion`.
//! - `asignacion`: las carteras y las asignaciones de los pedidos (toma, reparto y a mano).
//! - `seguimiento`: las gestiones de novedades y oficina (GES-18, GES-19).
//! - `otros_modulos`: lo que se lee de `configuracion`, `pedidos`, `productos`, `clientes`, `notificaciones` y
//!   `envios` por sus API.
//! - `comprobantes`: el comprobante de un anticipo, por la API de `archivos`.
//! - `retencion`: lo de gestión de los pedidos de más de 3 meses, que se borran.

pub(crate) mod asignacion;
pub(crate) mod comprobantes;
pub(crate) mod otros_modulos;
pub(crate) mod postgres;
pub(crate) mod retencion;
pub(crate) mod seguimiento;
