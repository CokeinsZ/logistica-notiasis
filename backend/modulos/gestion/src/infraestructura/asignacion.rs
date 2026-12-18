//! [`RepositorioAsignacion`] con SQLx: `gestion.cartera` y `gestion.asignacion`, siempre con la RLS de la empresa y
//! el filtro por `empresa_id`.

use std::collections::HashMap;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::aplicacion::puertos::RepositorioAsignacion;
use crate::dominio::asignacion::{Asignacion, Cartera, Carteras, Origen};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AsignacionPg;

#[derive(sqlx::FromRow)]
struct FilaAsignacion {
    pedido_id: i64,
    usuario_id: i64,
    origen: String,
    asignada_en: jiff_sqlx::Timestamp,
    vence_en: Option<jiff_sqlx::Timestamp>,
}

impl TryFrom<FilaAsignacion> for Asignacion {
    type Error = ErrorPersistencia;

    fn try_from(f: FilaAsignacion) -> Result<Self, Self::Error> {
        Ok(Self {
            pedido: f.pedido_id,
            usuario: IdUsuario::nuevo(f.usuario_id),
            origen: Origen::desde_clave(&f.origen).ok_or_else(|| {
                ErrorPersistencia::Otro(format!("origen de asignación inesperado: {}", f.origen))
            })?,
            asignada_en: f.asignada_en.to_jiff(),
            vence_en: f.vence_en.map(|v| v.to_jiff()),
        })
    }
}

