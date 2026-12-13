use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

/// Errores de los casos de uso del módulo.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorClientes {
    #[error("No tienes permiso para esto. Pídeselo al administrador.")]
    SinPermiso,
    #[error("Solo quien puso la marca o un administrador la puede quitar.")]
    MarcaAjena,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Ese cliente no existe.")]
    ClienteNoEncontrado,
    #[error("Esa marca no existe o ya se quitó.")]
    MarcaNoEncontrada,
    #[error("El cliente ya tiene esa marca.")]
    MarcaRepetida,
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

impl From<ErrorPersistencia> for ErrorClientes {
    fn from(error: ErrorPersistencia) -> Self {
        match &error {
            ErrorPersistencia::Duplicado { restriccion } if restriccion == "marca_vigente_uk" => {
                Self::MarcaRepetida
            }
            _ => Self::Persistencia(error),
        }
    }
}

impl ErrorDeAplicacion for ErrorClientes {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso | Self::MarcaAjena => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::ClienteNoEncontrado | Self::MarcaNoEncontrada => Categoria::NoEncontrado,
            Self::MarcaRepetida => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::MarcaAjena => "marca_ajena",
            Self::Datos(_) => "datos_invalidos",
            Self::ClienteNoEncontrado => "cliente_no_encontrado",
            Self::MarcaNoEncontrada => "marca_no_encontrada",
            Self::MarcaRepetida => "marca_repetida",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::MarcaRepetida => vec![ErrorDeCampo::nuevo("tipo", self.to_string())],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_marca_repetida_es_un_conflicto_del_tipo() {
        let error = ErrorClientes::from(ErrorPersistencia::Duplicado {
            restriccion: "marca_vigente_uk".into(),
        });
        assert_eq!(error.codigo(), "marca_repetida");
        assert_eq!(error.categoria(), Categoria::Conflicto);
        assert_eq!(error.errores_de_campo()[0].campo, "tipo");
        let otro = ErrorClientes::from(ErrorPersistencia::Duplicado {
            restriccion: "cliente_telefono_uk".into(),
        });
        assert!(matches!(otro, ErrorClientes::Persistencia(_)));
    }
}
