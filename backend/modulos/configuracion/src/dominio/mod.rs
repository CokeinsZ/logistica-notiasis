//! Ajustes de una empresa (CFG-01) y sus reglas. Los valores por omisión son los del sistema actual.

use jiff::civil::{Time, time};
use nucleo::ErrorDeCampo;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Ajustes {
    pub(crate) horario_dia_inicio: Time,
    pub(crate) horario_dia_fin: Time,
    pub(crate) monto_anticipo: i64,
    pub(crate) minutos_espera_reflejo: i16,
    pub(crate) alerta_precio: bool,
    pub(crate) alerta_direccion: bool,
    pub(crate) alerta_otro_pedido: bool,
    pub(crate) alerta_historial_cliente: bool,
    pub(crate) alerta_cantidad: bool,
    pub(crate) cantidad_inusual: i16,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self {
            horario_dia_inicio: time(7, 0, 0, 0),
            horario_dia_fin: time(21, 0, 0, 0),
            monto_anticipo: 5_000,
            minutos_espera_reflejo: 60,
            alerta_precio: true,
            alerta_direccion: false,
            alerta_otro_pedido: false,
            alerta_historial_cliente: false,
            alerta_cantidad: false,
            cantidad_inusual: 4,
        }
    }
}

impl Ajustes {
    /// Todos los errores juntos, por campo.
    pub(crate) fn validar(&self) -> Vec<ErrorDeCampo> {
        let mut errores = Vec::new();
        if self.horario_dia_inicio >= self.horario_dia_fin {
            errores.push(ErrorDeCampo::nuevo(
                "horario_dia_fin",
                "El horario de día debe terminar después de empezar.",
            ));
        }
        if !(0..=10_000_000).contains(&self.monto_anticipo) {
            errores.push(ErrorDeCampo::nuevo(
                "monto_anticipo",
                "El anticipo va de $0 a $10.000.000.",
            ));
        }
        if !(5..=1440).contains(&self.minutos_espera_reflejo) {
            errores.push(ErrorDeCampo::nuevo(
                "minutos_espera_reflejo",
                "La espera va de 5 a 1.440 minutos.",
            ));
        }
        if !(2..=100).contains(&self.cantidad_inusual) {
            errores.push(ErrorDeCampo::nuevo(
                "cantidad_inusual",
                "La cantidad inusual va de 2 a 100 unidades.",
            ));
        }
        errores
    }
}

/// `HH:MM` → hora.
pub(crate) fn hora(texto: &str, campo: &str) -> Result<Time, ErrorDeCampo> {
    let error = || ErrorDeCampo::nuevo(campo, "Escribe la hora como HH:MM (p. ej. 07:00).");
    let (h, m) = texto.trim().split_once(':').ok_or_else(error)?;
    let (h, m): (i8, i8) = (h.parse().map_err(|_| error())?, m.parse().map_err(|_| error())?);
    if !(0..=23).contains(&h) || !(0..=59).contains(&m) {
        return Err(error());
    }
    Ok(time(h, m, 0, 0))
}

/// Hora → `HH:MM`.
pub(crate) fn texto_de(hora: Time) -> String {
    format!("{:02}:{:02}", hora.hour(), hora.minute())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_valores_por_omision_son_validos_y_las_horas_se_leen() {
        assert!(Ajustes::default().validar().is_empty());
        assert_eq!(texto_de(hora("7:05", "x").unwrap()), "07:05");
        assert_eq!(texto_de(hora(" 23:59 ", "x").unwrap()), "23:59");
        for mala in ["25:00", "07:60", "-1:00", "siete", "0700"] {
            assert_eq!(hora(mala, "inicio").unwrap_err().campo, "inicio", "{mala}");
        }
    }

    #[test]
    fn junta_todos_los_errores() {
        let ajustes = Ajustes {
            horario_dia_inicio: time(22, 0, 0, 0),
            monto_anticipo: -1,
            minutos_espera_reflejo: 1,
            cantidad_inusual: 1,
            ..Ajustes::default()
        };
        let campos: Vec<String> = ajustes.validar().into_iter().map(|e| e.campo).collect();
        assert_eq!(
            campos,
            [
                "horario_dia_fin",
                "monto_anticipo",
                "minutos_espera_reflejo",
                "cantidad_inusual"
            ]
        );
    }
}
