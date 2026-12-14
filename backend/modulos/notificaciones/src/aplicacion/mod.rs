//! Casos de uso: los avisos de una persona (NOT-05) y las plantillas de WhatsApp de la empresa (NOT-01). Los
//! cambios en vivo (NOT-04) no pasan por aquí: la central de eventos (`infraestructura::oyente`) los reparte
//! directamente.

pub(crate) mod plantillas;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;

use std::fmt;
use std::sync::Arc;

use auditoria::api::Auditar;
use contratos::acceso::SesionActiva;
use nucleo::{
    Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia, IdEmpresa, Reloj, Transacciones,
};

use self::puertos::{AvisoLeido, RepositorioAvisos, RepositorioPlantillas};
use crate::api::Eventos;

pub(crate) const MODULO: &str = "notificaciones";

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorNotificaciones {
    #[error("Ese aviso no existe.")]
    AvisoNoEncontrado,
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Esa plantilla no existe.")]
    PlantillaNoEncontrada,
    #[error("Ya hay una plantilla con ese nombre.")]
    PlantillaRepetida,
    #[error("Ya hay 60 plantillas: borra o cambia alguna que no se use.")]
    DemasiadasPlantillas,
    #[error("Otra persona cambió esta plantilla mientras la editabas. Recarga y vuelve a intentar.")]
    Cambiado,
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

impl From<ErrorPersistencia> for ErrorNotificaciones {
    fn from(error: ErrorPersistencia) -> Self {
        match &error {
            ErrorPersistencia::Duplicado { restriccion } if restriccion == "plantilla_nombre_uk" => {
                Self::PlantillaRepetida
            }
            ErrorPersistencia::Restriccion { restriccion }
                if restriccion == "plantilla_producto_producto_fk" =>
            {
                Self::Datos(vec![ErrorDeCampo::nuevo(
                    "productos",
                    "Uno de los productos ya no está en el catálogo: recarga y vuelve a elegir.",
                )])
            }
            _ => Self::Persistencia(error),
        }
    }
}

impl ErrorDeAplicacion for ErrorNotificaciones {
    fn categoria(&self) -> Categoria {
        match self {
            Self::AvisoNoEncontrado | Self::PlantillaNoEncontrada => Categoria::NoEncontrado,
            Self::SinPermiso => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::PlantillaRepetida | Self::DemasiadasPlantillas | Self::Cambiado => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::AvisoNoEncontrado => "aviso_no_encontrado",
            Self::SinPermiso => "sin_permiso",
            Self::Datos(_) => "datos_invalidos",
            Self::PlantillaNoEncontrada => "plantilla_no_encontrada",
            Self::PlantillaRepetida => "plantilla_repetida",
            Self::DemasiadasPlantillas => "demasiadas_plantillas",
            Self::Cambiado => "registro_cambiado",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::PlantillaRepetida => vec![ErrorDeCampo::nuevo("nombre", self.to_string())],
            _ => Vec::new(),
        }
    }
}

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) avisos: Arc<dyn RepositorioAvisos<C>>,
    pub(crate) plantillas: Arc<dyn RepositorioPlantillas<C>>,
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
    /// NOT-05 · Mis avisos: los de la empresa con la que trabajo y los de plataforma; sin leer primero.
    pub(crate) async fn mis_avisos(
        &self,
        sesion: &SesionActiva,
        empresa: Option<IdEmpresa>,
    ) -> Result<Vec<AvisoLeido>, ErrorNotificaciones> {
        let mut contexto = self.transacciones.iniciar(sesion.alcance()).await?;
        let avisos = self
            .avisos
            .de(&mut contexto, sesion.usuario, empresa.map(IdEmpresa::valor))
            .await?;
        self.transacciones.confirmar(contexto).await?;
        Ok(avisos)
    }

    /// NOT-05 · Marcar un aviso propio como leído.
    pub(crate) async fn marcar_leido(
        &self,
        sesion: &SesionActiva,
        aviso: i64,
    ) -> Result<(), ErrorNotificaciones> {
        let mut contexto = self.transacciones.iniciar(sesion.alcance()).await?;
        let marcado = self
            .avisos
            .marcar_leido(&mut contexto, sesion.usuario, aviso, self.reloj.ahora())
            .await?;
        self.transacciones.confirmar(contexto).await?;
        if marcado {
            Ok(())
        } else {
            Err(ErrorNotificaciones::AvisoNoEncontrado)
        }
    }
}
