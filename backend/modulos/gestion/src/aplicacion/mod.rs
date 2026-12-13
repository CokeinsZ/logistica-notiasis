//! Casos de uso de `gestion`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! - `mi_dia`: Mi día (GES-01 a GES-04, GES-12, GES-13) y la bandeja «Por pasar a Dropi» (GES-20).
//! - `gestiones`: registrar y anular gestiones (GES-05 a GES-07), con la marca tardía.
//! - `atribucion`: cada salida de pendiente, a quien la marcó (GES-08). La usan la sincronización (por `api.rs`)
//!   y `gestiones`.
//! - `notas`: notas con etiquetas (GES-10) y las etiquetas de la empresa (CFG-03).
//! - `motivos`: los motivos de cancelación (CFG-04) que pide cancelar (GES-06).
//! - `ficha`: lo de la gestión en la ficha del pedido, con su línea de tiempo (GES-11), y el WhatsApp (NOT-02,
//!   NOT-03).
//! - `anticipos`: anticipos con su comprobante (GES-17).
//! - `avisos`: las marcas sin reflejar y los programados del día (GES-09, GES-12), desde el worker.
//! - `reparto`: quién trabaja cada pedido (fase 8): la cartera de cada persona (las cuentas o los países que
//!   atiende), la toma «lo estoy gestionando» (GES-15), el reparto (GES-16) y la asignación a mano.
//! - `seguimiento`: las novedades y los pedidos en oficina (GES-18, GES-19), con sus gestiones y su WhatsApp.
//!
//! **Datos del cliente y valores**: quien gestiona pedidos o su seguimiento ve el nombre, el celular, la dirección y
//! el total de los pedidos (los necesita para llamar al cliente y cobrar, como en el sistema anterior). Quien solo
//! los ve (`ver_pedidos`) los ve según `ver_clientes` y `ver_valores`.

pub(crate) mod anticipos;
pub(crate) mod atribucion;
pub(crate) mod avisos;
pub(crate) mod errores;
pub(crate) mod ficha;
pub(crate) mod gestiones;
pub(crate) mod mi_dia;
pub(crate) mod motivos;
pub(crate) mod notas;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;
pub(crate) mod reparto;
pub(crate) mod seguimiento;

use std::fmt;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use notificaciones::api::{Evento, Eventos};
use nucleo::{IdEmpresa, Reloj, Transacciones};

pub(crate) use self::errores::ErrorGestion;
use self::puertos::{
    Comprobantes, Equipo, OtrosModulos, RepositorioAsignacion, RepositorioGestion, RepositorioSeguimiento,
};

pub(crate) const MODULO: &str = "gestion";

