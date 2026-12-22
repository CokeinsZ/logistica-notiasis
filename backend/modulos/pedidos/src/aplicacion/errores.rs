//! Errores de los casos de uso de `pedidos`, con su categoría y su código estable para la API.

use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorPedidos {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Ese pedido no existe.")]
    PedidoNoEncontrado,
    #[error("Ese estado no existe.")]
    EstadoNoEncontrado,
    #[error("Ese motivo de novedad no existe.")]
    MotivoNoEncontrado,
    #[error("Ya hay un motivo de novedad con ese nombre.")]
    MotivoRepetido,
    #[error("Otra persona cambió este registro mientras lo editabas. Recarga y vuelve a intentar.")]
    Cambiado,
    #[error(
        "Son {pedidos} pedidos: se pueden descargar hasta {limite} a la vez. Escoge menos días o menos grupos."
    )]
    DemasiadosPedidos { pedidos: u32, limite: u32 },
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

impl From<ErrorPersistencia> for ErrorPedidos {
    fn from(error: ErrorPersistencia) -> Self {
        match &error {
            ErrorPersistencia::Duplicado { restriccion } if restriccion == "motivo_novedad_nombre_uk" => {
                Self::MotivoRepetido
            }
            _ => Self::Persistencia(error),
        }
    }
}

impl ErrorDeAplicacion for ErrorPedidos {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso => Categoria::Prohibido,
            Self::Datos(_) | Self::DemasiadosPedidos { .. } => Categoria::Validacion,
            Self::PedidoNoEncontrado | Self::EstadoNoEncontrado | Self::MotivoNoEncontrado => {
                Categoria::NoEncontrado
            }
            Self::Cambiado | Self::MotivoRepetido => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::Datos(_) => "datos_invalidos",
            Self::PedidoNoEncontrado => "pedido_no_encontrado",
            Self::EstadoNoEncontrado => "estado_no_encontrado",
            Self::MotivoNoEncontrado => "motivo_no_encontrado",
            Self::MotivoRepetido => "motivo_repetido",
            Self::Cambiado => "registro_cambiado",
            Self::DemasiadosPedidos { .. } => "demasiados_pedidos",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::MotivoRepetido => vec![ErrorDeCampo::nuevo("nombre", self.to_string())],
            _ => Vec::new(),
        }
    }
}
