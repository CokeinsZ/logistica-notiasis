//! NOV-02 a NOV-05 · El análisis de novedades (fase 12, lo que se toma de Optimux): dónde y por qué se traban los
//! pedidos. Reglas puras: reciben los conteos ya agrupados (de los pedidos de hoy y de los totales de lo borrado) y
//! arman lo que muestra la pantalla.
//!
//! - **La base**: los pedidos creados en el periodo que la transportadora ya recogió (en camino, en oficina, en
//!   novedad, entregados, devueltos o perdidos: los «enviados», como ENV-10). La unidad es el pedido; las novedades
//!   (cada vez que un pedido entró en novedad) se cuentan aparte.
//! - **% de novedad** de una transportadora: sus pedidos que pasaron por novedad ÷ sus enviados.
//! - **Por motivo**: un pedido cuenta en cada motivo que tuvo (uno con novedades de dos motivos cuenta en los dos), así
//!   que los motivos no suman el total de su transportadora.
//! - **Con solución**: su última novedad (de ese motivo, por motivo) se solucionó en Dropi («NOVEDAD SOLUCIONADA») o en
//!   el seguimiento («Solucionado», GES-18); si fue en los dos, cuenta una vez.
//! - **Cómo terminó**: el grupo de hoy del pedido: entregado (recuperado), devuelto, perdido o en curso.
//! - **Gestionado**: el equipo le registró alguna gestión de novedad en el seguimiento.

use std::collections::BTreeMap;

/// El motivo de una novedad.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Motivo {
    /// Uno de los motivos de la empresa (o de lo borrado: el nombre que tenía).
    Regla(String),
    /// Con texto, pero ninguna regla lo reconoce.
    Otros,
    /// La transportadora no dijo nada.
    SinTexto,
}

/// Pedidos que pasaron por novedad, de una transportadora, en un grupo de hoy, con o sin solución y con o sin gestión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FilaDePedidos {
    pub(crate) transportadora: String,
    pub(crate) grupo: String,
    pub(crate) solucion: bool,
    pub(crate) gestionado: bool,
    pub(crate) pedidos: u32,
    pub(crate) novedades: u32,
}

/// Lo mismo por motivo: cada pedido con novedades de ese motivo (y solo las de ese motivo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FilaDeMotivo {
    pub(crate) transportadora: String,
    pub(crate) motivo: Motivo,
    pub(crate) grupo: String,
    pub(crate) solucion: bool,
    pub(crate) gestionado: bool,
    pub(crate) pedidos: u32,
    pub(crate) novedades: u32,
}

/// Los pedidos enviados de una transportadora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Enviados {
    pub(crate) transportadora: String,
    pub(crate) pedidos: u32,
}

/// Los conteos de un periodo, como salen de la base (de los pedidos de hoy y de lo borrado), ordenados.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ConteosDeNovedades {
    pub(crate) enviados: Vec<Enviados>,
    pub(crate) pedidos: Vec<FilaDePedidos>,
    pub(crate) motivos: Vec<FilaDeMotivo>,
}

/// Cómo van unos pedidos que pasaron por novedad, por su grupo de hoy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Desenlace {
    /// Recuperados.
    pub(crate) entregados: u32,
    pub(crate) devueltos: u32,
    /// En camino, en oficina o de nuevo en novedad.
    pub(crate) en_curso: u32,
    /// Indemnizados o perdidos.
    pub(crate) perdidos: u32,
}

impl Desenlace {
    fn sumar(&mut self, grupo: &str, n: u32) {
        match grupo {
            "entregado" => self.entregados += n,
            "devolucion" => self.devueltos += n,
            "indemnizado_perdido" => self.perdidos += n,
            _ => self.en_curso += n,
        }
    }

    pub(crate) fn pedidos(&self) -> u32 {
        self.entregados + self.devueltos + self.en_curso + self.perdidos
    }
}

/// Los pedidos que pasaron por novedad (de una transportadora, un motivo o todos): cómo terminaron, con y sin
/// solución, gestionados y sin gestión, y cuántas novedades tuvieron.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Conteo {
    pub(crate) novedades: u32,
    pub(crate) desenlace: Desenlace,
    pub(crate) con_solucion: Desenlace,
    pub(crate) sin_solucion: Desenlace,
    pub(crate) gestionados: Desenlace,
    pub(crate) sin_gestion: Desenlace,
}

impl Conteo {
    fn sumar(&mut self, grupo: &str, solucion: bool, gestionado: bool, pedidos: u32, novedades: u32) {
        self.novedades += novedades;
        self.desenlace.sumar(grupo, pedidos);
        if solucion {
            self.con_solucion.sumar(grupo, pedidos);
        } else {
            self.sin_solucion.sumar(grupo, pedidos);
        }
        if gestionado {
            self.gestionados.sumar(grupo, pedidos);
        } else {
            self.sin_gestion.sumar(grupo, pedidos);
        }
    }

