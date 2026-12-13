use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

/// Errores de los casos de uso de `identidad`.
#[derive(Debug, thiserror::Error)]
pub enum ErrorIdentidad {
    #[error("Usuario o contraseña incorrectos.")]
    CredencialesInvalidas,
    #[error("Demasiados intentos. Intenta de nuevo en {}.", en_minutos(*.minutos))]
    DemasiadosIntentos { minutos: i64 },
    #[error("Tu cuenta está bloqueada. Habla con quien administra la plataforma.")]
    CuentaBloqueada,
    #[error("Tu sesión terminó. Vuelve a entrar.")]
    SesionInvalida,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("El enlace no sirve: ya se usó o venció. Pide uno nuevo.")]
    EnlaceInvalido,
    #[error("Ese usuario ya existe. Elige otro.")]
    UsuarioRepetido,
    #[error("La cuenta no existe.")]
    CuentaNoEncontrada,
    #[error("Esa sesión no existe o ya se cerró.")]
    SesionNoEncontrada,
    #[error("No se pudo calcular la huella de la contraseña: {0}")]
    Seguridad(#[from] plataforma::seguridad::ErrorSeguridad),
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

fn en_minutos(minutos: i64) -> String {
    if minutos == 1 {
        "1 minuto".into()
    } else {
        format!("{minutos} minutos")
    }
}

impl From<ErrorPersistencia> for ErrorIdentidad {
    fn from(error: ErrorPersistencia) -> Self {
        match &error {
            ErrorPersistencia::Duplicado { restriccion } if restriccion == "usuario_usuario_uk" => {
                Self::UsuarioRepetido
            }
            _ => Self::Persistencia(error),
        }
    }
}

impl ErrorIdentidad {
    pub(crate) fn de_campo(error: ErrorDeCampo) -> Self {
        Self::Datos(vec![error])
    }
}

impl ErrorDeAplicacion for ErrorIdentidad {
    fn categoria(&self) -> Categoria {
        match self {
            Self::CredencialesInvalidas | Self::SesionInvalida => Categoria::NoAutenticado,
            Self::DemasiadosIntentos { .. } => Categoria::DemasiadosIntentos,
            Self::CuentaBloqueada => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::EnlaceInvalido | Self::CuentaNoEncontrada | Self::SesionNoEncontrada => {
                Categoria::NoEncontrado
            }
            Self::UsuarioRepetido => Categoria::Conflicto,
            Self::Seguridad(_) => Categoria::Interno,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::CredencialesInvalidas => "credenciales_invalidas",
            Self::DemasiadosIntentos { .. } => "demasiados_intentos",
            Self::CuentaBloqueada => "cuenta_bloqueada",
            Self::SesionInvalida => "sesion_requerida",
            Self::Datos(_) => "datos_invalidos",
            Self::EnlaceInvalido => "enlace_invalido",
            Self::UsuarioRepetido => "usuario_repetido",
            Self::CuentaNoEncontrada => "cuenta_no_encontrada",
            Self::SesionNoEncontrada => "sesion_no_encontrada",
            Self::Seguridad(_) => "error_interno",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::UsuarioRepetido => vec![ErrorDeCampo::nuevo(
                "usuario",
                "Ese usuario ya existe. Elige otro.",
            )],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_minutos_de_espera_se_escriben_bien() {
        assert_eq!(
            ErrorIdentidad::DemasiadosIntentos { minutos: 1 }.to_string(),
            "Demasiados intentos. Intenta de nuevo en 1 minuto."
        );
        assert_eq!(
            ErrorIdentidad::DemasiadosIntentos { minutos: 15 }.to_string(),
            "Demasiados intentos. Intenta de nuevo en 15 minutos."
        );
    }
}
