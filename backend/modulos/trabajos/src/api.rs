//! Encolar trabajos dentro de la transacción de otro módulo: si la acción se revierte, el trabajo
//! no queda en la cola.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

/// Un trabajo para la cola.
#[derive(Debug, Clone, PartialEq)]
pub struct NuevoTrabajo {
    pub empresa: Option<IdEmpresa>,
    /// `modulo.accion`, p. ej. `dropi.sincronizar`.
    pub tipo: &'static str,
    pub carga: serde_json::Value,
    /// Menor sale antes (100 por omisión; lo que pide una persona, 10).
    pub prioridad: i16,
    pub ejecutar_en: Option<Timestamp>,
    /// Idempotencia: un solo trabajo con esta clave, para siempre.
    pub clave_unica: Option<String>,
    /// A lo sumo un trabajo pendiente o en proceso con esta clave (p. ej. una sincronización por cuenta).
    pub clave_activa: Option<String>,
    pub solicitado_por: Option<IdUsuario>,
    pub max_intentos: i16,
}

impl NuevoTrabajo {
    pub fn nuevo(tipo: &'static str, carga: serde_json::Value) -> Self {
        Self {
            empresa: None,
            tipo,
            carga,
            prioridad: 100,
            ejecutar_en: None,
            clave_unica: None,
            clave_activa: None,
            solicitado_por: None,
            max_intentos: 5,
        }
    }
}

/// Qué pasó al pedir un trabajo que quizá ya estaba en la cola ([`Trabajos::encolar_o_adelantar`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encolado {
    /// No había otro con su `clave_activa`: quedó en la cola.
    Nuevo(i64),
    /// Había uno pendiente: ahora sale antes (su prioridad y su hora, las mejores de los dos).
    Adelantado(i64),
    /// Ya se está ejecutando.
    EnCurso(i64),
}

impl Encolado {
    pub const fn id(self) -> i64 {
        match self {
            Self::Nuevo(id) | Self::Adelantado(id) | Self::EnCurso(id) => id,
        }
    }
}

#[async_trait]
pub trait Trabajos<C: Send>: Send + Sync + fmt::Debug {
    /// Encola el trabajo. `None` si ya existía uno con la misma clave (no es un error).
    async fn encolar(
        &self,
        contexto: &mut C,
        trabajo: NuevoTrabajo,
    ) -> Result<Option<i64>, ErrorPersistencia>;

