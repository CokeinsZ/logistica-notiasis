//! Casos de uso de `reportes`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! - `tablero`: «Ahora mismo» (REP-01) y los pedidos del periodo con sus tablas y duplicados (REP-02 a REP-04,
//!   CLI-03), con `ver_pedidos`. El valor entregado, solo con `ver_valores` y por moneda.
//! - `desempeno`: hoy por franja, y por día (REP-05), y los motivos de cancelación (REP-07), con `ver_desempeno`.
//! - `calculadora`: las cifras reales para llenar la calculadora (CAL-05), con `ver_pedidos`; el dinero, con
//!   `ver_valores`.
//! - `novedades`: el análisis de novedades (NOV-02 a NOV-05), con `ver_pedidos`.
//!
//! El «hoy» es el de la zona horaria de la empresa (antes era el del aparato de cada persona).

pub(crate) mod calculadora;
pub(crate) mod desempeno;
pub(crate) mod errores;
pub(crate) mod novedades;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;
pub(crate) mod tablero;

use std::fmt;
use std::sync::Arc;

use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use nucleo::texto::normalizar;
use nucleo::{IdEmpresa, IdUsuario, Reloj, Transacciones};

pub(crate) use self::errores::ErrorReportes;
use self::puertos::{AjustesDeLaEmpresa, RepositorioReportes};
use crate::api::Equipo;

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`: PostgreSQL en
/// producción, `()` en las pruebas con dobles en memoria.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioReportes<C>>,
    pub(crate) ajustes: Arc<dyn AjustesDeLaEmpresa<C>>,
    pub(crate) equipo: Arc<dyn Equipo<C>>,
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
