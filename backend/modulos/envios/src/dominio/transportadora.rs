//! Transportadora: catálogo compartido por todas las empresas, por país (TCC, Envía, Coordinadora…).
//! La mantiene la superadministración (ENV-05): nombre, enlace de rastreo y los alias con que llega
//! de Dropi («INTER RAPIDISIMO», «DEROCHA-EXPRESS»).

use nucleo::{ErrorDeCampo, texto};

use super::Pais;

/// Identificador de una transportadora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct IdTransportadora(i16);

impl IdTransportadora {
    pub(crate) fn nuevo(valor: i16) -> Self {
        Self(valor)
    }

    pub(crate) fn valor(self) -> i16 {
        self.0
    }
}

/// Nombre ya validado: sin espacios sobrantes y de 2 a 60 caracteres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NombreTransportadora(String);

impl NombreTransportadora {
    pub(crate) fn nuevo(nombre: &str) -> Result<Self, ErrorDeCampo> {
        texto::obligatorio(
            "nombre",
            nombre,
            2..=60,
            "El nombre de la transportadora debe tener entre 2 y 60 caracteres.",
        )
        .map(Self)
    }

    pub(crate) fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Enlace para seguir un envío: `https://…` con `{guia}` donde va el número de guía.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UrlRastreo(String);

impl UrlRastreo {
    pub(crate) fn nueva(url: &str) -> Result<Self, ErrorDeCampo> {
        let url = url.trim();
        let valida = url.starts_with("https://")
            && url.len() > "https://".len() + "{guia}".len()
            && url.contains("{guia}")
            && url.chars().count() <= 300
            && !url.chars().any(char::is_whitespace);
        if valida {
            Ok(Self(url.to_owned()))
        } else {
            Err(ErrorDeCampo::nuevo(
                "url_rastreo",
                "El enlace de rastreo empieza por https:// y lleva {guia} donde va el número de guía.",
            ))
        }
    }

    pub(crate) fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Lo que la superadministración escribe de una transportadora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosTransportadora {
    pub(crate) nombre: NombreTransportadora,
    pub(crate) url_rastreo: Option<UrlRastreo>,
    pub(crate) activa: bool,
    /// Sin repetir (sin tildes ni mayúsculas); la base los guarda normalizados.
    pub(crate) alias: Vec<String>,
}

pub(crate) const MAXIMO_ALIAS: usize = 20;

impl DatosTransportadora {
    pub(crate) fn nuevos(
        nombre: &str,
        url_rastreo: Option<&str>,
        activa: bool,
        alias: &[String],
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let nombre = NombreTransportadora::nuevo(nombre)
            .map_err(|e| errores.push(e))
            .ok();
        let url_rastreo = match url_rastreo.map(str::trim).filter(|u| !u.is_empty()) {
            Some(url) => UrlRastreo::nueva(url).map_err(|e| errores.push(e)).ok(),
            None => None,
        };
        let alias = alias_validos(alias).map_err(|e| errores.push(e)).ok();
        match (nombre, alias) {
            (Some(nombre), Some(alias)) if errores.is_empty() => Ok(Self {
                nombre,
                url_rastreo,
                activa,
                alias,
            }),
            _ => Err(errores),
        }
    }
}

fn alias_validos(alias: &[String]) -> Result<Vec<String>, ErrorDeCampo> {
    let mut validos: Vec<String> = Vec::new();
    for uno in alias {
        let limpio = texto::espacios_simples(uno);
        if limpio.is_empty() {
            continue;
        }
        if !(2..=60).contains(&limpio.chars().count()) {
            return Err(ErrorDeCampo::nuevo(
                "alias",
                "Cada alias debe tener entre 2 y 60 caracteres.",
            ));
        }
        if !validos.iter().any(|v| v.to_lowercase() == limpio.to_lowercase()) {
            validos.push(limpio);
        }
    }
    if validos.len() > MAXIMO_ALIAS {
        return Err(ErrorDeCampo::nuevo(
            "alias",
            format!("Una transportadora puede tener hasta {MAXIMO_ALIAS} alias."),
        ));
    }
    Ok(validos)
}

/// Una transportadora del catálogo, como se guardó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Transportadora {
    pub(crate) id: IdTransportadora,
    pub(crate) pais: Pais,
    pub(crate) nombre: String,
    pub(crate) url_rastreo: Option<String>,
    pub(crate) activa: bool,
    /// Normalizados (sin tildes ni mayúsculas), en orden alfabético.
    pub(crate) alias: Vec<String>,
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_se_limpia_y_se_valida() {
        assert_eq!(
            NombreTransportadora::nuevo("  Derocha   Express ")
                .unwrap()
                .como_texto(),
            "Derocha Express"
        );
        assert!(NombreTransportadora::nuevo(" T ").is_err());
        assert!(NombreTransportadora::nuevo(&"x".repeat(61)).is_err());
        assert!(NombreTransportadora::nuevo("Interrapidísimo").is_ok());
    }

    #[test]
    fn el_enlace_de_rastreo_es_https_y_lleva_la_guia() {
        let buena = "https://www.interrapidisimo.com/sigue-tu-envio/?guia={guia}";
        assert_eq!(UrlRastreo::nueva(buena).unwrap().como_texto(), buena);
        for mala in [
            "http://rastreo.co/{guia}",
            "https://rastreo.co/sin-guia",
            "https://{guia}",
            "https://rastreo.co/{guia} con espacios",
            "rastreo.co/{guia}",
        ] {
            assert!(UrlRastreo::nueva(mala).is_err(), "{mala}");
        }
    }

    #[test]
    fn los_alias_se_limpian_sin_repetirse() {
        let datos = DatosTransportadora::nuevos(
            "Interrapidísimo",
            Some("  "),
            true,
            &[
                " INTER  RAPIDISIMO ".into(),
                "inter rapidisimo".into(),
                "".into(),
                "INTERRAPIDISIMO S.A.".into(),
            ],
        )
        .unwrap();
        assert_eq!(datos.alias, ["INTER RAPIDISIMO", "INTERRAPIDISIMO S.A."]);
        assert_eq!(datos.url_rastreo, None, "un enlace vacío es ninguno");
    }

    #[test]
    fn junta_los_errores_de_todos_los_campos() {
        let errores =
            DatosTransportadora::nuevos("T", Some("http://x/{guia}"), true, &["x".into()]).unwrap_err();
        let campos: Vec<_> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["nombre", "url_rastreo", "alias"]);
    }

    #[test]
    fn no_admite_mas_de_veinte_alias() {
        let muchos: Vec<String> = (0..=MAXIMO_ALIAS).map(|i| format!("alias {i}")).collect();
        let errores = DatosTransportadora::nuevos("TCC", None, true, &muchos).unwrap_err();
        assert_eq!(errores[0].campo, "alias");
    }
}
