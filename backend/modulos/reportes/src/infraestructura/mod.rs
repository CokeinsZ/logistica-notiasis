//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
//!
//! - `postgres`: los reportes sobre las vistas publicadas (`pedidos.v_pedido`, `gestion.v_gestion`,
//!   `gestion.v_atribucion`) más los totales de lo borrado.
//! - `otros_modulos`: la zona horaria de la empresa, con la API de `configuracion`.
//! - `borrados`: los totales de los pedidos que se borran por la retención de 3 meses (`reportes.*_borrados`).
//! - `dinero`: el SQL del dinero por producto que comparten la rentabilidad (DIN-07) y el borrado.
//! - `novedades`: el análisis de novedades (NOV-02 a NOV-05) y sus totales de lo borrado.
//! - `logistica`: las hojas de la logística (LOG-01 a LOG-08) y sus totales de lo borrado.
//! - `costos`: los costos del mes de cada tienda (CAJ-01).
//! - `resultados`: el resultado que gana en cada pedido y día (el desempeño, los motivos y su borrado).

pub(crate) mod borrados;
pub(crate) mod costos;
pub(crate) mod dinero;
pub(crate) mod logistica;
pub(crate) mod novedades;
pub(crate) mod otros_modulos;
pub(crate) mod postgres;
pub(crate) mod resultados;
