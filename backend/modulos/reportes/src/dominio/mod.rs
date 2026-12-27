//! Reglas de los reportes, sin base de datos: los conteos por grupo, los periodos y las cifras del desempeño.
//!
//! Las fórmulas son las del sistema anterior (`legado/google-sheets.txt`: `dropiMetricas_`, `ganadores_`,
//! `cuentaDia_`, `desempeno_`), para que den los mismos números con los mismos pedidos y gestiones.

pub(crate) mod caja;
pub(crate) mod calculadora;
pub(crate) mod cancelaciones;
pub(crate) mod costos;
pub(crate) mod dinero;
pub(crate) mod efectividad;
pub(crate) mod logistica;
pub(crate) mod novedades;
pub(crate) mod proyeccion;
pub(crate) mod rendimiento;
pub(crate) mod rentabilidad;

use jiff::ToSpan;
use jiff::civil::Date;
use nucleo::ErrorDeCampo;

/// Cuántos pedidos hay en cada grupo de estados (los de `pedidos.grupo_estado`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PorGrupo {
    pub(crate) pendiente_confirmacion: u32,
    pub(crate) cancelado: u32,
    pub(crate) por_despachar: u32,
    pub(crate) en_camino: u32,
    pub(crate) en_oficina: u32,
    pub(crate) novedad: u32,
    pub(crate) entregado: u32,
    pub(crate) devolucion: u32,
    pub(crate) indemnizado_perdido: u32,
    pub(crate) sin_estado: u32,
}

impl PorGrupo {
    /// Suma `n` pedidos al grupo. `false` si el grupo no existe.
    pub(crate) fn sumar(&mut self, grupo: &str, n: u32) -> bool {
        let contador = match grupo {
            "pendiente_confirmacion" => &mut self.pendiente_confirmacion,
            "cancelado" => &mut self.cancelado,
            "por_despachar" => &mut self.por_despachar,
            "en_camino" => &mut self.en_camino,
            "en_oficina" => &mut self.en_oficina,
            "novedad" => &mut self.novedad,
            "entregado" => &mut self.entregado,
            "devolucion" => &mut self.devolucion,
            "indemnizado_perdido" => &mut self.indemnizado_perdido,
            "sin_estado" => &mut self.sin_estado,
            _ => return false,
        };
        *contador += n;
        true
    }

    pub(crate) fn total(&self) -> u32 {
        self.pendiente_confirmacion
            + self.cancelado
            + self.por_despachar
            + self.en_camino
            + self.en_oficina
            + self.novedad
            + self.entregado
            + self.devolucion
            + self.indemnizado_perdido
            + self.sin_estado
    }

    /// «Confirmados» del tablero: todo lo que avanzó (el total sin los pendientes ni los cancelados).
    pub(crate) fn confirmados(&self) -> u32 {
        self.total() - self.pendiente_confirmacion - self.cancelado
    }
}

/// Un periodo de días (los dos incluidos), en la zona de la empresa o de la cuenta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Periodo {
    pub(crate) desde: Date,
    pub(crate) hasta: Date,
}

impl Periodo {
    /// Un periodo válido de hasta `maximo` días. Sin fechas, es solo `hoy`; con una sola, ese día.
    pub(crate) fn nuevo(
        desde: Option<Date>,
        hasta: Option<Date>,
        hoy: Date,
        maximo: i32,
        texto_maximo: &str,
    ) -> Result<Self, ErrorDeCampo> {
        let (desde, hasta) = match (desde, hasta) {
            (Some(d), Some(h)) => (d, h),
            (Some(d), None) => (d, d),
            (None, Some(h)) => (h, h),
            (None, None) => (hoy, hoy),
        };
        if desde > hasta {
            return Err(ErrorDeCampo::nuevo(
                "desde",
                "La fecha inicial va antes de la final.",
            ));
        }
        if dias_entre(desde, hasta) >= maximo {
            return Err(ErrorDeCampo::nuevo("desde", texto_maximo));
        }
        Ok(Self { desde, hasta })
    }

    /// Los días del periodo, del más nuevo al más viejo (como las tablas del sistema anterior).
    pub(crate) fn dias_al_reves(&self) -> Vec<Date> {
        let mut dias = Vec::new();
        let mut dia = self.hasta;
        while dia >= self.desde {
            dias.push(dia);
            match dia.checked_sub(1.day()) {
                Ok(anterior) => dia = anterior,
                Err(_) => break,
            }
        }
        dias
    }
}

/// Días de `desde` a `hasta` (0 si son el mismo).
pub(crate) fn dias_entre(desde: Date, hasta: Date) -> i32 {
    (hasta - desde).get_days()
}

/// REP-05 · El rango del desempeño por día: por omisión los últimos 7 días hasta hoy; si pasa de 120 días antes
/// de `hasta`, empieza 120 días antes (como `desempeno_` del sistema anterior).
pub(crate) fn rango_de_desempeno(
    desde: Option<Date>,
    hasta: Option<Date>,
    hoy: Date,
) -> Result<Periodo, ErrorDeCampo> {
    let hasta = hasta.unwrap_or(hoy);
    let desde = desde.unwrap_or_else(|| hoy.checked_sub(6.days()).unwrap_or(hoy));
    if desde > hasta {
        return Err(ErrorDeCampo::nuevo(
            "desde",
            "La fecha inicial va antes de la final.",
        ));
    }
    let limite = hasta.checked_sub(MAXIMO_DIAS_DESEMPENO.days()).unwrap_or(hasta);
    Ok(Periodo {
        desde: desde.max(limite),
        hasta,
    })
}

