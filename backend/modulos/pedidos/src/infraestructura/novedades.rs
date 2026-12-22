//! NOV-01 · Las novedades de los pedidos (fase 12): lo que registra la sincronización y los motivos de la empresa.
//!
//! - **Lo que se ve en las listas** ([`guardar_observadas`]): cuando un pedido entra en novedad empieza una, con la hora
//!   del cambio y el texto que trae; mientras sigue en novedad, un texto nuevo es el de esa misma novedad; un estado que
//!   soluciona la novedad le pone la hora a la última sin solución.
//! - **El historial del pedido completo** ([`guardar_del_historial`]): reemplaza las novedades del pedido por las que
//!   salen de él (las exactas, [`crate::dominio::novedades::del_historial`]).
//!
//! El motivo de cada una lo pone `pedidos.motivo_de_novedad` con las reglas de la empresa; cada cambio de los motivos
//! las vuelve a clasificar ([`reclasificar`]).

use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use serde::Serialize;

use crate::aplicacion::puertos::{MotivoDeNovedad, RepositorioMotivosDeNovedad, TextoSinMotivo};
use crate::dominio::novedades::{MotivoValido, Novedad};

/// Lo que se vio de un pedido que cambió en una lista (no del pedido completo).
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Observacion {
    pub(crate) pedido_id: i64,
    /// Entró en novedad en esta página (venía de otro grupo, o es nuevo y llegó en novedad).
    pub(crate) entro: bool,
    /// Está en novedad ahora.
    pub(crate) en_novedad: bool,
    /// Cuándo: la hora del cambio de grupo que dice el origen o, si no la dice, cuando se vio.
    pub(crate) en: Timestamp,
    pub(crate) texto: Option<String>,
    /// Su estado de ahora soluciona la novedad.
    pub(crate) soluciona: bool,
}

/// Las columnas de las observaciones en `jsonb_to_recordset`.
const COLUMNAS_OBSERVACION: &str = "f(pedido_id bigint, entro boolean, en_novedad boolean, en timestamptz, texto text, \
     soluciona boolean)";

/// La última novedad de `f.pedido_id`.
const ULTIMA: &str = "(SELECT x.id FROM pedidos.novedad x WHERE x.pedido_id = f.pedido_id \
     ORDER BY x.ocurrida_en DESC, x.id DESC LIMIT 1)";

pub(crate) async fn guardar_observadas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    observaciones: &[Observacion],
) -> Result<(), ErrorPersistencia> {
    let utiles: Vec<&Observacion> = observaciones
        .iter()
        .filter(|o| o.entro || o.en_novedad || o.soluciona)
        .collect();
    if utiles.is_empty() {
        return Ok(());
    }
    let filas = serde_json::to_value(&utiles).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
    // Una nueva al entrar; también si está en novedad y no tiene ninguna (estaba en novedad antes de guardarlas).
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO pedidos.novedad (empresa_id, pedido_id, ocurrida_en, texto, motivo_id) \
         SELECT $1, f.pedido_id, f.en, f.texto, pedidos.motivo_de_novedad($1, f.texto) \
         FROM jsonb_to_recordset($2) AS {COLUMNAS_OBSERVACION} \
         WHERE f.entro OR (f.en_novedad AND NOT EXISTS (SELECT 1 FROM pedidos.novedad n WHERE n.pedido_id = f.pedido_id))"
    )))
    .bind(empresa.valor())
    .bind(&filas)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    // Sigue en novedad con otro texto: es el de la misma novedad.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE pedidos.novedad n SET texto = f.texto, motivo_id = pedidos.motivo_de_novedad($1, f.texto) \
         FROM jsonb_to_recordset($2) AS {COLUMNAS_OBSERVACION} \
         WHERE f.en_novedad AND NOT f.entro AND f.texto IS NOT NULL AND n.empresa_id = $1 \
           AND n.id = {ULTIMA} AND n.texto IS DISTINCT FROM f.texto"
    )))
    .bind(empresa.valor())
    .bind(&filas)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    // Se solucionó: la última, si no lo estaba.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE pedidos.novedad n SET solucionada_en = greatest(f.en, n.ocurrida_en) \
         FROM jsonb_to_recordset($2) AS {COLUMNAS_OBSERVACION} \
         WHERE f.soluciona AND n.empresa_id = $1 AND n.id = {ULTIMA} AND n.solucionada_en IS NULL"
    )))
    .bind(empresa.valor())
    .bind(&filas)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

#[derive(Serialize)]
struct FilaDelHistorial {
    id_externo: i64,
    ocurrida_en: String,
    texto: Option<String>,
    solucionada_en: Option<String>,
}

