//! La cola del worker. Todo corre en modo plataforma: el worker atiende a todas las empresas, y cada
//! manejador abre después sus propias transacciones con el alcance de la empresa del trabajo.

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use async_trait::async_trait;
use futures_util::FutureExt;
use nucleo::{Alcance, ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use sqlx::PgPool;

/// Un trabajo tomado por este worker.
#[derive(Debug, Clone, PartialEq)]
pub struct TrabajoTomado {
    pub id: i64,
    pub empresa: Option<IdEmpresa>,
    pub tipo: String,
    pub carga: serde_json::Value,
    /// Intentos hechos, contando este.
    pub intentos: i16,
}

/// Cómo va la cola (OPS-03).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumenDeLaCola {
    /// El último trabajo terminado (bien o mal).
    pub ultimo_terminado: Option<jiff::Timestamp>,
    pub pendientes: i64,
    /// Pendientes que debían salir hace más de 10 minutos.
    pub atrasados: i64,
    pub en_proceso: i64,
    /// Los que agotaron sus intentos en las últimas 24 horas, por tipo.
    pub fallidos: Vec<(String, i64)>,
}

/// Quien sabe ejecutar un tipo de trabajo.
#[async_trait]
pub trait Manejador: Send + Sync + fmt::Debug {
    fn tipo(&self) -> &'static str;
    /// `Err` con un mensaje sin datos personales: el trabajo se reintenta (o falla al agotar intentos).
    async fn ejecutar(&self, trabajo: &TrabajoTomado) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct Cola {
    pool: PgPool,
    nombre: String,
    manejadores: HashMap<&'static str, Arc<dyn Manejador>>,
}

impl Cola {
    /// `nombre`: quién toma los trabajos (para diagnosticar), p. ej. el *hostname* del worker.
    pub fn nueva(pool: PgPool, nombre: impl Into<String>) -> Self {
        Self {
            pool,
            nombre: nombre.into(),
            manejadores: HashMap::new(),
        }
    }

    pub fn con(mut self, manejador: Arc<dyn Manejador>) -> Self {
        self.manejadores.insert(manejador.tipo(), manejador);
        self
    }

    async fn plataforma(&self) -> Result<UnidadDeTrabajo, ErrorPersistencia> {
        UnidadDeTrabajo::iniciar(&self.pool, Alcance::Plataforma)
            .await
            .map_err(a_error_persistencia)
    }

    /// Toma el siguiente trabajo listo (prioridad, luego antigüedad), sin chocar con otros workers.
    pub async fn tomar(&self) -> Result<Option<TrabajoTomado>, ErrorPersistencia> {
        #[derive(sqlx::FromRow)]
        struct Fila {
            id: i64,
            empresa_id: Option<i64>,
            tipo: String,
            carga: serde_json::Value,
            intentos: i16,
        }
        let mut c = self.plataforma().await?;
        let fila: Option<Fila> = sqlx::query_as(
            "UPDATE trabajos.trabajo SET estado = 'en_proceso', tomado_en = now(), tomado_por = $1, intentos = intentos + 1 \
             WHERE id = (SELECT id FROM trabajos.trabajo WHERE estado = 'pendiente' AND ejecutar_en <= now() \
                         ORDER BY prioridad, ejecutar_en FOR UPDATE SKIP LOCKED LIMIT 1) \
             RETURNING id, empresa_id, tipo, carga, intentos",
        )
        .bind(&self.nombre)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(fila.map(|f| TrabajoTomado {
            id: f.id,
            empresa: f.empresa_id.map(IdEmpresa::nuevo),
            tipo: f.tipo,
            carga: f.carga,
            intentos: f.intentos,
        }))
    }

