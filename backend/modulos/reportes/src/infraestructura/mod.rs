//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
//!
//! - `postgres`: los reportes sobre las vistas publicadas (`pedidos.v_pedido`, `gestion.v_gestion`,
//!   `gestion.v_atribucion`) más los totales de lo borrado.
//! - `otros_modulos`: la zona horaria de la empresa, con la API de `configuracion`.
//! - `borrados`: los totales de los pedidos que se borran por la retención de 3 meses (`reportes.*_borrados`).
//! - `dinero`: el SQL del dinero por producto que comparten la rentabilidad (DIN-07) y el borrado.

pub(crate) mod borrados;
pub(crate) mod dinero;
pub(crate) mod otros_modulos;
pub(crate) mod postgres;
