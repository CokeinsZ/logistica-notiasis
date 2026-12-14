//! Productos de la empresa activa (PRO-01 a PRO-03). Los consulta quien tiene `gestionar_pedidos` o
//! `gestionar_productos`; los cambia quien tiene `gestionar_productos`. Los IDs de Dropi y los precios
//! viajan con el producto: lo que se envía reemplaza lo que había. Los que llegan en los pedidos sin estar en
//! el catálogo se pueden agregar de una vez (PED-08).

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, Consulta, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Estado, FiltroActivos, activo_por_omision, datos_invalidos};
use crate::aplicacion::puertos::{PrecioConVigencia, Producto, ProveedorResumen};
use crate::aplicacion::{Omitido, ProductoNuevo};
use crate::dominio::{DatosProducto, PrecioPorCantidad};

/// El precio de vender `cantidad` unidades juntas (x1, x2, x3…), en la unidad menor de la moneda del país del
/// producto (en Colombia, pesos).
#[derive(Serialize, Deserialize, ToSchema)]
pub(crate) struct PrecioDeProducto {
    #[schema(example = 2, minimum = 1, maximum = 20)]
    cantidad: i16,
    #[schema(example = 99_000)]
    precio: i64,
}

impl From<PrecioPorCantidad> for PrecioDeProducto {
    fn from(p: PrecioPorCantidad) -> Self {
        Self {
            cantidad: p.cantidad,
            precio: p.precio,
        }
    }
}

/// El proveedor de un producto, con lo que sirve al confirmar (de dónde despacha).
#[derive(Serialize, ToSchema)]
pub(crate) struct ProveedorDelProducto {
    id: i64,
    nombre: String,
    /// Su ID en Dropi.
    id_externo: Option<String>,
    #[schema(example = "Bogotá")]
    ciudad_bodega: Option<String>,
    activo: bool,
}

impl From<ProveedorResumen> for ProveedorDelProducto {
    fn from(p: ProveedorResumen) -> Self {
        Self {
            id: p.id,
            nombre: p.nombre,
            id_externo: p.id_externo,
            ciudad_bodega: p.ciudad_bodega,
            activo: p.activo,
        }
    }
}

/// Un producto con sus precios de hoy.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoRespuesta {
    id: i64,
    /// Exacto como sale en Dropi.
    #[schema(example = "Reloj Cayenne Pro")]
    nombre: String,
    /// El país de Dropi del producto: sus precios van en su moneda y sus IDs son de ese país.
    #[schema(example = "CO")]
    pais: String,
    /// Sus IDs en Dropi, de menor a mayor.
    ids_dropi: Vec<i64>,
    especificaciones: Option<String>,
    proveedor: Option<ProveedorDelProducto>,
    activo: bool,
    /// Los vigentes hoy, de menor a mayor cantidad.
    precios: Vec<PrecioDeProducto>,
    version: i32,
}

impl From<Producto> for ProductoRespuesta {
    fn from(p: Producto) -> Self {
        Self {
            id: p.id,
            nombre: p.nombre,
            pais: p.pais,
            ids_dropi: p.ids_dropi,
            especificaciones: p.especificaciones,
            proveedor: p.proveedor.map(Into::into),
            activo: p.activo,
            precios: p.precios.into_iter().map(Into::into).collect(),
            version: p.version,
        }
    }
}

/// Un producto como se escribe. `ids_dropi` y `precios` son la lista completa: reemplazan los que
/// había (un precio que cambia rige desde hoy; el anterior queda en el historial).
#[derive(Deserialize, ToSchema)]
pub(crate) struct ProductoPeticion {
    #[schema(example = "Reloj Cayenne Pro")]
    nombre: String,
    /// El país de Dropi del producto (`CO`, `GT`…). Si no viene, Colombia.
    #[serde(default = "colombia")]
    #[schema(example = "CO")]
    pais: String,
    ids_dropi: Vec<i64>,
    especificaciones: Option<String>,
    proveedor_id: Option<i64>,
    /// `false` lo desactiva (no se borran). Si no viene, activo.
    #[serde(default = "activo_por_omision")]
    activo: bool,
    precios: Vec<PrecioDeProducto>,
}

impl ProductoPeticion {
    fn datos(&self) -> Result<DatosProducto, ErrorHttp> {
        let precios: Vec<PrecioPorCantidad> = self
            .precios
            .iter()
            .map(|p| PrecioPorCantidad {
                cantidad: p.cantidad,
                precio: p.precio,
            })
            .collect();
        DatosProducto::nuevos(
            &self.nombre,
            &self.pais,
            &self.ids_dropi,
            self.especificaciones.as_deref(),
            self.proveedor_id,
            self.activo,
            &precios,
        )
        .map_err(datos_invalidos)
    }
}

fn colombia() -> String {
    "CO".into()
}

/// Un producto editado, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionProductoPeticion {
    version: i32,
    #[serde(flatten)]
    producto: ProductoPeticion,
}

/// Un precio que tuvo o tiene el producto, con su vigencia (fechas de Bogotá, incluidas).
#[derive(Serialize, ToSchema)]
pub(crate) struct PrecioConVigenciaRespuesta {
    cantidad: i16,
    precio: i64,
    #[schema(example = "2026-12-03")]
    desde: String,
    /// `null`: sigue vigente.
    #[schema(example = "2026-12-31")]
    hasta: Option<String>,
}

impl From<PrecioConVigencia> for PrecioConVigenciaRespuesta {
    fn from(p: PrecioConVigencia) -> Self {
        Self {
            cantidad: p.cantidad,
            precio: p.precio,
            desde: p.desde.to_string(),
            hasta: p.hasta.map(|d| d.to_string()),
        }
    }
}