/// Reemplaza las novedades de esos pedidos (por su número en el origen) por las de su historial completo.
pub(crate) async fn guardar_del_historial(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    pedidos: &[(i64, Vec<Novedad>)],
) -> Result<(), ErrorPersistencia> {
    if pedidos.is_empty() {
        return Ok(());
    }
    let ids: Vec<i64> = pedidos.iter().map(|(id, _)| *id).collect();
    let filas: Vec<FilaDelHistorial> = pedidos
        .iter()
        .flat_map(|(id, novedades)| {
            novedades.iter().map(move |n| FilaDelHistorial {
                id_externo: *id,
                ocurrida_en: n.ocurrida_en.to_string(),
                texto: n.texto.clone(),
                solucionada_en: n.solucionada_en.map(|t| t.to_string()),
            })
        })
        .collect();
    sqlx::query(
        "DELETE FROM pedidos.novedad n USING pedidos.pedido p \
         WHERE p.empresa_id = $1 AND p.fuente_id = $2 AND p.id_externo = ANY($3) AND n.pedido_id = p.id",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(&ids)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    if filas.is_empty() {
        return Ok(());
    }
    let filas = serde_json::to_value(&filas).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
    sqlx::query(
        "INSERT INTO pedidos.novedad (empresa_id, pedido_id, ocurrida_en, texto, motivo_id, solucionada_en, \
            del_historial) \
         SELECT $1, p.id, f.ocurrida_en, f.texto, pedidos.motivo_de_novedad($1, f.texto), f.solucionada_en, true \
         FROM jsonb_to_recordset($3) AS f(id_externo bigint, ocurrida_en timestamptz, texto text, \
            solucionada_en timestamptz) \
         JOIN pedidos.pedido p ON p.empresa_id = $1 AND p.fuente_id = $2 AND p.id_externo = f.id_externo",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(filas)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Los motivos con que empieza una empresa (`pedidos.sembrar_motivos_de_novedad`).
pub(crate) async fn sembrar(c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<(), ErrorPersistencia> {
    sqlx::query("CALL pedidos.sembrar_motivos_de_novedad($1)")
        .bind(empresa.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(())
}

/// Vuelve a poner el motivo de cada novedad de la empresa con sus reglas de ahora. Devuelve cuántas cambiaron.
pub(crate) async fn reclasificar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<u64, ErrorPersistencia> {
    let cambiadas = sqlx::query(
        "UPDATE pedidos.novedad SET motivo_id = m.nuevo \
         FROM (SELECT id, pedidos.motivo_de_novedad(empresa_id, texto) AS nuevo FROM pedidos.novedad \
               WHERE empresa_id = $1) m \
         WHERE pedidos.novedad.id = m.id AND pedidos.novedad.motivo_id IS DISTINCT FROM m.nuevo",
    )
    .bind(empresa.valor())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .rows_affected();
    Ok(cambiadas)
}

#[derive(sqlx::FromRow)]
struct FilaMotivo {
    id: i64,
    nombre: String,
    palabras: Vec<String>,
    orden: i16,
    version: i32,
    novedades: i64,
}

impl From<FilaMotivo> for MotivoDeNovedad {
    fn from(f: FilaMotivo) -> Self {
        Self {
            id: f.id,
            nombre: f.nombre,
            palabras: f.palabras,
            orden: f.orden,
            version: f.version,
            novedades: u32::try_from(f.novedades).unwrap_or(u32::MAX),
        }
    }
}

/// Los motivos, con cuántas novedades de pedidos sin retirar tienen.
const MOTIVOS: &str = "SELECT m.id, m.nombre, m.palabras, m.orden, m.version, \
            (SELECT count(*) FROM pedidos.novedad n JOIN pedidos.pedido p ON p.id = n.pedido_id \
             WHERE n.empresa_id = m.empresa_id AND n.motivo_id = m.id AND p.retirado_en IS NULL) AS novedades \
     FROM pedidos.motivo_novedad m WHERE m.empresa_id = $1";

pub(crate) async fn motivos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<MotivoDeNovedad>, ErrorPersistencia> {
    let filas: Vec<FilaMotivo> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{MOTIVOS} ORDER BY m.orden, m.id")))
            .bind(empresa.valor())
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().map(Into::into).collect())
}

pub(crate) async fn motivo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    id: i64,
) -> Result<Option<MotivoDeNovedad>, ErrorPersistencia> {
    let fila: Option<FilaMotivo> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{MOTIVOS} AND m.id = $2")))
        .bind(empresa.valor())
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(fila.map(Into::into))
}

/// Un motivo nuevo, al final.
pub(crate) async fn crear_motivo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    motivo: &MotivoValido,
) -> Result<i64, ErrorPersistencia> {
    sqlx::query_scalar(
        "INSERT INTO pedidos.motivo_novedad (empresa_id, nombre, palabras, orden) \
         SELECT $1, $2, $3, coalesce(max(orden), 0) + 1 FROM pedidos.motivo_novedad WHERE empresa_id = $1 \
         RETURNING id",
    )
    .bind(empresa.valor())
    .bind(&motivo.nombre)
    .bind(&motivo.palabras)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

/// Cambia el nombre y las palabras si la `version` es la que se leyó. `false`: otra persona lo cambió o no existe.
pub(crate) async fn actualizar_motivo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    id: i64,
    version: i32,
    motivo: &MotivoValido,
) -> Result<bool, ErrorPersistencia> {
    let filas = sqlx::query(
        "UPDATE pedidos.motivo_novedad SET nombre = $4, palabras = $5, version = version + 1 \
         WHERE empresa_id = $1 AND id = $2 AND version = $3",
    )
    .bind(empresa.valor())
    .bind(id)
    .bind(version)
    .bind(&motivo.nombre)
    .bind(&motivo.palabras)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .rows_affected();
    Ok(filas == 1)
}

/// Borra un motivo: sus novedades quedan sin motivo hasta que se reclasifican. `false` si no existe.
pub(crate) async fn borrar_motivo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    id: i64,
) -> Result<bool, ErrorPersistencia> {
    let existe: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pedidos.motivo_novedad WHERE empresa_id = $1 AND id = $2 FOR UPDATE)",
    )
    .bind(empresa.valor())
    .bind(id)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    if !existe {
        return Ok(false);
    }
    sqlx::query("UPDATE pedidos.novedad SET motivo_id = NULL WHERE empresa_id = $1 AND motivo_id = $2")
        .bind(empresa.valor())
        .bind(id)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    sqlx::query("DELETE FROM pedidos.motivo_novedad WHERE empresa_id = $1 AND id = $2")
        .bind(empresa.valor())
        .bind(id)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(true)
}

