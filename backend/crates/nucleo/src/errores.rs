//! Errores compartidos.
//!
//! Cada módulo define sus errores con `thiserror` e implementa [`ErrorDeAplicacion`]: la capa
//! HTTP (en `plataforma`) los traduce a respuestas sin que el dominio conozca HTTP.

use serde::Serialize;

/// Categoría de un error, independiente del transporte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Categoria {
    Validacion,
    NoAutenticado,
    Prohibido,
    NoEncontrado,
    Conflicto,
    DemasiadosIntentos,
    NoDisponible,
    Interno,
}

/// Error de un campo, para mostrarlo junto al campo en la pantalla.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorDeCampo {
    pub campo: String,
    pub mensaje: String,
}

impl ErrorDeCampo {
    pub fn nuevo(campo: impl Into<String>, mensaje: impl Into<String>) -> Self {
        Self {
            campo: campo.into(),
            mensaje: mensaje.into(),
        }
    }
}

/// Error que puede salir de un caso de uso: un código estable (p. ej. `nombre_repetido`) que usa
/// el frontend y un mensaje (`Display`) pensado para la persona.
pub trait ErrorDeAplicacion: std::error::Error + Send + Sync + 'static {
    fn categoria(&self) -> Categoria;

    fn codigo(&self) -> &'static str;

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        Vec::new()
    }
}

/// Fallo al leer o escribir datos. Conserva el nombre de la restricción violada para que el
/// caso de uso decida qué decirle a la persona (p. ej. `transportadora_nombre_uk` → «ya existe»).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorPersistencia {
    #[error("se viola la restricción única {restriccion}")]
    Duplicado { restriccion: String },
    #[error("se viola la restricción {restriccion}")]
    Restriccion { restriccion: String },
    #[error("la fila no pertenece a la empresa de la transacción")]
    FueraDeAlcance,
    #[error("Otra persona hizo un cambio al mismo tiempo. Intenta de nuevo.")]
    Concurrencia,
    #[error("El servicio no está disponible en este momento. Intenta de nuevo en un minuto.")]
    NoDisponible,
    #[error("error de base de datos: {0}")]
    Otro(String),
}

/// Un error de persistencia que el caso de uso no tradujo: la base no responde (503), un choque
/// de concurrencia que se puede reintentar (409) o un error interno.
impl ErrorDeAplicacion for ErrorPersistencia {
    fn categoria(&self) -> Categoria {
        match self {
            Self::NoDisponible => Categoria::NoDisponible,
            Self::Concurrencia => Categoria::Conflicto,
            Self::Duplicado { .. } | Self::Restriccion { .. } | Self::FueraDeAlcance | Self::Otro(_) => {
                Categoria::Interno
            }
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::NoDisponible => "no_disponible",
            Self::Concurrencia => "conflicto_concurrencia",
            Self::Duplicado { .. } | Self::Restriccion { .. } | Self::FueraDeAlcance | Self::Otro(_) => {
                "error_interno"
            }
        }
    }
}
