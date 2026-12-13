//! Las líneas de un pedido y su resumen («2 x Crema | 1 x Jabón»), que se guarda en el pedido para listar
//! y buscar sin unir las líneas.

/// Largo máximo del resumen (el resto se corta).
pub(crate) const LARGO_RESUMEN: usize = 600;

/// Una línea como llega del origen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Linea<'a> {
    pub(crate) nombre: &'a str,
    pub(crate) cantidad: u32,
}

/// El resumen de los productos y el total de unidades.
pub(crate) fn resumir(lineas: &[Linea<'_>]) -> (String, u32) {
    let resumen = lineas
        .iter()
        .map(|l| match l.cantidad {
            0 => l.nombre.trim().to_owned(),
            n => format!("{n} x {}", l.nombre.trim()),
        })
        .collect::<Vec<_>>()
        .join(" | ");
    let unidades = lineas.iter().map(|l| l.cantidad).sum();
    (resumen.chars().take(LARGO_RESUMEN).collect(), unidades)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn resume_como_el_sistema_actual() {
        let lineas = [
            Linea {
                nombre: "Crema ",
                cantidad: 2,
            },
            Linea {
                nombre: "Jabón",
                cantidad: 1,
            },
        ];
        assert_eq!(resumir(&lineas), ("2 x Crema | 1 x Jabón".to_owned(), 3));
        assert_eq!(resumir(&[]), (String::new(), 0));
        assert_eq!(
            resumir(&[Linea {
                nombre: "Gorra",
                cantidad: 0
            }]),
            ("Gorra".to_owned(), 0)
        );
    }

    #[test]
    fn un_resumen_largo_se_corta() {
        let nombre = "x".repeat(400);
        let lineas = [
            Linea {
                nombre: &nombre,
                cantidad: 1,
            },
            Linea {
                nombre: &nombre,
                cantidad: 1,
            },
        ];
        assert_eq!(resumir(&lineas).0.chars().count(), LARGO_RESUMEN);
    }
}
