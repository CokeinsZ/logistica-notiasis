//! Fachada del módulo para otros módulos y la raíz de composición: lo único que pueden usar de
//! `productos`. `pedidos` reconoce aquí los productos de cada línea (PED-08); `gestion` lee los precios del
//! día de cada pedido (alerta de precio, GES-13) y la ficha de los productos de un pedido; `envios` elige y nombra
//! los que van con otra transportadora en una ciudad (ENV-02).

use std::collections::HashMap;

use jiff::civil::Date;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;

pub use crate::aplicacion::puertos::{AlCatalogarProducto, ProductoCatalogado};

/// PED-08 · El producto del catálogo de la empresa que corresponde a cada línea de un pedido de una cuenta de
/// `pais`, en el mismo orden: primero por el ID de Dropi y, si no, por el nombre (sin tildes ni mayúsculas),
/// entre los productos de ese país. `None` si no está en el catálogo.
pub async fn reconocer(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pais: &str,
    lineas: &[(Option<i64>, &str)],
) -> Result<Vec<Option<i64>>, ErrorPersistencia> {
    crate::infraestructura::postgres::reconocer(c, empresa, pais, lineas).await
}

/// Los nombres de unos productos de la empresa (para mostrarlos junto a las líneas de un pedido). Los que
/// no son de la empresa no aparecen.
pub async fn nombres(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<HashMap<i64, String>, ErrorPersistencia> {
    crate::infraestructura::postgres::nombres(c, empresa, ids).await
}

/// Un producto del catálogo, para elegirlo o nombrarlo en otro módulo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductoDelCatalogo {
    pub id: i64,
    /// Código del país (`CO`, `GT`…).
    pub pais: String,
    pub nombre: String,
    /// `false` si está desactivado: se nombra, pero no se elige en registros nuevos.
    pub activo: bool,
}

/// Todos los productos de la empresa (también los desactivados), por nombre.
pub async fn catalogo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<ProductoDelCatalogo>, ErrorPersistencia> {
    crate::infraestructura::postgres::catalogo(c, empresa).await
}

/// GES-13 · El precio de cada (producto, cantidad) vigente un día, en el mismo orden. `None` si no tiene.
pub async fn precios_en(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    consultas: &[(i64, u32, Date)],
) -> Result<Vec<Option<i64>>, ErrorPersistencia> {
    crate::infraestructura::postgres::precios_en(c, empresa, consultas).await
}

/// Lo que necesita saber quien confirma de un producto del catálogo (la ficha de gestión).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FichaDeProducto {
    pub id: i64,
    pub nombre: String,
    pub especificaciones: Option<String>,
    pub activo: bool,
    pub proveedor: Option<String>,
    /// La ciudad de la bodega del proveedor.
    pub ciudad_bodega: Option<String>,
    /// Los precios por cantidad vigentes `hoy`: (cantidad, precio), de menor a mayor cantidad.
    pub precios: Vec<(u32, i64)>,
}

/// Las fichas de unos productos de la empresa, con los precios vigentes `hoy`. Los que no son de la empresa
/// no aparecen.
pub async fn fichas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
    hoy: Date,
) -> Result<Vec<FichaDeProducto>, ErrorPersistencia> {
    crate::infraestructura::postgres::fichas(c, empresa, ids, hoy).await
}

/// EMP-19 · Lo de este módulo para la exportación de la empresa: un CSV por tabla, sin secretos. En la
/// transacción de quien exporta.
pub async fn exportar(
    c: &mut plataforma::base_datos::UnidadDeTrabajo,
    empresa: nucleo::IdEmpresa,
) -> Result<Vec<plataforma::exportacion::ArchivoExportado>, nucleo::ErrorPersistencia> {
    plataforma::exportacion::tablas(
        c,
        empresa,
        &[
            ("productos/proveedores.csv", "productos.proveedor", &[]),
            ("productos/productos.csv", "productos.producto", &[]),
            ("productos/ids_en_dropi.csv", "productos.id_externo", &[]),
            ("productos/precios.csv", "productos.precio", &[]),
        ],
    )
    .await
}