/// Hasta cuántos días antes de `hasta` llega el desempeño por día.
pub(crate) const MAXIMO_DIAS_DESEMPENO: i32 = 120;

/// Lo que resultó de un pedido en un día (uno por pedido: confirmado gana a cancelado y este a gestionado).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Resultado {
    Gestionado,
    Confirmado,
    Cancelado,
}

impl Resultado {
    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "gestionado" => Some(Self::Gestionado),
            "confirmado" => Some(Self::Confirmado),
            "cancelado" => Some(Self::Cancelado),
            _ => None,
        }
    }
}

/// Cuántos pedidos gestionados, confirmados y cancelados.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Cifras {
    pub(crate) gestionados: u32,
    pub(crate) confirmados: u32,
    pub(crate) cancelados: u32,
}

impl Cifras {
    pub(crate) fn sumar(&mut self, resultado: Resultado, n: u32) {
        match resultado {
            Resultado::Gestionado => self.gestionados += n,
            Resultado::Confirmado => self.confirmados += n,
            Resultado::Cancelado => self.cancelados += n,
        }
    }

    pub(crate) fn total(&self) -> u32 {
        self.gestionados + self.confirmados + self.cancelados
    }
}

/// Las franjas del día: antes de las 12:00, de 12:00 a 18:00 y desde las 18:00.
pub(crate) const FRANJAS: usize = 3;

/// Las cifras de un día, en total y por franja (la hora del resultado que ganó decide la franja).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CifrasDelDia {
    pub(crate) total: Cifras,
    pub(crate) franjas: [Cifras; FRANJAS],
}

impl CifrasDelDia {
    /// `franja`: 0, 1 o 2 (otra se ignora en las franjas, pero cuenta en el total).
    pub(crate) fn sumar(&mut self, resultado: Resultado, franja: usize, n: u32) {
        self.total.sumar(resultado, n);
        if let Some(f) = self.franjas.get_mut(franja) {
            f.sumar(resultado, n);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn los_confirmados_del_tablero_son_todo_lo_que_avanzo() {
        let mut g = PorGrupo::default();
        for (grupo, n) in [
            ("pendiente_confirmacion", 3),
            ("cancelado", 2),
            ("por_despachar", 4),
            ("entregado", 5),
            ("sin_estado", 1),
        ] {
            assert!(g.sumar(grupo, n));
        }
        assert!(!g.sumar("otro", 1));
        assert_eq!(g.total(), 15);
        assert_eq!(g.confirmados(), 10);
    }

    #[test]
    fn el_periodo_es_hoy_por_omision_y_no_pasa_del_maximo() {
        let hoy = date(2026, 12, 5);
        let p = Periodo::nuevo(None, None, hoy, 731, "máximo").unwrap();
        assert_eq!((p.desde, p.hasta), (hoy, hoy));
        let p = Periodo::nuevo(Some(date(2026, 12, 1)), None, hoy, 731, "máximo").unwrap();
        assert_eq!((p.desde, p.hasta), (date(2026, 12, 1), date(2026, 12, 1)));
        let error = Periodo::nuevo(Some(hoy), Some(date(2026, 12, 4)), hoy, 731, "máximo").unwrap_err();
        assert_eq!(error.campo, "desde");
        assert!(Periodo::nuevo(Some(date(2025, 1, 1)), Some(hoy), hoy, 731, "máximo").is_ok());
        let error = Periodo::nuevo(Some(date(2024, 12, 4)), Some(hoy), hoy, 731, "máximo").unwrap_err();
        assert_eq!(error.mensaje, "máximo");
    }

    #[test]
    fn los_dias_van_del_mas_nuevo_al_mas_viejo() {
        let p = Periodo {
            desde: date(2026, 11, 29),
            hasta: date(2026, 12, 1),
        };
        assert_eq!(
            p.dias_al_reves(),
            [date(2026, 12, 1), date(2026, 11, 30), date(2026, 11, 29)]
        );
    }

    #[test]
    fn el_desempeno_es_de_7_dias_por_omision_y_llega_a_120_antes() {
        let hoy = date(2026, 12, 5);
        let p = rango_de_desempeno(None, None, hoy).unwrap();
        assert_eq!((p.desde, p.hasta), (date(2026, 11, 29), hoy));
        // Como `desempeno_`: si empieza antes, empieza 120 días antes de `hasta` (121 días en la tabla).
        let p = rango_de_desempeno(Some(date(2026, 1, 1)), Some(hoy), hoy).unwrap();
        assert_eq!(p.desde, date(2026, 8, 7));
        assert_eq!(p.dias_al_reves().len(), 121);
        assert!(rango_de_desempeno(Some(hoy), Some(date(2026, 12, 4)), hoy).is_err());
    }

    #[test]
    fn cada_resultado_suma_en_su_franja() {
        let mut dia = CifrasDelDia::default();
        dia.sumar(Resultado::Confirmado, 0, 2);
        dia.sumar(Resultado::Gestionado, 2, 1);
        dia.sumar(Resultado::Cancelado, 1, 3);
        assert_eq!(dia.total.total(), 6);
        assert_eq!(
            dia.franjas[1],
            Cifras {
                cancelados: 3,
                ..Cifras::default()
            }
        );
        assert_eq!(Resultado::desde_clave("confirmado"), Some(Resultado::Confirmado));
        assert_eq!(Resultado::desde_clave("otro"), None);
    }
}
