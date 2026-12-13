//! Reglas de las cuentas (docs/diseno/acceso-y-empresas.md §1 y §2): usuario, nombre, contraseña
//! y los tiempos de sesiones, bloqueos y enlaces.

use std::collections::HashSet;
use std::sync::LazyLock;

use jiff::SignedDuration;
use nucleo::ErrorDeCampo;

/// 5 contraseñas equivocadas seguidas bloquean la cuenta 15 minutos.
pub(crate) const MAXIMO_INTENTOS: i16 = 5;
pub(crate) const DURACION_BLOQUEO: SignedDuration = SignedDuration::from_mins(15);
/// Intentos fallidos por IP en la ventana antes de responder 429 (al entrar y al cambiar la
/// contraseña).
pub(crate) const MAXIMO_FALLOS_POR_IP: usize = 20;
pub(crate) const MINUTOS_VENTANA_POR_IP: i64 = 15;
pub(crate) const VENTANA_FALLOS_POR_IP: std::time::Duration =
    std::time::Duration::from_secs(MINUTOS_VENTANA_POR_IP.unsigned_abs() * 60);

/// Una sesión vence tras 12 h sin uso, o 30 días con «Recordarme»; nunca dura más de 30 días.
pub(crate) const INACTIVIDAD: SignedDuration = SignedDuration::from_hours(12);
pub(crate) const INACTIVIDAD_RECORDARME: SignedDuration = SignedDuration::from_hours(24 * 30);
pub(crate) const DURACION_MAXIMA: SignedDuration = SignedDuration::from_hours(24 * 30);
/// El último uso se anota como mucho cada 5 minutos (menos escrituras).
pub(crate) const INTERVALO_TOQUE: SignedDuration = SignedDuration::from_mins(5);

/// Vigencia de los enlaces: activar la cuenta (72 h) o restablecer la contraseña (1 h).
pub(crate) const VIGENCIA_ACTIVACION: SignedDuration = SignedDuration::from_hours(72);
pub(crate) const VIGENCIA_RECUPERACION: SignedDuration = SignedDuration::from_hours(1);

/// Con lo que la persona entra: un nombre de usuario (3 a 30 de `a-z 0-9 . _ -`) o un correo,
/// siempre en minúsculas y sin espacios, como hoy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NombreDeUsuario(String);

impl NombreDeUsuario {
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDeCampo> {
        let limpio = texto.trim().to_lowercase();
        let simple = (3..=30).contains(&limpio.chars().count())
            && limpio
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c));
        if simple || es_correo(&limpio) {
            Ok(Self(limpio))
        } else {
            Err(ErrorDeCampo::nuevo(
                "usuario",
                "Usa de 3 a 30 letras, números, puntos o guiones (o un correo), sin espacios.",
            ))
        }
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

fn es_correo(texto: &str) -> bool {
    let Some((local, dominio)) = texto.split_once('@') else {
        return false;
    };
    let Some((nombre, tld)) = dominio.rsplit_once('.') else {
        return false;
    };
    texto.len() <= 120
        && !local.is_empty()
        && !nombre.is_empty()
        && tld.chars().count() >= 2
        && !texto.chars().any(char::is_whitespace)
        && !dominio.contains('@')
}

/// Nombre de la persona (2 a 80 caracteres, sin espacios de más).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NombrePersona(String);

impl NombrePersona {
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDeCampo> {
        let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        if (2..=80).contains(&limpio.chars().count()) {
            Ok(Self(limpio))
        } else {
            Err(ErrorDeCampo::nuevo(
                "nombre",
                "Escribe un nombre de 2 a 80 caracteres.",
            ))
        }
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Contraseñas comunes que cumplen la regla, en minúsculas y una por línea: las propias de aquí y las que cumplen
/// la regla entre el millón más común de dos listas de SecLists (ASVS 6.2.4 pide al menos las 3000 más comunes).
/// Las que no cumplen la regla ya las rechaza la regla. Se regenera con `backend/scripts/contrasenas-comunes.py`.
static COMUNES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| include_str!("contrasenas-comunes.txt").lines().collect());

/// Contraseña nueva que cumple la política (02/12/2026): 6 a 128 caracteres, con al menos una letra,
/// un número y un carácter especial; no común y sin el usuario. Lo corto se compensa con el bloqueo
/// por intentos (5 fallos → 15 minutos) y el límite por IP.
#[derive(Clone, PartialEq, Eq)]
pub struct ContrasenaNueva(String);

/// Largo mínimo de una contraseña.
pub const MINIMO_CONTRASENA: usize = 6;
/// La regla, como se le explica a la persona.
pub const AYUDA_CONTRASENA: &str =
    "Usa al menos 6 caracteres, con letras, números y un carácter especial (por ejemplo . - _ ! @ #).";

impl std::fmt::Debug for ContrasenaNueva {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ContrasenaNueva(***)")
    }
}

