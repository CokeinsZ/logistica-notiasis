use identidad::api::ErrorIdentidad;
use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo, ErrorPersistencia};

use crate::dominio::ErrorDominio;

/// Errores de los casos de uso de `empresas`.
#[derive(Debug, thiserror::Error)]
pub enum ErrorEmpresas {
    #[error("Solo los administradores de la empresa pueden hacer esto.")]
    SinPermiso,
    #[error("Solo el propietario de la empresa puede hacer esto.")]
    SoloPropietario,
    #[error("Revisa los datos.")]
    Datos(Vec<ErrorDeCampo>),
    #[error("{0}")]
    Dominio(#[from] ErrorDominio),
    #[error("Ya existe una empresa con ese nombre.")]
    NombreEmpresaRepetido,
    #[error("Ya existe una empresa con ese NIT.")]
    NitRepetido,
    #[error("Ya hay alguien con ese nombre en la empresa. Usa otro (p. ej. con el apellido).")]
    NombreVisibleRepetido,
    #[error("Ya existe un perfil con ese nombre.")]
    PerfilRepetido,
    #[error("Esa empresa no existe.")]
    EmpresaNoEncontrada,
    #[error("Esa persona no está en la empresa.")]
    MiembroNoEncontrado,
    #[error("Ese perfil no existe.")]
    PerfilNoEncontrado,
    #[error("La invitación no sirve: venció, se revocó o ya se usó. Pide una nueva.")]
    InvitacionInvalida,
    #[error("Ya perteneces a esta empresa.")]
    YaEsMiembro,
    #[error("Esa pausa ya no está: terminó o se canceló.")]
    PausaNoEncontrada,
    #[error("Alguien ya tiene una pausa a esa hora. Recarga y vuelve a intentar.")]
    PausaCruzada,
    /// El enlace de esa cuenta solo lo genera soporte (`notiasis enlace-acceso`): con él, quien lo pide se
    /// quedaría con una cuenta que vale más que esta empresa.
    #[error("{0}")]
    EnlaceNoPermitido(&'static str),
    #[error(transparent)]
    Identidad(ErrorIdentidad),
    #[error(transparent)]
    Persistencia(ErrorPersistencia),
}

impl From<ErrorPersistencia> for ErrorEmpresas {
    fn from(error: ErrorPersistencia) -> Self {
        match &error {
            ErrorPersistencia::Duplicado { restriccion } => match restriccion.as_str() {
                "empresa_nombre_uk" => Self::NombreEmpresaRepetido,
                "empresa_nit_uk" => Self::NitRepetido,
                "miembro_nombre_uk" => Self::NombreVisibleRepetido,
                "perfil_nombre_uk" => Self::PerfilRepetido,
                "miembro_pkey" => Self::YaEsMiembro,
                _ => Self::Persistencia(error),
            },
            ErrorPersistencia::Restriccion { restriccion } if restriccion == "pausa_sin_cruce_ex" => {
                Self::PausaCruzada
            }
            _ => Self::Persistencia(error),
        }
    }
}

impl From<ErrorIdentidad> for ErrorEmpresas {
    fn from(error: ErrorIdentidad) -> Self {
        match error {
            ErrorIdentidad::Persistencia(e) => e.into(),
            otro => Self::Identidad(otro),
        }
    }
}

impl ErrorEmpresas {
    pub(crate) fn de_campo(error: ErrorDeCampo) -> Self {
        Self::Datos(vec![error])
    }
}

impl ErrorDeAplicacion for ErrorEmpresas {
    fn categoria(&self) -> Categoria {
        match self {
            Self::SinPermiso | Self::SoloPropietario | Self::EnlaceNoPermitido(_) => Categoria::Prohibido,
            Self::Datos(_) => Categoria::Validacion,
            Self::Dominio(_)
            | Self::NombreEmpresaRepetido
            | Self::NitRepetido
            | Self::NombreVisibleRepetido
            | Self::PerfilRepetido
            | Self::YaEsMiembro
            | Self::PausaCruzada => Categoria::Conflicto,
            Self::EmpresaNoEncontrada
            | Self::MiembroNoEncontrado
            | Self::PerfilNoEncontrado
            | Self::InvitacionInvalida
            | Self::PausaNoEncontrada => Categoria::NoEncontrado,
            Self::Identidad(e) => e.categoria(),
            Self::Persistencia(e) => e.categoria(),
        }
    }

    fn codigo(&self) -> &'static str {
        match self {
            Self::SinPermiso => "sin_permiso",
            Self::SoloPropietario => "solo_propietario",
            Self::Datos(_) => "datos_invalidos",
            Self::Dominio(ErrorDominio::Propietario) => "propietario",
            Self::Dominio(ErrorDominio::Transicion(_)) => "estado_invalido",
            Self::NombreEmpresaRepetido => "nombre_empresa_repetido",
            Self::NitRepetido => "nit_repetido",
            Self::NombreVisibleRepetido => "nombre_visible_repetido",
            Self::PerfilRepetido => "perfil_repetido",
            Self::EmpresaNoEncontrada => "empresa_no_encontrada",
            Self::MiembroNoEncontrado => "miembro_no_encontrado",
            Self::PerfilNoEncontrado => "perfil_no_encontrado",
            Self::InvitacionInvalida => "invitacion_invalida",
            Self::YaEsMiembro => "ya_es_miembro",
            Self::PausaNoEncontrada => "pausa_no_encontrada",
            Self::PausaCruzada => "pausa_cruzada",
            Self::EnlaceNoPermitido(_) => "enlace_no_permitido",
            Self::Identidad(e) => e.codigo(),
            Self::Persistencia(e) => e.codigo(),
        }
    }

    fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
        match self {
            Self::Datos(errores) => errores.clone(),
            Self::NombreEmpresaRepetido => vec![ErrorDeCampo::nuevo("nombre", self.to_string())],
            Self::NitRepetido => vec![ErrorDeCampo::nuevo("nit", self.to_string())],
            Self::NombreVisibleRepetido => vec![ErrorDeCampo::nuevo("nombre_visible", self.to_string())],
            Self::PerfilRepetido => vec![ErrorDeCampo::nuevo("nombre", self.to_string())],
            Self::Identidad(e) => e.errores_de_campo(),
            _ => Vec::new(),
        }
    }
}
