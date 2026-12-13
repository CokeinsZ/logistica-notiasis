//! El planificador del worker (cada 30 s, alcance `Plataforma`): recorre las cuentas que sincronizan, de las
//! empresas activas, y encola la vuelta de las que tienen algo que hacer (una activa por cuenta: si ya hay
//! una en la cola o en curso, no hace nada). También cierra las vueltas que quedaron en curso de un worker
//! que se detuvo.

use std::collections::HashSet;
use std::sync::Arc;

use nucleo::{Alcance, ErrorPersistencia, Reloj};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use sqlx::PgPool;
use trabajos::api::{Trabajos, TrabajosPg};

use super::postgres;
use crate::api::DirectorioDeEmpresas;
use crate::aplicacion::trabajo_de_sincronizar;

#[derive(Debug)]
pub(crate) struct Planificador {
    pub(crate) pool: PgPool,
    pub(crate) empresas: Arc<dyn DirectorioDeEmpresas>,
    pub(crate) reloj: Arc<dyn Reloj>,
}

impl Planificador {
    /// Encola la vuelta de cada cuenta a la que le toca algo. Devuelve cuántas encoló.
    pub(crate) async fn planificar(&self) -> Result<u32, ErrorPersistencia> {
        let ahora = self.reloj.ahora();
        let mut c = UnidadDeTrabajo::iniciar(&self.pool, Alcance::Plataforma)
            .await
            .map_err(a_error_persistencia)?;
        let abandonadas = postgres::cerrar_abandonadas(&mut c).await?;
        if abandonadas > 0 {
            tracing::warn!(
                ejecuciones = abandonadas,
                "vueltas de Dropi abandonadas, cerradas como fallidas"
            );
        }
        let activas: HashSet<_> = self.empresas.activas(&mut c).await?.into_iter().collect();
        let mut encoladas = 0;
        for cuenta in postgres::cuentas_activas(&mut c, ahora).await? {
            if !activas.contains(&cuenta.empresa()) || cuenta.situacion()?.tareas(ahora).is_empty() {
                continue;
            }
            let trabajo = trabajo_de_sincronizar(cuenta.empresa(), cuenta.id, None);
            if TrabajosPg.encolar(&mut c, trabajo).await?.is_some() {
                encoladas += 1;
            }
        }
        c.confirmar().await.map_err(a_error_persistencia)?;
        Ok(encoladas)
    }
}
