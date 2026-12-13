//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto
//! transaccional `C`. Los implementan `infraestructura` (PostgreSQL) y los dobles de las pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::civil::Date;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::{DatosProducto, DatosProveedor, PrecioPorCantidad};

/// El proveedor de un producto, con lo que sirve al confirmar (de dónde despacha).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProveedorResumen {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    pub(crate) id_externo: Option<String>,
    pub(crate) ciudad_bodega: Option<String>,
    pub(crate) activo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Producto {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    /// El país de Dropi del producto: sus precios van en esa moneda y sus IDs son de ese catálogo.
    pub(crate) pais: String,
    pub(crate) ids_dropi: Vec<i64>,
    pub(crate) especificaciones: Option<String>,
    pub(crate) proveedor: Option<ProveedorResumen>,
    pub(crate) activo: bool,
    /// Los vigentes en la fecha consultada, de menor a mayor cantidad.
    pub(crate) precios: Vec<PrecioPorCantidad>,
    pub(crate) version: i32,
}

/// Un precio con su vigencia: desde un día hasta otro (incluidos); sin `hasta`, sigue vigente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PrecioConVigencia {
    pub(crate) cantidad: i16,
    pub(crate) precio: i64,
    pub(crate) desde: Date,
    pub(crate) hasta: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proveedor {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    pub(crate) id_externo: Option<String>,
    pub(crate) ciudad_bodega: Option<String>,
    pub(crate) contacto: Option<String>,
    pub(crate) notas: Option<String>,
    pub(crate) activo: bool,
    pub(crate) version: i32,
    /// Cuántos productos lo tienen.
    pub(crate) productos: i64,
}

/// Productos, precios y proveedores de cada empresa.
#[async_trait]
pub(crate) trait RepositorioProductos<C: Send>: Send + Sync + fmt::Debug {
    /// Ordenados por nombre (sin tildes ni mayúsculas), con los precios vigentes en `hoy`.
    async fn productos(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        hoy: Date,
        incluir_inactivos: bool,
    ) -> Result<Vec<Producto>, ErrorPersistencia>;

    async fn producto(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        hoy: Date,
    ) -> Result<Option<Producto>, ErrorPersistencia>;

    /// Crea el producto sin IDs ni precios (van con `reemplazar_ids` y `reemplazar_precios`).
    async fn crear_producto(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        datos: &DatosProducto,
        por: IdUsuario,
    ) -> Result<i64, ErrorPersistencia>;

    /// `false` si la versión ya no es `version` (otra persona lo cambió).
    async fn editar_producto(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosProducto,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia>;

    /// Reemplaza los IDs de Dropi del producto. Devuelve los que ya eran de otro producto de la
    /// empresa, con su nombre (no se guardan).
    async fn reemplazar_ids(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        producto: i64,
        ids: &[i64],
    ) -> Result<Vec<(i64, String)>, ErrorPersistencia>;

    /// Desde `hoy`, los precios del producto son `precios`: el vigente que cambia o se quita termina
    /// ayer (o se borra, si empezó hoy) y el nuevo empieza hoy. Los que no cambian siguen igual.
    async fn reemplazar_precios(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        producto: i64,
        precios: &[PrecioPorCantidad],
        hoy: Date,
        por: IdUsuario,
    ) -> Result<(), ErrorPersistencia>;

    /// Todos los precios que ha tenido, por cantidad y del más reciente al más viejo.
    async fn historial_de_precios(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        producto: i64,
    ) -> Result<Vec<PrecioConVigencia>, ErrorPersistencia>;

    /// Ordenados por nombre (sin tildes ni mayúsculas).
    async fn proveedores(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        incluir_inactivos: bool,
    ) -> Result<Vec<Proveedor>, ErrorPersistencia>;

    async fn proveedor(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Proveedor>, ErrorPersistencia>;

    async fn crear_proveedor(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        datos: &DatosProveedor,
    ) -> Result<i64, ErrorPersistencia>;

    /// `false` si la versión ya no es `version` (otra persona lo cambió).
    async fn editar_proveedor(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosProveedor,
    ) -> Result<bool, ErrorPersistencia>;
}

/// Un producto del catálogo, con lo que sirve para reconocerlo en los pedidos (PED-08).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductoCatalogado {
    pub empresa: IdEmpresa,
    pub id: i64,
    pub nombre: String,
    /// Solo se relaciona con los pedidos de las cuentas de este país.
    pub pais: String,
    pub ids_dropi: Vec<i64>,
}

/// Lo que hacen otros módulos cuando se crea o se edita un producto, en la misma transacción: `pedidos`
/// vuelve a relacionar las líneas con el catálogo (PED-08). Lo implementa `app` (`reacciones.rs`).
#[async_trait]
pub trait AlCatalogarProducto<C: Send>: Send + Sync + fmt::Debug {
    async fn producto_catalogado(
        &self,
        contexto: &mut C,
        producto: ProductoCatalogado,
    ) -> Result<(), ErrorPersistencia>;
}
