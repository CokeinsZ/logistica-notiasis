//! Casos de uso de `envios`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! - `catalogo`: lo que consulta cualquier persona con sesión (transportadoras, municipios).
//! - `transportadoras_de_empresa`, `recomendaciones` y `oficinas`: lo de cada empresa (ENV-01 a ENV-04).
//! - `propuestas`: los usos de las oficinas y las oficinas propuestas a partir de los pedidos (ENV-09).
//! - `descarga`: las transportadoras por ciudad y producto y las oficinas en un Excel (ENV-11).
//! - `plataforma`: la superadministración de los catálogos compartidos (ENV-05, ENV-06).

mod catalogo;
mod descarga;
pub(crate) mod errores;
mod oficinas;
mod plataforma;
mod propuestas;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;
mod recomendaciones;
mod transportadoras_de_empresa;

use std::fmt;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::{ActorDeEmpresa, Permiso};
use notificaciones::api::{Evento, Eventos};
use nucleo::{ErrorDeCampo, IdEmpresa, Transacciones};

pub(crate) use self::errores::ErrorEnvios;
pub(crate) use self::plataforma::CiudadEscrita;
pub use self::propuestas::RevisionDeOficinas;
pub(crate) use self::propuestas::{PropuestaOmitida, PropuestasAgregadas, revisar};
use self::puertos::{
    CatalogoCompartido, CatalogoDeProductos, DireccionesDePedidos, EnviosDeEmpresa, UsosDeOficinas,
};
pub(crate) use self::transportadoras_de_empresa::TransportadorasConVersion;
use crate::dominio::{IdTransportadora, Pais};

pub(crate) const MODULO: &str = "envios";

/// Tema de los cambios en vivo: las pantallas abiertas de la empresa recargan sus envíos.
const TEMA: &str = "envios";

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`:
/// PostgreSQL en producción, `()` en las pruebas con dobles en memoria.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) catalogo: Arc<dyn CatalogoCompartido<C>>,
    pub(crate) empresas: Arc<dyn EnviosDeEmpresa<C>>,
    pub(crate) productos: Arc<dyn CatalogoDeProductos<C>>,
    pub(crate) usos: Arc<dyn UsosDeOficinas<C>>,
    pub(crate) direcciones: Arc<dyn DireccionesDePedidos<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

/// Una transportadora elegida en un formulario, con el campo donde se eligió.
struct Elegida {
    campo: String,
    id: IdTransportadora,
}

impl Elegida {
    fn nueva(campo: impl Into<String>, id: IdTransportadora) -> Self {
        Self {
            campo: campo.into(),
            id,
        }
    }
}

/// El país pedido o, si no se pidió, el de las empresas mientras no se elige por cuenta de Dropi
/// (fase 4).
fn pais_o_inicial(pais: Option<&str>) -> Result<Pais, ErrorEnvios> {
    pais.map_or_else(
        || Ok(Pais::inicial()),
        |codigo| Pais::nuevo(codigo).map_err(ErrorEnvios::de_campo),
    )
}

impl<C: Send> CasosDeUso<C> {
    /// ENV-02 y ENV-04: editar recomendaciones y oficinas pide `editar_envios` (el administrador lo tiene).
    fn exigir_edicion(actor: &ActorDeEmpresa) -> Result<(), ErrorEnvios> {
        if actor.puede(Permiso::EditarEnvios) {
            Ok(())
        } else {
            Err(ErrorEnvios::SinPermiso)
        }
    }

    async fn auditar(&self, c: &mut C, entrada: EntradaAuditoria) -> Result<(), ErrorEnvios> {
        Ok(self.auditoria.registrar(c, entrada).await?)
    }

    /// Las pantallas abiertas de la empresa (o de la superadministración, sin empresa) recargan.
    async fn avisar_cambio(&self, c: &mut C, empresa: Option<IdEmpresa>) -> Result<(), ErrorEnvios> {
        let evento = Evento {
            empresa: empresa.map(IdEmpresa::valor),
            tema: TEMA,
        };
        Ok(self.eventos.publicar(c, evento).await?)
    }

    /// Cada transportadora elegida existe en el país, está activa y está en la lista de la empresa. Una
    /// desactivada o que la empresa quitó de su lista se acepta solo si el registro ya la tenía (editar
    /// la nota de una recomendación vieja no obliga a cambiarla).
    async fn validar_transportadoras(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        pais: &Pais,
        elegidas: &[Elegida],
        ya_tenia: &[IdTransportadora],
    ) -> Result<(), ErrorEnvios> {
        let catalogo = self.catalogo.transportadoras(c, Some(pais), true).await?;
        let de_la_empresa = self.empresas.transportadoras_de_la_empresa(c, empresa).await?;
        let errores: Vec<ErrorDeCampo> = elegidas
            .iter()
            .filter_map(|elegida| match catalogo.iter().find(|t| t.id == elegida.id) {
                None => Some(ErrorDeCampo::nuevo(
                    &elegida.campo,
                    "Esa transportadora no existe.",
                )),
                Some(t) if ya_tenia.contains(&t.id) => None,
                Some(t) if !t.activa => Some(ErrorDeCampo::nuevo(
                    &elegida.campo,
                    "Esa transportadora está desactivada. Elige otra.",
                )),
                Some(t) if !de_la_empresa.iter().any(|d| d.id == t.id.valor()) => Some(ErrorDeCampo::nuevo(
                    &elegida.campo,
                    "Esa transportadora no está en la lista de la empresa. Agrégala primero en «Transportadoras de la empresa».",
                )),
                Some(_) => None,
            })
            .collect();
        if errores.is_empty() {
            Ok(())
        } else {
            Err(ErrorEnvios::Datos(errores))
        }
    }
}