#[async_trait]
impl RepositorioAsignacion<UnidadDeTrabajo> for AsignacionPg {
    async fn carteras(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
    ) -> Result<Carteras, ErrorPersistencia> {
        let filas: Vec<(i64, Option<String>, Option<i64>)> =
            sqlx::query_as("SELECT usuario_id, pais, fuente_id FROM gestion.cartera WHERE empresa_id = $1")
                .bind(empresa.valor())
                .fetch_all(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        let mut por_persona: HashMap<IdUsuario, Cartera> = HashMap::new();
        for (usuario, pais, fuente) in filas {
            let cartera = por_persona.entry(IdUsuario::nuevo(usuario)).or_default();
            if let Some(pais) = pais {
                cartera.paises.insert(pais);
            }
            if let Some(fuente) = fuente {
                cartera.cuentas.insert(fuente);
            }
        }
        Ok(Carteras::nuevas(por_persona))
    }

    async fn guardar_cartera(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        persona: IdUsuario,
        cartera: &Cartera,
    ) -> Result<(), ErrorPersistencia> {
        sqlx::query("DELETE FROM gestion.cartera WHERE empresa_id = $1 AND usuario_id = $2")
            .bind(empresa.valor())
            .bind(persona.valor())
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        let paises: Vec<&str> = cartera.paises.iter().map(String::as_str).collect();
        let cuentas: Vec<i64> = cartera.cuentas.iter().copied().collect();
        sqlx::query(
            "INSERT INTO gestion.cartera (empresa_id, usuario_id, pais) SELECT $1, $2, unnest($3::text[])",
        )
        .bind(empresa.valor())
        .bind(persona.valor())
        .bind(&paises)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        sqlx::query(
            "INSERT INTO gestion.cartera (empresa_id, usuario_id, fuente_id) SELECT $1, $2, unnest($3::bigint[])",
        )
        .bind(empresa.valor())
        .bind(persona.valor())
        .bind(&cuentas)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(())
    }

    async fn asignaciones(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<Vec<Asignacion>, ErrorPersistencia> {
        if pedidos.is_empty() {
            return Ok(Vec::new());
        }
        let filas: Vec<FilaAsignacion> = sqlx::query_as(
            "SELECT pedido_id, usuario_id, origen::text AS origen, asignada_en, vence_en FROM gestion.asignacion \
             WHERE empresa_id = $1 AND pedido_id = ANY($2)",
        )
        .bind(empresa.valor())
        .bind(pedidos)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        filas.into_iter().map(Asignacion::try_from).collect()
    }

    async fn tomar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
        ahora: Timestamp,
        vence_en: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        // Si ya hay una asignación, solo se pisa una toma vencida o de la misma persona.
        let tomado: Option<i64> = sqlx::query_scalar(
            "INSERT INTO gestion.asignacion AS a (pedido_id, empresa_id, usuario_id, origen, asignada_en, asignada_por, \
                                                 vence_en) \
             VALUES ($2, $1, $3, 'toma', $4, $3, $5) \
             ON CONFLICT (pedido_id) DO UPDATE \
               SET usuario_id = EXCLUDED.usuario_id, origen = 'toma', asignada_en = EXCLUDED.asignada_en, \
                   asignada_por = EXCLUDED.asignada_por, vence_en = EXCLUDED.vence_en \
               WHERE a.origen = 'toma' AND (a.vence_en <= EXCLUDED.asignada_en OR a.usuario_id = EXCLUDED.usuario_id) \
             RETURNING a.pedido_id",
        )
        .bind(empresa.valor())
        .bind(pedido)
        .bind(persona.valor())
        .bind(ahora.to_sqlx())
        .bind(vence_en.to_sqlx())
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(tomado.is_some())
    }

    async fn soltar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        let r = sqlx::query(
            "DELETE FROM gestion.asignacion \
             WHERE empresa_id = $1 AND pedido_id = $2 AND usuario_id = $3 AND origen = 'toma'",
        )
        .bind(empresa.valor())
        .bind(pedido)
        .bind(persona.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(r.rows_affected() > 0)
    }

    async fn asignar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        asignaciones: &[(i64, IdUsuario)],
        origen: Origen,
        por: IdUsuario,
        ahora: Timestamp,
    ) -> Result<u64, ErrorPersistencia> {
        if asignaciones.is_empty() {
            return Ok(0);
        }
        if origen == Origen::Toma {
            return Err(ErrorPersistencia::Otro("una toma se registra con `tomar`".into()));
        }
        let pedidos: Vec<i64> = asignaciones.iter().map(|(p, _)| *p).collect();
        let personas: Vec<i64> = asignaciones.iter().map(|(_, u)| u.valor()).collect();
        // Lo que se asigna a mano pisa lo que haya; el reparto no pisa una toma vigente (alguien lo tomó mientras se
        // repartía).
        let r = sqlx::query(
            "INSERT INTO gestion.asignacion AS a (pedido_id, empresa_id, usuario_id, origen, asignada_en, asignada_por) \
             SELECT t.pedido, $1, t.persona, $4::gestion.origen_asignacion, $5, $6 \
             FROM unnest($2::bigint[], $3::bigint[]) AS t(pedido, persona) \
             ON CONFLICT (pedido_id) DO UPDATE \
               SET usuario_id = EXCLUDED.usuario_id, origen = EXCLUDED.origen, asignada_en = EXCLUDED.asignada_en, \
                   asignada_por = EXCLUDED.asignada_por, vence_en = NULL \
               WHERE EXCLUDED.origen = 'manual' OR a.origen <> 'toma' OR a.vence_en <= EXCLUDED.asignada_en",
        )
        .bind(empresa.valor())
        .bind(&pedidos)
        .bind(&personas)
        .bind(origen.clave())
        .bind(ahora.to_sqlx())
        .bind(por.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(r.rows_affected())
    }

    async fn quitar_de(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedido: i64,
        persona: IdUsuario,
    ) -> Result<bool, ErrorPersistencia> {
        // Con la persona y el origen: si otra lo acaba de tomar, su toma no se borra.
        let r = sqlx::query(
            "DELETE FROM gestion.asignacion \
             WHERE empresa_id = $1 AND pedido_id = $2 AND usuario_id = $3 AND origen <> 'toma'",
        )
        .bind(empresa.valor())
        .bind(pedido)
        .bind(persona.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(r.rows_affected() > 0)
    }

    async fn quitar(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedidos: &[i64],
    ) -> Result<u64, ErrorPersistencia> {
        if pedidos.is_empty() {
            return Ok(0);
        }
        let r = sqlx::query("DELETE FROM gestion.asignacion WHERE empresa_id = $1 AND pedido_id = ANY($2)")
            .bind(empresa.valor())
            .bind(pedidos)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(r.rows_affected())
    }

    async fn quitar_reparto(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        pedidos: Option<&[i64]>,
    ) -> Result<u64, ErrorPersistencia> {
        let r = sqlx::query(
            "DELETE FROM gestion.asignacion WHERE empresa_id = $1 AND origen = 'reparto' \
               AND ($2::bigint[] IS NULL OR pedido_id = ANY($2))",
        )
        .bind(empresa.valor())
        .bind(pedidos)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(r.rows_affected())
    }
}
