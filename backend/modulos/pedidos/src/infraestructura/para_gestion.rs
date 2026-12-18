//! Lo que `gestion` lee de los pedidos por `api.rs`: los pendientes de Mi día, unos pedidos por ID, el
//! historial de uno y su última salida de pendiente. Dos consultas por llamada (pedidos y líneas), con la RLS
//! y el filtro por empresa.

use std::collections::HashMap;

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::{
    CambioDeEstado, FuenteDeLaEmpresa, LineaParaGestion, PedidoDeCliente, PedidoEnSeguimiento,
    PedidoParaGestion, SalidaDePendiente,
};

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

/// Las columnas de un pedido (`p`) con el nombre de su estado (`e`); `resto` va al final (p. ej. el bloqueo).
fn consulta_pedidos(condicion: &str) -> sqlx::AssertSqlSafe<String> {
    consulta_pedidos_con(condicion, "")
}

fn consulta_pedidos_con(condicion: &str, resto: &str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(format!(
        "SELECT p.id, p.fuente_id, p.id_externo, p.creado_en_origen AS creado_en, p.fecha_creacion, e.nombre AS estado, \
                p.estado_externo_id, p.grupo::text AS grupo, p.retirado_en IS NOT NULL AS retirado, p.cliente_id, \
                p.nombre_cliente, p.telefono, p.departamento, p.ciudad, p.municipio_id, p.direccion, p.transportadora, \
                p.transportadora_id, p.guia, p.moneda, p.total::bigint AS total, p.tienda, p.notas_origen, p.novedad \
         FROM pedidos.pedido p \
         JOIN pedidos.estado_externo e ON e.empresa_id = p.empresa_id AND e.id = p.estado_externo_id \
         WHERE p.empresa_id = $1 AND {condicion} \
         ORDER BY p.creado_en_origen, p.id {resto}"
    ))
}

#[derive(sqlx::FromRow)]
struct FilaPedido {
    id: i64,
    fuente_id: i64,
    id_externo: i64,
    creado_en: jiff_sqlx::Timestamp,
    fecha_creacion: jiff_sqlx::Date,
    estado: String,
    estado_externo_id: i64,
    grupo: String,
    retirado: bool,
    cliente_id: Option<i64>,
    nombre_cliente: String,
    telefono: String,
    departamento: String,
    ciudad: String,
    municipio_id: Option<i32>,
    direccion: String,
    transportadora: String,
    transportadora_id: Option<i16>,
    guia: Option<String>,
    moneda: String,
    total: i64,
    tienda: Option<String>,
    notas_origen: Option<String>,
    novedad: Option<String>,
}

#[derive(sqlx::FromRow)]
struct FilaLinea {
    pedido_id: i64,
    producto_id: Option<i64>,
    nombre_producto: String,
    cantidad: i64,
}

/// Completa los pedidos con sus líneas (en su orden).
async fn con_lineas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    filas: Vec<FilaPedido>,
) -> Result<Vec<PedidoParaGestion>, ErrorPersistencia> {
    let ids: Vec<i64> = filas.iter().map(|f| f.id).collect();
    let lineas: Vec<FilaLinea> = sqlx::query_as(
        "SELECT pedido_id, producto_id, nombre_producto, cantidad::bigint AS cantidad FROM pedidos.linea \
         WHERE empresa_id = $1 AND pedido_id = ANY($2) ORDER BY pedido_id, posicion",
    )
    .bind(empresa.valor())
    .bind(&ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let mut por_pedido: HashMap<i64, Vec<LineaParaGestion>> = HashMap::new();
    for l in lineas {
        por_pedido.entry(l.pedido_id).or_default().push(LineaParaGestion {
            producto: l.producto_id,
            nombre: l.nombre_producto,
            cantidad: u32::try_from(l.cantidad).map_err(|_| corrupto("cantidad"))?,
        });
    }
    Ok(filas
        .into_iter()
        .map(|f| PedidoParaGestion {
            lineas: por_pedido.remove(&f.id).unwrap_or_default(),
            id: f.id,
            fuente: f.fuente_id,
            id_externo: f.id_externo,
            creado_en: f.creado_en.to_jiff(),
            fecha_creacion: f.fecha_creacion.to_jiff(),
            estado: f.estado,
            estado_externo_id: f.estado_externo_id,
            grupo: f.grupo,
            retirado: f.retirado,
            cliente_id: f.cliente_id,
            nombre_cliente: f.nombre_cliente,
            telefono: f.telefono,
            departamento: f.departamento,
            ciudad: f.ciudad,
            municipio_id: f.municipio_id,
            direccion: f.direccion,
            transportadora: f.transportadora,
            transportadora_id: f.transportadora_id,
            guia: f.guia,
            moneda: f.moneda,
            total: f.total,
            tienda: f.tienda,
            notas_origen: f.notas_origen,
            novedad: f.novedad,
        })
        .collect())
}

pub(crate) async fn fuentes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<FuenteDeLaEmpresa>, ErrorPersistencia> {
    let filas: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, nombre, pais FROM pedidos.fuente WHERE empresa_id = $1 ORDER BY pais, nucleo.normalizar(nombre), id",
    )
    .bind(empresa.valor())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(id, nombre, pais)| FuenteDeLaEmpresa { id, nombre, pais })
        .collect())
}

pub(crate) async fn de_la_fuente(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    ids: &[i64],
) -> Result<Vec<i64>, ErrorPersistencia> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        "SELECT id FROM pedidos.pedido WHERE empresa_id = $1 AND fuente_id = $2 AND id = ANY($3) ORDER BY id",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

