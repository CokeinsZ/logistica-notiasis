//! Errores de los casos de uso de `dropi`, con su categoría y su código estable para la API.

use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorDropi {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Esa cuenta de Dropi no existe.")]
    CuentaNoEncontrada,
    #[error("Ese pedido no existe o no es de una cuenta de Dropi.")]
    PedidoNoEncontrado,
    #[error("La empresa no tiene cuentas de Dropi activas.")]
    SinCuentas,
    #[error("Ya hay una cuenta de Dropi con ese nombre.")]
    NombreRepetido,
    #[error("{0}")]
    CuentaDetenida(String),
    #[error("Otra persona cambió este registro mientras lo editabas. Recarga y vuelve a intentar.")]
    Cambiado,
    #[error("No se pudo cifrar el token. Avísale al equipo de la plataforma.")]
    Cifrado,
    #[error(transparent)]
    Persistencia(#[from] ErrorPersistencia),
}

impl ErrorDeAplicacion for ErrorDropi {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::CuentaNoEncontrada | Self::PedidoNoEncontrado => Categoria::NoEncontrado,
            Self::SinCuentas | Self::NombreRepetido | Self::CuentaDetenida(_) | Self::Cambiado => {
                Categoria::Conflicto
            }
            Self::Cifrado => Categoria::Interno,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::Datos(_) => "datos_invalidos",
            Self::CuentaNoEncontrada => "cuenta_no_encontrada",
            Self::PedidoNoEncontrado => "pedido_no_encontrado",
            Self::SinCuentas => "sin_cuentas_dropi",
            Self::NombreRepetido => "nombre_repetido",
            Self::CuentaDetenida(_) => "cuenta_detenida",
            Self::Cambiado => "registro_cambiado",
            Self::Cifrado => "error_interno",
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
