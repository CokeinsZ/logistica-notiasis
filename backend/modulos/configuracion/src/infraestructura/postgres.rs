//! Ajustes con PostgreSQL (`configuracion.ajustes`, una fila por empresa, con RLS).

use async_trait::async_trait;
use jiff::tz::TimeZone;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, ZONA_HORARIA};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::AjustesDeGestion;
use crate::aplicacion::puertos::{AjustesGuardados, RepositorioAjustes};
use crate::dominio::Ajustes;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AjustesPg;

#[derive(sqlx::FromRow)]
struct Fila {
    horario_dia_inicio: jiff_sqlx::Time,
    horario_dia_fin: jiff_sqlx::Time,
    monto_anticipo: i64,
    minutos_espera_reflejo: i16,
    alerta_precio: bool,
    alerta_direccion: bool,
    alerta_otro_pedido: bool,
    alerta_historial_cliente: bool,
    alerta_cantidad: bool,
    cantidad_inusual: i16,
    version: i32,
}

impl From<Fila> for AjustesGuardados {
    fn from(f: Fila) -> Self {
        Self {
            ajustes: Ajustes {
                horario_dia_inicio: f.horario_dia_inicio.to_jiff(),
                horario_dia_fin: f.horario_dia_fin.to_jiff(),
                monto_anticipo: f.monto_anticipo,
                minutos_espera_reflejo: f.minutos_espera_reflejo,
                alerta_precio: f.alerta_precio,
                alerta_direccion: f.alerta_direccion,
                alerta_otro_pedido: f.alerta_otro_pedido,
                alerta_historial_cliente: f.alerta_historial_cliente,
                alerta_cantidad: f.alerta_cantidad,
                cantidad_inusual: f.cantidad_inusual,
            },
            version: f.version,
        }
    }
}

const COLUMNAS: &str = "horario_dia_inicio, horario_dia_fin, monto_anticipo::bigint AS monto_anticipo, \
                        minutos_espera_reflejo, alerta_precio, alerta_direccion, alerta_otro_pedido, \
                        alerta_historial_cliente, alerta_cantidad, cantidad_inusual, version";

#[async_trait]
impl RepositorioAjustes<UnidadDeTrabajo> for AjustesPg {
    async fn obtener(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Option<AjustesGuardados>, ErrorPersistencia> {
        let fila: Option<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS} FROM configuracion.ajustes WHERE empresa_id = $1"
        )))
        .bind(empresa.valor())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }

    async fn guardar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        a: &Ajustes,
        version: i32,
        por: IdUsuario,
    ) -> Result<Option<AjustesGuardados>, ErrorPersistencia> {
        // Con versión 0 se crea la fila (si ya existe, otra persona la creó antes: conflicto).
        let fila: Option<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO configuracion.ajustes AS a (empresa_id, horario_dia_inicio, horario_dia_fin, monto_anticipo, \
                    minutos_espera_reflejo, alerta_precio, alerta_direccion, alerta_otro_pedido, alerta_historial_cliente, \
                    alerta_cantidad, cantidad_inusual, actualizado_por, version) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, 1) \
             ON CONFLICT (empresa_id) DO UPDATE SET horario_dia_inicio = EXCLUDED.horario_dia_inicio, \
                    horario_dia_fin = EXCLUDED.horario_dia_fin, monto_anticipo = EXCLUDED.monto_anticipo, \
                    minutos_espera_reflejo = EXCLUDED.minutos_espera_reflejo, alerta_precio = EXCLUDED.alerta_precio, \
                    alerta_direccion = EXCLUDED.alerta_direccion, alerta_otro_pedido = EXCLUDED.alerta_otro_pedido, \
                    alerta_historial_cliente = EXCLUDED.alerta_historial_cliente, alerta_cantidad = EXCLUDED.alerta_cantidad, \
                    cantidad_inusual = EXCLUDED.cantidad_inusual, \
                    actualizado_por = EXCLUDED.actualizado_por, version = a.version + 1 \
             WHERE a.version = $13 \
             RETURNING {COLUMNAS}"
        )))
        .bind(empresa.valor())
        .bind(a.horario_dia_inicio.to_sqlx())
        .bind(a.horario_dia_fin.to_sqlx())
        .bind(a.monto_anticipo)
        .bind(a.minutos_espera_reflejo)
        .bind(a.alerta_precio)
        .bind(a.alerta_direccion)
        .bind(a.alerta_otro_pedido)
        .bind(a.alerta_historial_cliente)
        .bind(a.alerta_cantidad)
        .bind(a.cantidad_inusual)
        .bind(por.valor())
        .bind(version)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(fila.map(Into::into))
    }
}

#[derive(sqlx::FromRow)]
struct FilaDeGestion {
    zona_horaria: String,
    horario_dia_inicio: jiff_sqlx::Time,
    monto_anticipo: i64,
    minutos_espera_reflejo: i16,
    alerta_precio: bool,
    alerta_direccion: bool,
    alerta_otro_pedido: bool,
    alerta_historial_cliente: bool,
    alerta_cantidad: bool,
    cantidad_inusual: i16,
}

pub(crate) async fn para_gestion(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<AjustesDeGestion, ErrorPersistencia> {
    let fila: Option<FilaDeGestion> = sqlx::query_as(
        "SELECT zona_horaria, horario_dia_inicio, monto_anticipo::bigint AS monto_anticipo, \
                minutos_espera_reflejo, alerta_precio, alerta_direccion, alerta_otro_pedido, \
                alerta_historial_cliente, alerta_cantidad, cantidad_inusual \
         FROM configuracion.ajustes WHERE empresa_id = $1",
    )
    .bind(empresa.valor())
    .fetch_optional(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let omision = Ajustes::default();
    Ok(match fila {
        Some(f) => AjustesDeGestion {
            zona: zona(&f.zona_horaria),
            horario_dia_inicio: f.horario_dia_inicio.to_jiff(),
            monto_anticipo: f.monto_anticipo,
            minutos_espera_reflejo: u16::try_from(f.minutos_espera_reflejo)
                .unwrap_or(omision.minutos_espera_reflejo.unsigned_abs()),
            alerta_precio: f.alerta_precio,
            alerta_direccion: f.alerta_direccion,
            alerta_otro_pedido: f.alerta_otro_pedido,
            alerta_historial_cliente: f.alerta_historial_cliente,
            alerta_cantidad: f.alerta_cantidad,
            cantidad_inusual: f.cantidad_inusual.unsigned_abs(),
        },
        None => AjustesDeGestion {
            zona: ZONA_HORARIA.clone(),
            horario_dia_inicio: omision.horario_dia_inicio,
            monto_anticipo: omision.monto_anticipo,
            minutos_espera_reflejo: omision.minutos_espera_reflejo.unsigned_abs(),
            alerta_precio: omision.alerta_precio,
            alerta_direccion: omision.alerta_direccion,
            alerta_otro_pedido: omision.alerta_otro_pedido,
            alerta_historial_cliente: omision.alerta_historial_cliente,
            alerta_cantidad: omision.alerta_cantidad,
            cantidad_inusual: omision.cantidad_inusual.unsigned_abs(),
        },
    })
}

/// La zona guardada; si el sistema no la conoce (no debería pasar: la base solo acepta nombres IANA), la de
/// Colombia.
fn zona(nombre: &str) -> TimeZone {
    TimeZone::get(nombre).unwrap_or_else(|error| {
        tracing::warn!(%error, zona = nombre, "zona horaria desconocida: se usa la de Colombia");
        ZONA_HORARIA.clone()
    })
}
