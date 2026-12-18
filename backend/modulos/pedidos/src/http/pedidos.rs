//! Búsqueda y ficha de pedidos (PED-07) y listas por grupos y fechas (PED-10), con `ver_pedidos` o
//! `gestionar_pedidos`; su descarga en CSV o XLSX (PED-11), que pide además `exportar`; y productos que llegan
//! sin estar en el catálogo (PED-09), con `gestionar_productos`.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use jiff::Timestamp;
use jiff::civil::Date;
use nucleo::ErrorDeCampo;
use plataforma::http::{ConEmpresa, Consulta, ContextoDeAcceso, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{Estado, GrupoEstado};
use crate::aplicacion::puertos::{
    CambioDeGrupo, Cursor, DatosDelCliente, FichaPedido, FiltroDeLista, HistorialDelCliente, LineaDelPedido,
    PedidoResumen, ProductoSinCatalogo, Valores,
};
use crate::aplicacion::{Busqueda, ErrorPedidos, Exportacion, Formato, Lista};
use crate::dominio::Grupo;

/// Los datos personales del cliente (solo con `ver_clientes`).
#[derive(Serialize, ToSchema)]
pub(crate) struct ClienteDelPedido {
    nombre: String,
    /// Como llegó del origen.
    telefono: String,
    direccion: String,
    /// Las notas del pedido en el origen.
    notas: Option<String>,
}

impl From<DatosDelCliente> for ClienteDelPedido {
    fn from(d: DatosDelCliente) -> Self {
        Self {
            nombre: d.nombre,
            telefono: d.telefono,
            direccion: d.direccion,
            notas: d.notas,
        }
    }
}

/// Los montos del pedido (solo con `ver_valores`), en la unidad menor de su moneda (los pesos colombianos no
/// tienen decimales).
#[derive(Serialize, ToSchema)]
pub(crate) struct ValoresDelPedido {
    #[schema(example = "COP")]
    moneda: String,
    #[schema(example = 99_000)]
    total: i64,
    #[schema(example = 0)]
    flete: i64,
}

impl From<Valores> for ValoresDelPedido {
    fn from(v: Valores) -> Self {
        Self {
            moneda: v.moneda,
            total: v.total,
            flete: v.flete,
        }
    }
}

/// Un pedido en una lista.
#[derive(Serialize, ToSchema)]
pub(crate) struct PedidoRespuesta {
    id: i64,
    /// Su número en el origen (Dropi).
    #[schema(example = 81_234_567)]
    id_externo: i64,
    /// La cuenta de Dropi de la que llegó.
    fuente: String,
    /// Cuándo se creó en el origen (RFC 3339).
    creado_en: String,
    /// El día del pedido, en la zona horaria de su cuenta.
    #[schema(example = "2026-12-03")]
    fecha: String,
    /// Como lo escribe el origen.
    #[schema(example = "PENDIENTE CONFIRMACION")]
    estado: String,
    grupo: GrupoEstado,
    departamento: String,
    ciudad: String,
    transportadora: String,
    guia: Option<String>,
    /// «2 x Crema | 1 x Jabón».
    productos: String,
    unidades: u32,
    /// `null` sin `ver_clientes`.
    cliente: Option<ClienteDelPedido>,
    /// `null` sin `ver_valores`.
    valores: Option<ValoresDelPedido>,
}

impl From<PedidoResumen> for PedidoRespuesta {
    fn from(p: PedidoResumen) -> Self {
        Self {
            id: p.id,
            id_externo: p.id_externo,
            fuente: p.fuente,
            creado_en: p.creado_en.to_string(),
            fecha: p.fecha.to_string(),
            estado: p.estado,
            grupo: p.grupo.into(),
            departamento: p.departamento,
            ciudad: p.ciudad,
            transportadora: p.transportadora,
            guia: p.guia,
            productos: p.productos,
            unidades: p.unidades,
            cliente: p.cliente.map(Into::into),
            valores: p.valores.map(Into::into),
        }
    }
}

/// Lo que encontró una búsqueda (PED-07) o una página de una lista (PED-10), del pedido más nuevo al más viejo.
#[derive(Serialize, ToSchema)]
pub(crate) struct BusquedaRespuesta {
    /// Hasta 100.
    pedidos: Vec<PedidoRespuesta>,
    /// Hay más de 100: en la búsqueda conviene escribir algo más preciso; en una lista, pedir la página
    /// `siguiente`.
    hay_mas: bool,
    /// Solo en la primera página de una lista: cuántos pedidos hay en el filtro.
    total: Option<u32>,
    /// Solo en una lista con más páginas: el `cursor` de la siguiente.
    siguiente: Option<String>,
}

impl From<Busqueda> for BusquedaRespuesta {
    fn from(b: Busqueda) -> Self {
        Self {
            pedidos: b.pedidos.into_iter().map(Into::into).collect(),
            hay_mas: b.hay_mas,
            total: None,
            siguiente: None,
        }
    }
}

impl From<Lista> for BusquedaRespuesta {
    fn from(l: Lista) -> Self {
        Self {
            pedidos: l.pedidos.into_iter().map(Into::into).collect(),
            hay_mas: l.siguiente.is_some(),
            total: l.total,
            siguiente: l
                .siguiente
                .map(|c| format!("{}_{}", c.creado_en.as_microsecond(), c.id)),
        }
    }
}

/// El producto del catálogo que le corresponde a una línea.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoDeLaLinea {
    id: i64,
    nombre: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct LineaRespuesta {
    /// Como llegó del origen.
    nombre: String,
    cantidad: u32,
    /// Su ID en Dropi.
    producto_id_externo: Option<i64>,
    /// `null`: no está en el catálogo (sale en productos sin catálogo).
    producto: Option<ProductoDeLaLinea>,
}

impl From<LineaDelPedido> for LineaRespuesta {
    fn from(l: LineaDelPedido) -> Self {
        Self {
            nombre: l.nombre,
            cantidad: l.cantidad,
            producto_id_externo: l.producto_id_externo,
            producto: l.producto.map(|(id, nombre)| ProductoDeLaLinea { id, nombre }),
        }
    }
}

/// Un cambio de grupo del pedido (PED-05).
#[derive(Serialize, ToSchema)]
pub(crate) struct CambioDeGrupoRespuesta {
    /// El estado del origen que lo produjo.
    estado: String,
    grupo: GrupoEstado,
    /// `null`: el primero que se le conoce.
    grupo_anterior: Option<GrupoEstado>,
    /// RFC 3339.
    ocurrido_en: String,
}

impl From<CambioDeGrupo> for CambioDeGrupoRespuesta {
    fn from(c: CambioDeGrupo) -> Self {
        Self {
            estado: c.estado,
            grupo: c.grupo.into(),
            grupo_anterior: c.grupo_anterior.map(Into::into),
            ocurrido_en: c.ocurrido_en.to_string(),
        }
    }
}

/// Cuántos pedidos del cliente hay en un grupo.
#[derive(Serialize, ToSchema)]
pub(crate) struct PedidosPorGrupo {
    grupo: GrupoEstado,
    pedidos: u32,
}

/// CLI-02 · Los pedidos (sin retirar) del cliente en la empresa, reconocido por su celular.
#[derive(Serialize, ToSchema)]
pub(crate) struct HistorialDelClienteRespuesta {
    /// Todos, contando este.
    pedidos: u32,
    /// Solo los grupos que tienen alguno.
    por_grupo: Vec<PedidosPorGrupo>,
    /// Los demás, del más nuevo al más viejo (hasta 20).
    otros: Vec<PedidoRespuesta>,
}

impl From<HistorialDelCliente> for HistorialDelClienteRespuesta {
    fn from(h: HistorialDelCliente) -> Self {
        Self {
            pedidos: h.pedidos,
            por_grupo: h
                .por_grupo
                .into_iter()
                .map(|(grupo, pedidos)| PedidosPorGrupo {
                    grupo: grupo.into(),
                    pedidos,
                })
                .collect(),
            otros: h.otros.into_iter().map(Into::into).collect(),
        }
    }
}

/// La ficha de un pedido.
#[derive(Serialize, ToSchema)]
pub(crate) struct FichaPedidoRespuesta {
    pedido: PedidoRespuesta,
    /// La tienda del pedido en el origen.
    tienda: Option<String>,
    /// Su último cambio en el origen (RFC 3339), si se conoce.
    actualizado_en_origen: Option<String>,
    /// La última vez que la sincronización le trajo un cambio, o cuando lo creó (RFC 3339). Traerlo igual no
    /// lo cambia.
    sincronizado_en: String,
    /// El origen ya no lo trae (se borró allá): no sale en listas ni búsquedas.
    retirado: bool,
    lineas: Vec<LineaRespuesta>,
    /// Del más viejo al más nuevo.
    historial: Vec<CambioDeGrupoRespuesta>,
    /// `null` sin `ver_clientes` o si no se reconoció al cliente por su celular.
    historial_del_cliente: Option<HistorialDelClienteRespuesta>,
}

impl From<FichaPedido> for FichaPedidoRespuesta {
    fn from(f: FichaPedido) -> Self {
        Self {
            pedido: f.pedido.into(),
            tienda: f.tienda,
            actualizado_en_origen: f.actualizado_en_origen.map(|t| t.to_string()),
            sincronizado_en: f.sincronizado_en.to_string(),
            retirado: f.retirado,
            lineas: f.lineas.into_iter().map(Into::into).collect(),
            historial: f.historial.into_iter().map(Into::into).collect(),
            historial_del_cliente: f.historial_del_cliente.map(Into::into),
        }
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct FiltroPedidos {
    /// Número del pedido, celular, nombre del cliente, producto, ciudad o guía (de 3 a 100 letras o
    /// números; sin tildes ni mayúsculas).
    #[serde(default)]
    q: String,
    /// Los grupos, separados por comas (`entregado,devolucion`). Vacío: todos.
    #[serde(default)]
    #[param(example = "entregado,devolucion")]
    grupos: String,
    /// El primer día del pedido (AAAA-MM-DD), incluido.
    desde: Option<String>,
    /// El último día del pedido (AAAA-MM-DD), incluido.
    hasta: Option<String>,
    /// El `siguiente` de la página anterior de la lista.
    cursor: Option<String>,
}

/// Los grupos de `grupos=entregado,devolucion` (vacío: todos).
fn grupos(texto: &str) -> Result<Vec<Grupo>, ErrorDeCampo> {
    texto
        .split(',')
        .map(str::trim)
        .filter(|clave| !clave.is_empty())
        .map(|clave| {
            Grupo::desde_clave(clave)
                .ok_or_else(|| ErrorDeCampo::nuevo("grupos", format!("No existe el grupo «{clave}».")))
        })
        .collect()
}

/// Una fecha AAAA-MM-DD opcional.
fn fecha(texto: Option<&str>, campo: &str) -> Result<Option<Date>, ErrorDeCampo> {
    match texto.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(t) => t
            .parse::<Date>()
            .map(Some)
            .map_err(|_| ErrorDeCampo::nuevo(campo, "Escribe la fecha como AAAA-MM-DD.")),
    }
}

/// El cursor de una página (`{microsegundos}_{id}`, como lo entrega `siguiente`).
fn cursor(texto: Option<&str>) -> Result<Option<Cursor>, ErrorDeCampo> {
    let Some(texto) = texto.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    texto
        .split_once('_')
        .and_then(|(micros, id)| {
            let creado_en = Timestamp::from_microsecond(micros.parse().ok()?).ok()?;
            Some(Cursor {
                creado_en,
                id: id.parse().ok()?,
            })
        })
        .map(Some)
        .ok_or_else(|| ErrorDeCampo::nuevo("cursor", "Vuelve a cargar la lista."))
}

/// El filtro de una lista o una descarga, con todos los errores de los parámetros a la vez.
fn filtro_de_lista(
    q: &str,
    texto_grupos: &str,
    desde: Option<&str>,
    hasta: Option<&str>,
) -> Result<FiltroDeLista, ErrorPedidos> {
    let grupos = grupos(texto_grupos);
    let desde = fecha(desde, "desde");
    let hasta = fecha(hasta, "hasta");
    match (grupos, desde, hasta) {
        (Ok(grupos), Ok(desde), Ok(hasta)) => Ok(FiltroDeLista {
            grupos,
            desde,
            hasta,
            texto: Some(q.to_owned()),
            tienda: None,
        }),
        (g, d, h) => Err(ErrorPedidos::Datos(
            [g.err(), d.err(), h.err()].into_iter().flatten().collect(),
        )),
    }
}

/// Buscar pedidos (PED-07) o listarlos por grupos y fechas (PED-10), sin los retirados, del más nuevo al más
/// viejo.
///
/// - Solo con `q`: la búsqueda, hasta 100 (`hay_mas` si hay más).
/// - Con `grupos`, `desde` o `hasta` (o sin nada): la lista por páginas de 100, con `total` en la primera y
///   `siguiente` para pedir la otra (`cursor`). `q` la filtra como en la búsqueda.
#[utoipa::path(get, path = "/pedidos", tag = "pedidos", params(FiltroPedidos),
    responses((status = 200, description = "Correcto", body = BusquedaRespuesta),
              (status = 403, description = "Sin `ver_pedidos` ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Texto muy corto o muy largo, grupo o fecha inválidos o fechas al revés (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn buscar_pedidos(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(filtro): Consulta<FiltroPedidos>,
) -> Result<Json<BusquedaRespuesta>, ErrorHttp> {
    let vacio = |t: &Option<String>| t.as_deref().is_none_or(|t| t.trim().is_empty());
    let solo_texto = !filtro.q.trim().is_empty()
        && filtro.grupos.trim().is_empty()
        && vacio(&filtro.desde)
        && vacio(&filtro.hasta)
        && vacio(&filtro.cursor);
    if solo_texto {
        return Ok(Json(casos.buscar(&actor, &filtro.q).await?.into()));
    }
    let despues_de = cursor(filtro.cursor.as_deref()).map_err(|e| ErrorPedidos::Datos(vec![e]))?;
    let lista_filtro = filtro_de_lista(
        &filtro.q,
        &filtro.grupos,
        filtro.desde.as_deref(),
        filtro.hasta.as_deref(),
    )?;
    Ok(Json(casos.listar(&actor, lista_filtro, despues_de).await?.into()))
}

/// Qué pedidos descargar: los mismos filtros de la lista.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(crate) struct FiltroDeExportacion {
    /// Como en la lista: número, celular, nombre, producto, ciudad o guía (de 3 a 100 letras o números).
    #[serde(default)]
    q: String,
    /// Los grupos, separados por comas (`entregado,devolucion`). Vacío: todos.
    #[serde(default)]
    #[param(example = "entregado,devolucion")]
    grupos: String,
    /// El primer día del pedido (AAAA-MM-DD), incluido.
    desde: Option<String>,
    /// El último día del pedido (AAAA-MM-DD), incluido.
    hasta: Option<String>,
}

/// El archivo para el navegador: se descarga con su nombre y no se guarda en ninguna caché.
fn descarga(exportacion: Exportacion, tipo: &'static str) -> Response {
    let disposicion = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", exportacion.nombre))
        .unwrap_or(HeaderValue::from_static("attachment"));
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(tipo)),
            (header::CONTENT_DISPOSITION, disposicion),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        exportacion.contenido,
    )
        .into_response()
}

