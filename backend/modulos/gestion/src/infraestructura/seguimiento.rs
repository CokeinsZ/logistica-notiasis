//! GES-18 y GES-19 · Las gestiones de novedades y oficina en `gestion.gestion` (las de proceso `novedad` y
//! `oficina`), con la RLS de la empresa y el filtro por `empresa_id`. La base revisa que cada resultado sea de su
//! proceso (`gestion_resultado_ck`).

use async_trait::async_trait;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::{NuevoSeguimiento, RepositorioSeguimiento};
use crate::dominio::seguimiento::{GestionDeSeguimiento, Proceso, ResultadoDeSeguimiento};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SeguimientoPg;

const COLUMNAS: &str = "g.id, g.pedido_id, g.proceso::text AS proceso, g.resultado::text AS resultado, g.usuario_id, \
     g.registrada_en, g.fecha_operacion, g.hora_operacion, g.programada_para, g.nota";

#[derive(sqlx::FromRow)]
struct Fila {
    id: i64,
    pedido_id: i64,
    proceso: String,
    resultado: String,
    usuario_id: i64,
    registrada_en: jiff_sqlx::Timestamp,
    fecha_operacion: jiff_sqlx::Date,
    hora_operacion: jiff_sqlx::Time,
    programada_para: Option<jiff_sqlx::Date>,
    nota: Option<String>,
}

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}

impl TryFrom<Fila> for GestionDeSeguimiento {
    type Error = ErrorPersistencia;

    fn try_from(f: Fila) -> Result<Self, Self::Error> {
        Ok(Self {
            id: f.id,
            pedido: f.pedido_id,
            proceso: Proceso::desde_clave(&f.proceso).ok_or_else(|| corrupto(&f.proceso))?,
            resultado: ResultadoDeSeguimiento::desde_clave(&f.resultado)
                .ok_or_else(|| corrupto(&f.resultado))?,
            usuario: IdUsuario::nuevo(f.usuario_id),
            registrada_en: f.registrada_en.to_jiff(),
            fecha: f.fecha_operacion.to_jiff(),
            hora: f.hora_operacion.to_jiff(),
            programada_para: f.programada_para.map(|d| d.to_jiff()),
            nota: f.nota,
        })
    }
}

#[async_trait]
impl RepositorioSeguimiento<UnidadDeTrabajo> for SeguimientoPg {
    async fn seguimientos(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<GestionDeSeguimiento>, ErrorPersistencia> {
        if pedidos.is_empty() {
            return Ok(Vec::new());
        }
        // Usa `gestion_pedido_idx`.
        let filas: Vec<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS} FROM gestion.gestion g \
             WHERE g.empresa_id = $1 AND g.pedido_id = ANY($2) AND g.anulada_en IS NULL \
               AND g.proceso IN ('novedad', 'oficina') \
             ORDER BY g.registrada_en, g.id"
        )))
        .bind(empresa.valor())
        .bind(pedidos)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas.into_iter().map(GestionDeSeguimiento::try_from).collect()
    }

    async fn registrar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        nuevo: &NuevoSeguimiento,
    ) -> Result<GestionDeSeguimiento, ErrorPersistencia> {
        let fila: Fila = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO gestion.gestion AS g (empresa_id, pedido_id, proceso, resultado, usuario_id, registrada_en, \
                 fecha_operacion, hora_operacion, programada_para, nota) \
             VALUES ($1, $2, $3::gestion.proceso, $4::gestion.resultado, $5, $6, $7, $8, $9, $10) \
             RETURNING {COLUMNAS}"
        )))
        .bind(empresa.valor())
        .bind(nuevo.pedido)
        .bind(nuevo.datos.proceso.clave())
        .bind(nuevo.datos.resultado.clave())
        .bind(nuevo.usuario.valor())
        .bind(nuevo.registrada_en.to_sqlx())
        .bind(nuevo.fecha.to_sqlx())
        .bind(nuevo.hora.to_sqlx())
        .bind(nuevo.datos.programada_para.map(ToSqlx::to_sqlx))
        .bind(nuevo.datos.nota.as_deref())
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        GestionDeSeguimiento::try_from(fila)
    }

    async fn seguimiento(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<GestionDeSeguimiento>, ErrorPersistencia> {
        let fila: Option<Fila> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNAS} FROM gestion.gestion g \
             WHERE g.empresa_id = $1 AND g.id = $2 AND g.anulada_en IS NULL AND g.proceso IN ('novedad', 'oficina')"
        )))
        .bind(empresa.valor())
        .bind(id)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        fila.map(GestionDeSeguimiento::try_from).transpose()
    }
}