/// Los productos de la empresa por nombre, con sus precios de hoy (PRO-01). La pantalla busca sobre
/// esta lista por nombre, ID de Dropi, proveedor o especificaciones.
#[utoipa::path(get, path = "/productos", tag = "productos", params(FiltroActivos),
    responses((status = 200, description = "Correcto", body = [ProductoRespuesta]),
              (status = 403, description = "Sin `gestionar_pedidos` ni `gestionar_productos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn productos(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(filtro): Consulta<FiltroActivos>,
) -> Result<Json<Vec<ProductoRespuesta>>, ErrorHttp> {
    let lista = casos.productos(&actor, filtro.incluir_inactivos).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Registrar un producto con sus IDs de Dropi y precios (PRO-02 y PRO-03, `gestionar_productos`).
#[utoipa::path(post, path = "/productos", tag = "productos", request_body = ProductoPeticion,
    responses((status = 201, description = "Creado", body = ProductoRespuesta),
              (status = 403, description = "Sin `gestionar_productos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya hay uno con ese nombre (producto_repetido) o un ID de Dropi es de otro producto (id_dropi_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_producto(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<ProductoPeticion>,
) -> Result<(StatusCode, Json<ProductoRespuesta>), ErrorHttp> {
    let creado = casos.crear_producto(&actor, p.datos()?, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(creado.into())))
}

/// Editar o desactivar un producto (PRO-02 y PRO-03, `gestionar_productos`).
#[utoipa::path(put, path = "/productos/{id}", tag = "productos", params(("id" = i64, Path)),
    request_body = EdicionProductoPeticion,
    responses((status = 200, description = "Correcto", body = ProductoRespuesta),
              (status = 403, description = "Sin `gestionar_productos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (producto_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona lo cambió (registro_cambiado), ya hay otro con ese nombre (producto_repetido) o un ID de Dropi es de otro producto (id_dropi_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_producto(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionProductoPeticion>,
) -> Result<Json<ProductoRespuesta>, ErrorHttp> {
    let datos = p.producto.datos()?;
    let editado = casos
        .editar_producto(&actor, id, p.version, datos, acceso.ip)
        .await?;
    Ok(Json(editado.into()))
}

/// Los precios que ha tenido un producto, por cantidad y del más reciente al más viejo (PRO-03).
#[utoipa::path(get, path = "/productos/{id}/precios", tag = "productos", params(("id" = i64, Path)),
    responses((status = 200, description = "Correcto", body = [PrecioConVigenciaRespuesta]),
              (status = 403, description = "Sin `gestionar_pedidos` ni `gestionar_productos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (producto_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn historial_de_precios(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(id): Ruta<i64>,
) -> Result<Json<Vec<PrecioConVigenciaRespuesta>>, ErrorHttp> {
    let historial = casos.historial_de_precios(&actor, id).await?;
    Ok(Json(historial.into_iter().map(Into::into).collect()))
}

/// Un producto que se agrega junto con otros (PED-08): como llega en los pedidos de Dropi.
#[derive(Deserialize, ToSchema)]
pub(crate) struct ProductoNuevoPeticion {
    #[schema(example = "Reloj Cayenne Pro")]
    nombre: String,
    /// El país de la cuenta de Dropi de sus pedidos. Si no viene, Colombia.
    #[serde(default = "colombia")]
    #[schema(example = "CO")]
    pais: String,
    #[serde(default)]
    ids_dropi: Vec<i64>,
}

/// Los productos que se agregan de una vez (de 1 a 300).
#[derive(Deserialize, ToSchema)]
pub(crate) struct VariosProductosPeticion {
    productos: Vec<ProductoNuevoPeticion>,
}

/// Uno que no se agregó, y por qué (ya estaba en el catálogo, uno de sus IDs es de otro o no es válido).
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoOmitido {
    nombre: String,
    #[schema(example = "CO")]
    pais: String,
    #[schema(example = "Ya está en el catálogo como «Reloj Cayenne Pro».")]
    motivo: String,
}

impl From<Omitido> for ProductoOmitido {
    fn from(o: Omitido) -> Self {
        Self {
            nombre: o.nombre,
            pais: o.pais,
            motivo: o.motivo,
        }
    }
}

/// Lo que pasó al agregar varios productos.
#[derive(Serialize, ToSchema)]
pub(crate) struct VariosProductosRespuesta {
    agregados: Vec<ProductoRespuesta>,
    omitidos: Vec<ProductoOmitido>,
}

/// Agregar de una vez los productos que llegan en los pedidos y no están en el catálogo (PED-08,
/// `gestionar_productos`): con su nombre, país e IDs de Dropi, sin precios. Los que ya están o no son
/// válidos se omiten con el motivo; los demás quedan creados y sus pedidos relacionados.
#[utoipa::path(post, path = "/productos/varios", tag = "productos", request_body = VariosProductosPeticion,
    responses((status = 200, description = "Los agregados y los omitidos con su motivo", body = VariosProductosRespuesta),
              (status = 403, description = "Sin `gestionar_productos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Ninguno o más de 300 (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn agregar_productos(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<VariosProductosPeticion>,
) -> Result<Json<VariosProductosRespuesta>, ErrorHttp> {
    let nuevos = p
        .productos
        .into_iter()
        .map(|p| ProductoNuevo {
            nombre: p.nombre,
            pais: p.pais,
            ids_dropi: p.ids_dropi,
        })
        .collect();
    let lote = casos.agregar_productos(&actor, nuevos, acceso.ip).await?;
    Ok(Json(VariosProductosRespuesta {
        agregados: lote.agregados.into_iter().map(Into::into).collect(),
        omitidos: lote.omitidos.into_iter().map(Into::into).collect(),
    }))
}
