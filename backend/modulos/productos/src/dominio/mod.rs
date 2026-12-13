//! Reglas puras del módulo: sin SQL, sin HTTP, sin otros módulos. Tipos que solo se construyen
//! válidos, con sus pruebas al lado.

mod producto;
mod proveedor;

pub(crate) use producto::{DatosProducto, PrecioPorCantidad};
pub(crate) use proveedor::DatosProveedor;
