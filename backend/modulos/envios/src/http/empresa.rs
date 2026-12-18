//! Transportadoras, recomendaciones y oficinas de la empresa activa (ENV-01 a ENV-04). Las ve
//! cualquier miembro; las edita quien tiene `editar_envios`. Al editar se envía la `version` que se
//! leyó: si otra persona la cambió, 409 `registro_cambiado`. Las oficinas propuestas a partir de los
//! pedidos (ENV-09) son de quien edita. Todo se descarga en un Excel con `exportar` (ENV-11).

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use plataforma::http::{ConEmpresa, Consulta, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{Estado, MunicipioRespuesta, TransportadoraElegida, datos_invalidos};
use crate::aplicacion::puertos::{
    Oficina, ProductoResumen, PropuestaDeOficina, Recomendacion, RecomendacionDeProductos,
    TransportadoraDeEmpresa,
};
use crate::aplicacion::{
    PropuestaOmitida, PropuestasAgregadas, RevisionDeOficinas, TransportadorasConVersion,
};
use crate::dominio::{DatosOficina, DatosRecomendacion, DatosTransportadorasDeEmpresa, ProductosEscritos};

/// Una transportadora con que trabaja la empresa.
#[derive(Serialize, ToSchema)]
pub(crate) struct TransportadoraDeEmpresaRespuesta {
    id: i16,
    #[schema(example = "CO")]
    pais: String,
    #[schema(example = "Interrapidísimo")]
    nombre: String,
    /// `false` si la plataforma la desactivó: sigue en la lista, pero no se elige en registros nuevos.
    activa: bool,
    #[schema(example = "No recoge los sábados")]
    nota: Option<String>,
}

impl From<TransportadoraDeEmpresa> for TransportadoraDeEmpresaRespuesta {
    fn from(t: TransportadoraDeEmpresa) -> Self {
        Self {
            id: t.id,
            pais: t.pais,
            nombre: t.nombre,
            activa: t.activa,
            nota: t.nota,
        }
    }
}

/// Las transportadoras con que trabaja la empresa, con la versión de la lista (la que se envía al
/// cambiarla).
#[derive(Serialize, ToSchema)]
pub(crate) struct TransportadorasDeEmpresaRespuesta {
    transportadoras: Vec<TransportadoraDeEmpresaRespuesta>,
    version: String,
}

impl From<TransportadorasConVersion> for TransportadorasDeEmpresaRespuesta {
    fn from(lista: TransportadorasConVersion) -> Self {
        Self {
            transportadoras: lista.transportadoras.into_iter().map(Into::into).collect(),
            version: lista.version,
        }
    }
}

/// Una transportadora del catálogo de un país, con la nota de la empresa.
#[derive(Deserialize, ToSchema)]
pub(crate) struct TransportadoraDeEmpresaPeticion {
    id: i16,
    #[schema(example = "No recoge los sábados")]
    nota: Option<String>,
}

/// La lista completa (reemplaza la anterior), con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct TransportadorasDeEmpresaPeticion {
    version: String,
    transportadoras: Vec<TransportadoraDeEmpresaPeticion>,
}

/// Las transportadoras con que trabaja la empresa, por país y nombre (cualquier miembro). Los
/// formularios de recomendaciones y oficinas ofrecen solo estas.
#[utoipa::path(get, path = "/envios/mis-transportadoras", tag = "envios",
    responses((status = 200, description = "Correcto", body = TransportadorasDeEmpresaRespuesta)))]