/// Pone los motivos en ese orden. `false` si la lista no tiene exactamente los motivos de la empresa.
pub(crate) async fn ordenar_motivos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    ids: &[i64],
) -> Result<bool, ErrorPersistencia> {
    let mut actuales: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM pedidos.motivo_novedad WHERE empresa_id = $1 FOR UPDATE")
            .bind(empresa.valor())
            .fetch_all(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
    let mut pedidos: Vec<i64> = ids.to_vec();
    actuales.sort_unstable();
    pedidos.sort_unstable();
    if actuales != pedidos {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE pedidos.motivo_novedad m SET orden = o.orden, version = version + 1 \
         FROM unnest($2::bigint[]) WITH ORDINALITY AS o(id, orden) \
         WHERE m.empresa_id = $1 AND m.id = o.id AND m.orden IS DISTINCT FROM o.orden::smallint",
    )
    .bind(empresa.valor())
    .bind(ids)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(true)
}

/// Los textos que más se repiten sin motivo (de pedidos sin retirar), para armar las reglas: solo los que salen dos o
/// más veces (un texto libre del mensajero con el nombre del cliente casi nunca se repite), sin contar mayúsculas ni
/// tildes, cada uno como se escribe más.
pub(crate) async fn textos_sin_motivo(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    limite: u32,
) -> Result<Vec<TextoSinMotivo>, ErrorPersistencia> {
    let filas: Vec<(String, i64)> = sqlx::query_as(
        "SELECT mode() WITHIN GROUP (ORDER BY n.texto), count(*) \
         FROM pedidos.novedad n JOIN pedidos.pedido p ON p.id = n.pedido_id \
         WHERE n.empresa_id = $1 AND n.motivo_id IS NULL AND n.texto IS NOT NULL AND p.retirado_en IS NULL \
         GROUP BY nucleo.normalizar(n.texto) HAVING count(*) >= 2 \
         ORDER BY count(*) DESC, nucleo.normalizar(n.texto) LIMIT $2",
    )
    .bind(empresa.valor())
    .bind(i64::from(limite))
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas
        .into_iter()
        .map(|(texto, novedades)| TextoSinMotivo {
            texto,
            novedades: u32::try_from(novedades).unwrap_or(u32::MAX),
        })
        .collect())
}

/// Los motivos de novedad en PostgreSQL (las funciones de arriba).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MotivosPg;

#[async_trait::async_trait]
impl RepositorioMotivosDeNovedad<UnidadDeTrabajo> for MotivosPg {
    async fn motivos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Vec<MotivoDeNovedad>, ErrorPersistencia> {
        motivos(c, empresa).await
    }

    async fn motivo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<MotivoDeNovedad>, ErrorPersistencia> {
        motivo(c, empresa, id).await
    }

    async fn crear(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        motivo: &MotivoValido,
    ) -> Result<i64, ErrorPersistencia> {
        crear_motivo(c, empresa, motivo).await
    }

    async fn actualizar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        motivo: &MotivoValido,
    ) -> Result<bool, ErrorPersistencia> {
        actualizar_motivo(c, empresa, id, version, motivo).await
    }

    async fn borrar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<bool, ErrorPersistencia> {
        borrar_motivo(c, empresa, id).await
    }

    async fn ordenar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        ids: &[i64],
    ) -> Result<bool, ErrorPersistencia> {
        ordenar_motivos(c, empresa, ids).await
    }

    async fn reclasificar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<(), ErrorPersistencia> {
        reclasificar(c, empresa).await.map(|_| ())
    }

    async fn textos_sin_motivo(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        limite: u32,
    ) -> Result<Vec<TextoSinMotivo>, ErrorPersistencia> {
        textos_sin_motivo(c, empresa, limite).await
    }
}
