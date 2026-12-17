//! EMP-21 · Las pausas activas que un administrador programa a quienes confirman: el día y la hora en la zona de la
//! empresa, cuántos minutos dura (de 1 a 240) y para quiénes. Mientras dura, la persona no trabaja en la empresa.

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nucleo::{ErrorDeCampo, IdUsuario};

/// Lo más que dura una pausa (4 horas, como dice `pausa_duracion_ck`).
pub(crate) const MINUTOS_MAXIMOS: i64 = 240;

/// Hasta cuántos días adelante se programa.
pub(crate) const DIAS_ADELANTE: i64 = 90;

/// A cuántas personas se les programa a la vez.
pub(crate) const PERSONAS_POR_VEZ: usize = 50;

/// Una pausa pedida, ya válida: cuándo empieza (en la zona de la empresa), cuánto dura y para quiénes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosPausa {
    pub(crate) fecha: Date,
    pub(crate) hora: Time,
    pub(crate) minutos: i64,
    /// Sin repetidas, en el orden en que se eligieron.
    pub(crate) usuarios: Vec<IdUsuario>,
}

impl DatosPausa {
    /// `fecha` como AAAA-MM-DD y `hora` como HH:MM (de 00:00 a 23:59). Junta todos los errores.
    pub(crate) fn nuevos(
        fecha: &str,
        hora: &str,
        minutos: i64,
        usuarios: &[i64],
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let fecha_leida = fecha
            .trim()
            .parse::<Date>()
            .ok()
            .filter(|_| fecha.trim().len() == 10);
        if fecha_leida.is_none() {
            errores.push(ErrorDeCampo::nuevo("fecha", "Escribe la fecha como AAAA-MM-DD."));
        }
        let hora_leida = leer_hora(hora);
        if hora_leida.is_none() {
            errores.push(ErrorDeCampo::nuevo(
                "hora",
                "Escribe la hora como HH:MM (de 00:00 a 23:59).",
            ));
        }
        if !(1..=MINUTOS_MAXIMOS).contains(&minutos) {
            errores.push(ErrorDeCampo::nuevo(
                "minutos",
                "La pausa dura de 1 a 240 minutos (4 horas).",
            ));
        }
        let mut elegidos: Vec<IdUsuario> = Vec::new();
        for id in usuarios {
            let usuario = IdUsuario::nuevo(*id);
            if !elegidos.contains(&usuario) {
                elegidos.push(usuario);
            }
        }
        if elegidos.is_empty() {
            errores.push(ErrorDeCampo::nuevo("usuarios", "Elige al menos una persona."));
        } else if elegidos.len() > PERSONAS_POR_VEZ {
            errores.push(ErrorDeCampo::nuevo(
                "usuarios",
                format!("Elige hasta {PERSONAS_POR_VEZ} personas a la vez."),
            ));
        }
        match (fecha_leida, hora_leida) {
            (Some(fecha), Some(hora)) if errores.is_empty() => Ok(Self {
                fecha,
                hora,
                minutos,
                usuarios: elegidos,
            }),
            _ => Err(errores),
        }
    }

    /// Cuándo empieza y cuándo termina, con la hora en la zona de la empresa. Desde el minuto en curso y hasta 90 días
    /// después de `ahora`.
    pub(crate) fn intervalo(
        &self,
        zona: &TimeZone,
        ahora: Timestamp,
    ) -> Result<(Timestamp, Timestamp), ErrorDeCampo> {
        let inicio = zona
            .to_timestamp(self.fecha.to_datetime(self.hora))
            .map_err(|_| ErrorDeCampo::nuevo("hora", "Esa hora no existe ese día. Elige otra."))?;
        let minuto_en_curso = zona
            .to_datetime(ahora)
            .with()
            .second(0)
            .subsec_nanosecond(0)
            .build()
            .ok()
            .and_then(|m| zona.to_timestamp(m).ok())
            .unwrap_or(ahora);
        if inicio < minuto_en_curso {
            return Err(ErrorDeCampo::nuevo(
                "hora",
                "Esa hora ya pasó: elige una desde ahora.",
            ));
        }
        if inicio.duration_since(ahora) > SignedDuration::from_hours(24 * DIAS_ADELANTE) {
            return Err(ErrorDeCampo::nuevo(
                "fecha",
                format!("Programa la pausa dentro de los próximos {DIAS_ADELANTE} días."),
            ));
        }
        let fin = inicio
            .checked_add(SignedDuration::from_mins(self.minutos))
            .map_err(|_| ErrorDeCampo::nuevo("fecha", "Esa fecha no se puede usar."))?;
        Ok((inicio, fin))
    }
}

/// HH:MM o HH:MM:SS (los navegadores mandan los segundos si el campo los pide); sin segundos ni fracciones.
fn leer_hora(texto: &str) -> Option<Time> {
    let texto = texto.trim();
    let hora = texto.parse::<Time>().ok()?;
    let bien_escrita = matches!(texto.len(), 5 | 8) && texto.as_bytes().get(2) == Some(&b':');
    (bien_escrita && hora.subsec_nanosecond() == 0).then(|| hora.with().second(0).build().unwrap_or(hora))
}