    fn agregar(&mut self, otro: &Conteo) {
        self.novedades += otro.novedades;
        for (a, b) in [
            (&mut self.desenlace, otro.desenlace),
            (&mut self.con_solucion, otro.con_solucion),
            (&mut self.sin_solucion, otro.sin_solucion),
            (&mut self.gestionados, otro.gestionados),
            (&mut self.sin_gestion, otro.sin_gestion),
        ] {
            a.entregados += b.entregados;
            a.devueltos += b.devueltos;
            a.en_curso += b.en_curso;
            a.perdidos += b.perdidos;
        }
    }

    /// Los pedidos que pasaron por novedad.
    pub(crate) fn pedidos(&self) -> u32 {
        self.desenlace.pedidos()
    }
}

/// Un motivo con sus pedidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeMotivo {
    pub(crate) motivo: Motivo,
    pub(crate) conteo: Conteo,
}

/// Una transportadora con sus enviados, los que pasaron por novedad y sus motivos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeTransportadora {
    pub(crate) nombre: String,
    pub(crate) enviados: u32,
    pub(crate) conteo: Conteo,
    pub(crate) motivos: Vec<DeMotivo>,
}

/// Lo que se elige en la pantalla (NOV-05).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Filtro {
    pub(crate) transportadora: Option<String>,
    pub(crate) motivo: Option<Motivo>,
}

/// El análisis del periodo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Analisis {
    pub(crate) enviados: u32,
    pub(crate) total: Conteo,
    /// De más a menos enviados (y por nombre); con las que no tuvieron novedades.
    pub(crate) transportadoras: Vec<DeTransportadora>,
    /// De todas las transportadoras: los de la empresa de más a menos pedidos (y por nombre), y al final «otros» y
    /// «sin texto».
    pub(crate) motivos: Vec<DeMotivo>,
    /// Para los filtros: las del periodo y los del periodo, sin filtrar.
    pub(crate) transportadoras_disponibles: Vec<String>,
    pub(crate) motivos_disponibles: Vec<Motivo>,
}

impl Analisis {
    /// NOV-05 · La transportadora con más pedidos que pasaron por novedad (a igual número, la de más enviados).
    pub(crate) fn mayor_transportadora(&self) -> Option<&DeTransportadora> {
        self.transportadoras
            .iter()
            .filter(|t| t.conteo.pedidos() > 0)
            .max_by(|a, b| {
                (a.conteo.pedidos(), a.enviados)
                    .cmp(&(b.conteo.pedidos(), b.enviados))
                    .then_with(|| b.nombre.cmp(&a.nombre))
            })
    }

    /// NOV-03 · El motivo de la empresa más repetido (en pedidos): «otros» y «sin texto» no cuentan.
    pub(crate) fn mayor_motivo(&self) -> Option<&DeMotivo> {
        self.motivos
            .iter()
            .filter(|m| matches!(m.motivo, Motivo::Regla(_)) && m.conteo.pedidos() > 0)
            .max_by(|a, b| {
                a.conteo
                    .pedidos()
                    .cmp(&b.conteo.pedidos())
                    .then_with(|| b.motivo.cmp(&a.motivo))
            })
    }
}

/// El orden de los motivos: los de la empresa por nombre, luego «otros» y «sin texto» (el de `Motivo`).
fn ordenar_motivos(motivos: &mut [DeMotivo]) {
    motivos.sort_by(|a, b| {
        let regla = |m: &DeMotivo| matches!(m.motivo, Motivo::Regla(_));
        regla(b)
            .cmp(&regla(a))
            .then_with(|| b.conteo.pedidos().cmp(&a.conteo.pedidos()))
            .then_with(|| a.motivo.cmp(&b.motivo))
    });
}

