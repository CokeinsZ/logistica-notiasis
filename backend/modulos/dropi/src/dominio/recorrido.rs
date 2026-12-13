//! Cómo se pagina un filtro de Dropi sin saltarse pedidos (ADR 0006): páginas de 100 en orden ascendente,
//! `start` avanza de 90 en 90 (cada página repite 10 de la anterior, por los pedidos creados en el mismo
//! segundo en el borde) y se quitan los repetidos por ID. Termina cuando una página trae menos de 100.

use std::collections::HashSet;

/// El máximo de Dropi.
pub(crate) const TAMANO_DE_PAGINA: u32 = 100;
/// Lo que avanza `start` de una página a la siguiente.
pub(crate) const AVANCE: u32 = 90;
/// Más páginas que esto en un solo filtro (27 000 pedidos) es que Dropi no está paginando.
const MAXIMO_DE_PAGINAS: u32 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ErrorDeRecorrido {
    #[error("Dropi devolvió una página llena sin pedidos nuevos: no está paginando")]
    SinAvance,
    #[error("el filtro pasó de {MAXIMO_DE_PAGINAS} páginas")]
    Interminable,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Recorrido {
    inicio: u32,
    paginas: u32,
    vistos: HashSet<i64>,
    /// En el orden en que llegaron.
    orden: Vec<i64>,
    terminado: bool,
}

impl Recorrido {
    /// El `start` de la página que sigue.
    pub(crate) fn inicio(&self) -> u32 {
        self.inicio
    }

    pub(crate) fn terminado(&self) -> bool {
        self.terminado
    }

    /// Recibe los IDs de la página pedida, en su orden. Devuelve las posiciones de los que no se habían
    /// visto (los que hay que registrar).
    pub(crate) fn recibir(&mut self, ids: &[i64]) -> Result<Vec<usize>, ErrorDeRecorrido> {
        self.paginas += 1;
        let nuevos: Vec<usize> = ids
            .iter()
            .enumerate()
            .filter(|(_, id)| self.vistos.insert(**id))
            .map(|(i, _)| i)
            .collect();
        self.orden.extend(nuevos.iter().map(|i| ids[*i]));
        if ids.len() < TAMANO_DE_PAGINA as usize {
            self.terminado = true;
        } else if nuevos.is_empty() {
            return Err(ErrorDeRecorrido::SinAvance);
        } else if self.paginas >= MAXIMO_DE_PAGINAS {
            return Err(ErrorDeRecorrido::Interminable);
        } else {
            self.inicio += AVANCE;
        }
        Ok(nuevos)
    }

    /// Todos los IDs distintos que trajo el filtro.
    pub(crate) fn vistos(&self) -> &[i64] {
        &self.orden
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un día con `n` pedidos (IDs 1..=n) y Dropi paginando bien.
    fn pagina(n: i64, inicio: u32) -> Vec<i64> {
        (i64::from(inicio) + 1..=n)
            .take(TAMANO_DE_PAGINA as usize)
            .collect()
    }

    fn recorrer(n: i64) -> (Vec<u32>, Vec<i64>) {
        let mut r = Recorrido::default();
        let mut inicios = Vec::new();
        while !r.terminado() {
            inicios.push(r.inicio());
            r.recibir(&pagina(n, r.inicio())).unwrap();
        }
        (inicios, r.vistos().to_vec())
    }

    #[test]
    fn cada_pagina_se_solapa_10_y_ningun_pedido_se_repite() {
        let (inicios, vistos) = recorrer(130);
        assert_eq!(inicios, [0, 90]);
        assert_eq!(vistos, (1..=130).collect::<Vec<_>>());
        assert_eq!(recorrer(190).0, [0, 90, 180], "190 justos: la tercera trae 10");
        assert_eq!(recorrer(0), (vec![0], vec![]));
        assert_eq!(recorrer(99).0, [0]);
    }

    #[test]
    fn devuelve_solo_las_posiciones_de_los_que_no_habia_visto() {
        let mut r = Recorrido::default();
        let primera: Vec<i64> = (1..=100).collect();
        assert_eq!(r.recibir(&primera).unwrap().len(), 100);
        // La segunda repite los 10 del borde y trae uno repetido de más (creados en el mismo segundo).
        let segunda: Vec<i64> = (91..=100).chain([50]).chain(101..=140).collect();
        let nuevos = r.recibir(&segunda).unwrap();
        assert_eq!(nuevos, (11..51).collect::<Vec<usize>>());
        assert!(r.terminado());
        assert_eq!(r.vistos().len(), 140);
    }

    #[test]
    fn si_dropi_ignora_start_se_detiene() {
        let mut r = Recorrido::default();
        let siempre_la_misma: Vec<i64> = (1..=100).collect();
        r.recibir(&siempre_la_misma).unwrap();
        assert_eq!(r.recibir(&siempre_la_misma), Err(ErrorDeRecorrido::SinAvance));
    }

    #[test]
    fn un_filtro_interminable_se_detiene() {
        let mut r = Recorrido::default();
        let mut siguiente = 0;
        let resultado = loop {
            let ids: Vec<i64> = (siguiente..siguiente + 100).collect();
            siguiente += 100;
            if let Err(e) = r.recibir(&ids) {
                break e;
            }
        };
        assert_eq!(resultado, ErrorDeRecorrido::Interminable);
    }
}
