//! Casos de uso de `reportes`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! - `tablero`: «Ahora mismo» (REP-01) y los pedidos del periodo con sus tablas y duplicados (REP-02 a REP-04,
//!   CLI-03), con `ver_pedidos`. El valor entregado, solo con `ver_valores` y por moneda.
//! - `desempeno`: hoy por franja, y por día (REP-05), y los motivos de cancelación (REP-07), con `ver_desempeno`.
//! - `calculadora`: las cifras reales para llenar la calculadora (CAL-05), con `ver_pedidos`; el dinero, con
//!   `ver_valores`.
//! - `novedades`: el análisis de novedades (NOV-02 a NOV-05), con `ver_pedidos`.
//! - `logistica`: la logística (LOG-01 a LOG-10), con `ver_pedidos`; el dinero, con `ver_valores`; el Excel, con
//!   `exportar`.
//! - `costos`: los costos del mes de cada tienda (CAJ-01), solo administradores.
//! - `reporte`: el reporte del periodo con su proyección y su caja (CAJ-02, CAJ-03, CAJ-05), con `ver_pedidos`; el
//!   dinero, con `ver_valores`; los motivos de cancelación, con `ver_desempeno`; el Excel (CAJ-06, `libro_del_reporte`),
//!   con `exportar`.
//!
//! El «hoy» es el de la zona horaria de la empresa (antes era el del aparato de cada persona).

pub(crate) mod calculadora;
pub(crate) mod costos;
pub(crate) mod desempeno;
pub(crate) mod errores;
mod libro_del_reporte;
pub(crate) mod logistica;
pub(crate) mod novedades;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;
pub(crate) mod reporte;
pub(crate) mod tablero;

use std::fmt;
use std::sync::Arc;

use auditoria::api::Auditar;
use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use notificaciones::api::Eventos;
use nucleo::texto::normalizar;
use nucleo::{ErrorDeCampo, IdEmpresa, IdUsuario, Reloj, Transacciones};

pub(crate) use self::errores::ErrorReportes;
use self::puertos::{AjustesDeLaEmpresa, RepositorioCostos, RepositorioReportes};
use crate::api::{Equipo, Tienda, Tiendas};
use crate::dominio::Periodo;

/// Hasta cuántos días de pedidos se ven a la vez (dos años).
const MAXIMO_DIAS_TABLERO: i32 = 731;

/// Un archivo para descargar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Archivo {
    pub(crate) nombre: String,
    pub(crate) contenido: Vec<u8>,
}

/// El periodo del tablero y de los reportes que miran los mismos pedidos: sin fechas, hoy; hasta dos años.
fn periodo_del_tablero(desde: Option<Date>, hasta: Option<Date>, hoy: Date) -> Result<Periodo, ErrorDeCampo> {
    Periodo::nuevo(
        desde,
        hasta,
        hoy,
        MAXIMO_DIAS_TABLERO,
        "El periodo puede ser de hasta dos años.",
    )
}

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`: PostgreSQL en
/// producción, `()` en las pruebas con dobles en memoria.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioReportes<C>>,
    pub(crate) ajustes: Arc<dyn AjustesDeLaEmpresa<C>>,
    pub(crate) equipo: Arc<dyn Equipo<C>>,
    pub(crate) tiendas: Arc<dyn Tiendas<C>>,
    pub(crate) costos: Arc<dyn RepositorioCostos<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
    pub(crate) reloj: Arc<dyn Reloj>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

impl<C: Send> CasosDeUso<C> {
    fn exigir(actor: &ActorDeEmpresa, permiso: Permiso) -> Result<(), ErrorReportes> {
        if actor.puede(permiso) {
            Ok(())
        } else {
            Err(ErrorReportes::SinPermiso)
        }
    }

    fn exigir_administrador(actor: &ActorDeEmpresa) -> Result<(), ErrorReportes> {
        if actor.es_administrador() {
            Ok(())
        } else {
            Err(ErrorReportes::SinPermiso)
        }
    }

    /// Las tiendas de trabajo de quien pregunta: la que eligió o, sin elegir, todas las de la empresa.
    async fn tiendas_de_trabajo(
        &self,
        c: &mut C,
        actor: &ActorDeEmpresa,
    ) -> Result<Vec<Tienda>, ErrorReportes> {
        let mut tiendas = self.tiendas.tiendas(c, actor.empresa).await?;
        if let Some(elegida) = actor.tienda() {
            tiendas.retain(|t| t.id == elegida);
        }
        Ok(tiendas)
    }

    /// La zona de la empresa y su momento en ella: su día y su hora.
    async fn momento(&self, c: &mut C, empresa: IdEmpresa) -> Result<(TimeZone, DateTime), ErrorReportes> {
        let zona = self.ajustes.zona(c, empresa).await?;
        let ahora = zona.to_datetime(self.reloj.ahora());
        Ok((zona, ahora))
    }

    /// Las personas del desempeño, por nombre: quienes confirman (aunque no hayan registrado nada) y quienes
    /// tienen resultados (también un administrador o alguien que ya salió), como `personasGestion_`.
    async fn personas(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        mut con_resultados: Vec<IdUsuario>,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorReportes> {
        let mut personas = self.equipo.quienes_gestionan(c, empresa).await?;
        con_resultados.retain(|u| !personas.iter().any(|(p, _)| p == u));
        con_resultados.sort_unstable();
        con_resultados.dedup();
        if !con_resultados.is_empty() {
            let nombres = self.equipo.nombres(c, empresa, &con_resultados).await?;
            personas.extend(con_resultados.into_iter().map(|u| {
                let nombre = nombres.get(&u).cloned().unwrap_or_default();
                (u, nombre)
            }));
        }
        personas.sort_by_cached_key(|(u, nombre)| (normalizar(nombre), *u));
        Ok(personas)
    }
}