async fn exportar(
    casos: &Estado,
    actor: &contratos::acceso::ActorDeEmpresa,
    acceso: &ContextoDeAcceso,
    filtro: &FiltroDeExportacion,
    formato: Formato,
) -> Result<Exportacion, ErrorHttp> {
    let filtro = filtro_de_lista(
        &filtro.q,
        &filtro.grupos,
        filtro.desde.as_deref(),
        filtro.hasta.as_deref(),
    )?;
    Ok(casos.exportar(actor, filtro, formato, acceso.ip).await?)
}

/// Descargar en CSV los pedidos de una lista (PED-11): hasta 20.000, con BOM y `;` (Excel lo abre en español),
/// las columnas del «Descargar Excel» anterior y ningún texto que una hoja de cálculo tome por fórmula. Los datos
/// de los clientes y los valores, según permiso. Queda en la auditoría.
#[utoipa::path(get, path = "/pedidos/exportacion.csv", tag = "pedidos", params(FiltroDeExportacion),
    responses((status = 200, description = "El archivo CSV", content_type = "text/csv"),
              (status = 403, description = "Sin `exportar`, o sin `ver_pedidos` ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Más de 20.000 pedidos (demasiados_pedidos) o filtro inválido (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn exportar_pedidos_csv(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Consulta(filtro): Consulta<FiltroDeExportacion>,
) -> Result<Response, ErrorHttp> {
    let exportacion = exportar(&casos, &actor, &acceso, &filtro, Formato::Csv).await?;
    Ok(descarga(exportacion, "text/csv; charset=utf-8"))
}

/// Descargar en Excel (XLSX) los pedidos de una lista (PED-11): como el CSV, con los encabezados en negrita y
/// fijos, y todo el texto como texto.
#[utoipa::path(get, path = "/pedidos/exportacion.xlsx", tag = "pedidos", params(FiltroDeExportacion),
    responses((status = 200, description = "El libro de Excel", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
              (status = 403, description = "Sin `exportar`, o sin `ver_pedidos` ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 422, description = "Más de 20.000 pedidos (demasiados_pedidos) o filtro inválido (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn exportar_pedidos_xlsx(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Consulta(filtro): Consulta<FiltroDeExportacion>,
) -> Result<Response, ErrorHttp> {
    let exportacion = exportar(&casos, &actor, &acceso, &filtro, Formato::Xlsx).await?;
    Ok(descarga(
        exportacion,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ))
}

/// La ficha de un pedido: sus líneas, su historial de grupos, su última sincronización y, con
/// `ver_clientes`, los demás pedidos del cliente (CLI-02).
#[utoipa::path(get, path = "/pedidos/{id}", tag = "pedidos", params(("id" = i64, Path)),
    responses((status = 200, description = "Correcto", body = FichaPedidoRespuesta),
              (status = 403, description = "Sin `ver_pedidos` ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (pedido_no_encontrado)", content_type = "application/problem+json")))]
pub(crate) async fn ficha_de_pedido(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(id): Ruta<i64>,
) -> Result<Json<FichaPedidoRespuesta>, ErrorHttp> {
    Ok(Json(casos.ficha(&actor, id).await?.into()))
}

/// Un producto que llega en los pedidos sin estar en el catálogo.
#[derive(Serialize, ToSchema)]
pub(crate) struct ProductoSinCatalogoRespuesta {
    /// El país de la cuenta de Dropi de sus pedidos (su ID es de ese país).
    #[schema(example = "CO")]
    pais: String,
    /// Su ID en Dropi, si llega.
    producto_id_externo: Option<i64>,
    /// Como llega en el pedido más reciente.
    nombre: String,
    /// Pedidos (sin retirar) que lo traen.
    pedidos: u32,
    /// RFC 3339.
    ultimo_pedido_en: String,
}

impl From<ProductoSinCatalogo> for ProductoSinCatalogoRespuesta {
    fn from(p: ProductoSinCatalogo) -> Self {
        Self {
            pais: p.pais,
            producto_id_externo: p.producto_id_externo,
            nombre: p.nombre,
            pedidos: p.pedidos,
            ultimo_pedido_en: p.ultimo_pedido_en.to_string(),
        }
    }
}

/// Productos que llegan en los pedidos sin estar en el catálogo, los de más pedidos primero (PED-09). Al
/// registrarlos (con su ID de Dropi o su nombre), sus líneas quedan relacionadas.
#[utoipa::path(get, path = "/pedidos/productos-sin-catalogo", tag = "pedidos",
    responses((status = 200, description = "Correcto", body = [ProductoSinCatalogoRespuesta]),
              (status = 403, description = "Sin `gestionar_productos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn productos_sin_catalogo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<ProductoSinCatalogoRespuesta>>, ErrorHttp> {
    let productos = casos.productos_sin_catalogo(&actor).await?;
    Ok(Json(productos.into_iter().map(Into::into).collect()))
}
