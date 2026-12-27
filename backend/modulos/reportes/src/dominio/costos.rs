//! CAJ-01 · Los costos del mes de una tienda (fase 14): lo que se gasta fuera de Dropi, escrito por un administrador en
//! la moneda de la tienda: administrativos y publicidad. Son de todo el mes: a un periodo que no lo cubre entero le toca
//! su parte por días (de un mes de 30, a 10 días les toca un tercio), así 7 días no cargan con el gasto del mes.

use std::fmt;
use std::ops::AddAssign;

use jiff::ToSpan;
use jiff::civil::Date;
use nucleo::ErrorDeCampo;

use super::proyeccion::Fraccion;
use super::{Periodo, dias_entre};

/// Hasta cuánto se puede escribir, en la unidad menor (el mismo tope de la base).
pub(crate) const COSTO_MAXIMO: i64 = 1_000_000_000_000;

/// Un mes, por su primer día.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Mes(Date);

impl Mes {
    /// El mes de ese día.
    pub(crate) fn de(dia: Date) -> Self {
        Self(dia.first_of_month())
    }

    pub(crate) fn primer_dia(self) -> Date {
        self.0
    }

    /// Todos sus días.
    pub(crate) fn periodo(self) -> Periodo {
        Periodo {
            desde: self.0,
            hasta: self.0.last_of_month(),
        }
    }

    /// Los meses que toca un periodo, del más viejo al más nuevo.
    pub(crate) fn del_periodo(periodo: Periodo) -> Vec<Self> {
        let ultimo = Self::de(periodo.hasta);
        std::iter::successors(Some(Self::de(periodo.desde)), |m| {
            m.0.checked_add(1.month()).ok().map(Self)
        })
        .take_while(|m| *m <= ultimo)
        .collect()
    }

    /// Qué parte de sus días está en el periodo.
    fn parte_en(self, periodo: Periodo) -> Fraccion {
        let mes = self.periodo();
        let dias = |p: Periodo| i64::from(dias_entre(p.desde, p.hasta) + 1).max(0);
        Fraccion::nueva(
            dias(Periodo {
                desde: mes.desde.max(periodo.desde),
                hasta: mes.hasta.min(periodo.hasta),
            }),
            dias(mes),
        )
    }
}

/// «2026-12».
impl fmt::Display for Mes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.0.year(), self.0.month())
    }
}

/// Lo que se gastó, en la unidad menor de una moneda.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Costos {
    pub(crate) administrativos: i64,
    pub(crate) publicidad: i64,
}

impl AddAssign for Costos {
    fn add_assign(&mut self, o: Self) {
        self.administrativos += o.administrativos;
        self.publicidad += o.publicidad;
    }
}

impl Costos {
    /// Unos costos escritos: desde 0 hasta [`COSTO_MAXIMO`]. Si no, un error por campo.
    pub(crate) fn nuevos(administrativos: i64, publicidad: i64) -> Result<Self, Vec<ErrorDeCampo>> {
        let errores: Vec<ErrorDeCampo> = [("administrativos", administrativos), ("publicidad", publicidad)]
            .into_iter()
            .filter(|(_, valor)| !(0..=COSTO_MAXIMO).contains(valor))
            .map(|(campo, _)| ErrorDeCampo::nuevo(campo, "Escribe un valor válido, desde 0."))
            .collect();
        if errores.is_empty() {
            Ok(Self {
                administrativos,
                publicidad,
            })
        } else {
            Err(errores)
        }
    }

    pub(crate) fn total(&self) -> i64 {
        self.administrativos + self.publicidad
    }
}

/// Los costos de una tienda en un mes, como están guardados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CostoGuardado {
    pub(crate) tienda: i64,
    pub(crate) mes: Mes,
    pub(crate) moneda: String,
    pub(crate) costos: Costos,
    /// La que se envía al cambiarlos.
    pub(crate) version: i32,
}

/// Los costos que le tocan a un periodo en una moneda.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CostosDelPeriodo {
    pub(crate) costos: Costos,
    /// Los meses del periodo en los que a alguna tienda de esa moneda no le han escrito sus costos: sin ellos, la
    /// utilidad se ve mejor de lo que es.
    pub(crate) sin_escribir: Vec<Mes>,
}

