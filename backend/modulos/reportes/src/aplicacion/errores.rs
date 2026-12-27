//! Errores de los casos de uso de `reportes`, con su categoría y su código estable para la API.

use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorReportes {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("No hay pedidos confirmados de ese producto en el periodo.")]
    ProductoNoEncontrado,
    #[error("Esa tienda no existe.")]
    TiendaNoEncontrada,
    #[error("Otra persona cambió estos costos mientras los editabas. Recarga y vuelve a intentar.")]
    Cambiado,
    #[error(transparent)]
    Persistencia(#[from] ErrorPersistencia),
}

impl From<ErrorDeCampo> for ErrorReportes {
    fn from(error: ErrorDeCampo) -> Self {
        Self::Datos(vec![error])
    }
}

impl ErrorDeAplicacion for ErrorReportes {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::ProductoNoEncontrado | Self::TiendaNoEncontrada => Categoria::NoEncontrado,
            Self::Cambiado => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::Datos(_) => "datos_invalidos",
            Self::ProductoNoEncontrado => "producto_no_encontrado",
            Self::TiendaNoEncontrada => "tienda_no_encontrada",
            Self::Cambiado => "registro_cambiado",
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
