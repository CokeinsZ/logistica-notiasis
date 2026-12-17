use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

/// Errores de los casos de uso del módulo.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ErrorEnvios {
    #[error("No tienes permiso para editar transportadoras y oficinas. Pídeselo al administrador.")]
    SinPermiso,
    #[error("No tienes permiso para descargar listas. Pídeselo al administrador.")]
    SinPermisoParaDescargar,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("Esa recomendación no existe o ya se borró.")]
    RecomendacionNoEncontrada,
    #[error("Esa oficina no existe.")]
    OficinaNoEncontrada,
    #[error("Esa propuesta ya no está: se descartó o se agregó como oficina.")]
    PropuestaNoEncontrada,
    #[error("Esa transportadora no existe.")]
    TransportadoraNoEncontrada,
    #[error("Ese alias no existe.")]
    AliasNoEncontrado,
    #[error(
        "Esa ciudad ya tiene una recomendación (quizás escrita de otra forma). Edítala en lugar de agregar otra."
    )]
    CiudadRepetida,
    #[error("Esa oficina ya está en la lista.")]
    OficinaRepetida,
    #[error("Ya hay una transportadora con ese nombre en ese país.")]
    TransportadoraRepetida,
    #[error("Estos alias ya son de otra transportadora: {}.", .0.join(", "))]
    AliasRepetidos(Vec<String>),
    #[error("Otra persona cambió este registro mientras lo editabas. Recarga y vuelve a intentar.")]
    Cambiado,
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

impl From<ErrorPersistencia> for ErrorEnvios {
    fn from(error: ErrorPersistencia) -> Self {
        match &error {
            ErrorPersistencia::Duplicado { restriccion } => match restriccion.as_str() {
                "recomendacion_ciudad_uk" | "recomendacion_municipio_uk" => Self::CiudadRepetida,
                "oficina_uk" => Self::OficinaRepetida,
                "transportadora_nombre_uk" => Self::TransportadoraRepetida,
                _ => Self::Persistencia(error),
            },
            _ => Self::Persistencia(error),
        }
    }
}

impl ErrorEnvios {
    pub(crate) fn de_campo(error: ErrorDeCampo) -> Self {
        Self::Datos(vec![error])
    }
}

impl ErrorDeAplicacion for ErrorEnvios {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso | Self::SinPermisoParaDescargar => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::RecomendacionNoEncontrada
            | Self::OficinaNoEncontrada
            | Self::PropuestaNoEncontrada
            | Self::TransportadoraNoEncontrada
            | Self::AliasNoEncontrado => Categoria::NoEncontrado,
            Self::CiudadRepetida
            | Self::OficinaRepetida
            | Self::TransportadoraRepetida
            | Self::AliasRepetidos(_)
            | Self::Cambiado => Categoria::Conflicto,
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso | Self::SinPermisoParaDescargar => "sin_permiso",
            Self::Datos(_) => "datos_invalidos",
            Self::RecomendacionNoEncontrada => "recomendacion_no_encontrada",
            Self::OficinaNoEncontrada => "oficina_no_encontrada",
            Self::PropuestaNoEncontrada => "propuesta_no_encontrada",
            Self::TransportadoraNoEncontrada => "transportadora_no_encontrada",
            Self::AliasNoEncontrado => "alias_no_encontrado",
            Self::CiudadRepetida => "ciudad_repetida",
            Self::OficinaRepetida => "oficina_repetida",
            Self::TransportadoraRepetida => "transportadora_repetida",
            Self::AliasRepetidos(_) => "alias_repetido",
            Self::Cambiado => "registro_cambiado",
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        let campo = |campo: &str| vec![ErrorDeCampo::nuevo(campo, self.to_string())];
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::CiudadRepetida => campo("ciudad"),
            Self::OficinaRepetida => campo("direccion"),
            Self::TransportadoraRepetida => campo("nombre"),
            Self::AliasRepetidos(_) => campo("alias"),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn duplicado(restriccion: &str) -> ErrorEnvios {
        ErrorPersistencia::Duplicado {
            restriccion: restriccion.into(),
        }
        .into()
    }

    #[test]
    fn cada_restriccion_unica_tiene_su_error_y_su_campo() {
        for (restriccion, codigo, campo) in [
            ("recomendacion_ciudad_uk", "ciudad_repetida", "ciudad"),
            ("recomendacion_municipio_uk", "ciudad_repetida", "ciudad"),
            ("oficina_uk", "oficina_repetida", "direccion"),
            ("transportadora_nombre_uk", "transportadora_repetida", "nombre"),
        ] {
            let error = duplicado(restriccion);
            assert_eq!(error.codigo(), codigo);
            assert_eq!(error.categoria(), Categoria::Conflicto);
            assert_eq!(error.errores_de_campo()[0].campo, campo);
        }
        assert_eq!(duplicado("otra_uk").codigo(), "error_interno");
    }

    #[test]
    fn los_alias_repetidos_se_nombran() {
        let error = ErrorEnvios::AliasRepetidos(vec!["envia".into(), "tcc".into()]);
        assert_eq!(
            error.to_string(),
            "Estos alias ya son de otra transportadora: envia, tcc."
        );
    }
}