/// Tema de los cambios en vivo: Mi día, «Por pasar a Dropi» y la ficha de los pedidos recargan.
pub(crate) const TEMA: &str = "gestion";

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`: PostgreSQL en
/// producción, `()` en las pruebas con dobles en memoria.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioGestion<C>>,
    pub(crate) asignaciones: Arc<dyn RepositorioAsignacion<C>>,
    pub(crate) seguimientos: Arc<dyn RepositorioSeguimiento<C>>,
    pub(crate) otros: Arc<dyn OtrosModulos<C>>,
    pub(crate) equipo: Arc<dyn Equipo<C>>,
    pub(crate) comprobantes: Arc<dyn Comprobantes<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
    pub(crate) reloj: Arc<dyn Reloj>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

/// El momento en la empresa: su día y su hora, en su zona.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Momento {
    pub(crate) ahora: Timestamp,
    pub(crate) hoy: Date,
    pub(crate) hora: Time,
}

impl Momento {
    pub(crate) fn en(ahora: Timestamp, zona: &TimeZone) -> Self {
        let local = zona.to_datetime(ahora);
        Self {
            ahora,
            hoy: local.date(),
            hora: local.time(),
        }
    }
}

/// Qué datos de los pedidos ve quien pregunta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Vista {
    pub(crate) clientes: bool,
    pub(crate) valores: bool,
}

impl Vista {
    pub(crate) fn de(actor: &ActorDeEmpresa) -> Self {
        let gestiona = actor.puede(Permiso::GestionarPedidos) || actor.puede(Permiso::GestionarSeguimiento);
        Self {
            clientes: gestiona || actor.puede(Permiso::VerClientes),
            valores: gestiona || actor.puede(Permiso::VerValores),
        }
    }
}

impl<C: Send> CasosDeUso<C> {
    /// Mi día, las gestiones, las notas, el WhatsApp y los anticipos piden `gestionar_pedidos` (el
    /// administrador lo tiene).
    fn exigir_gestion(actor: &ActorDeEmpresa) -> Result<Vista, ErrorGestion> {
        if actor.puede(Permiso::GestionarPedidos) {
            Ok(Vista::de(actor))
        } else {
            Err(ErrorGestion::SinPermiso)
        }
    }

    /// GES-18 y GES-19 · El seguimiento (novedades y oficina) pide `gestionar_seguimiento` (el administrador lo
    /// tiene).
    fn exigir_seguimiento(actor: &ActorDeEmpresa) -> Result<Vista, ErrorGestion> {
        if actor.puede(Permiso::GestionarSeguimiento) {
            Ok(Vista::de(actor))
        } else {
            Err(ErrorGestion::SinPermiso)
        }
    }

    /// Ver lo de la gestión de un pedido (su ficha) también se puede con `ver_pedidos` o
    /// `gestionar_seguimiento`.
    fn exigir_ver(actor: &ActorDeEmpresa) -> Result<Vista, ErrorGestion> {
        if actor.puede(Permiso::GestionarPedidos)
            || actor.puede(Permiso::VerPedidos)
            || actor.puede(Permiso::GestionarSeguimiento)
        {
            Ok(Vista::de(actor))
        } else {
            Err(ErrorGestion::SinPermiso)
        }
    }

    fn exigir_administrador(actor: &ActorDeEmpresa) -> Result<(), ErrorGestion> {
        if actor.es_administrador() {
            Ok(())
        } else {
            Err(ErrorGestion::SinPermiso)
        }
    }

    /// El momento en la zona de la empresa (la de sus ajustes).
    async fn momento(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<(Momento, puertos::Ajustes), ErrorGestion> {
        let ajustes = self.otros.ajustes(c, empresa).await?;
        Ok((Momento::en(self.reloj.ahora(), &ajustes.zona), ajustes))
    }

    /// El nombre de quien pregunta (para responder lo que acaba de registrar).
    async fn nombre_de(&self, c: &mut C, actor: &ActorDeEmpresa) -> Result<String, ErrorGestion> {
        Ok(self
            .equipo
            .nombres(c, actor.empresa, &[actor.usuario])
            .await?
            .remove(&actor.usuario)
            .unwrap_or_default())
    }

    async fn auditar(&self, c: &mut C, entrada: EntradaAuditoria) -> Result<(), ErrorGestion> {
        Ok(self.auditoria.registrar(c, entrada).await?)
    }

    /// Las pantallas abiertas de la empresa recargan lo de `tema`.
    async fn avisar_cambio(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        tema: &'static str,
    ) -> Result<(), ErrorGestion> {
        let evento = Evento {
            empresa: Some(empresa.valor()),
            tema,
        };
        Ok(self.eventos.publicar(c, evento).await?)
    }
}

#[cfg(test)]
mod pruebas_del_momento {
    use super::*;

    #[test]
    fn el_momento_es_el_de_la_zona_de_la_empresa() {
        // Las 03:00 UTC del 5 de diciembre son las 22:00 del 4 en Bogotá.
        let ahora: Timestamp = "2026-12-05T03:00:00Z".parse().unwrap();
        let momento = Momento::en(ahora, &nucleo::ZONA_HORARIA);
        assert_eq!(momento.hoy, jiff::civil::date(2026, 12, 4));
        assert_eq!(momento.hora, jiff::civil::time(22, 0, 0, 0));
        let guatemala = TimeZone::get("America/Guatemala").unwrap();
        assert_eq!(
            Momento::en(ahora, &guatemala).hora,
            jiff::civil::time(21, 0, 0, 0)
        );
    }
}
