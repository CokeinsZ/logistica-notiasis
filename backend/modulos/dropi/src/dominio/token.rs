//! El token de integración de una cuenta de Dropi (ADR 0009). Se valida al escribirlo y nunca se muestra
//! entero: ni en las respuestas ni en los logs (su `Debug` muestra solo los últimos 4 caracteres).

use std::fmt;

use nucleo::ErrorDeCampo;

const LARGO_MINIMO: usize = 16;
const LARGO_MAXIMO: usize = 2000;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TokenDropi(String);

impl TokenDropi {
    /// Como lo pega el administrador (se quitan los espacios de los lados).
    pub(crate) fn nuevo(texto: &str) -> Result<Self, ErrorDeCampo> {
        let token = texto.trim();
        let valido = (LARGO_MINIMO..=LARGO_MAXIMO).contains(&token.len())
            && token.chars().all(|c| c.is_ascii_graphic());
        if valido {
            Ok(Self(token.to_owned()))
        } else {
            Err(ErrorDeCampo::nuevo(
                "token",
                "Pega el token completo, tal como lo copias de Dropi.",
            ))
        }
    }

    pub(crate) fn como_texto(&self) -> &str {
        &self.0
    }

    /// Los últimos 4 caracteres: lo único que se muestra.
    pub(crate) fn final_visible(&self) -> String {
        // Solo caracteres ASCII: cada uno es un byte.
        self.0[self.0.len() - 4..].to_owned()
    }
}

impl fmt::Debug for TokenDropi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TokenDropi(…{})", self.final_visible())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_guarda_sin_espacios_y_solo_se_muestran_sus_ultimos_4() {
        let token = TokenDropi::nuevo("  abcDEF123456.ghiJKL-789xyz \n").unwrap();
        assert_eq!(token.como_texto(), "abcDEF123456.ghiJKL-789xyz");
        assert_eq!(token.final_visible(), "9xyz");
        assert_eq!(format!("{token:?}"), "TokenDropi(…9xyz)");
    }

    #[test]
    fn un_token_cortado_o_con_espacios_por_dentro_no_sirve() {
        for malo in [
            "",
            "corto",
            "abc def ghi jkl mno",
            "token-con-tilde-ñññññññ",
            &"x".repeat(2001),
        ] {
            assert_eq!(TokenDropi::nuevo(malo).unwrap_err().campo, "token", "{malo:?}");
        }
    }
}
