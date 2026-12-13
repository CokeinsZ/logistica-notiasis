//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
//!
//! - `postgres`: sus tablas (`cortes.hora_programada`, `corte`, `corte_persona`) y, para la foto, las vistas
//!   publicadas (`pedidos.v_pedido`, `v_historial_estado`, `gestion.v_gestion`, `v_atribucion`).
//! - `otros_modulos`: la zona horaria de la empresa, con la API de `configuracion`.

pub(crate) mod otros_modulos;
pub(crate) mod postgres;