    /// Anota el resultado: completado; o, si falló, de vuelta a la cola con espera exponencial
    /// (30 s, 1 min, 2 min… hasta 1 h), o fallido si agotó sus intentos.
    pub async fn terminar(
        &self,
        trabajo: &TrabajoTomado,
        resultado: Result<(), String>,
    ) -> Result<(), ErrorPersistencia> {
        let mut c = self.plataforma().await?;
        match resultado {
            Ok(()) => {
                sqlx::query(
                    "UPDATE trabajos.trabajo SET estado = 'completado', terminado_en = now(), ultimo_error = NULL WHERE id = $1",
                )
                .bind(trabajo.id)
                .execute(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
            }
            Err(error) => {
                let error: String = error.chars().take(2000).collect();
                sqlx::query(
                    "UPDATE trabajos.trabajo SET ultimo_error = $2, \
                        estado = CASE WHEN intentos >= max_intentos THEN 'fallido' ELSE 'pendiente' END::trabajos.estado, \
                        terminado_en = CASE WHEN intentos >= max_intentos THEN now() END, \
                        ejecutar_en = now() + least(interval '30 seconds' * power(2, intentos - 1), interval '1 hour') \
                     WHERE id = $1",
                )
                .bind(trabajo.id)
                .bind(error)
                .execute(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
            }
        }
        c.confirmar().await.map_err(a_error_persistencia)
    }

    /// Toma y ejecuta un trabajo. `false` si no había ninguno listo.
    pub async fn procesar_uno(&self) -> Result<bool, ErrorPersistencia> {
        let Some(trabajo) = self.tomar().await? else {
            return Ok(false);
        };
        let resultado = match self.manejadores.get(trabajo.tipo.as_str()) {
            // Un pánico del manejador cuenta como un intento fallido: el worker sigue con lo demás.
            Some(manejador) => AssertUnwindSafe(manejador.ejecutar(&trabajo))
                .catch_unwind()
                .await
                .unwrap_or_else(|panico| Err(format!("pánico: {}", mensaje_de_panico(panico.as_ref())))),
            None => Err(format!("no hay quien ejecute trabajos de tipo {}", trabajo.tipo)),
        };
        match &resultado {
            Ok(()) => tracing::info!(id = trabajo.id, tipo = %trabajo.tipo, "trabajo completado"),
            Err(error) => {
                tracing::warn!(id = trabajo.id, tipo = %trabajo.tipo, intento = trabajo.intentos, error = %error, "trabajo fallido")
            }
        }
        self.terminar(&trabajo, resultado).await?;
        Ok(true)
    }

    /// Devuelve a la cola los trabajos que llevan más de 10 minutos en proceso (el worker se cayó). Si
    /// ya agotaron sus intentos quedan fallidos: un trabajo que tumba al worker no vuelve para siempre.
    pub async fn rescatar_abandonados(&self) -> Result<u64, ErrorPersistencia> {
        let mut c = self.plataforma().await?;
        let r = sqlx::query(
            "UPDATE trabajos.trabajo SET ultimo_error = 'abandonado: el worker se detuvo', \
                estado = CASE WHEN intentos >= max_intentos THEN 'fallido' ELSE 'pendiente' END::trabajos.estado, \
                terminado_en = CASE WHEN intentos >= max_intentos THEN now() END \
             WHERE estado = 'en_proceso' AND tomado_en < now() - interval '10 minutes'",
        )
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(r.rows_affected())
    }

    /// Al arrancar: devuelve a la cola los trabajos que este mismo worker (por su nombre) dejó en proceso al
    /// detenerse, sin esperar los 10 minutos de [`Cola::rescatar_abandonados`]. No cuenta como intento.
    pub async fn devolver_los_propios(&self) -> Result<u64, ErrorPersistencia> {
        let mut c = self.plataforma().await?;
        let r = sqlx::query(
            "UPDATE trabajos.trabajo SET estado = 'pendiente', intentos = greatest(intentos - 1, 0), \
                ultimo_error = 'devuelto: el worker se reinició' \
             WHERE estado = 'en_proceso' AND tomado_por = $1",
        )
        .bind(&self.nombre)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(r.rows_affected())
    }

    /// Mantenimiento (OPS-04): borra los trabajos terminados hace más de 30 días.
    pub async fn limpiar(&self) -> Result<u64, ErrorPersistencia> {
        let mut c = self.plataforma().await?;
        let r = sqlx::query("DELETE FROM trabajos.trabajo WHERE terminado_en < now() - interval '30 days'")
            .execute(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(r.rows_affected())
    }

    /// Cómo va la cola (OPS-03). El worker termina un trabajo por minuto aunque no haya nada más (los cortes
    /// programados): si el último terminado es viejo, está caído o atascado.
    pub async fn resumen(&self) -> Result<ResumenDeLaCola, ErrorPersistencia> {
        let mut c = self.plataforma().await?;
        let (ultimo_terminado, pendientes, atrasados, en_proceso): (Option<jiff_sqlx::Timestamp>, i64, i64, i64) =
            sqlx::query_as(
                "SELECT (SELECT max(terminado_en) FROM trabajos.trabajo WHERE terminado_en IS NOT NULL), \
                        count(*) FILTER (WHERE estado = 'pendiente'), \
                        count(*) FILTER (WHERE estado = 'pendiente' AND ejecutar_en < now() - interval '10 minutes'), \
                        count(*) FILTER (WHERE estado = 'en_proceso') \
                 FROM trabajos.trabajo WHERE estado IN ('pendiente', 'en_proceso')",
            )
            .fetch_one(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
        let fallidos: Vec<(String, i64)> = sqlx::query_as(
            "SELECT tipo, count(*) FROM trabajos.trabajo \
             WHERE estado = 'fallido' AND terminado_en > now() - interval '24 hours' GROUP BY tipo ORDER BY tipo",
        )
        .fetch_all(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(ResumenDeLaCola {
            ultimo_terminado: ultimo_terminado.map(|t| t.to_jiff()),
            pendientes,
            atrasados,
            en_proceso,
            fallidos,
        })
    }

    /// Encola un trabajo de plataforma (lo usa el planificador del worker).
    pub async fn encolar(&self, trabajo: crate::api::NuevoTrabajo) -> Result<Option<i64>, ErrorPersistencia> {
        use crate::api::{Trabajos, TrabajosPg};
        let mut c = self.plataforma().await?;
        let id = TrabajosPg.encolar(&mut c, trabajo).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(id)
    }
}

/// El texto de un pánico (`panic!("...")` deja un `&str` o un `String`).
fn mensaje_de_panico(panico: &(dyn Any + Send)) -> &str {
    panico
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panico.downcast_ref::<&str>().copied())
        .unwrap_or("sin mensaje")
}