pub(crate) async fn pendientes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<PedidoParaGestion>, ErrorPersistencia> {
    // Usa `pedido_pendiente_idx`.
    let filas: Vec<FilaPedido> = sqlx::query_as(consulta_pedidos(
        "p.grupo = 'pendiente_confirmacion' AND p.retirado_en IS NULL",
    ))
    .bind(empresa.valor())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    con_lineas(c, empresa, filas).await
}

pub(crate) async fn en_seguimiento(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<PedidoEnSeguimiento>, ErrorPersistencia> {
    // Usa `pedido_grupo_fecha_idx`; desde cuándo, `historial_pedido_idx`.
    let filas: Vec<FilaPedido> = sqlx::query_as(consulta_pedidos(
        "p.grupo IN ('novedad', 'en_oficina') AND p.retirado_en IS NULL",
    ))
    .bind(empresa.valor())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let ids: Vec<i64> = filas.iter().map(|f| f.id).collect();
    let desde: HashMap<i64, jiff_sqlx::Timestamp> = sqlx::query_as(
        "SELECT p.id, coalesce(max(h.ocurrido_en), p.actualizado_en_origen, p.creado_en_origen) \
         FROM pedidos.pedido p \
         LEFT JOIN pedidos.historial_estado h \
           ON h.empresa_id = p.empresa_id AND h.pedido_id = p.id AND h.grupo = p.grupo \
         WHERE p.empresa_id = $1 AND p.id = ANY($2) \
         GROUP BY p.id",
    )
    .bind(empresa.valor())
    .bind(&ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .into_iter()
    .collect();
    let mut lista: Vec<PedidoEnSeguimiento> = con_lineas(c, empresa, filas)
        .await?
        .into_iter()
        .map(|pedido| {
            let desde = desde.get(&pedido.id).map_or(pedido.creado_en, |d| d.to_jiff());
            PedidoEnSeguimiento { pedido, desde }
        })
        .collect();
    lista.sort_by_key(|p| (p.desde, p.pedido.id));
    Ok(lista)
}

pub(crate) async fn por_id(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<Vec<PedidoParaGestion>, ErrorPersistencia> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let filas: Vec<FilaPedido> = sqlx::query_as(consulta_pedidos("p.id = ANY($2)"))
        .bind(empresa.valor())
        .bind(ids)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    con_lineas(c, empresa, filas).await
}

pub(crate) async fn para_gestionar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Option<PedidoParaGestion>, ErrorPersistencia> {
    let filas: Vec<FilaPedido> = sqlx::query_as(consulta_pedidos_con("p.id = $2", "FOR SHARE OF p"))
        .bind(empresa.valor())
        .bind(pedido)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(con_lineas(c, empresa, filas).await?.into_iter().next())
}

#[derive(sqlx::FromRow)]
struct FilaCambio {
    historial: i64,
    estado_externo_id: i64,
    estado: String,
    grupo: String,
    grupo_anterior: Option<String>,
    ocurrido_en: jiff_sqlx::Timestamp,
}

pub(crate) async fn historial(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Vec<CambioDeEstado>, ErrorPersistencia> {
    let filas: Vec<FilaCambio> = sqlx::query_as(
        "SELECT h.id AS historial, h.estado_externo_id, e.nombre AS estado, h.grupo::text AS grupo, \
                h.grupo_anterior::text AS grupo_anterior, h.ocurrido_en \
         FROM pedidos.historial_estado h \
         JOIN pedidos.estado_externo e ON e.empresa_id = h.empresa_id AND e.id = h.estado_externo_id \
         WHERE h.empresa_id = $1 AND h.pedido_id = $2 ORDER BY h.ocurrido_en, h.id",
    )
    .bind(empresa.valor())
    .bind(pedido)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|f| CambioDeEstado {
            historial: f.historial,
            estado_externo_id: f.estado_externo_id,
            estado: f.estado,
            grupo: f.grupo,
            grupo_anterior: f.grupo_anterior,
            ocurrido_en: f.ocurrido_en.to_jiff(),
        })
        .collect())
}

pub(crate) async fn ultima_salida(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedido: i64,
) -> Result<Option<SalidaDePendiente>, ErrorPersistencia> {
    let fila: Option<(i64, String, jiff_sqlx::Timestamp)> = sqlx::query_as(
        "SELECT id, grupo::text, ocurrido_en FROM pedidos.historial_estado \
         WHERE empresa_id = $1 AND pedido_id = $2 AND grupo_anterior = 'pendiente_confirmacion' \
         ORDER BY ocurrido_en DESC, id DESC LIMIT 1",
    )
    .bind(empresa.valor())
    .bind(pedido)
    .fetch_optional(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(fila.map(|(historial, grupo, ocurrido_en)| SalidaDePendiente {
        historial,
        pedido,
        grupo,
        ocurrido_en: ocurrido_en.to_jiff(),
    }))
}

pub(crate) async fn de_los_clientes(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    clientes: &[i64],
) -> Result<Vec<PedidoDeCliente>, ErrorPersistencia> {
    if clientes.is_empty() {
        return Ok(Vec::new());
    }
    let filas: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "SELECT p.cliente_id, p.id, p.id_externo, p.grupo::text \
         FROM pedidos.pedido p \
         WHERE p.empresa_id = $1 AND p.cliente_id = ANY($2) AND p.retirado_en IS NULL \
         ORDER BY p.cliente_id, p.creado_en_origen DESC, p.id DESC",
    )
    .bind(empresa.valor())
    .bind(clientes)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(cliente_id, id, id_externo, grupo)| PedidoDeCliente {
            cliente_id,
            id,
            id_externo,
            grupo,
        })
        .collect())
}
