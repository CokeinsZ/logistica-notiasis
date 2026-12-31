//! Reglas puras del módulo: sin SQL, sin HTTP, sin otros módulos.
//!
//! - [`grupo`]: los grupos de estado y las reglas que sugieren el grupo de un estado nuevo (PED-02).
//! - [`retiro`]: cuándo se quitan los pedidos que ya no trae el origen (PED-06).
//! - [`lineas`]: el resumen de productos de un pedido.
//! - [`exportacion`]: los archivos CSV y XLSX de la exportación (PED-11).
//! - [`momentos`]: cuándo se confirmó, salió, se entregó y se devolvió un pedido según su historial (LOG-02).
//! - [`novedades`]: las novedades de un pedido según su historial y los motivos que escribe la empresa (NOV-01).

pub(crate) mod exportacion;
pub(crate) mod grupo;
pub(crate) mod lineas;
pub(crate) mod momentos;
pub(crate) mod novedades;
pub(crate) mod retiro;

pub(crate) use grupo::Grupo;
