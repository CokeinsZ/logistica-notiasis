//! Casos de uso: ver los ajustes (cualquier miembro) y cambiarlos (administradores, con
//! concurrencia optimista: si otra persona los cambió antes, 409).

pub(crate) mod puertos;

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::ActorDeEmpresa;
use notificaciones::api::{Evento, Eventos};
use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia, Transacciones};

use self::puertos::{AjustesGuardados, RepositorioAjustes};
use crate::dominio::Ajustes;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorConfiguracion {
    #[error("Solo los administradores cambian los ajustes.")]
    SinPermiso,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Otra persona cambió los ajustes mientras los editabas. Recarga y vuelve a intentar.")]
    Conflicto,
    #[error(transparent)]
    Persistencia(#[from] ErrorPersistencia),
}

impl ErrorDeAplicacion for ErrorConfiguracion {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::Conflicto => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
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

pub(crate) struct CasosDeUso<C: Send> {
    transacciones: Arc<dyn Transacciones<C>>,
    repositorio: Arc<dyn RepositorioAjustes<C>>,
    auditoria: Arc<dyn Auditar<C>>,
    eventos: Arc<dyn Eventos<C>>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

impl<C: Send> CasosDeUso<C> {
    pub(crate) fn nuevos(
        transacciones: Arc<dyn Transacciones<C>>,
        repositorio: Arc<dyn RepositorioAjustes<C>>,
        auditoria: Arc<dyn Auditar<C>>,
        eventos: Arc<dyn Eventos<C>>,
    ) -> Self {
        Self {
            transacciones,
            repositorio,
            auditoria,
            eventos,
        }
    }

    /// CFG-01 · Los ajustes de la empresa (los de siempre si nunca se cambiaron).
    pub(crate) async fn obtener(
        &self,
        actor: &ActorDeEmpresa,
    ) -> Result<AjustesGuardados, ErrorConfiguracion> {
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let ajustes = self
            .repositorio
            .obtener(&mut c, actor.empresa)
            .await?
            .unwrap_or_else(|| AjustesGuardados {
                ajustes: Ajustes::default(),
                version: 0,
            });
        self.transacciones.confirmar(c).await?;
        Ok(ajustes)
    }

    /// CFG-01 · Cambiar los ajustes. `version` es la que se leyó: si cambió, 409.
    pub(crate) async fn cambiar(
        &self,
        actor: &ActorDeEmpresa,
        ajustes: Ajustes,
        version: i32,
        ip: IpAddr,
    ) -> Result<AjustesGuardados, ErrorConfiguracion> {
        if !actor.es_administrador() {
            return Err(ErrorConfiguracion::SinPermiso);
        }
        let errores = ajustes.validar();
        if !errores.is_empty() {
            return Err(ErrorConfiguracion::Datos(errores));
        }
        let mut c = self.transacciones.iniciar(actor.alcance()).await?;
        let antes = self.repositorio.obtener(&mut c, actor.empresa).await?;
        // Sin fila, lo leído tuvo que ser la versión 0 (los valores por defecto): otra versión no se leyó aquí.
        if antes.is_none() && version != 0 {
            return Err(ErrorConfiguracion::Conflicto);
        }
        let guardados = self
            .repositorio
            .guardar(&mut c, actor.empresa, &ajustes, version, actor.usuario)
            .await?
            .ok_or(ErrorConfiguracion::Conflicto)?;
        self.auditoria
            .registrar(
                &mut c,
                EntradaAuditoria::nueva("configuracion", "ajustes.cambiados", "ajustes", actor.empresa)
                    .en_empresa(actor.empresa)
                    .por(actor.usuario)
                    .desde(ip)
                    .antes(serde_json::to_value(antes.map(|a| a.ajustes)).unwrap_or_default())
                    .despues(serde_json::to_value(&guardados.ajustes).unwrap_or_default()),
            )
            .await?;
        self.eventos
            .publicar(
                &mut c,
                Evento {
                    empresa: Some(actor.empresa.valor()),
                    tema: "configuracion",
                },
            )
            .await?;
        self.transacciones.confirmar(c).await?;
        Ok(guardados)
    }
}
