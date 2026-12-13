//! ENV-10 · Cómo le fue a cada transportadora en cada ciudad: de los pedidos creados en el periodo que salieron
//! con ella, cuántos entregó, cuántos se devolvieron y cuánto tardó en entregar.
//!
//! - **Despachados**: los que la transportadora ya recogió (en camino, en oficina, en novedad, entregados,
//!   devueltos o perdidos). Los pendientes, cancelados y por despachar no dicen nada de ella.
//! - **Efectividad**: de los que terminaron (entregados, devueltos o perdidos), la parte entregada. Los que siguen
//!   en camino no cuentan todavía.
//! - **Días hasta entregar**: la mediana, desde que salió (el primer cambio a en camino, en oficina o novedad)
//!   hasta que se entregó. Solo de los pedidos que se guardan (lo borrado guarda los totales, no el historial).
//!
//! La ciudad y la transportadora van como las escribe el origen, igual que en las tablas del tablero.

use std::collections::HashMap;

use super::PorGrupo;

/// Cuántas ciudades se muestran: las de más despachos.
pub(crate) const LIMITE_CIUDADES_RENDIMIENTO: usize = 60;

/// Los pedidos de una transportadora en una ciudad, por grupo (los que se guardan y los totales de lo borrado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cruce {
    pub(crate) ciudad: String,
    pub(crate) departamento: String,
    /// El municipio reconocido, si se reconoció.
    pub(crate) municipio_id: Option<i32>,
    /// Sin transportadora: «Sin transportadora».
    pub(crate) transportadora: String,
    pub(crate) grupos: PorGrupo,
}

/// Cuánto tardó una transportadora en entregar en una ciudad.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TiempoDeEntrega {
    pub(crate) ciudad: String,
    pub(crate) departamento: String,
    pub(crate) transportadora: String,
    /// La mediana, en días (con fracción).
    pub(crate) mediana_dias: f64,
    /// De cuántos entregados se midió.
    pub(crate) pedidos: u32,
}

/// Lo de una transportadora en una ciudad.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rendimiento {
    pub(crate) transportadora: String,
    pub(crate) despachados: u32,
    /// En camino, en oficina o en novedad.
    pub(crate) en_curso: u32,
    pub(crate) entregados: u32,
    pub(crate) devueltos: u32,
    /// Indemnizados o perdidos.
    pub(crate) perdidos: u32,
    /// Entregados ÷ terminados (entregados, devueltos y perdidos); sin terminados, `None`.
    pub(crate) efectividad: Option<f64>,
    pub(crate) dias_hasta_entregar: Option<f64>,
    /// De cuántos entregados salen los días.
    pub(crate) entregas_medidas: u32,
}

impl Rendimiento {
    pub(crate) fn terminados(&self) -> u32 {
        self.entregados + self.devueltos + self.perdidos
    }
}

/// Una ciudad con sus transportadoras.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CiudadConTransportadoras {
    pub(crate) ciudad: String,
    pub(crate) departamento: String,
    pub(crate) municipio_id: Option<i32>,
    pub(crate) despachados: u32,
    /// De más a menos despachos.
    pub(crate) transportadoras: Vec<Rendimiento>,
}

fn despachados(g: &PorGrupo) -> u32 {
    g.en_camino + g.en_oficina + g.novedad + g.entregado + g.devolucion + g.indemnizado_perdido
}

