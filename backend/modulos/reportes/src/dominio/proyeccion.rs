//! CAJ-02 · La proyección del periodo (fase 14, lo que se toma de Optimux): qué pasaría con lo que todavía no termina si
//! se cumplen el % de confirmación y el % de devolución esperados. De los pedidos creados en el periodo, en una moneda:
//!
//! - **Confirmaciones** = pendientes × % de confirmación.
//! - **El % de devolución vale para todo lo confirmado**, y lo que ya se devolvió cuenta. De lo que sigue en curso se
//!   devolvería lo que falta para llegar a él: (% de devolución × confirmados − devueltos) ÷ en curso, entre 0 y 1. De
//!   las confirmaciones proyectadas, el % de devolución.
//! - **Entregas** = lo demás: en curso + confirmaciones proyectadas = entregas + devoluciones, siempre.
//! - **Utilidad** = la ganancia de lo que se entregaría − los fletes de lo que se devolvería.
//!
//! Dos diferencias con Optimux, que tiene dos errores (docs/analisis-optimux.md §9 y §10.3): resta dos veces los fletes
//! de las devoluciones, y a las confirmaciones proyectadas les aplica la parte de lo que está en curso en vez del % de
//! devolución. Aquí cada flete se resta una vez y cada pedido se devuelve o se entrega.
//!
//! Las cuentas son con fracciones exactas; solo se redondea cada resultado.

use super::dinero::PedidosDeMoneda;

/// Una parte entre 0 y 1, exacta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fraccion {
    numerador: i128,
    denominador: i128,
}

impl Fraccion {
    /// `numerador ÷ denominador`, entre 0 y 1. Sin denominador, 0.
    pub(crate) fn nueva(numerador: i64, denominador: i64) -> Self {
        Self::exacta(numerador.into(), denominador.into())
    }

    fn exacta(numerador: i128, denominador: i128) -> Self {
        if denominador <= 0 {
            return Self {
                numerador: 0,
                denominador: 1,
            };
        }
        Self {
            numerador: numerador.clamp(0, denominador),
            denominador,
        }
    }

    /// Lo que falta para el todo.
    fn resto(self) -> Self {
        Self {
            numerador: self.denominador - self.numerador,
            ..self
        }
    }

    /// Una parte de esta parte.
    fn por(self, otra: Self) -> Self {
        Self {
            numerador: self.numerador * otra.numerador,
            denominador: self.denominador * otra.denominador,
        }
    }

    /// La parte de un valor, redondeada al entero más cercano (la mitad hacia arriba).
    pub(crate) fn de(self, valor: i64) -> i64 {
        let doble = 2 * i128::from(valor) * self.numerador + self.denominador;
        // Con una parte entre 0 y 1, el resultado cabe donde cabía el valor.
        i64::try_from(doble.div_euclid(2 * self.denominador)).unwrap_or(valor)
    }
}

/// Un porcentaje de 0 a 100 con un decimal, como se escribe y se muestra: lo que se ve es lo que se usa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Porcentaje {
    decimas: u16,
}

impl Porcentaje {
    const TODO: u16 = 1000;

    /// Uno escrito. `None` si no va de 0 a 100.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(crate) fn nuevo(valor: f64) -> Option<Self> {
        (0.0..=100.0).contains(&valor).then(|| Self {
            decimas: (valor * 10.0).round() as u16,
        })
    }

    /// Una parte de un total. `None` sin total.
    pub(crate) fn de(parte: u32, total: u32) -> Option<Self> {
        if total == 0 {
            return None;
        }
        let decimas = Fraccion::nueva(parte.into(), total.into()).de(Self::TODO.into());
        u16::try_from(decimas).ok().map(|decimas| Self { decimas })
    }

    /// De 0 a 100.
    pub(crate) fn valor(self) -> f64 {
        f64::from(self.decimas) / 10.0
    }

    fn fraccion(self) -> Fraccion {
        Fraccion::nueva(self.decimas.into(), Self::TODO.into())
    }
}