/// Si dos intervalos se cruzan (el fin de uno puede ser el inicio del otro).
pub(crate) fn se_cruzan(a: (Timestamp, Timestamp), b: (Timestamp, Timestamp)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used)]

    use jiff::civil::{date, time};

    use super::*;

    fn bogota() -> TimeZone {
        TimeZone::get("America/Bogota").unwrap()
    }

    /// 17 de diciembre de 2026, a las 10:20:30 de Bogotá.
    fn ahora() -> Timestamp {
        bogota()
            .to_timestamp(date(2026, 12, 17).at(10, 20, 30, 0))
            .unwrap()
    }

    fn campos(r: Result<DatosPausa, Vec<ErrorDeCampo>>) -> Vec<String> {
        r.unwrap_err().into_iter().map(|e| e.campo).collect()
    }

    #[test]
    fn se_programa_con_fecha_hora_minutos_y_personas_sin_repetir() {
        let d = DatosPausa::nuevos(" 2026-12-17 ", "15:00", 15, &[3, 4, 3]).unwrap();
        assert_eq!(d.fecha, date(2026, 12, 17));
        assert_eq!(d.hora, time(15, 0, 0, 0));
        assert_eq!(d.usuarios, [IdUsuario::nuevo(3), IdUsuario::nuevo(4)]);
        let con_segundos = DatosPausa::nuevos("2026-12-17", "07:05:00", 240, &[3]).unwrap();
        assert_eq!(con_segundos.hora, time(7, 5, 0, 0));
    }

    #[test]
    fn cada_dato_malo_tiene_su_error() {
        assert_eq!(
            campos(DatosPausa::nuevos("17/12/2026", "3 pm", 0, &[])),
            ["fecha", "hora", "minutos", "usuarios"]
        );
        assert_eq!(
            campos(DatosPausa::nuevos("2026-02-30", "24:00", 241, &[1])),
            ["fecha", "hora", "minutos"]
        );
        assert_eq!(campos(DatosPausa::nuevos("2026-12-17", "9:5", 5, &[1])), ["hora"]);
        let muchas: Vec<i64> = (1..=51).collect();
        let errores = DatosPausa::nuevos("2026-12-17", "15:00", 5, &muchas).unwrap_err();
        assert_eq!(errores[0].mensaje, "Elige hasta 50 personas a la vez.");
    }

    #[test]
    fn empieza_desde_el_minuto_en_curso_y_hasta_noventa_dias_despues() {
        let pausa = |fecha: &str, hora: &str| DatosPausa::nuevos(fecha, hora, 15, &[3]).unwrap();
        let (inicio, fin) = pausa("2026-12-17", "10:20")
            .intervalo(&bogota(), ahora())
            .unwrap();
        assert_eq!(
            inicio,
            bogota()
                .to_timestamp(date(2026, 12, 17).at(10, 20, 0, 0))
                .unwrap()
        );
        assert_eq!(fin.duration_since(inicio), SignedDuration::from_mins(15));
        let error = pausa("2026-12-17", "10:19")
            .intervalo(&bogota(), ahora())
            .unwrap_err();
        assert_eq!(
            (error.campo.as_str(), error.mensaje.as_str()),
            ("hora", "Esa hora ya pasó: elige una desde ahora.")
        );
        assert!(pausa("2027-03-17", "10:00").intervalo(&bogota(), ahora()).is_ok());
        let error = pausa("2027-03-18", "10:21")
            .intervalo(&bogota(), ahora())
            .unwrap_err();
        assert_eq!(error.campo, "fecha");
        // La hora es la de la zona de la empresa: las 15:00 de Guatemala son las 16:00 de Bogotá.
        let guatemala = TimeZone::get("America/Guatemala").unwrap();
        let (inicio, _) = pausa("2026-12-17", "15:00")
            .intervalo(&guatemala, ahora())
            .unwrap();
        assert_eq!(bogota().to_datetime(inicio).time(), time(16, 0, 0, 0));
    }

    #[test]
    fn dos_pausas_se_cruzan_si_comparten_algun_minuto() {
        let t = |h: i8, m: i8| bogota().to_timestamp(date(2026, 12, 17).at(h, m, 0, 0)).unwrap();
        assert!(se_cruzan((t(15, 0), t(15, 15)), (t(15, 10), t(15, 40))));
        assert!(se_cruzan((t(15, 0), t(16, 0)), (t(15, 10), t(15, 20))));
        assert!(
            !se_cruzan((t(15, 0), t(15, 15)), (t(15, 15), t(15, 30))),
            "una sigue a la otra"
        );
        assert!(!se_cruzan((t(9, 0), t(9, 5)), (t(15, 0), t(15, 15))));
    }
}
