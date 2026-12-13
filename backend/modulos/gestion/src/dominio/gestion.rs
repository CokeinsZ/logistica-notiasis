//! Una gestión (GES-05 y GES-06): sus datos validados y en qué va un pedido según sus gestiones (el
//! `estadoGestion_` del sistema anterior).

use jiff::civil::{Date, Time};
use jiff::{Timestamp, ToSpan};
use nucleo::texto::parrafos;
use nucleo::{ErrorDeCampo, IdUsuario};

use super::Resultado;

/// Largo máximo de la nota de una gestión (como en el sistema anterior).
pub(crate) const LARGO_NOTA: usize = 1_000;
/// Hasta cuántos días después de hoy se puede programar (evita fechas escritas de más, como 2062).
pub(crate) const DIAS_MAXIMOS_PROGRAMADO: i32 = 90;

/// El día de un programado (GES-12; también en una novedad, GES-18): de mañana a 90 días. Solo los programados
/// llevan día.
pub(crate) fn revisar_dia(programado: bool, dia: Option<Date>, hoy: Date) -> Option<ErrorDeCampo> {
    let mensaje = match (programado, dia) {
        (true, None) => "Elige el día en que el cliente quiere recibirlo.",
        (true, Some(dia)) if dia <= hoy => "Elige un día de mañana en adelante.",
        (true, Some(dia))
            if hoy
                .checked_add(DIAS_MAXIMOS_PROGRAMADO.days())
                .is_ok_and(|limite| dia > limite) =>
        {
            "Elige un día de los próximos 90."
        }
        (true, Some(_)) | (false, None) => return None,
        (false, Some(_)) => "Solo los programados llevan día.",
    };
    Some(ErrorDeCampo::nuevo("programada_para", mensaje))
}

/// Una gestión guardada y vigente (sin anular).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gestion {
    pub(crate) id: i64,
    pub(crate) pedido: i64,
    pub(crate) resultado: Resultado,
    pub(crate) usuario: IdUsuario,
    pub(crate) registrada_en: Timestamp,
    /// El día de la empresa (su zona horaria) en que se registró.
    pub(crate) fecha: Date,
    pub(crate) hora: Time,
    pub(crate) programada_para: Option<Date>,
    pub(crate) esperando_anticipo: bool,
    pub(crate) nota: Option<String>,
    /// GES-06 · Por qué se canceló (el id y el nombre del motivo); solo en un cancelado.
    pub(crate) motivo: Option<(i64, String)>,
}

/// Una gestión por registrar, ya validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosGestion {
    pub(crate) resultado: Resultado,
    pub(crate) programada_para: Option<Date>,
    pub(crate) esperando_anticipo: bool,
    pub(crate) nota: Option<String>,
    /// GES-06 · El motivo de un cancelado (que exista y esté activo lo revisa el caso de uso).
    pub(crate) motivo: Option<i64>,
}

impl DatosGestion {
    /// Valida contra `hoy` (el día de la empresa). Devuelve todos los errores juntos, por campo.
    pub(crate) fn nuevos(
        resultado: Resultado,
        programada_para: Option<Date>,
        esperando_anticipo: bool,
        nota: Option<&str>,
        motivo: Option<i64>,
        hoy: Date,
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        errores.extend(revisar_dia(
            resultado == Resultado::Programado,
            programada_para,
            hoy,
        ));
        if esperando_anticipo && resultado.es_marca() {
            errores.push(ErrorDeCampo::nuevo(
                "esperando_anticipo",
                "El anticipo se espera en un aviso o un programado, no al confirmar o cancelar.",
            ));
        }
        if motivo.is_some() && resultado != Resultado::Cancelado {
            errores.push(ErrorDeCampo::nuevo(
                "motivo_id",
                "Solo los cancelados llevan motivo.",
            ));
        }
        let nota = parrafos("nota", nota, LARGO_NOTA, "La nota va hasta 1.000 caracteres.")
            .map_err(|e| errores.push(e))
            .ok()
            .flatten();
        if !errores.is_empty() {
            return Err(errores);
        }
        Ok(Self {
            resultado,
            programada_para,
            esperando_anticipo,
            nota,
            motivo,
        })
    }
}

/// En qué va un pedido según sus gestiones vigentes, en el orden en que se registraron.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EstadoDeGestion {
    /// Cuántas gestiones vigentes tiene.
    pub(crate) gestiones: usize,
    /// El último aviso que se le dio: 0, 1 o 2.
    pub(crate) aviso: u8,
    pub(crate) esperando_anticipo: bool,
    pub(crate) programada_para: Option<Date>,
    /// La última gestión si es una marca (confirmado o cancelado). Otra gestión después la quita.
    pub(crate) marca: Option<Gestion>,
    pub(crate) ultima: Option<Gestion>,
    /// Alguien lo trabajó hoy.
    pub(crate) hecha_hoy: bool,
}

impl EstadoDeGestion {
    /// `gestiones`: las vigentes del pedido, de la más vieja a la más nueva.
    pub(crate) fn de(gestiones: &[Gestion], hoy: Date) -> Self {
        let mut estado = Self {
            gestiones: gestiones.len(),
            ..Self::default()
        };
        for g in gestiones {
            if g.fecha == hoy {
                estado.hecha_hoy = true;
            }
            if g.resultado.es_marca() {
                estado.marca = Some(g.clone());
            } else {
                estado.marca = None;
                match g.resultado {
                    Resultado::Aviso1 => estado.aviso = estado.aviso.max(1),
                    Resultado::Aviso2 => estado.aviso = 2,
                    _ => {}
                }
                estado.programada_para = g.programada_para;
                estado.esperando_anticipo = g.esperando_anticipo;
            }
            estado.ultima = Some(g.clone());
        }
        estado
    }