/// Los dos porcentajes de la proyección. `None`: no se escribió, o no hay de dónde sacarlo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Porcentajes {
    /// De los pendientes, cuántos se confirmarían.
    pub(crate) confirmacion: Option<Porcentaje>,
    /// De los confirmados, cuántos se devolverían.
    pub(crate) devolucion: Option<Porcentaje>,
}

impl Porcentajes {
    /// Los reales de esos pedidos: confirmados ÷ decididos (confirmados y cancelados), como la calculadora (CAL-05), y
    /// devueltos ÷ terminados (entregados, devueltos y perdidos): lo que sigue en curso todavía no dice nada.
    pub(crate) fn reales(p: &PedidosDeMoneda) -> Self {
        let n = |grupo: &str| p.del_grupo(grupo).pedidos;
        let confirmados = p.confirmados().pedidos;
        let terminados = n("entregado") + n("devolucion") + n("indemnizado_perdido");
        Self {
            confirmacion: Porcentaje::de(confirmados, confirmados + n("cancelado")),
            devolucion: Porcentaje::de(n("devolucion"), terminados),
        }
    }

    /// Estos y, donde no hay, los otros.
    pub(crate) fn o(self, otros: Self) -> Self {
        Self {
            confirmacion: self.confirmacion.or(otros.confirmacion),
            devolucion: self.devolucion.or(otros.devolucion),
        }
    }
}

/// Unos pedidos que se esperan, con su valor en la unidad menor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Esperados {
    pub(crate) pedidos: i64,
    pub(crate) valor: i64,
}

/// Lo que se espera de los pedidos que todavía no terminan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Proyeccion {
    /// De los pendientes, los que se confirmarían.
    pub(crate) confirmaciones: Esperados,
    /// De lo que sigue en curso y de esas confirmaciones, lo que se entregaría.
    pub(crate) entregas: Esperados,
    /// Lo demás.
    pub(crate) devoluciones: Esperados,
    /// La ganancia de las entregas (de los pedidos que la tienen).
    pub(crate) ganancia: i64,
    /// Los fletes de las devoluciones.
    pub(crate) fletes: i64,
    /// Los pedidos en curso o pendientes sin ganancia (les falta el costo): la utilidad no los cuenta.
    pub(crate) sin_ganancia: u32,
}

impl Proyeccion {
    /// Con los dos porcentajes. `None` si falta uno.
    pub(crate) fn de(p: &PedidosDeMoneda, esperado: Porcentajes) -> Option<Self> {
        let confirmacion = esperado.confirmacion?.fraccion();
        let devolucion = esperado.devolucion?.fraccion();
        let pendientes = p.del_grupo("pendiente_confirmacion");
        let en_curso = p.en_curso();
        // Lo que falta devolver para llegar al % esperado de todo lo confirmado, sobre lo que sigue en curso.
        let del_curso = Fraccion::exacta(
            devolucion.numerador * i128::from(p.confirmados().pedidos)
                - devolucion.denominador * i128::from(p.del_grupo("devolucion").pedidos),
            devolucion.denominador * i128::from(en_curso.pedidos),
        );
        let de_los_pendientes = confirmacion.por(devolucion);
        let esperados = |en_curso: i64, pendientes: i64| {
            let confirmaciones = confirmacion.de(pendientes);
            let devoluciones = del_curso.de(en_curso) + de_los_pendientes.de(pendientes);
            (
                confirmaciones,
                en_curso + confirmaciones - devoluciones,
                devoluciones,
            )
        };
        let pedidos = esperados(en_curso.pedidos.into(), pendientes.pedidos.into());
        let valor = esperados(en_curso.valor, pendientes.valor);
        Some(Self {
            confirmaciones: Esperados {
                pedidos: pedidos.0,
                valor: valor.0,
            },
            entregas: Esperados {
                pedidos: pedidos.1,
                valor: valor.1,
            },
            devoluciones: Esperados {
                pedidos: pedidos.2,
                valor: valor.2,
            },
            ganancia: del_curso.resto().de(en_curso.ganancia)
                + confirmacion.por(devolucion.resto()).de(pendientes.ganancia),
            fletes: del_curso.de(en_curso.flete) + de_los_pendientes.de(pendientes.flete),
            sin_ganancia: (en_curso.pedidos - en_curso.con_ganancia)
                + (pendientes.pedidos - pendientes.con_ganancia),
        })
    }

