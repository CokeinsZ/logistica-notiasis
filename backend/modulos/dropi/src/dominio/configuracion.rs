//! La configuración de la sincronización de una cuenta (DRO-02): cada cuántos minutos corre cada estrategia
//! de día y de noche, y qué horas son «el día» en la zona horaria de su país.

use nucleo::ErrorDeCampo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Configuracion {
    pub(crate) nuevos_dia_min: u16,
    pub(crate) nuevos_noche_min: u16,
    pub(crate) cambios_dia_min: u16,
    pub(crate) cambios_noche_min: u16,
    /// De noche no corre: lo pendiente se confirma de día.
    pub(crate) pendientes_dia_min: u16,
    /// Hora local en que empieza el día (incluida).
    pub(crate) dia_desde: u8,
    /// Hora local en que termina el día (excluida).
    pub(crate) dia_hasta: u8,
}

/// Los valores del ADR 0006: nuevos cada 2 min de 07:00 a 21:00 y cada 15 de noche; cambios cada 5 y 30;
/// pendientes cada 2 de día.
impl Default for Configuracion {
    fn default() -> Self {
        Self {
            nuevos_dia_min: 2,
            nuevos_noche_min: 15,
            cambios_dia_min: 5,
            cambios_noche_min: 30,
            pendientes_dia_min: 2,
            dia_desde: 7,
            dia_hasta: 21,
        }
    }
}

fn en_rango(errores: &mut Vec<ErrorDeCampo>, campo: &str, valor: u16, desde: u16, hasta: u16) {
    if !(desde..=hasta).contains(&valor) {
        errores.push(ErrorDeCampo::nuevo(
            campo,
            format!("Debe ser de {desde} a {hasta}."),
        ));
    }
}

impl Configuracion {
    /// Los mismos límites que la base (`dropi.cuenta`), con un mensaje por campo.
    pub(crate) fn validar(self) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        en_rango(&mut errores, "nuevos_dia_min", self.nuevos_dia_min, 1, 60);
        en_rango(&mut errores, "nuevos_noche_min", self.nuevos_noche_min, 5, 240);
        en_rango(&mut errores, "cambios_dia_min", self.cambios_dia_min, 2, 60);
        en_rango(&mut errores, "cambios_noche_min", self.cambios_noche_min, 5, 240);
        en_rango(&mut errores, "pendientes_dia_min", self.pendientes_dia_min, 1, 60);
        en_rango(&mut errores, "dia_desde", self.dia_desde.into(), 0, 23);
        en_rango(&mut errores, "dia_hasta", self.dia_hasta.into(), 1, 24);
        if self.dia_desde >= self.dia_hasta {
            errores.push(ErrorDeCampo::nuevo(
                "dia_hasta",
                "El día debe terminar después de empezar.",
            ));
        }
        if self.nuevos_noche_min < self.nuevos_dia_min {
            errores.push(ErrorDeCampo::nuevo(
                "nuevos_noche_min",
                "De noche no puede ser más seguido que de día.",
            ));
        }
        if self.cambios_noche_min < self.cambios_dia_min {
            errores.push(ErrorDeCampo::nuevo(
                "cambios_noche_min",
                "De noche no puede ser más seguido que de día.",
            ));
        }
        if errores.is_empty() {
            Ok(self)
        } else {
            Err(errores)
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn campos(c: Configuracion) -> Vec<String> {
        c.validar().unwrap_err().into_iter().map(|e| e.campo).collect()
    }

    #[test]
    fn la_de_omision_es_valida() {
        assert_eq!(Configuracion::default().validar(), Ok(Configuracion::default()));
    }

    #[test]
    fn cada_valor_fuera_de_su_rango_dice_su_campo() {
        let c = Configuracion {
            nuevos_dia_min: 0,
            nuevos_noche_min: 300,
            cambios_dia_min: 1,
            cambios_noche_min: 4,
            pendientes_dia_min: 61,
            dia_desde: 24,
            dia_hasta: 0,
        };
        assert_eq!(
            campos(c),
            [
                "nuevos_dia_min",
                "nuevos_noche_min",
                "cambios_dia_min",
                "cambios_noche_min",
                "pendientes_dia_min",
                "dia_desde",
                "dia_hasta",
                "dia_hasta"
            ]
        );
    }

    #[test]
    fn de_noche_no_es_mas_seguido_y_el_dia_termina_despues_de_empezar() {
        let c = Configuracion {
            nuevos_dia_min: 10,
            nuevos_noche_min: 5,
            cambios_dia_min: 30,
            cambios_noche_min: 20,
            dia_desde: 21,
            dia_hasta: 21,
            ..Configuracion::default()
        };
        assert_eq!(campos(c), ["dia_hasta", "nuevos_noche_min", "cambios_noche_min"]);
    }
}
