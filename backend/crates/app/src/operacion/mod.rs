//! OPS-03 · La operación de la plataforma: los respaldos (el `estado.json` del servicio `respaldo`), el worker (la
//! cola de trabajos) y, por empresa, su actividad y sus cuentas de Dropi. De ahí salen los problemas: los graves se
//! avisan a los superadministradores (el worker, cada 10 minutos) y, los de los respaldos y el worker, ponen en 503
//! `/api/salud/operacion`, que puede vigilar un monitor externo. Guía: `docs/despliegue.md` §8.
//!
//! - [`respaldos`]: lee el `estado.json`.
//! - [`revision`]: qué es un problema (reglas puras).
//! - [`http`]: `GET /api/v1/plataforma/operacion` (superadministradores) y `GET /api/salud/operacion` (público).
//! - [`alertas`]: el trabajo del worker que avisa.

pub mod alertas;
pub(crate) mod http;
mod respaldos;
mod revision;

use std::collections::HashMap;
use std::path::PathBuf;

use dropi::api::EstadoDeCuenta;
use empresas::api::ResumenDeEmpresa;
use jiff::{Timestamp, ToSpan};
use nucleo::{Alcance, ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use sqlx::PgPool;
use trabajos::{Cola, ResumenDeLaCola};

pub use respaldos::{EstadoRespaldos, LecturaRespaldos, Paso};
pub use revision::Problema;

/// La zona de los días del panel («los últimos 7 días») y de las claves de los avisos.
const ZONA: &str = "America/Bogota";

/// Lo que necesita para revisar: la base y dónde está el estado de los respaldos.
#[derive(Debug, Clone)]
pub struct Operacion {
    pub pool: PgPool,
    pub estado_respaldos: PathBuf,
}

/// La plataforma en un momento.
#[derive(Debug, Clone)]
pub struct Panorama {
    pub revisado_en: Timestamp,
    pub respaldos: LecturaRespaldos,
    pub cola: ResumenDeLaCola,
    /// Vacío en la revisión básica (la de la salud pública).
    pub empresas: Vec<EmpresaEnOperacion>,
}

/// Una empresa con su actividad de los últimos 7 días (hoy incluido) y sus cuentas de Dropi.
#[derive(Debug, Clone)]
pub struct EmpresaEnOperacion {
    pub empresa: ResumenDeEmpresa,
    pub pedidos_semana: i64,
    pub gestiones_semana: i64,
    pub cuentas: Vec<EstadoDeCuenta>,
}

impl Operacion {
    /// Lo de toda la plataforma: los respaldos y el worker.
    pub async fn basica(&self, ahora: Timestamp) -> Result<Panorama, ErrorPersistencia> {
        Ok(Panorama {
            revisado_en: ahora,
            respaldos: respaldos::leer(&self.estado_respaldos).await,
            cola: Cola::nueva(self.pool.clone(), "operacion").resumen().await?,
            empresas: Vec::new(),
        })
    }

    /// Además, cada empresa.
    pub async fn completa(&self, ahora: Timestamp) -> Result<Panorama, ErrorPersistencia> {
        let mut panorama = self.basica(ahora).await?;
        let hoy = zona().to_datetime(ahora).date();
        let desde = hoy.checked_sub(6.days()).unwrap_or(hoy);
        let mut c = UnidadDeTrabajo::iniciar(&self.pool, Alcance::Plataforma)
            .await
            .map_err(a_error_persistencia)?;
        let lista = empresas::api::resumen(&mut c).await?;
        let pedidos = pedidos::api::creados_por_empresa(&mut c, desde).await?;
        let gestiones = gestion::api::hechas_por_empresa(&mut c, desde).await?;
        c.confirmar().await.map_err(a_error_persistencia)?;
        let mut cuentas: HashMap<IdEmpresa, Vec<EstadoDeCuenta>> = HashMap::new();
        for cuenta in dropi::api::estado_de_las_cuentas(&self.pool).await? {
            cuentas.entry(cuenta.empresa).or_default().push(cuenta);
        }
        panorama.empresas = lista
            .into_iter()
            .map(|empresa| EmpresaEnOperacion {
                pedidos_semana: pedidos.get(&empresa.id).copied().unwrap_or(0),
                gestiones_semana: gestiones.get(&empresa.id).copied().unwrap_or(0),
                cuentas: cuentas.remove(&empresa.id).unwrap_or_default(),
                empresa,
            })
            .collect();
        Ok(panorama)
    }
}

impl Panorama {
    /// Los problemas, primero los graves.
    pub fn problemas(&self) -> Vec<Problema> {
        let mut problemas = revision::de_los_respaldos(&self.respaldos, self.revisado_en);
        problemas.extend(revision::del_worker(&self.cola, self.revisado_en));
        problemas.extend(revision::de_dropi(&self.empresas, self.revisado_en));
        problemas.sort_by_key(|p| !p.grave);
        problemas
    }
}

fn zona() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::get(ZONA).unwrap_or(jiff::tz::TimeZone::UTC)
}