/// ENV-10 · Las ciudades con más despachos (hasta `limite`), cada una con sus transportadoras. Las ciudades y las
/// transportadoras sin despachos no salen.
pub(crate) fn por_ciudad(
    cruces: &[Cruce],
    tiempos: &[TiempoDeEntrega],
    limite: usize,
) -> Vec<CiudadConTransportadoras> {
    let dias: HashMap<(&str, &str, &str), &TiempoDeEntrega> = tiempos
        .iter()
        .map(|t| {
            (
                (
                    t.ciudad.as_str(),
                    t.departamento.as_str(),
                    t.transportadora.as_str(),
                ),
                t,
            )
        })
        .collect();
    let mut ciudades: HashMap<(&str, &str), CiudadConTransportadoras> = HashMap::new();
    for cruce in cruces {
        let g = &cruce.grupos;
        let n = despachados(g);
        if n == 0 {
            continue;
        }
        let ciudad = ciudades
            .entry((cruce.ciudad.as_str(), cruce.departamento.as_str()))
            .or_insert_with(|| CiudadConTransportadoras {
                ciudad: cruce.ciudad.clone(),
                departamento: cruce.departamento.clone(),
                municipio_id: None,
                despachados: 0,
                transportadoras: Vec::new(),
            });
        ciudad.municipio_id = ciudad.municipio_id.max(cruce.municipio_id);
        ciudad.despachados += n;
        let tiempo = dias.get(&(
            cruce.ciudad.as_str(),
            cruce.departamento.as_str(),
            cruce.transportadora.as_str(),
        ));
        let terminados = g.entregado + g.devolucion + g.indemnizado_perdido;
        ciudad.transportadoras.push(Rendimiento {
            transportadora: cruce.transportadora.clone(),
            despachados: n,
            en_curso: g.en_camino + g.en_oficina + g.novedad,
            entregados: g.entregado,
            devueltos: g.devolucion,
            perdidos: g.indemnizado_perdido,
            efectividad: (terminados > 0).then(|| f64::from(g.entregado) / f64::from(terminados)),
            dias_hasta_entregar: tiempo.map(|t| t.mediana_dias),
            entregas_medidas: tiempo.map_or(0, |t| t.pedidos),
        });
    }
    let mut lista: Vec<CiudadConTransportadoras> = ciudades.into_values().collect();
    for ciudad in &mut lista {
        ciudad.transportadoras.sort_by(|a, b| {
            b.despachados
                .cmp(&a.despachados)
                .then_with(|| a.transportadora.cmp(&b.transportadora))
        });
    }
    lista.sort_by(|a, b| {
        b.despachados
            .cmp(&a.despachados)
            .then_with(|| (&a.ciudad, &a.departamento).cmp(&(&b.ciudad, &b.departamento)))
    });
    lista.truncate(limite);
    lista
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cruce(ciudad: &str, transportadora: &str, grupos: &[(&str, u32)]) -> Cruce {
        let mut g = PorGrupo::default();
        for (grupo, n) in grupos {
            assert!(g.sumar(grupo, *n), "{grupo}");
        }
        Cruce {
            ciudad: ciudad.into(),
            departamento: "ANTIOQUIA".into(),
            municipio_id: None,
            transportadora: transportadora.into(),
            grupos: g,
        }
    }

    #[test]
    fn la_efectividad_es_lo_entregado_de_lo_que_termino() {
        let mut con_municipio = cruce("MEDELLIN", "TCC", &[("en_camino", 2), ("novedad", 1)]);
        con_municipio.municipio_id = Some(5001);
        let cruces = [
            cruce(
                "MEDELLIN",
                "ENVIA",
                &[
                    ("entregado", 8),
                    ("devolucion", 1),
                    ("indemnizado_perdido", 1),
                    ("en_oficina", 3),
                    // No dicen nada de la transportadora.
                    ("pendiente_confirmacion", 5),
                    ("cancelado", 2),
                    ("por_despachar", 4),
                ],
            ),
            con_municipio,
            cruce("MEDELLIN", "Sin transportadora", &[("pendiente_confirmacion", 9)]),
        ];
        let tiempos = [TiempoDeEntrega {
            ciudad: "MEDELLIN".into(),
            departamento: "ANTIOQUIA".into(),
            transportadora: "ENVIA".into(),
            mediana_dias: 2.5,
            pedidos: 7,
        }];
        let [medellin]: [CiudadConTransportadoras; 1] =
            por_ciudad(&cruces, &tiempos, LIMITE_CIUDADES_RENDIMIENTO)
                .try_into()
                .unwrap();
        assert_eq!((medellin.despachados, medellin.municipio_id), (16, Some(5001)));
        let [envia, tcc]: [Rendimiento; 2] = medellin.transportadoras.try_into().unwrap();
        assert_eq!(
            (
                envia.despachados,
                envia.en_curso,
                envia.entregados,
                envia.devueltos,
                envia.perdidos
            ),
            (13, 3, 8, 1, 1)
        );
        assert_eq!((envia.terminados(), envia.efectividad), (10, Some(0.8)));
        assert_eq!(
            (envia.dias_hasta_entregar, envia.entregas_medidas),
            (Some(2.5), 7)
        );
        assert_eq!(
            (
                tcc.despachados,
                tcc.en_curso,
                tcc.efectividad,
                tcc.dias_hasta_entregar
            ),
            (3, 3, None, None),
            "ninguno terminó todavía"
        );
    }

    #[test]
    fn salen_las_ciudades_con_mas_despachos_y_en_cada_una_la_que_mas_despacho_primero() {
        let cruces = [
            cruce("CALI", "ENVIA", &[("entregado", 1)]),
            cruce("MEDELLIN", "TCC", &[("en_camino", 1)]),
            cruce("MEDELLIN", "ENVIA", &[("entregado", 1), ("devolucion", 1)]),
            // Solo pendientes: no sale.
            cruce("BELLO", "ENVIA", &[("pendiente_confirmacion", 40)]),
            cruce("ITAGUI", "COORDINADORA", &[("entregado", 3)]),
        ];
        let ciudades = por_ciudad(&cruces, &[], 2);
        let resumen: Vec<(&str, u32, Vec<&str>)> = ciudades
            .iter()
            .map(|c| {
                let nombres = c
                    .transportadoras
                    .iter()
                    .map(|t| t.transportadora.as_str())
                    .collect();
                (c.ciudad.as_str(), c.despachados, nombres)
            })
            .collect();
        assert_eq!(
            resumen,
            [
                ("ITAGUI", 3, vec!["COORDINADORA"]),
                ("MEDELLIN", 3, vec!["ENVIA", "TCC"])
            ],
            "a igual despacho, por nombre; hasta el límite"
        );
    }
}