    /// Como [`Trabajos::encolar`], pero si ya hay uno activo con la misma `clave_activa` lo adelanta y le
    /// suma la carga nueva (las claves de la nueva ganan). Para lo que pide una persona («Traer de Dropi»).
    /// El trabajo debe llevar `clave_activa`.
    async fn encolar_o_adelantar(
        &self,
        contexto: &mut C,
        trabajo: NuevoTrabajo,
    ) -> Result<Encolado, ErrorPersistencia>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TrabajosPg;

#[async_trait]
impl Trabajos<UnidadDeTrabajo> for TrabajosPg {
    async fn encolar(
        &self,
        c: &mut UnidadDeTrabajo,
        t: NuevoTrabajo,
    ) -> Result<Option<i64>, ErrorPersistencia> {
        sqlx::query_scalar(
            "INSERT INTO trabajos.trabajo (empresa_id, tipo, carga, prioridad, ejecutar_en, clave_unica, clave_activa, \
                                           solicitado_por, max_intentos) \
             VALUES ($1, $2, $3, $4, coalesce($5, now()), $6, $7, $8, $9) \
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(t.empresa.map(IdEmpresa::valor))
        .bind(t.tipo)
        .bind(t.carga)
        .bind(t.prioridad)
        .bind(t.ejecutar_en.map(ToSqlx::to_sqlx))
        .bind(t.clave_unica)
        .bind(t.clave_activa)
        .bind(t.solicitado_por.map(IdUsuario::valor))
        .bind(t.max_intentos)
        .fetch_optional(c.conexion())
        .await
        .map_err(a_error_persistencia)
    }

    async fn encolar_o_adelantar(
        &self,
        c: &mut UnidadDeTrabajo,
        t: NuevoTrabajo,
    ) -> Result<Encolado, ErrorPersistencia> {
        if t.clave_activa.is_none() {
            return Err(ErrorPersistencia::Otro(
                "encolar_o_adelantar necesita clave_activa".into(),
            ));
        }
        // `xmax = 0`: la fila es nueva (no hubo conflicto).
        let (id, nuevo, estado): (i64, bool, String) = sqlx::query_as(
            "INSERT INTO trabajos.trabajo AS t (empresa_id, tipo, carga, prioridad, ejecutar_en, clave_unica, clave_activa, \
                                                solicitado_por, max_intentos) \
             VALUES ($1, $2, $3, $4, coalesce($5, now()), $6, $7, $8, $9) \
             ON CONFLICT (clave_activa) WHERE estado IN ('pendiente', 'en_proceso') DO UPDATE \
               SET prioridad = least(t.prioridad, EXCLUDED.prioridad), \
                   ejecutar_en = least(t.ejecutar_en, EXCLUDED.ejecutar_en), \
                   carga = t.carga || EXCLUDED.carga, \
                   solicitado_por = coalesce(EXCLUDED.solicitado_por, t.solicitado_por) \
             RETURNING id, xmax = 0, estado::text",
        )
        .bind(t.empresa.map(IdEmpresa::valor))
        .bind(t.tipo)
        .bind(t.carga)
        .bind(t.prioridad)
        .bind(t.ejecutar_en.map(ToSqlx::to_sqlx))
        .bind(t.clave_unica)
        .bind(t.clave_activa)
        .bind(t.solicitado_por.map(IdUsuario::valor))
        .bind(t.max_intentos)
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
        Ok(match (nuevo, estado.as_str()) {
            (true, _) => Encolado::Nuevo(id),
            (false, "en_proceso") => Encolado::EnCurso(id),
            (false, _) => Encolado::Adelantado(id),
        })
    }
}

/// La cola en memoria, para las pruebas de los casos de uso de otros módulos. Respeta `clave_activa`
/// y `clave_unica` como la base (no hay worker: todo queda pendiente).
#[derive(Debug, Default)]
pub struct TrabajosEnMemoria {
    trabajos: std::sync::Mutex<Vec<NuevoTrabajo>>,
}

impl TrabajosEnMemoria {
    pub fn encolados(&self) -> Vec<NuevoTrabajo> {
        self.trabajos.lock().map(|t| t.clone()).unwrap_or_default()
    }

    fn con_lista<T>(&self, f: impl FnOnce(&mut Vec<NuevoTrabajo>) -> T) -> Result<T, ErrorPersistencia> {
        let mut lista = self
            .trabajos
            .lock()
            .map_err(|_| ErrorPersistencia::Otro("candado".into()))?;
        Ok(f(&mut lista))
    }
}

fn misma_clave(a: &NuevoTrabajo, b: &NuevoTrabajo) -> bool {
    (a.clave_unica.is_some() && a.clave_unica == b.clave_unica)
        || (a.clave_activa.is_some() && a.clave_activa == b.clave_activa)
}

#[async_trait]
impl Trabajos<()> for TrabajosEnMemoria {
    async fn encolar(&self, _: &mut (), t: NuevoTrabajo) -> Result<Option<i64>, ErrorPersistencia> {
        self.con_lista(|lista| {
            if lista.iter().any(|x| misma_clave(x, &t)) {
                return None;
            }
            lista.push(t);
            i64::try_from(lista.len()).ok()
        })
    }

    async fn encolar_o_adelantar(&self, _: &mut (), t: NuevoTrabajo) -> Result<Encolado, ErrorPersistencia> {
        self.con_lista(|lista| {
            let posicion = lista
                .iter()
                .position(|x| x.clave_activa.is_some() && x.clave_activa == t.clave_activa);
            match posicion {
                Some(i) => {
                    let x = &mut lista[i];
                    x.prioridad = x.prioridad.min(t.prioridad);
                    if let (Some(actual), Some(nueva)) = (x.carga.as_object_mut(), t.carga.as_object()) {
                        actual.extend(nueva.clone());
                    }
                    Encolado::Adelantado(i64::try_from(i + 1).unwrap_or(i64::MAX))
                }
                None => {
                    lista.push(t);
                    Encolado::Nuevo(i64::try_from(lista.len()).unwrap_or(i64::MAX))
                }
            }
        })
    }
}