impl ContrasenaNueva {
    pub fn nueva(texto: &str, usuario: Option<&str>) -> Result<Self, ErrorDeCampo> {
        let largo = texto.chars().count();
        let minuscula = texto.to_lowercase();
        let campo = |mensaje: &str| Err(ErrorDeCampo::nuevo("contrasena", mensaje));
        if largo < MINIMO_CONTRASENA {
            return campo("Usa al menos 6 caracteres.");
        }
        if largo > 128 {
            return campo("Usa como máximo 128 caracteres.");
        }
        let letra = texto.chars().any(char::is_alphabetic);
        let numero = texto.chars().any(|c| c.is_ascii_digit());
        let especial = texto.chars().any(|c| !c.is_alphanumeric() && !c.is_whitespace());
        if !(letra && numero && especial) {
            return campo(AYUDA_CONTRASENA);
        }
        if COMUNES.contains(minuscula.as_str()) {
            return campo("Esa contraseña es muy común. Elige otra.");
        }
        // Con usuarios cortos («ana») solo se compara la igualdad: «banana split…» sí sirve.
        let contiene_usuario = usuario.is_some_and(|u| {
            let u = u.to_lowercase();
            minuscula == u || (u.chars().count() >= 4 && minuscula.contains(&u))
        });
        if contiene_usuario {
            return campo("La contraseña no puede contener tu usuario.");
        }
        Ok(Self(texto.to_owned()))
    }

    pub fn exponer(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_usuario_se_normaliza_como_hoy() {
        assert_eq!(
            NombreDeUsuario::nuevo("  Ana.Perez ").unwrap().como_texto(),
            "ana.perez"
        );
        assert_eq!(
            NombreDeUsuario::nuevo("Ana@Ejemplo.CO").unwrap().como_texto(),
            "ana@ejemplo.co"
        );
        assert!(NombreDeUsuario::nuevo("ab").is_err());
        assert!(NombreDeUsuario::nuevo("ana perez").is_err());
        assert!(NombreDeUsuario::nuevo("ana@ejemplo").is_err());
        assert!(NombreDeUsuario::nuevo(&"a".repeat(31)).is_err());
    }

    #[test]
    fn la_contrasena_cumple_la_politica() {
        for (texto, por_que) in [
            ("a1.b2", "menos de 6"),
            ("sololetras", "sin números ni especiales"),
            ("letras123", "sin especial"),
            ("letras.-!", "sin número"),
            ("123.456", "sin letras"),
            ("abc 123", "el espacio no cuenta como especial"),
            ("P@ssw0rd", "común sin importar mayúsculas"),
            ("1qaz!QAZ", "común en las listas públicas"),
            ("Colombia2026!", "común de aquí"),
        ] {
            assert!(ContrasenaNueva::nueva(texto, None).is_err(), "{texto}: {por_que}");
        }
        assert!(ContrasenaNueva::nueva("ana.perez-2026!", Some("ana.perez")).is_err());
        assert!(ContrasenaNueva::nueva(&"x1.".repeat(43), None).is_err());
        assert!(ContrasenaNueva::nueva("banana.1", Some("ana")).is_ok());
        assert!(ContrasenaNueva::nueva("ñandú#7", None).is_ok());
        let buena = ContrasenaNueva::nueva("cielo.1", Some("ana")).unwrap();
        assert_eq!(format!("{buena:?}"), "ContrasenaNueva(***)");
    }

    /// Una común que no cumpliera la regla (o con mayúsculas) nunca llegaría a compararse: la lista no serviría.
    /// ASVS 6.2.4 pide al menos las 3000 más comunes que cumplen la regla.
    #[test]
    fn cada_contrasena_comun_cumple_la_regla_y_se_rechaza_por_comun() {
        assert!(COMUNES.len() >= 3000, "{}", COMUNES.len());
        for comun in COMUNES.iter() {
            let error = ContrasenaNueva::nueva(comun, None).unwrap_err();
            assert_eq!(
                error.mensaje, "Esa contraseña es muy común. Elige otra.",
                "{comun}"
            );
        }
    }

    #[test]
    fn el_nombre_se_limpia() {
        assert_eq!(
            NombrePersona::nuevo("  Ana   Pérez ").unwrap().como_texto(),
            "Ana Pérez"
        );
        assert!(NombrePersona::nuevo("A").is_err());
    }
}