pub(crate) async fn transportadoras_de_la_empresa(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<TransportadorasDeEmpresaRespuesta>, ErrorHttp> {
    let lista = casos.transportadoras_de_la_empresa(&actor).await?;
    Ok(Json(lista.into()))
}

/// Cambiar las transportadoras con que trabaja la empresa (`editar_envios`). Quitar una no cambia las
/// recomendaciones ni las oficinas que la tienen.
#[utoipa::path(put, path = "/envios/mis-transportadoras", tag = "envios",
    request_body = TransportadorasDeEmpresaPeticion,
    responses((status = 200, description = "Correcto", body = TransportadorasDeEmpresaRespuesta),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona cambió la lista (registro_cambiado)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn guardar_transportadoras_de_la_empresa(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<TransportadorasDeEmpresaPeticion>,
) -> Result<Json<TransportadorasDeEmpresaRespuesta>, ErrorHttp> {
    let lista: Vec<(i16, Option<&str>)> = p
        .transportadoras
        .iter()
        .map(|t| (t.id, t.nota.as_deref()))
        .collect();
    let datos = DatosTransportadorasDeEmpresa::nuevos(&lista).map_err(datos_invalidos)?;
    let guardada = casos
        .guardar_transportadoras_de_la_empresa(&actor, datos, &p.version, acceso.ip)
        .await?;
    Ok(Json(guardada.into()))
}

/// Un producto del catálogo de la empresa, elegido (o para elegir) en una ciudad.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoDeCiudadRespuesta {
    id: i64,
    #[schema(example = "Crema facial nocturna")]
    nombre: String,
    /// `false` si se desactivó después de elegirlo: se conserva en la ciudad, pero no se elige en otras.
    activo: bool,
}

impl From<ProductoResumen> for ProductoDeCiudadRespuesta {
    fn from(p: ProductoResumen) -> Self {
        Self {
            id: p.id,
            nombre: p.nombre,
            activo: p.activo,
        }
    }
}

/// La transportadora de unos productos en una ciudad, en vez de la de los demás.
#[derive(Serialize, ToSchema)]
pub(crate) struct RecomendacionDeProductosRespuesta {
    /// Por nombre.
    productos: Vec<ProductoDeCiudadRespuesta>,
    transportadora: TransportadoraElegida,
    alterna: Option<TransportadoraElegida>,
    nota: Option<String>,
}

impl From<RecomendacionDeProductos> for RecomendacionDeProductosRespuesta {
    fn from(r: RecomendacionDeProductos) -> Self {
        Self {
            productos: r.productos.into_iter().map(Into::into).collect(),
            transportadora: r.transportadora.into(),
            alterna: r.alterna.map(Into::into),
            nota: r.nota,
        }
    }
}

/// La transportadora recomendada para una ciudad, y la de los productos que van con otra.
#[derive(Serialize, ToSchema)]
pub(crate) struct RecomendacionRespuesta {
    id: i64,
    /// Como la escribió la empresa.
    #[schema(example = "Bello")]
    ciudad: String,
    /// El municipio que se reconoció (`null` si no se reconoció: un corregimiento, una errata…).
    municipio: Option<MunicipioRespuesta>,
    /// La de todos los productos, menos los de `por_producto`. `null`: ninguna (la ciudad solo tiene la de los
    /// productos de `por_producto`; los demás no tienen transportadora recomendada allí).
    transportadora: Option<TransportadoraElegida>,
    /// La alterna de la de la ciudad (sin ella, no hay).
    alterna: Option<TransportadoraElegida>,
    nota: Option<String>,
    /// Los productos que van con otra en esta ciudad, juntos los que van igual. Un producto está una sola vez.
    por_producto: Vec<RecomendacionDeProductosRespuesta>,
    version: i32,
}

impl From<Recomendacion> for RecomendacionRespuesta {
    fn from(r: Recomendacion) -> Self {
        Self {
            id: r.id,
            ciudad: r.ciudad,
            municipio: r.municipio.map(Into::into),
            transportadora: r.transportadora.map(Into::into),
            alterna: r.alterna.map(Into::into),
            nota: r.nota,
            por_producto: r.por_producto.into_iter().map(Into::into).collect(),
            version: r.version,
        }
    }
}

/// La transportadora de unos productos en la ciudad, en vez de la de los demás.
#[derive(Deserialize, ToSchema)]
pub(crate) struct RecomendacionDeProductosPeticion {
    /// Los IDs de los productos del catálogo (al menos uno; un producto, una sola vez en la ciudad).
    productos: Vec<i64>,
    transportadora_id: i16,
    alterna_id: Option<i16>,
    nota: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct RecomendacionPeticion {
    #[schema(example = "Bello")]
    ciudad: String,
    /// La de todos los productos, menos los de `por_producto`. `null` o sin enviar: ninguna («Ninguna» en el
    /// formulario); entonces `por_producto` lleva al menos una y no hay `alterna_id`.
    transportadora_id: Option<i16>,
    /// La alterna de la de la ciudad: solo si hay una.
    alterna_id: Option<i16>,
    nota: Option<String>,
    /// Los productos que van con otra transportadora en esta ciudad (hasta 300). Si no viene, todos van con la de
    /// la ciudad. Los errores de una llegan en `por_producto.{lugar}.{campo}`, contando desde 0.
    #[serde(default)]
    por_producto: Vec<RecomendacionDeProductosPeticion>,
}

impl RecomendacionPeticion {
    fn datos(&self) -> Result<DatosRecomendacion, ErrorHttp> {
        let por_producto: Vec<ProductosEscritos<'_>> = self
            .por_producto
            .iter()
            .map(|p| ProductosEscritos {
                productos: &p.productos,
                transportadora: p.transportadora_id,
                alterna: p.alterna_id,
                nota: p.nota.as_deref(),
            })
            .collect();
        DatosRecomendacion::nuevos(
            &self.ciudad,
            self.transportadora_id,
            self.alterna_id,
            self.nota.as_deref(),
            &por_producto,
        )
        .map_err(datos_invalidos)
    }
}

/// Una recomendación editada, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionRecomendacionPeticion {
    version: i32,
    #[serde(flatten)]
    recomendacion: RecomendacionPeticion,
}

/// Los productos que se pueden elegir en una ciudad (los activos del catálogo en Colombia), por nombre (ENV-02,
/// `editar_envios`).
#[utoipa::path(get, path = "/envios/productos", tag = "envios",
    responses((status = 200, description = "Correcto", body = [ProductoDeCiudadRespuesta]),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn productos_para_elegir(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<ProductoDeCiudadRespuesta>>, ErrorHttp> {
    let lista = casos.productos_para_elegir(&actor).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Las recomendaciones de la empresa, por ciudad, con los productos que van con otra transportadora en cada una
/// (ENV-01, cualquier miembro).
#[utoipa::path(get, path = "/envios/recomendaciones", tag = "envios",
    responses((status = 200, description = "Correcto", body = [RecomendacionRespuesta])))]
pub(crate) async fn recomendaciones(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<RecomendacionRespuesta>>, ErrorHttp> {
    let lista = casos.recomendaciones(&actor).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Agregar la recomendación de una ciudad, con los productos que van con otra allí (ENV-02, `editar_envios`).
#[utoipa::path(post, path = "/envios/recomendaciones", tag = "envios", request_body = RecomendacionPeticion,
    responses((status = 201, description = "Creada", body = RecomendacionRespuesta),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "La ciudad ya tiene una (ciudad_repetida)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_recomendacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<RecomendacionPeticion>,
) -> Result<(StatusCode, Json<RecomendacionRespuesta>), ErrorHttp> {
    let creada = casos.crear_recomendacion(&actor, p.datos()?, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(creada.into())))
}

/// Editar una recomendación, con sus productos: los que no vienen vuelven a ir con la de la ciudad (ENV-02,
/// `editar_envios`).
#[utoipa::path(put, path = "/envios/recomendaciones/{id}", tag = "envios", params(("id" = i64, Path)),
    request_body = EdicionRecomendacionPeticion,
    responses((status = 200, description = "Correcto", body = RecomendacionRespuesta),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (recomendacion_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona la cambió (registro_cambiado) o la ciudad ya tiene otra (ciudad_repetida)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_recomendacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionRecomendacionPeticion>,
) -> Result<Json<RecomendacionRespuesta>, ErrorHttp> {
    let datos = p.recomendacion.datos()?;
    let editada = casos
        .editar_recomendacion(&actor, id, p.version, datos, acceso.ip)
        .await?;
    Ok(Json(editada.into()))
}

/// Borrar una recomendación (ENV-02, `editar_envios`).
#[utoipa::path(delete, path = "/envios/recomendaciones/{id}", tag = "envios", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (recomendacion_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn borrar_recomendacion(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.borrar_recomendacion(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Una oficina donde el cliente reclama el pedido.
#[derive(Serialize, ToSchema)]
pub(crate) struct OficinaRespuesta {
    id: i64,
    /// Vacío si no se sabe.
    #[schema(example = "Antioquia")]
    departamento: String,
    #[schema(example = "Andes")]
    ciudad: String,
    /// El municipio que se reconoció (`null` si no se reconoció).
    municipio: Option<MunicipioRespuesta>,
    /// Se copia tal cual en Dropi.
    #[schema(example = "RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87")]
    direccion: String,
    transportadora: Option<TransportadoraElegida>,
    nota: Option<String>,
    /// ENV-09 · Cuántos pedidos guardados (los de los últimos 3 meses) se reclaman en esta oficina, según el
    /// último conteo (cada hora).
    usos: u32,
    activa: bool,
    version: i32,
}

impl From<Oficina> for OficinaRespuesta {
    fn from(o: Oficina) -> Self {
        Self {
            id: o.id,
            departamento: o.departamento,
            ciudad: o.ciudad,
            municipio: o.municipio.map(Into::into),
            direccion: o.direccion,
            transportadora: o.transportadora.map(Into::into),
            nota: o.nota,
            usos: o.usos,
            activa: o.activa,
            version: o.version,
        }
    }
}

fn activa_por_omision() -> bool {
    true
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct OficinaPeticion {
    departamento: Option<String>,
    ciudad: String,
    direccion: String,
    transportadora_id: Option<i16>,
    nota: Option<String>,
    /// `false` la desactiva (no se borran). Si no viene, activa.
    #[serde(default = "activa_por_omision")]
    activa: bool,
}

impl OficinaPeticion {
    fn datos(&self) -> Result<DatosOficina, ErrorHttp> {
        DatosOficina::nuevos(
            self.departamento.as_deref(),
            &self.ciudad,
            &self.direccion,
            self.transportadora_id,
            self.nota.as_deref(),
            self.activa,
        )
        .map_err(datos_invalidos)
    }
}

/// Una oficina editada, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionOficinaPeticion {
    version: i32,
    #[serde(flatten)]
    oficina: OficinaPeticion,
}

const TIPO_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// Descargar en Excel las transportadoras por ciudad y producto y las oficinas de la empresa (ENV-11): una hoja
/// «Transportadoras» (una fila por ciudad y otra por cada producto que va con otra allí) y una «Oficinas» (las
/// apagadas, con la columna «Activa», solo para quien tiene `editar_envios`). Pide `exportar`; queda en la auditoría.
#[utoipa::path(get, path = "/envios/descarga", tag = "envios",
    responses((status = 200, description = "El libro de Excel", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
              (status = 403, description = "Sin `exportar` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn descargar_envios(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
) -> Result<Response, ErrorHttp> {
    let descarga = casos.descargar(&actor, acceso.ip).await?;
    let disposicion = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", descarga.nombre))
        .unwrap_or(HeaderValue::from_static("attachment"));
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(TIPO_XLSX)),
            (header::CONTENT_DISPOSITION, disposicion),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        descarga.contenido,
    )
        .into_response())
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct FiltroOficinas {
    /// Incluir las desactivadas (solo con `editar_envios`; sin él no cambia nada).
    #[serde(default)]
    incluir_inactivas: bool,
}

/// Las oficinas de la empresa, por departamento y ciudad, de la más usada a la menos (ENV-03, cualquier miembro).
#[utoipa::path(get, path = "/envios/oficinas", tag = "envios", params(FiltroOficinas),
    responses((status = 200, description = "Correcto", body = [OficinaRespuesta])))]
pub(crate) async fn oficinas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(filtro): Consulta<FiltroOficinas>,
) -> Result<Json<Vec<OficinaRespuesta>>, ErrorHttp> {
    let lista = casos.oficinas(&actor, filtro.incluir_inactivas).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Agregar una oficina (ENV-04, `editar_envios`).
#[utoipa::path(post, path = "/envios/oficinas", tag = "envios", request_body = OficinaPeticion,
    responses((status = 201, description = "Creada", body = OficinaRespuesta),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya está en la lista (oficina_repetida)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_oficina(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<OficinaPeticion>,
) -> Result<(StatusCode, Json<OficinaRespuesta>), ErrorHttp> {
    let creada = casos.crear_oficina(&actor, p.datos()?, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(creada.into())))
}

/// Editar o desactivar una oficina (ENV-04, `editar_envios`).
#[utoipa::path(put, path = "/envios/oficinas/{id}", tag = "envios", params(("id" = i64, Path)),
    request_body = EdicionOficinaPeticion,
    responses((status = 200, description = "Correcto", body = OficinaRespuesta),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (oficina_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona la cambió (registro_cambiado) o ya está en la lista (oficina_repetida)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_oficina(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionOficinaPeticion>,
) -> Result<Json<OficinaRespuesta>, ErrorHttp> {
    let datos = p.oficina.datos()?;
    let editada = casos
        .editar_oficina(&actor, id, p.version, datos, acceso.ip)
        .await?;
    Ok(Json(editada.into()))
}

/// ENV-09 · Una dirección de reclamo en oficina que se repite en los pedidos guardados y no es de ninguna oficina de
/// la lista.
#[derive(Serialize, ToSchema)]
pub(crate) struct PropuestaRespuesta {
    id: i64,
    /// Como lo escribe Dropi, en el pedido más reciente.
    #[schema(example = "ANTIOQUIA")]
    departamento: String,
    #[schema(example = "YARUMAL")]
    ciudad: String,
    /// El municipio que se reconoció (`null` si no se reconoció).
    municipio: Option<MunicipioRespuesta>,
    /// Como llegó en el pedido más reciente: se puede agregar tal cual como oficina.
    #[schema(example = "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51")]
    direccion: String,
    /// La transportadora que llevó más de esos pedidos.
    transportadora: Option<TransportadoraElegida>,
    /// Cuántos pedidos guardados tienen esta dirección (2 o más).
    pedidos: u32,
    /// Cuándo se creó el más reciente (RFC 3339).
    ultimo_pedido_en: String,
}

impl From<PropuestaDeOficina> for PropuestaRespuesta {
    fn from(p: PropuestaDeOficina) -> Self {
        Self {
            id: p.id,
            departamento: p.departamento,
            ciudad: p.ciudad,
            municipio: p.municipio.map(Into::into),
            direccion: p.direccion,
            transportadora: p.transportadora.map(Into::into),
            pedidos: p.pedidos,
            ultimo_pedido_en: p.ultimo_pedido_en.to_string(),
        }
    }
}

/// ENV-09 · Lo que dejó revisar los pedidos.
#[derive(Serialize, ToSchema)]
pub(crate) struct RevisionRespuesta {
    /// Los pedidos guardados que se reclaman en una oficina («RECLAMA EN OFICINA - …»).
    pedidos: u32,
    /// Cuántos de ellos van a una oficina de la lista.
    en_la_lista: u32,
    /// Las propuestas a la vista.
    propuestas: u32,
}

impl From<RevisionDeOficinas> for RevisionRespuesta {
    fn from(r: RevisionDeOficinas) -> Self {
        Self {
            pedidos: r.pedidos,
            en_la_lista: r.en_la_lista,
            propuestas: r.propuestas,
        }
    }
}

/// Las oficinas propuestas: direcciones «reclama en oficina» de 2 pedidos o más que no son de ninguna oficina de la
/// lista, de la de más pedidos a la de menos (ENV-09, `editar_envios`). Se renuevan cada hora.
#[utoipa::path(get, path = "/envios/oficinas/propuestas", tag = "envios",
    responses((status = 200, description = "Correcto", body = [PropuestaRespuesta]),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn propuestas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<PropuestaRespuesta>>, ErrorHttp> {
    let lista = casos.propuestas_de_oficinas(&actor).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Revisar ahora los pedidos guardados: cuenta los usos de las oficinas y renueva las propuestas (ENV-09,
/// `editar_envios`; el worker lo hace cada hora).
#[utoipa::path(post, path = "/envios/oficinas/propuestas/revisar", tag = "envios",
    responses((status = 200, description = "Correcto", body = RevisionRespuesta),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn revisar_propuestas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<RevisionRespuesta>, ErrorHttp> {
    let revision = casos.revisar_oficinas(&actor).await?;
    Ok(Json(revision.into()))
}

/// Las propuestas que se agregan (las que la persona vio en la lista).
#[derive(Deserialize, ToSchema)]
pub(crate) struct AgregarPropuestasPeticion {
    /// Los IDs, de 1 a 500.
    propuestas: Vec<i64>,
}

/// Una propuesta que no se agregó.
#[derive(Serialize, ToSchema)]
pub(crate) struct PropuestaOmitidaRespuesta {
    #[schema(example = "YARUMAL")]
    ciudad: String,
    direccion: String,
    /// Por qué, para mostrarlo tal cual.
    motivo: String,
}

impl From<PropuestaOmitida> for PropuestaOmitidaRespuesta {
    fn from(p: PropuestaOmitida) -> Self {
        Self {
            ciudad: p.ciudad,
            direccion: p.direccion,
            motivo: p.motivo,
        }
    }
}

/// ENV-09 · Lo que pasó al agregar varias propuestas. Entre todas suman las que se pidieron.
#[derive(Serialize, ToSchema)]
pub(crate) struct PropuestasAgregadasRespuesta {
    /// Las oficinas nuevas.
    agregadas: usize,
    /// Las que eran la dirección de otra de esas oficinas (con algo más al final, o en la misma ciudad escrita
    /// distinto): quedaron en ella, con sus pedidos.
    unidas: usize,
    /// Las que ya no estaban: alguien las agregó o las descartó mientras tanto.
    ya_no_estaban: usize,
    omitidas: Vec<PropuestaOmitidaRespuesta>,
}

impl From<PropuestasAgregadas> for PropuestasAgregadasRespuesta {
    fn from(a: PropuestasAgregadas) -> Self {
        Self {
            agregadas: a.agregadas,
            unidas: a.unidas,
            ya_no_estaban: a.ya_no_estaban,
            omitidas: a.omitidas.into_iter().map(Into::into).collect(),
        }
    }
}

/// Agregar de una vez varias propuestas como oficinas (ENV-09, `editar_envios`): cada una con su dirección, su
/// ciudad y la transportadora que más la llevó, si está activa y en la lista de la empresa. Se queda con los pedidos
/// de su dirección.
#[utoipa::path(post, path = "/envios/oficinas/propuestas/agregar", tag = "envios",
    request_body = AgregarPropuestasPeticion,
    responses((status = 200, description = "Las que se pudieron agregar, y las que no con su motivo", body = PropuestasAgregadasRespuesta),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona agregó una a la vez (oficina_repetida): no se guardó nada", content_type = "application/problem+json"),
              (status = 422, description = "Ninguna o más de 500 (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn agregar_propuestas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<AgregarPropuestasPeticion>,
) -> Result<Json<PropuestasAgregadasRespuesta>, ErrorHttp> {
    let agregadas = casos.agregar_propuestas(&actor, &p.propuestas, acceso.ip).await?;
    Ok(Json(agregadas.into()))
}

/// Descartar una propuesta: no se vuelve a proponer mientras algún pedido guardado tenga esa dirección (ENV-09,
/// `editar_envios`). Para agregarla, se crea la oficina con su dirección: la oficina se queda con la propuesta.
#[utoipa::path(delete, path = "/envios/oficinas/propuestas/{id}", tag = "envios", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"),
              (status = 403, description = "Sin `editar_envios` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "Ya no está (propuesta_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn descartar_propuesta(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.descartar_propuesta(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
