//! Teléfonos con el prefijo de su país ([ADR 0014](../../../../docs/decisiones/0014-varios-paises.md)): con
//! ellos se reconoce al cliente dentro de una empresa (CLI-01).

use std::fmt;

/// Cómo se escriben los celulares de un país: su prefijo internacional y cuántos dígitos tiene el número
/// nacional (Colombia: `57` y 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatoTelefono<'a> {
    pub prefijo: &'a str,
    pub digitos: usize,
}

/// Un teléfono con el prefijo de su país, solo dígitos (E.164 sin «+»), p. ej. `573001234567`. Es lo que
/// guarda la base en el dominio `nucleo.telefono` (de 8 a 15 dígitos).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Telefono(String);

impl Telefono {
    /// Lee un número como llega (con espacios, guiones, «+57», «0057»…) en el formato de su país. Lo
    /// acepta si, sin lo que no es dígito, queda el número nacional completo, solo o precedido por el
    /// prefijo. `None` si no parece un número de ese país: el pedido conserva el texto, pero no se
    /// reconoce al cliente.
    pub fn del_pais(texto: &str, formato: FormatoTelefono<'_>) -> Option<Self> {
        let digitos: String = texto.chars().filter(char::is_ascii_digit).collect();
        let nacional = match digitos.len() {
            n if n == formato.digitos => digitos.as_str(),
            n if n > formato.digitos => {
                let (antes, nacional) = digitos.split_at(n - formato.digitos);
                let antes = antes.trim_start_matches('0');
                if antes != formato.prefijo {
                    return None;
                }
                nacional
            }
            _ => return None,
        };
        Self::guardado(format!("{}{nacional}", formato.prefijo))
    }

    /// Un número ya normalizado (el de la base). `None` si no son de 8 a 15 dígitos.
    pub fn guardado(digitos: impl Into<String>) -> Option<Self> {
        let digitos = digitos.into();
        let valido = (8..=15).contains(&digitos.len()) && digitos.chars().all(|c| c.is_ascii_digit());
        valido.then_some(Self(digitos))
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Telefono {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const COLOMBIA: FormatoTelefono<'static> = FormatoTelefono {
        prefijo: "57",
        digitos: 10,
    };
    const GUATEMALA: FormatoTelefono<'static> = FormatoTelefono {
        prefijo: "502",
        digitos: 8,
    };

    fn leer(texto: &str, formato: FormatoTelefono<'_>) -> Option<String> {
        Telefono::del_pais(texto, formato).map(|t| t.como_texto().to_owned())
    }

    #[test]
    fn el_numero_nacional_recibe_el_prefijo_de_su_pais() {
        assert_eq!(leer("3001234567", COLOMBIA).as_deref(), Some("573001234567"));
        assert_eq!(leer("300 123 45-67", COLOMBIA).as_deref(), Some("573001234567"));
        assert_eq!(leer("5512 3456", GUATEMALA).as_deref(), Some("50255123456"));
    }

    #[test]
    fn con_el_prefijo_escrito_queda_igual() {
        for escrito in [
            "+57 300 1234567",
            "573001234567",
            "0057 3001234567",
            "(+57) 300-123-4567",
        ] {
            assert_eq!(
                leer(escrito, COLOMBIA).as_deref(),
                Some("573001234567"),
                "{escrito}"
            );
        }
        assert_eq!(leer("+502 5512-3456", GUATEMALA).as_deref(), Some("50255123456"));
    }

    #[test]
    fn un_numero_incompleto_o_de_otro_pais_no_reconoce_al_cliente() {
        assert_eq!(leer("", COLOMBIA), None);
        assert_eq!(leer("123", COLOMBIA), None);
        assert_eq!(leer("300123456", COLOMBIA), None, "le falta un dígito");
        assert_eq!(leer("+502 3001234567", COLOMBIA), None, "otro prefijo");
        assert_eq!(leer("993001234567", COLOMBIA), None);
    }

    #[test]
    fn lo_guardado_son_de_8_a_15_digitos() {
        assert!(Telefono::guardado("573001234567").is_some());
        assert!(Telefono::guardado("5730012345").is_some());
        assert!(Telefono::guardado("1234567").is_none());
        assert!(Telefono::guardado("1234567890123456").is_none());
        assert!(Telefono::guardado("57300123456a").is_none());
    }
}