    /// Lo que dejaría lo que todavía no termina.
    pub(crate) fn utilidad(&self) -> i64 {
        self.ganancia - self.fletes
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::dominio::dinero::Sumas;

    /// Los pedidos de una moneda: por grupo, cuántos, el valor, el flete y la ganancia de cada uno.
    pub(crate) fn pedidos(grupos: &[(&str, u32, i64, i64, i64)]) -> PedidosDeMoneda {
        PedidosDeMoneda {
            moneda: "COP".into(),
            grupos: grupos
                .iter()
                .map(|(grupo, n, valor, flete, ganancia)| {
                    let todos = |cada_uno: i64| cada_uno * i64::from(*n);
                    (
                        (*grupo).to_owned(),
                        Sumas {
                            pedidos: *n,
                            valor: todos(*valor),
                            flete: todos(*flete),
                            con_flete: *n,
                            ganancia: todos(*ganancia),
                            con_ganancia: *n,
                            ..Sumas::default()
                        },
                    )
                })
                .collect(),
        }
    }

    pub(crate) fn esperado(confirmacion: f64, devolucion: f64) -> Porcentajes {
        Porcentajes {
            confirmacion: Porcentaje::nuevo(confirmacion),
            devolucion: Porcentaje::nuevo(devolucion),
        }
    }

    /// 100 confirmados (50 entregados, 10 devueltos y 40 en curso), 20 pendientes y 25 cancelados.
    pub(crate) fn ejemplo() -> PedidosDeMoneda {
        pedidos(&[
            ("pendiente_confirmacion", 20, 100_000, 20_000, 30_000),
            ("cancelado", 25, 100_000, 20_000, 30_000),
            ("en_camino", 30, 100_000, 20_000, 30_000),
            ("novedad", 10, 100_000, 20_000, 30_000),
            ("entregado", 50, 100_000, 20_000, 30_000),
            ("devolucion", 10, 100_000, 20_000, 30_000),
        ])
    }

    #[test]
    fn el_porcentaje_de_devolucion_vale_para_todo_lo_confirmado_y_lo_devuelto_cuenta() {
        // 20 % de 100 confirmados: 20 devueltos; ya van 10, así que de los 40 en curso se devuelven 10 (un cuarto).
        // De los 20 pendientes se confirman 10 (50 %) y de esos se devuelven 2.
        let p = Proyeccion::de(&ejemplo(), esperado(50.0, 20.0)).unwrap();
        assert_eq!(
            (p.confirmaciones.pedidos, p.confirmaciones.valor),
            (10, 1_000_000)
        );
        assert_eq!((p.devoluciones.pedidos, p.devoluciones.valor), (12, 1_200_000));
        assert_eq!((p.entregas.pedidos, p.entregas.valor), (38, 3_800_000));
        // 38 entregas a 30.000 y 12 devoluciones a 20.000 de flete, una sola vez.
        assert_eq!((p.ganancia, p.fletes), (1_140_000, 240_000));
        assert_eq!(p.utilidad(), 900_000);
        assert_eq!(p.sin_ganancia, 0);
    }

    #[test]
    fn cada_pedido_que_no_termina_se_entrega_o_se_devuelve() {
        for confirmacion in [0.0, 33.3, 66.7, 100.0] {
            for devolucion in [0.0, 7.7, 25.0, 81.3, 100.0] {
                let p = Proyeccion::de(&ejemplo(), esperado(confirmacion, devolucion)).unwrap();
                assert_eq!(
                    p.entregas.pedidos + p.devoluciones.pedidos,
                    40 + p.confirmaciones.pedidos
                );
                assert_eq!(
                    p.entregas.valor + p.devoluciones.valor,
                    4_000_000 + p.confirmaciones.valor
                );
                assert!(p.entregas.pedidos >= 0 && p.devoluciones.pedidos >= 0);
            }
        }
    }

    #[test]
    fn de_lo_que_esta_en_curso_no_se_devuelve_menos_de_nada_ni_mas_de_todo() {
        // Ya se devolvió más del 5 % esperado: lo que sigue en curso se entregaría todo.
        let p = Proyeccion::de(&ejemplo(), esperado(0.0, 5.0)).unwrap();
        assert_eq!((p.entregas.pedidos, p.devoluciones.pedidos), (40, 0));
        // 90 % no cabe en los 40 en curso: se devolverían todos.
        let p = Proyeccion::de(&ejemplo(), esperado(0.0, 90.0)).unwrap();
        assert_eq!((p.entregas.pedidos, p.devoluciones.pedidos), (0, 40));
        assert_eq!(p.utilidad(), -800_000, "solo quedan los fletes");
    }

    #[test]
    fn un_mes_cerrado_no_proyecta_nada() {
        let cerrado = pedidos(&[
            ("cancelado", 5, 100_000, 20_000, 30_000),
            ("entregado", 8, 100_000, 20_000, 30_000),
            ("devolucion", 2, 100_000, 20_000, 30_000),
        ]);
        let p = Proyeccion::de(&cerrado, Porcentajes::reales(&cerrado)).unwrap();
        assert_eq!(p, Proyeccion::default());
    }

    #[test]
    fn los_reales_son_de_lo_que_ya_se_decidio_y_de_lo_que_ya_termino() {
        let r = Porcentajes::reales(&ejemplo());
        // 100 de 125 decididos; 10 de 60 terminados.
        assert_eq!(r.confirmacion.unwrap().valor(), 80.0);
        assert_eq!(r.devolucion.unwrap().valor(), 16.7);
        // Lo escrito gana; lo que falta sale de lo real.
        let escrito = Porcentajes {
            confirmacion: Porcentaje::nuevo(50.0),
            devolucion: None,
        };
        assert_eq!(escrito.o(r), esperado(50.0, 16.7));

        let sin_terminar = pedidos(&[("pendiente_confirmacion", 3, 100_000, 20_000, 30_000)]);
        let r = Porcentajes::reales(&sin_terminar);
        assert_eq!(r, Porcentajes::default());
        assert_eq!(
            Proyeccion::de(&sin_terminar, r),
            None,
            "sin porcentajes no se inventa nada"
        );
    }

    #[test]
    fn dice_cuantos_no_tienen_ganancia() {
        let mut p = ejemplo();
        p.grupos.get_mut("en_camino").unwrap().con_ganancia = 26;
        p.grupos.get_mut("pendiente_confirmacion").unwrap().con_ganancia = 19;
        assert_eq!(Proyeccion::de(&p, esperado(50.0, 20.0)).unwrap().sin_ganancia, 5);
    }

    #[test]
    fn un_porcentaje_va_de_0_a_100_con_un_decimal() {
        assert_eq!(Porcentaje::nuevo(72.54).unwrap().valor(), 72.5);
        assert_eq!(Porcentaje::nuevo(100.0).unwrap().valor(), 100.0);
        for malo in [-0.1, 100.1, f64::NAN, f64::INFINITY] {
            assert_eq!(Porcentaje::nuevo(malo), None);
        }
        assert_eq!(Porcentaje::de(2, 3).unwrap().valor(), 66.7);
        assert_eq!(Porcentaje::de(0, 0), None);
    }

    #[test]
    fn una_parte_de_un_valor_negativo_tambien_se_redondea() {
        assert_eq!(Fraccion::nueva(1, 3).de(100), 33);
        assert_eq!(Fraccion::nueva(1, 2).de(-5), -2);
        assert_eq!(Fraccion::nueva(5, 0).de(100), 0);
        assert_eq!(Fraccion::nueva(9, 3).de(100), 100, "nunca más que el todo");
    }
}
