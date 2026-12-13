//! Avisos y eventos con PostgreSQL (esquema `notificaciones` y canal `notiasis_eventos`).

use async_trait::async_trait;
use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::{AvisoNuevo, Avisos, Evento, Eventos};
use crate::aplicacion::puertos::{AvisoLeido, RepositorioAvisos};

/// Canal de `LISTEN`/`NOTIFY` de los cambios en vivo.
pub(crate) const CANAL: &str = "notiasis_eventos";

#[derive(Debug, Clone, Copy, Default)]
pub struct AvisosPg;

#[async_trait]
impl Avisos<UnidadDeTrabajo> for AvisosPg {
    async fn avisar(&self, c: &mut UnidadDeTrabajo, aviso: AvisoNuevo) -> Result<(), ErrorPersistencia> {
        let destinatarios: Vec<i64> = aviso.destinatarios.iter().map(|u| u.valor()).collect();
        // Por la función: un `INSERT … ON CONFLICT` directo exige poder leer el aviso de cada destinatario, y
        // el worker (alcance de sistema) no puede.
        sqlx::query("SELECT notificaciones.avisar($1, $2, $3::notificaciones.tipo_aviso, $4, $5, $6, $7)")
            .bind(aviso.empresa.map(|e| e.valor()))
            .bind(&destinatarios)
            .bind(aviso.tipo.clave())
            .bind(&aviso.titulo)
            .bind(&aviso.detalle)
            .bind(&aviso.enlace)
            .bind(&aviso.clave)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EventosPg;

#[async_trait]
impl Eventos<UnidadDeTrabajo> for EventosPg {
    async fn publicar(&self, c: &mut UnidadDeTrabajo, evento: Evento) -> Result<(), ErrorPersistencia> {
        let carga = serde_json::to_string(&evento).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
        sqlx::query("SELECT pg_notify($1, $2)")
            .bind(CANAL)
            .bind(carga)
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct FilaAviso {
    id: i64,
    empresa_id: Option<i64>,
    tipo: String,
    titulo: String,
    detalle: Option<String>,
    enlace: Option<String>,
    creado_en: jiff_sqlx::Timestamp,
    leido: bool,
}

#[async_trait]
impl RepositorioAvisos<UnidadDeTrabajo> for AvisosPg {
    async fn de(
        &self,
        c: &mut UnidadDeTrabajo,
        usuario: IdUsuario,
        empresa: Option<i64>,
    ) -> Result<Vec<AvisoLeido>, ErrorPersistencia> {
        // La RLS ya limita a los avisos propios; el filtro explícito es la defensa en profundidad.
        let filas: Vec<FilaAviso> = sqlx::query_as(
            "SELECT id, empresa_id, tipo::text AS tipo, titulo, detalle, enlace, creado_en, leido_en IS NOT NULL AS leido \
             FROM notificaciones.aviso \
             WHERE usuario_id = $1 AND (empresa_id IS NULL OR empresa_id = $2) \
             ORDER BY leido_en IS NOT NULL, creado_en DESC LIMIT 100",
        )
        .bind(usuario.valor())
        .bind(empresa)
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(filas
            .into_iter()
            .map(|f| AvisoLeido {
                id: f.id,
                empresa_id: f.empresa_id,
                tipo: f.tipo,
                titulo: f.titulo,
                detalle: f.detalle,
                enlace: f.enlace,
                creado_en: f.creado_en.to_jiff(),
                leido: f.leido,
            })
            .collect())
    }

    async fn marcar_leido(
        &self,
        c: &mut UnidadDeTrabajo,
        usuario: IdUsuario,
        aviso: i64,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia> {
        let r = sqlx::query(
            "UPDATE notificaciones.aviso SET leido_en = coalesce(leido_en, $3) WHERE id = $2 AND usuario_id = $1",
        )
        .bind(usuario.valor())
        .bind(aviso)
        .bind(ahora.to_sqlx())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(r.rows_affected() == 1)
    }
}

/// OPS-04 · Avisos leídos hace más de 90 días (solo la plataforma los borra).
pub(crate) async fn limpiar(pool: &sqlx::PgPool) -> Result<u64, ErrorPersistencia> {
    let mut c = UnidadDeTrabajo::iniciar(pool, nucleo::Alcance::Plataforma)
        .await
        .map_err(a_error_persistencia)?;
    let avisos = sqlx::query("DELETE FROM notificaciones.aviso WHERE leido_en < now() - interval '90 days'")
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
    c.confirmar().await.map_err(a_error_persistencia)?;
    Ok(avisos)
}
