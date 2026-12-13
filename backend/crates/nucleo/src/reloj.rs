//! Reloj inyectable. Nada en el código pide la hora directamente (`Timestamp::now()`): así las
//! pruebas la fijan (p. ej. «hoy» en el semáforo de Mi día o la hora de un corte).

use std::fmt;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// Zona horaria de operación: Colombia (`America/Bogota`, sin horario de verano), la misma con la
/// que el sistema actual calcula sus fechas en el Apps Script. Va dentro del binario: no depende
/// del `tzdata` de la imagen de Docker.
pub static ZONA_HORARIA: TimeZone = jiff::tz::get!("America/Bogota");

pub trait Reloj: Send + Sync + fmt::Debug {
    fn ahora(&self) -> Timestamp;

    /// Fecha de hoy en Bogotá.
    fn hoy(&self) -> Date {
        ZONA_HORARIA.to_datetime(self.ahora()).date()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct RelojSistema;

impl Reloj for RelojSistema {
    fn ahora(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// Reloj detenido en un instante, para pruebas.
#[derive(Debug, Clone, Copy)]
pub struct RelojFijo(pub Timestamp);

impl Reloj for RelojFijo {
    fn ahora(&self) -> Timestamp {
        self.0
    }
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn hoy_es_la_fecha_de_bogota() {
        // Las 03:00 UTC del 30 de noviembre son las 22:00 del 29 en Bogotá.
        let reloj = RelojFijo("2026-11-30T03:00:00Z".parse().unwrap());
        assert_eq!(reloj.hoy(), date(2026, 11, 29));
        // A las 05:00 UTC ya es 30 en Bogotá (UTC−5).
        let reloj = RelojFijo("2026-11-30T05:00:00Z".parse().unwrap());
        assert_eq!(reloj.hoy(), date(2026, 11, 30));
    }

    #[test]
    fn la_zona_es_la_de_bogota() {
        assert_eq!(ZONA_HORARIA.iana_name(), Some("America/Bogota"));
    }
}
