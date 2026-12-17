//! Reglas puras del módulo: sin SQL, sin HTTP, sin otros módulos. Tipos que solo se construyen
//! válidos, con sus pruebas al lado.

pub(crate) mod libro;
mod oficina;
mod pais;
mod propuesta;
mod recomendacion;
mod transportadora;
mod transportadoras_de_empresa;

pub(crate) use oficina::DatosOficina;
pub(crate) use pais::Pais;
pub use propuesta::DireccionDePedidos;
pub(crate) use propuesta::{
    Guardada, Lugar, OficinaParaContar, PropuestaContada, absorbe, contar, cuerpo, frases_de_reclamo, renovar,
};
pub(crate) use recomendacion::{DatosRecomendacion, DeProductos, ProductosEscritos, campo_por_producto};
pub(crate) use transportadora::{DatosTransportadora, IdTransportadora, Transportadora};
pub(crate) use transportadoras_de_empresa::DatosTransportadorasDeEmpresa;
