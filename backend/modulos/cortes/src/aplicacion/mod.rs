//! Casos de uso de `cortes`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! - Ver las horas programadas (`ver_desempeno`) y cambiarlas (CFG-02, administradores, con concurrencia
//!   optimista: si otra persona las cambió antes, 409).
//! - Tomar un corte ahora (COR-02, administradores): los dos tipos a la vez, como el botón del sistema anterior.
//! - Consultar los cortes de un periodo (COR-03, `ver_desempeno`).
//! - Los programados (COR-01) los toma el worker con [`toma::tomar_programados`].

#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;
pub(crate) mod toma;

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::{ActorDeEmpresa, Permiso};
use jiff::ToSpan;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use notificaciones::api::{Evento, Eventos};
use nucleo::{
    Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia, IdEmpresa, IdUsuario, Reloj, Transacciones,
};

use self::puertos::{AjustesDeLaEmpresa, Corte, RepositorioCortes};
use crate::api::Equipo;
use crate::dominio::{Fila, Horas, Tipo, texto};

/// Hasta cuántos días antes de `hasta` llega la consulta de cortes (como el desempeño por día).
pub(crate) const MAXIMO_DIAS: i32 = 120;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorCortes {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Solo un administrador puede hacer esto.")]
    SoloAdministrador,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Otra persona cambió las horas mientras las editabas. Recarga y vuelve a intentar.")]
    Conflicto,
    #[error(transparent)]
    Persistencia(#[from] ErrorPersistencia),
}

impl From<ErrorDeCampo> for ErrorCortes {
    fn from(error: ErrorDeCampo) -> Self {
        Self::Datos(vec![error])
    }
}

impl ErrorDeAplicacion for ErrorCortes {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso | Self::SoloAdministrador => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::Conflicto => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso | Self::SoloAdministrador => "sin_permiso",
            Self::Datos(_) => "datos_invalidos",
            Self::Conflicto => "registro_cambiado",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Datos(errores) => errores.clone(),
            _ => Vec::new(),
        }
    }
}

/// Las horas con su versión (la que se envía al cambiarlas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HorasConVersion {
    pub(crate) horas: Horas,
    pub(crate) version: String,
}

impl From<Horas> for HorasConVersion {
    fn from(horas: Horas) -> Self {
        Self {
            version: horas.version(),
            horas,
        }
    }
}

