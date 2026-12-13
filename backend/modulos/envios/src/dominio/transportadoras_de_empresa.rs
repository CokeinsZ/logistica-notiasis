//! Las transportadoras con que trabaja cada empresa: las elige de los catálogos de sus países (que
//! mantiene la plataforma), cada una con una nota suya («no recoge los sábados»). Sus formularios de
//! recomendaciones y oficinas ofrecen solo estas.

use nucleo::ErrorDeCampo;

use super::IdTransportadora;
use super::recomendacion::nota_valida;

/// Más que las de cualquier catálogo: un tope contra peticiones absurdas.
const MAXIMO: usize = 100;

/// La lista que guarda una empresa, ya validada: sin repetidas y cada nota de hasta 300 caracteres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosTransportadorasDeEmpresa {
    pub(crate) elegidas: Vec<(IdTransportadora, Option<String>)>,
}

impl DatosTransportadorasDeEmpresa {
    pub(crate) fn nuevos(lista: &[(i16, Option<&str>)]) -> Result<Self, Vec<ErrorDeCampo>> {
        if lista.len() > MAXIMO {
            return Err(vec![ErrorDeCampo::nuevo(
                "transportadoras",
                format!("Elige hasta {MAXIMO} transportadoras."),
            )]);
        }
        let mut errores = Vec::new();
        let mut elegidas: Vec<(IdTransportadora, Option<String>)> = Vec::with_capacity(lista.len());
        for (id, nota) in lista {
            let id = IdTransportadora::nuevo(*id);
            if elegidas.iter().any(|(ya, _)| *ya == id) {
                errores.push(ErrorDeCampo::nuevo(
                    "transportadoras",
                    "Una transportadora está dos veces en la lista.",
                ));
                continue;
            }
            match nota_valida(*nota) {
                Ok(nota) => elegidas.push((id, nota)),
                Err(error) => errores.push(ErrorDeCampo::nuevo("transportadoras", error.mensaje)),
            }
        }
        if errores.is_empty() {
            Ok(Self { elegidas })
        } else {
            errores.dedup();
            Err(errores)
        }
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = IdTransportadora> + '_ {
        self.elegidas.iter().map(|(id, _)| *id)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_lista_queda_limpia() {
        let datos = DatosTransportadorasDeEmpresa::nuevos(&[
            (1, Some("  no recoge  los sábados ")),
            (6, Some("  ")),
            (3, None),
        ])
        .unwrap();
        assert_eq!(
            datos.elegidas,
            [
                (IdTransportadora::nuevo(1), Some("no recoge los sábados".into())),
                (IdTransportadora::nuevo(6), None),
                (IdTransportadora::nuevo(3), None),
            ]
        );
        assert!(
            DatosTransportadorasDeEmpresa::nuevos(&[])
                .unwrap()
                .elegidas
                .is_empty()
        );
    }

    #[test]
    fn sin_repetidas_ni_notas_largas_ni_listas_enormes() {
        let larga = "x".repeat(301);
        let errores = DatosTransportadorasDeEmpresa::nuevos(&[
            (1, None),
            (1, Some("otra")),
            (2, Some(&larga)),
            (3, Some(&larga)),
        ])
        .unwrap_err();
        let mensajes: Vec<&str> = errores.iter().map(|e| e.mensaje.as_str()).collect();
        assert_eq!(
            mensajes,
            [
                "Una transportadora está dos veces en la lista.",
                "La nota puede tener hasta 300 caracteres.",
            ]
        );
        assert!(errores.iter().all(|e| e.campo == "transportadoras"));

        let muchas: Vec<(i16, Option<&str>)> = (1..=101).map(|id| (id, None)).collect();
        assert_eq!(
            DatosTransportadorasDeEmpresa::nuevos(&muchas).unwrap_err()[0].mensaje,
            "Elige hasta 100 transportadoras."
        );
    }
}