/// NOV-02 a NOV-05 · Arma el análisis con los conteos del periodo y lo que se eligió.
pub(crate) fn analizar(
    enviados: &[Enviados],
    pedidos: &[FilaDePedidos],
    motivos: &[FilaDeMotivo],
    filtro: &Filtro,
) -> Analisis {
    let mut transportadoras_disponibles: Vec<String> = enviados
        .iter()
        .map(|e| e.transportadora.clone())
        .chain(pedidos.iter().map(|p| p.transportadora.clone()))
        .collect();
    transportadoras_disponibles.sort();
    transportadoras_disponibles.dedup();
    let mut motivos_disponibles: Vec<Motivo> = motivos.iter().map(|m| m.motivo.clone()).collect();
    motivos_disponibles.sort();
    motivos_disponibles.dedup();

    let de_la_transportadora = |t: &str| {
        filtro
            .transportadora
            .as_deref()
            .is_none_or(|elegida| elegida == t)
    };
    let del_motivo = |m: &Motivo| filtro.motivo.as_ref().is_none_or(|elegido| elegido == m);

    // Por transportadora: enviados, pedidos con novedad (con un motivo elegido, los de ese motivo) y sus motivos.
    let mut por_transportadora: BTreeMap<String, (u32, Conteo, BTreeMap<Motivo, Conteo>)> = BTreeMap::new();
    for e in enviados
        .iter()
        .filter(|e| de_la_transportadora(&e.transportadora))
    {
        por_transportadora.entry(e.transportadora.clone()).or_default().0 += e.pedidos;
    }
    if filtro.motivo.is_none() {
        for p in pedidos.iter().filter(|p| de_la_transportadora(&p.transportadora)) {
            por_transportadora
                .entry(p.transportadora.clone())
                .or_default()
                .1
                .sumar(&p.grupo, p.solucion, p.gestionado, p.pedidos, p.novedades);
        }
    }
    for m in motivos
        .iter()
        .filter(|m| de_la_transportadora(&m.transportadora) && del_motivo(&m.motivo))
    {
        let entrada = por_transportadora.entry(m.transportadora.clone()).or_default();
        if filtro.motivo.is_some() {
            entrada
                .1
                .sumar(&m.grupo, m.solucion, m.gestionado, m.pedidos, m.novedades);
        }
        entrada.2.entry(m.motivo.clone()).or_default().sumar(
            &m.grupo,
            m.solucion,
            m.gestionado,
            m.pedidos,
            m.novedades,
        );
    }

    let mut total = Conteo::default();
    let mut todos_los_motivos: BTreeMap<Motivo, Conteo> = BTreeMap::new();
    let mut transportadoras: Vec<DeTransportadora> = por_transportadora
        .into_iter()
        .map(|(nombre, (enviados, conteo, motivos))| {
            total.agregar(&conteo);
            for (motivo, c) in &motivos {
                todos_los_motivos.entry(motivo.clone()).or_default().agregar(c);
            }
            let mut motivos: Vec<DeMotivo> = motivos
                .into_iter()
                .map(|(motivo, conteo)| DeMotivo { motivo, conteo })
                .collect();
            ordenar_motivos(&mut motivos);
            DeTransportadora {
                nombre,
                enviados,
                conteo,
                motivos,
            }
        })
        .collect();
    transportadoras.sort_by(|a, b| b.enviados.cmp(&a.enviados).then_with(|| a.nombre.cmp(&b.nombre)));
    let mut motivos: Vec<DeMotivo> = todos_los_motivos
        .into_iter()
        .map(|(motivo, conteo)| DeMotivo { motivo, conteo })
        .collect();
    ordenar_motivos(&mut motivos);
    Analisis {
        enviados: transportadoras.iter().map(|t| t.enviados).sum(),
        total,
        transportadoras,
        motivos,
        transportadoras_disponibles,
        motivos_disponibles,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn enviados(t: &str, n: u32) -> Enviados {
        Enviados {
            transportadora: t.into(),
            pedidos: n,
        }
    }

    fn pedidos(
        t: &str,
        grupo: &str,
        solucion: bool,
        gestionado: bool,
        n: u32,
        novedades: u32,
    ) -> FilaDePedidos {
        FilaDePedidos {
            transportadora: t.into(),
            grupo: grupo.into(),
            solucion,
            gestionado,
            pedidos: n,
            novedades,
        }
    }

    fn motivo(t: &str, m: Motivo, grupo: &str, solucion: bool, n: u32, novedades: u32) -> FilaDeMotivo {
        FilaDeMotivo {
            transportadora: t.into(),
            motivo: m,
            grupo: grupo.into(),
            solucion,
            gestionado: false,
            pedidos: n,
            novedades,
        }
    }

    fn regla(nombre: &str) -> Motivo {
        Motivo::Regla(nombre.into())
    }

    /// Envía 10 pedidos y pasan por novedad 4: uno entregado con solución (gestionado), uno devuelto sin solución, uno
    /// en camino con dos novedades de dos motivos (la última sin solución) y uno perdido sin texto. Servientrega envía
    /// 5 y ninguno pasa por novedad.
    fn caso() -> (Vec<Enviados>, Vec<FilaDePedidos>, Vec<FilaDeMotivo>) {
        (
            vec![enviados("ENVIA", 10), enviados("SERVIENTREGA", 5)],
            vec![
                pedidos("ENVIA", "entregado", true, true, 1, 1),
                pedidos("ENVIA", "devolucion", false, false, 1, 1),
                pedidos("ENVIA", "en_camino", false, false, 1, 2),
                pedidos("ENVIA", "indemnizado_perdido", false, false, 1, 1),
            ],
            vec![
                motivo("ENVIA", regla("No contesta"), "entregado", true, 1, 1),
                motivo("ENVIA", regla("No contesta"), "devolucion", false, 1, 1),
                motivo("ENVIA", regla("No contesta"), "en_camino", true, 1, 1),
                motivo("ENVIA", Motivo::Otros, "en_camino", false, 1, 1),
                motivo("ENVIA", Motivo::SinTexto, "indemnizado_perdido", false, 1, 1),
            ],
        )
    }

    #[test]
    fn por_transportadora_cuenta_cada_pedido_una_vez_y_por_motivo_en_cada_motivo() {
        let (e, p, m) = caso();
        let a = analizar(&e, &p, &m, &Filtro::default());
        assert_eq!(a.enviados, 15);
        assert_eq!((a.total.pedidos(), a.total.novedades), (4, 5));
        assert_eq!(
            a.total.desenlace,
            Desenlace {
                entregados: 1,
                devueltos: 1,
                en_curso: 1,
                perdidos: 1
            }
        );
        assert_eq!(
            (a.total.con_solucion.pedidos(), a.total.con_solucion.entregados),
            (1, 1)
        );
        assert_eq!(
            (a.total.gestionados.pedidos(), a.total.sin_gestion.pedidos()),
            (1, 3)
        );
        let envia = &a.transportadoras[0];
        assert_eq!(
            (envia.nombre.as_str(), envia.enviados, envia.conteo.pedidos()),
            ("ENVIA", 10, 4)
        );
        assert_eq!(
            envia
                .motivos
                .iter()
                .map(|x| (&x.motivo, x.conteo.pedidos()))
                .collect::<Vec<_>>(),
            [
                (&regla("No contesta"), 3),
                (&Motivo::Otros, 1),
                (&Motivo::SinTexto, 1)
            ],
            "el pedido con dos motivos cuenta en los dos: 5 en motivos, 4 pedidos"
        );
        // Por motivo, la solución es la de su última novedad de ese motivo.
        assert_eq!(envia.motivos[0].conteo.con_solucion.pedidos(), 2);
        let servientrega = &a.transportadoras[1];
        assert_eq!((servientrega.enviados, servientrega.conteo.pedidos()), (5, 0));
        assert_eq!(a.mayor_transportadora().unwrap().nombre, "ENVIA");
        assert_eq!(a.mayor_motivo().unwrap().motivo, regla("No contesta"));
        assert_eq!(a.transportadoras_disponibles, ["ENVIA", "SERVIENTREGA"]);
        assert_eq!(
            a.motivos_disponibles,
            [regla("No contesta"), Motivo::Otros, Motivo::SinTexto]
        );
    }

    #[test]
    fn con_un_motivo_elegido_los_pedidos_son_los_de_ese_motivo() {
        let (e, p, m) = caso();
        let filtro = Filtro {
            transportadora: None,
            motivo: Some(regla("No contesta")),
        };
        let a = analizar(&e, &p, &m, &filtro);
        assert_eq!(a.enviados, 15, "los enviados no dependen del motivo");
        assert_eq!((a.total.pedidos(), a.total.novedades), (3, 3));
        assert_eq!(a.motivos.len(), 1);
        assert_eq!(a.transportadoras[0].motivos.len(), 1);
        assert_eq!(
            a.motivos_disponibles.len(),
            3,
            "los filtros muestran todo lo del periodo"
        );
    }

    #[test]
    fn con_una_transportadora_elegida_solo_sale_ella() {
        let (e, p, m) = caso();
        let filtro = Filtro {
            transportadora: Some("SERVIENTREGA".into()),
            motivo: None,
        };
        let a = analizar(&e, &p, &m, &filtro);
        assert_eq!(a.enviados, 5);
        assert_eq!(a.total.pedidos(), 0);
        assert!(a.motivos.is_empty());
        assert!(a.mayor_transportadora().is_none());
        assert!(a.mayor_motivo().is_none());
        assert_eq!(a.transportadoras_disponibles.len(), 2);
    }

    #[test]
    fn sin_motivos_de_la_empresa_no_hay_motivo_mayor() {
        let a = analizar(
            &[enviados("ENVIA", 3)],
            &[pedidos("ENVIA", "novedad", false, false, 2, 2)],
            &[motivo("ENVIA", Motivo::Otros, "novedad", false, 2, 2)],
            &Filtro::default(),
        );
        assert_eq!(a.total.desenlace.en_curso, 2, "en novedad todavía: en curso");
        assert!(a.mayor_motivo().is_none());
    }
}