    /// El aviso que sigue: sin avisos, el 1; después del 1, el 2; después del 2, ninguno.
    pub(crate) fn siguiente_aviso(&self) -> Option<Resultado> {
        match self.aviso {
            0 => Some(Resultado::Aviso1),
            1 => Some(Resultado::Aviso2),
            _ => None,
        }
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use jiff::civil::{date, time};

    use super::*;

    const HOY: Date = date(2026, 12, 4);

    /// Una gestión de Dalia (usuario 7) sobre el pedido 1, registrada `dia` a las `hora`.
    pub(crate) fn gestion(id: i64, resultado: Resultado, dia: Date, hora: i8) -> Gestion {
        let hora = time(hora, 0, 0, 0);
        Gestion {
            id,
            pedido: 1,
            resultado,
            usuario: IdUsuario::nuevo(7),
            registrada_en: nucleo::ZONA_HORARIA.to_timestamp(dia.to_datetime(hora)).unwrap(),
            fecha: dia,
            hora,
            programada_para: None,
            esperando_anticipo: false,
            nota: None,
            motivo: None,
        }
    }

    #[test]
    fn sin_gestiones_le_toca_el_aviso_1() {
        let estado = EstadoDeGestion::de(&[], HOY);
        assert_eq!(estado.gestiones, 0);
        assert_eq!(estado.siguiente_aviso(), Some(Resultado::Aviso1));
        assert!(!estado.hecha_hoy);
    }

    #[test]
    fn los_avisos_suben_y_el_ultimo_manda_en_el_anticipo_y_el_programado() {
        let ayer = date(2026, 12, 3);
        let mut aviso_1 = gestion(1, Resultado::Aviso1, ayer, 9);
        aviso_1.esperando_anticipo = true;
        let mut programado = gestion(2, Resultado::Programado, ayer, 10);
        programado.programada_para = Some(date(2026, 12, 6));
        let estado = EstadoDeGestion::de(&[aviso_1.clone(), programado.clone()], HOY);
        assert_eq!(estado.aviso, 1);
        assert_eq!(estado.programada_para, Some(date(2026, 12, 6)));
        assert!(!estado.esperando_anticipo, "el programado no esperaba anticipo");
        assert_eq!(estado.siguiente_aviso(), Some(Resultado::Aviso2));

        let aviso_2 = gestion(3, Resultado::Aviso2, HOY, 8);
        let estado = EstadoDeGestion::de(&[aviso_1, programado, aviso_2.clone()], HOY);
        assert_eq!(estado.aviso, 2);
        assert_eq!(estado.programada_para, None, "otra gestión quita el programado");
        assert_eq!(estado.siguiente_aviso(), None);
        assert!(estado.hecha_hoy);
        assert_eq!(estado.ultima, Some(aviso_2));
    }

    #[test]
    fn la_marca_queda_hasta_que_llega_otra_gestion() {
        let confirmado = gestion(1, Resultado::Confirmado, HOY, 9);
        let estado = EstadoDeGestion::de(std::slice::from_ref(&confirmado), HOY);
        assert_eq!(estado.marca, Some(confirmado.clone()));
        let aviso = gestion(2, Resultado::Aviso1, HOY, 10);
        let estado = EstadoDeGestion::de(&[confirmado, aviso], HOY);
        assert_eq!(estado.marca, None);
        assert_eq!(estado.aviso, 1);
    }

    #[test]
    fn programado_con_dia_de_manana_en_adelante() {
        let datos = DatosGestion::nuevos(
            Resultado::Programado,
            Some(date(2026, 12, 5)),
            true,
            Some("  Llamar en la tarde  "),
            None,
            HOY,
        )
        .unwrap();
        assert_eq!(datos.nota.as_deref(), Some("Llamar en la tarde"));
        for dia in [None, Some(HOY), Some(date(2026, 12, 3)), Some(date(2027, 3, 10))] {
            let errores =
                DatosGestion::nuevos(Resultado::Programado, dia, false, None, None, HOY).unwrap_err();
            assert_eq!(errores[0].campo, "programada_para", "{dia:?}");
        }
        assert!(
            DatosGestion::nuevos(
                Resultado::Programado,
                Some(date(2027, 3, 4)),
                false,
                None,
                None,
                HOY
            )
            .is_ok()
        );
    }

    #[test]
    fn solo_los_programados_llevan_dia_y_las_marcas_no_esperan_anticipo() {
        let errores =
            DatosGestion::nuevos(Resultado::Aviso1, Some(date(2026, 12, 5)), false, None, None, HOY)
                .unwrap_err();
        assert_eq!(errores[0].campo, "programada_para");
        let errores = DatosGestion::nuevos(Resultado::Confirmado, None, true, None, None, HOY).unwrap_err();
        assert_eq!(errores[0].campo, "esperando_anticipo");
        let larga = "x".repeat(LARGO_NOTA + 1);
        let errores =
            DatosGestion::nuevos(Resultado::Cancelado, None, true, Some(&larga), None, HOY).unwrap_err();
        let campos: Vec<&str> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["esperando_anticipo", "nota"], "todos los errores juntos");
    }

    #[test]
    fn solo_los_cancelados_llevan_motivo() {
        let cancelado = DatosGestion::nuevos(Resultado::Cancelado, None, false, None, Some(4), HOY).unwrap();
        assert_eq!(cancelado.motivo, Some(4));
        for resultado in [Resultado::Aviso1, Resultado::Aviso2, Resultado::Confirmado] {
            let errores = DatosGestion::nuevos(resultado, None, false, None, Some(4), HOY).unwrap_err();
            assert_eq!(errores[0].campo, "motivo_id", "{resultado:?}");
        }
    }
}