impl CostosDelPeriodo {
    /// `tiendas`: cuántas tiendas usan esa moneda (las de trabajo).
    pub(crate) fn de(guardados: &[CostoGuardado], moneda: &str, tiendas: usize, periodo: Periodo) -> Self {
        let mut r = Self::default();
        for mes in Mes::del_periodo(periodo) {
            let mut del_mes = Costos::default();
            let mut escritos = 0;
            for g in guardados.iter().filter(|g| g.mes == mes && g.moneda == moneda) {
                del_mes += g.costos;
                escritos += 1;
            }
            let parte = mes.parte_en(periodo);
            r.costos += Costos {
                administrativos: parte.de(del_mes.administrativos),
                publicidad: parte.de(del_mes.publicidad),
            };
            if escritos < tiendas {
                r.sin_escribir.push(mes);
            }
        }
        r
    }
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;

    fn periodo(desde: Date, hasta: Date) -> Periodo {
        Periodo { desde, hasta }
    }

    fn guardado(
        tienda: i64,
        mes: Date,
        moneda: &str,
        administrativos: i64,
        publicidad: i64,
    ) -> CostoGuardado {
        CostoGuardado {
            tienda,
            mes: Mes::de(mes),
            moneda: moneda.into(),
            costos: Costos {
                administrativos,
                publicidad,
            },
            version: 1,
        }
    }

    #[test]
    fn un_mes_se_escribe_con_su_ano_y_un_periodo_toca_varios() {
        assert_eq!(Mes::de(date(2026, 2, 17)).to_string(), "2026-02");
        assert_eq!(
            Mes::de(date(2026, 2, 17)).periodo(),
            periodo(date(2026, 2, 1), date(2026, 2, 28))
        );
        let meses = Mes::del_periodo(periodo(date(2026, 11, 30), date(2027, 1, 1)));
        let textos: Vec<String> = meses.iter().map(ToString::to_string).collect();
        assert_eq!(textos, ["2026-11", "2026-12", "2027-01"]);
    }

    #[test]
    fn a_un_periodo_le_toca_su_parte_del_mes_por_dias() {
        // Noviembre tiene 30 días y diciembre 31. 10 de 30 y 31 de 31.
        let guardados = [
            guardado(1, date(2026, 11, 1), "COP", 300_000, 900_000),
            guardado(1, date(2026, 12, 1), "COP", 310_000, 0),
        ];
        let c = CostosDelPeriodo::de(
            &guardados,
            "COP",
            1,
            periodo(date(2026, 11, 21), date(2026, 12, 31)),
        );
        assert_eq!(
            c.costos,
            Costos {
                administrativos: 410_000,
                publicidad: 300_000
            }
        );
        assert_eq!(c.costos.total(), 710_000);
        assert!(c.sin_escribir.is_empty());
        // Un solo día de diciembre: 310.000 ÷ 31.
        let c = CostosDelPeriodo::de(
            &guardados,
            "COP",
            1,
            periodo(date(2026, 12, 5), date(2026, 12, 5)),
        );
        assert_eq!(c.costos.administrativos, 10_000);
    }

    #[test]
    fn suma_las_tiendas_de_la_moneda_y_dice_que_meses_faltan() {
        let guardados = [
            guardado(1, date(2026, 11, 1), "COP", 100, 0),
            guardado(2, date(2026, 11, 1), "COP", 50, 7),
            guardado(1, date(2026, 12, 1), "COP", 31, 0),
            guardado(3, date(2026, 11, 1), "GTQ", 999, 999),
        ];
        let todo = periodo(date(2026, 11, 1), date(2026, 12, 31));
        let c = CostosDelPeriodo::de(&guardados, "COP", 2, todo);
        assert_eq!((c.costos.administrativos, c.costos.publicidad), (181, 7));
        assert_eq!(
            c.sin_escribir,
            [Mes::de(date(2026, 12, 1))],
            "a la tienda 2 le falta diciembre"
        );
        let c = CostosDelPeriodo::de(&guardados, "GTQ", 1, todo);
        assert_eq!(c.costos.total(), 1998, "cada moneda aparte");
        assert_eq!(c.sin_escribir.len(), 1);
    }

    #[test]
    fn los_costos_van_de_cero_al_tope() {
        assert!(Costos::nuevos(0, COSTO_MAXIMO).is_ok());
        let errores = Costos::nuevos(-1, COSTO_MAXIMO + 1).unwrap_err();
        let campos: Vec<&str> = errores.iter().map(|e| e.campo.as_ref()).collect();
        assert_eq!(campos, ["administrativos", "publicidad"]);
    }
}