/// Los cortes de un periodo, con los nombres de las personas.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CortesDelPeriodo {
    pub(crate) hoy: Date,
    pub(crate) desde: Date,
    pub(crate) hasta: Date,
    /// La zona de la empresa (para la hora a la que se tomó cada corte).
    pub(crate) zona: TimeZone,
    /// Del más nuevo al más viejo.
    pub(crate) cortes: Vec<Corte>,
    pub(crate) nombres: HashMap<IdUsuario, String>,
}

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`: PostgreSQL en
/// producción, `()` en las pruebas con dobles en memoria.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioCortes<C>>,
    pub(crate) ajustes: Arc<dyn AjustesDeLaEmpresa<C>>,
    pub(crate) equipo: Arc<dyn Equipo<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
    pub(crate) reloj: Arc<dyn Reloj>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

fn exigir_desempeno(actor: &ActorDeEmpresa) -> Result<(), ErrorCortes> {
    if actor.puede(Permiso::VerDesempeno) {
        Ok(())
    } else {
        Err(ErrorCortes::SinPermiso)
    }
}

fn exigir_administrador(actor: &ActorDeEmpresa) -> Result<(), ErrorCortes> {
    if actor.es_administrador() {
        Ok(())
    } else {
        Err(ErrorCortes::SoloAdministrador)
    }
}

fn horas_json(horas: &Horas) -> serde_json::Value {
    let lista = |h: &[jiff::civil::Time]| h.iter().map(|x| texto(*x)).collect::<Vec<_>>();
    serde_json::json!({ "gestion": lista(&horas.gestion), "plataforma": lista(&horas.plataforma) })
}

impl<C: Send> CasosDeUso<C> {
    async fn ahora_en(&self, c: &mut C, empresa: IdEmpresa) -> Result<(TimeZone, DateTime), ErrorCortes> {
        let zona = self.ajustes.zona(c, empresa).await?;
        let ahora = zona.to_datetime(self.reloj.ahora());
        Ok((zona, ahora))
    }

    async fn avisar(&self, c: &mut C, empresa: IdEmpresa) -> Result<(), ErrorCortes> {
        self.eventos
            .publicar(
                c,
                Evento {
                    empresa: Some(empresa.valor()),
                    tema: "cortes",
                },
            )
            .await?;
        Ok(())
    }

    /// CFG-02 · Las horas a las que se toman solos los cortes.
    pub(crate) async fn horas(&self, actor: &ActorDeEmpresa) -> Result<HorasConVersion, ErrorCortes> {
        exigir_desempeno(actor)?;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let horas = self.repositorio.horas(&mut c, actor.empresa).await?;
        self.transacciones.confirmar(c).await?;
        Ok(horas.into())
    }

    /// CFG-02 · Cambiar las horas (administradores). `version` es la que se leyó: si cambió, 409.
    pub(crate) async fn cambiar_horas(
        &self,
        actor: &ActorDeEmpresa,
        gestion: &[String],
        plataforma: &[String],
        version: &str,
        ip: IpAddr,
    ) -> Result<HorasConVersion, ErrorCortes> {
        exigir_administrador(actor)?;
        let nuevas = Horas::nuevas(gestion, plataforma).map_err(ErrorCortes::Datos)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self.repositorio.horas(&mut c, empresa).await?;
        if antes.version() != version {
            return Err(ErrorCortes::Conflicto);
        }
        if antes != nuevas {
            self.repositorio.guardar_horas(&mut c, empresa, &nuevas).await?;
            self.auditoria
                .registrar(
                    &mut c,
                    EntradaAuditoria::nueva("cortes", "cortes.horas_cambiadas", "horas_de_cortes", empresa)
                        .en_empresa(empresa)
                        .por(actor.usuario)
                        .desde(ip)
                        .antes(horas_json(&antes))
                        .despues(horas_json(&nuevas)),
                )
                .await?;
            self.avisar(&mut c, empresa).await?;
        }
        self.transacciones.confirmar(c).await?;
        Ok(nuevas.into())
    }

    /// COR-02 · Tomar un corte ahora (administradores): el de gestión y el de plataforma a la vez, de todas las
    /// tiendas y de cada una. Devuelve los dos cortes tomados (con una tienda elegida, con las filas de esa tienda).
    pub(crate) async fn tomar_ahora(
        &self,
        actor: &ActorDeEmpresa,
        ip: IpAddr,
    ) -> Result<CortesDelPeriodo, ErrorCortes> {
        exigir_administrador(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (zona, ahora) = self.ahora_en(&mut c, empresa).await?;
        let hoy = ahora.date();
        let tipos: Vec<(Tipo, Option<jiff::civil::Time>)> = Tipo::TODOS.iter().map(|t| (*t, None)).collect();
        let ids = toma::tomar(
            self.repositorio.as_ref(),
            self.equipo.as_ref(),
            &mut c,
            empresa,
            hoy,
            self.reloj.ahora(),
            &tipos,
            Some(actor.usuario),
        )
        .await?;
        self.auditoria
            .registrar(
                &mut c,
                EntradaAuditoria::nueva(
                    "cortes",
                    "cortes.tomado",
                    "corte",
                    ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(","),
                )
                .en_empresa(empresa)
                .por(actor.usuario)
                .desde(ip),
            )
            .await?;
        self.avisar(&mut c, empresa).await?;
        let cortes: Vec<Corte> = self
            .repositorio
            .cortes(&mut c, empresa, hoy, hoy, actor.tienda())
            .await?
            .into_iter()
            .filter(|corte| ids.contains(&corte.id))
            .collect();
        let nombres = self.nombres(&mut c, empresa, &cortes).await?;
        self.transacciones.confirmar(c).await?;
        Ok(CortesDelPeriodo {
            hoy,
            desde: hoy,
            hasta: hoy,
            zona,
            cortes,
            nombres,
        })
    }

    /// COR-03 · Los cortes de un periodo: por omisión los últimos 7 días; si empieza más de 120 días antes de
    /// `hasta`, empieza 120 días antes. Con una tienda elegida, las filas son las de esa tienda.
    pub(crate) async fn cortes(
        &self,
        actor: &ActorDeEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
    ) -> Result<CortesDelPeriodo, ErrorCortes> {
        exigir_desempeno(actor)?;
        let empresa = actor.empresa;
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let (zona, ahora) = self.ahora_en(&mut c, empresa).await?;
        let hoy = ahora.date();
        let hasta = hasta.unwrap_or(hoy);
        let desde = desde.unwrap_or_else(|| hoy.checked_sub(6.days()).unwrap_or(hoy));
        if desde > hasta {
            return Err(ErrorDeCampo::nuevo("desde", "La fecha inicial va antes de la final.").into());
        }
        let desde = desde.max(hasta.checked_sub(MAXIMO_DIAS.days()).unwrap_or(hasta));
        let cortes = self
            .repositorio
            .cortes(&mut c, empresa, desde, hasta, actor.tienda())
            .await?;
        let nombres = self.nombres(&mut c, empresa, &cortes).await?;
        self.transacciones.confirmar(c).await?;
        Ok(CortesDelPeriodo {
            hoy,
            desde,
            hasta,
            zona,
            cortes,
            nombres,
        })
    }

    async fn nombres(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cortes: &[Corte],
    ) -> Result<HashMap<IdUsuario, String>, ErrorCortes> {
        let mut usuarios: Vec<IdUsuario> = cortes
            .iter()
            .flat_map(|corte| {
                corte
                    .datos
                    .filas
                    .iter()
                    .filter_map(|(fila, _)| match fila {
                        Fila::Persona(u) => Some(*u),
                        _ => None,
                    })
                    .chain(corte.datos.tomado_por)
            })
            .collect();
        usuarios.sort_unstable();
        usuarios.dedup();
        Ok(self.equipo.nombres(c, empresa, &usuarios).await?)
    }
}
