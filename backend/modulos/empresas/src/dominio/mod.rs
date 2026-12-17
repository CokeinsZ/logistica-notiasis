//! Reglas de empresas y miembros (docs/diseno/acceso-y-empresas.md §3 y §4): nombres, NIT, estados
//! y sus transiciones. El propietario no se bloquea, no cambia de rol ni sale.

use contratos::acceso::Rol;
use jiff::{SignedDuration, Timestamp};
use nucleo::{ErrorDeCampo, IdEmpresa, IdUsuario};

pub(crate) mod pausa;

/// Vigencia de las invitaciones personales (un uso) y del enlace abierto de la empresa.
pub(crate) const VIGENCIA_PERSONAL: SignedDuration = SignedDuration::from_hours(24 * 7);
pub(crate) const VIGENCIA_ABIERTA: SignedDuration = SignedDuration::from_hours(24 * 30);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorDominio {
    #[error("{0}")]
    Transicion(&'static str),
    #[error(
        "Al propietario no se le cambia el rol ni el estado, y no puede salir. Primero transfiere la propiedad."
    )]
    Propietario,
}

fn limpio(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Nombre de la empresa (2 a 80).
pub(crate) fn nombre_empresa(texto: &str) -> Result<String, ErrorDeCampo> {
    let nombre = limpio(texto);
    if (2..=80).contains(&nombre.chars().count()) {
        Ok(nombre)
    } else {
        Err(ErrorDeCampo::nuevo(
            "nombre",
            "Escribe el nombre de la empresa (2 a 80 caracteres).",
        ))
    }
}

/// NIT opcional: solo dígitos (6 a 12) y el dígito de verificación (`900123456-7`).
pub(crate) fn nit(texto: Option<&str>) -> Result<Option<String>, ErrorDeCampo> {
    let Some(texto) = texto.map(|t| t.replace(['.', ' '], "")).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let (numero, verificacion) = match texto.split_once('-') {
        Some((n, v)) => (n, Some(v)),
        None => (texto.as_str(), None),
    };
    let numero_valido = (6..=12).contains(&numero.len()) && numero.bytes().all(|b| b.is_ascii_digit());
    let verificacion_valida =
        verificacion.is_none_or(|v| v.len() == 1 && v.bytes().all(|b| b.is_ascii_digit()));
    if numero_valido && verificacion_valida {
        Ok(Some(texto))
    } else {
        Err(ErrorDeCampo::nuevo(
            "nit",
            "El NIT son de 6 a 12 dígitos, con el de verificación opcional (900123456-7).",
        ))
    }
}

/// Motivo para inhabilitar una empresa (3 a 500), p. ej. «Falta de pago».
pub(crate) fn motivo_suspension(texto: &str) -> Result<String, ErrorDeCampo> {
    let motivo = limpio(texto);
    if (3..=500).contains(&motivo.chars().count()) {
        Ok(motivo)
    } else {
        Err(ErrorDeCampo::nuevo(
            "motivo",
            "Escribe el motivo (3 a 500 caracteres).",
        ))
    }
}

/// Nombre visible de un miembro dentro de la empresa (2 a 60; único en la empresa).
pub(crate) fn nombre_visible(texto: &str) -> Result<String, ErrorDeCampo> {
    let nombre = limpio(texto);
    if (2..=60).contains(&nombre.chars().count()) {
        Ok(nombre)
    } else {
        Err(ErrorDeCampo::nuevo(
            "nombre_visible",
            "Escribe un nombre de 2 a 60 caracteres.",
        ))
    }
}

/// Nombre de un perfil de permisos (2 a 40).
pub(crate) fn nombre_perfil(texto: &str) -> Result<String, ErrorDeCampo> {
    let nombre = limpio(texto);
    if (2..=40).contains(&nombre.chars().count()) {
        Ok(nombre)
    } else {
        Err(ErrorDeCampo::nuevo(
            "nombre",
            "Escribe un nombre de 2 a 40 caracteres.",
        ))
    }
}

macro_rules! estados {
    ($(#[$doc:meta])* $nombre:ident { $($variante:ident => $clave:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $nombre { $($variante),+ }

        impl $nombre {
            pub const fn clave(self) -> &'static str {
                match self { $(Self::$variante => $clave),+ }
            }

            pub fn desde_clave(clave: &str) -> Option<Self> {
                match clave { $($clave => Some(Self::$variante),)+ _ => None }
            }
        }
    };
}

estados!(
    /// Estado de una empresa. Solo en una activa alguien puede trabajar. `pendiente` quedó sin uso
    /// el 02/12/2026, cuando se quitó el registro público: solo un superadministrador crea empresas.
    EstadoEmpresa { Pendiente => "pendiente", Activa => "activa", Suspendida => "suspendida", Cerrada => "cerrada" }
);
estados!(
    /// Estado de un miembro.
    EstadoMiembro { Pendiente => "pendiente", Activo => "activo", Bloqueado => "bloqueado", Retirado => "retirado" }
);
estados!(
    /// Invitación personal (un uso, entra activa) o enlace abierto (queda pendiente).
    TipoInvitacion { Personal => "personal", Abierta => "abierta" }
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Empresa {
    pub(crate) id: IdEmpresa,
    pub(crate) nombre: String,
    pub(crate) nit: Option<String>,
    pub(crate) estado: EstadoEmpresa,
    pub(crate) aprobada_por: Option<IdUsuario>,
    pub(crate) aprobada_en: Option<Timestamp>,
    pub(crate) suspendida_en: Option<Timestamp>,
    pub(crate) motivo_suspension: Option<String>,
    pub(crate) creado_en: Timestamp,
}

impl Empresa {
    pub(crate) fn suspender(&mut self, motivo: String, ahora: Timestamp) -> Result<(), ErrorDominio> {
        if self.estado != EstadoEmpresa::Activa {
            return Err(ErrorDominio::Transicion("Solo se inhabilita una empresa activa."));
        }
        self.estado = EstadoEmpresa::Suspendida;
        self.suspendida_en = Some(ahora);
        self.motivo_suspension = Some(motivo);
        Ok(())
    }

    pub(crate) fn reactivar(&mut self) -> Result<(), ErrorDominio> {
        if self.estado != EstadoEmpresa::Suspendida {
            return Err(ErrorDominio::Transicion(
                "Solo se habilita una empresa inhabilitada.",
            ));
        }
        self.estado = EstadoEmpresa::Activa;
        self.suspendida_en = None;
        self.motivo_suspension = None;
        Ok(())
    }

    pub(crate) fn cerrar(&mut self) -> Result<(), ErrorDominio> {
        if self.estado == EstadoEmpresa::Cerrada {
            return Err(ErrorDominio::Transicion("La empresa ya está cerrada."));
        }
        self.estado = EstadoEmpresa::Cerrada;
        self.suspendida_en = None;
        self.motivo_suspension = None;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Miembro {
    pub(crate) empresa: IdEmpresa,
    pub(crate) usuario: IdUsuario,
    pub(crate) nombre_visible: String,
    pub(crate) rol: Rol,
    pub(crate) estado: EstadoMiembro,
    pub(crate) es_propietario: bool,
    pub(crate) invitado_por: Option<IdUsuario>,
    pub(crate) aprobado_por: Option<IdUsuario>,
    pub(crate) aprobado_en: Option<Timestamp>,
    pub(crate) ultimo_acceso_en: Option<Timestamp>,
    pub(crate) creado_en: Timestamp,
}

impl Miembro {
    fn tocable(&self) -> Result<(), ErrorDominio> {
        if self.es_propietario {
            Err(ErrorDominio::Propietario)
        } else {
            Ok(())
        }
    }

    /// Pendiente → activo (CU-07).
    pub(crate) fn aprobar(&mut self, por: IdUsuario, ahora: Timestamp) -> Result<(), ErrorDominio> {
        if self.estado != EstadoMiembro::Pendiente {
            return Err(ErrorDominio::Transicion("Solo se aprueba a alguien pendiente."));
        }
        self.estado = EstadoMiembro::Activo;
        self.aprobado_por = Some(por);
        self.aprobado_en = Some(ahora);
        Ok(())
    }

    /// Activo o pendiente → bloqueado (CU-08). El propietario no se bloquea.
    pub(crate) fn bloquear(&mut self) -> Result<(), ErrorDominio> {
        self.tocable()?;
        if !matches!(self.estado, EstadoMiembro::Activo | EstadoMiembro::Pendiente) {
            return Err(ErrorDominio::Transicion(
                "Solo se bloquea a alguien activo o pendiente.",
            ));
        }
        self.estado = EstadoMiembro::Bloqueado;
        Ok(())
    }

    /// Bloqueado → activo (CU-08).
    pub(crate) fn reactivar(&mut self, por: IdUsuario, ahora: Timestamp) -> Result<(), ErrorDominio> {
        if self.estado != EstadoMiembro::Bloqueado {
            return Err(ErrorDominio::Transicion("Solo se reactiva a alguien bloqueado."));
        }
        self.estado = EstadoMiembro::Activo;
        if self.aprobado_por.is_none() {
            self.aprobado_por = Some(por);
            self.aprobado_en = Some(ahora);
        }
        Ok(())
    }

    /// Administrador ⇄ confirmador (CU-09). El propietario siempre es administrador.
    pub(crate) fn cambiar_rol(&mut self, rol: Rol) -> Result<(), ErrorDominio> {
        self.tocable()?;
        self.rol = rol;
        Ok(())
    }

    /// Salir de la empresa (EMP-18). El propietario primero transfiere la propiedad.
    pub(crate) fn retirar(&mut self) -> Result<(), ErrorDominio> {
        self.tocable()?;
        if self.estado == EstadoMiembro::Retirado {
            return Err(ErrorDominio::Transicion("Ya saliste de esta empresa."));
        }
        self.estado = EstadoMiembro::Retirado;
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn ahora() -> Timestamp {
        "2026-12-01T15:00:00Z".parse().unwrap()
    }

    fn miembro(propietario: bool, estado: EstadoMiembro) -> Miembro {
        Miembro {
            empresa: IdEmpresa::nuevo(1),
            usuario: IdUsuario::nuevo(2),
            nombre_visible: "Ana".into(),
            rol: if propietario {
                Rol::Administrador
            } else {
                Rol::Confirmador
            },
            estado,
            es_propietario: propietario,
            invitado_por: None,
            aprobado_por: None,
            aprobado_en: None,
            ultimo_acceso_en: None,
            creado_en: ahora(),
        }
    }

    #[test]
    fn el_nit_admite_puntos_y_digito_de_verificacion() {
        assert_eq!(
            nit(Some("900.123.456-7")).unwrap().as_deref(),
            Some("900123456-7")
        );
        assert_eq!(nit(Some("  ")).unwrap(), None);
        assert!(nit(Some("12345")).is_err());
        assert!(nit(Some("900123456-77")).is_err());
    }

    #[test]
    fn al_propietario_no_se_le_toca() {
        let mut propietario = miembro(true, EstadoMiembro::Activo);
        assert_eq!(propietario.bloquear(), Err(ErrorDominio::Propietario));
        assert_eq!(
            propietario.cambiar_rol(Rol::Confirmador),
            Err(ErrorDominio::Propietario)
        );
        assert_eq!(propietario.retirar(), Err(ErrorDominio::Propietario));
    }

    #[test]
    fn un_miembro_pasa_por_sus_estados() {
        let mut m = miembro(false, EstadoMiembro::Pendiente);
        m.aprobar(IdUsuario::nuevo(9), ahora()).unwrap();
        assert!(m.aprobar(IdUsuario::nuevo(9), ahora()).is_err());
        m.bloquear().unwrap();
        m.reactivar(IdUsuario::nuevo(9), ahora()).unwrap();
        assert_eq!(m.estado, EstadoMiembro::Activo);
        m.retirar().unwrap();
        assert!(m.retirar().is_err());
    }

    #[test]
    fn una_empresa_pasa_por_sus_estados() {
        let mut e = Empresa {
            id: IdEmpresa::nuevo(1),
            nombre: "Notiasis".into(),
            nit: None,
            estado: EstadoEmpresa::Activa,
            aprobada_por: None,
            aprobada_en: None,
            suspendida_en: None,
            motivo_suspension: None,
            creado_en: ahora(),
        };
        assert!(e.reactivar().is_err());
        e.suspender("Falta de pago".into(), ahora()).unwrap();
        assert!(e.suspender("otra vez".into(), ahora()).is_err());
        assert!(e.suspendida_en.is_some());
        e.reactivar().unwrap();
        // Habilitada de nuevo, el motivo ya no aplica (queda en la auditoría).
        assert_eq!((e.suspendida_en, e.motivo_suspension.as_deref()), (None, None));
        e.suspender("Otra vez sin pago".into(), ahora()).unwrap();
        e.cerrar().unwrap();
        assert!(e.cerrar().is_err());
        assert_eq!((e.suspendida_en, e.motivo_suspension.as_deref()), (None, None));
    }

    #[test]
    fn el_motivo_de_inhabilitar_se_limpia_y_se_valida() {
        assert_eq!(motivo_suspension("  Falta   de pago ").unwrap(), "Falta de pago");
        assert!(motivo_suspension(" no ").is_err());
        assert!(motivo_suspension(&"x".repeat(501)).is_err());
    }
}
