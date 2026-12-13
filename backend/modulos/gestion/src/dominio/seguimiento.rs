//! GES-18 y GES-19 · El seguimiento de lo que ya salió: las novedades que reporta la transportadora y los pedidos
//! que esperan en una oficina. Cada uno se gestiona en su proceso (`gestion.proceso`) con sus resultados:
//!
//! - **novedad**: contactado, sin respuesta, programado (el cliente lo quiere otro día: se esconde hasta ese
//!   día), solucionado (la solución ya se reportó en dropi.co) o devolución pedida (el cliente ya no lo quiere);
//! - **oficina**: aviso 1 y aviso 2 (los recordatorios por WhatsApp, con la dirección de la oficina), contactado,
//!   sin respuesta o devolución pedida.
//!
//! Solucionado y devolución pedida **cierran** el seguimiento: el pedido queda al final, esperando que Dropi lo
//! saque de novedad u oficina (el token es de solo lectura: la solución se reporta a mano en dropi.co). Solo
//! cuentan las gestiones desde que el pedido entró a su grupo: si vuelve a novedad, empieza de cero.

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use nucleo::texto::parrafos;
use nucleo::{ErrorDeCampo, IdUsuario};

use super::gestion::{LARGO_NOTA, revisar_dia};
use super::pedido::{EN_OFICINA, NOVEDAD};

/// Lo que se sigue: una novedad o un pedido en oficina.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Proceso {
    Novedad,
    Oficina,
}

impl Proceso {
    pub(crate) const TODOS: [Self; 2] = [Self::Novedad, Self::Oficina];

    /// Clave estable (la de `gestion.proceso` y la API).
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Novedad => "novedad",
            Self::Oficina => "oficina",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|p| p.clave() == clave)
    }

    /// El grupo de `pedidos` que sigue.
    pub(crate) const fn grupo(self) -> &'static str {
        match self {
            Self::Novedad => NOVEDAD,
            Self::Oficina => EN_OFICINA,
        }
    }

    /// El proceso de un pedido según su grupo: `None` si no está en novedad ni en oficina.
    pub(crate) fn del_grupo(grupo: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|p| p.grupo() == grupo)
    }

    /// Los resultados que se registran en este proceso (los de `gestion_resultado_ck`).
    pub(crate) const fn resultados(self) -> &'static [ResultadoDeSeguimiento] {
        use ResultadoDeSeguimiento as R;
        match self {
            Self::Novedad => &[
                R::Contactado,
                R::SinRespuesta,
                R::Programado,
                R::Solucionado,
                R::DevolucionPedida,
            ],
            Self::Oficina => &[
                R::Aviso1,
                R::Aviso2,
                R::Contactado,
                R::SinRespuesta,
                R::DevolucionPedida,
            ],
        }
    }
}

/// Lo que se registró al seguir un pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ResultadoDeSeguimiento {
    Aviso1,
    Aviso2,
    Contactado,
    SinRespuesta,
    Programado,
    Solucionado,
    DevolucionPedida,
}

impl ResultadoDeSeguimiento {
    pub(crate) const TODOS: [Self; 7] = [
        Self::Aviso1,
        Self::Aviso2,
        Self::Contactado,
        Self::SinRespuesta,
        Self::Programado,
        Self::Solucionado,
        Self::DevolucionPedida,
    ];

    /// Clave estable (la de `gestion.resultado` y la API).
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Aviso1 => "aviso_1",
            Self::Aviso2 => "aviso_2",
            Self::Contactado => "contactado",
            Self::SinRespuesta => "sin_respuesta",
            Self::Programado => "programado",
            Self::Solucionado => "solucionado",
            Self::DevolucionPedida => "devolucion_pedida",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|r| r.clave() == clave)
    }

    /// Solucionado o devolución pedida: cierra el seguimiento hasta que Dropi saque el pedido del grupo.
    pub(crate) const fn cierra(self) -> bool {
        matches!(self, Self::Solucionado | Self::DevolucionPedida)
    }
}

/// Una gestión de seguimiento guardada y vigente (sin anular).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GestionDeSeguimiento {
    pub(crate) id: i64,
    pub(crate) pedido: i64,
    pub(crate) proceso: Proceso,
    pub(crate) resultado: ResultadoDeSeguimiento,
    pub(crate) usuario: IdUsuario,
    pub(crate) registrada_en: Timestamp,
    /// El día de la empresa (su zona horaria) en que se registró.
    pub(crate) fecha: Date,
    pub(crate) hora: Time,
    pub(crate) programada_para: Option<Date>,
    pub(crate) nota: Option<String>,
}

/// Una gestión de seguimiento por registrar, ya validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosSeguimiento {
    pub(crate) proceso: Proceso,
    pub(crate) resultado: ResultadoDeSeguimiento,
    pub(crate) programada_para: Option<Date>,
    pub(crate) nota: Option<String>,
}

impl DatosSeguimiento {
    /// Valida contra `hoy` (el día de la empresa). Devuelve todos los errores juntos, por campo.
    pub(crate) fn nuevos(
        proceso: Proceso,
        resultado: ResultadoDeSeguimiento,
        programada_para: Option<Date>,
        nota: Option<&str>,
        hoy: Date,
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        if !proceso.resultados().contains(&resultado) {
            errores.push(ErrorDeCampo::nuevo(
                "resultado",
                match proceso {
                    Proceso::Novedad => {
                        "En una novedad: contactado, sin respuesta, programado, solucionado o devolución pedida."
                    }
                    Proceso::Oficina => {
                        "En oficina: aviso 1, aviso 2, contactado, sin respuesta o devolución pedida."
                    }
                },
            ));
        }
        errores.extend(revisar_dia(
            resultado == ResultadoDeSeguimiento::Programado,
            programada_para,
            hoy,
        ));
        let nota = parrafos("nota", nota, LARGO_NOTA, "La nota va hasta 1.000 caracteres.")
            .map_err(|e| errores.push(e))
            .ok()
            .flatten();
        if !errores.is_empty() {
            return Err(errores);
        }
        Ok(Self {
            proceso,
            resultado,
            programada_para,
            nota,
        })
    }
}

/// En qué va el seguimiento de un pedido desde que entró a su grupo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EstadoDeSeguimiento {
    /// Cuántas gestiones tiene desde que entró.
    pub(crate) gestiones: usize,
    /// En oficina, el último aviso que se le dio: 0, 1 o 2.
    pub(crate) aviso: u8,
    /// El día que pidió el cliente, si la última es un programado.
    pub(crate) programada_para: Option<Date>,
    pub(crate) ultima: Option<GestionDeSeguimiento>,
    /// Alguien lo siguió hoy.
    pub(crate) hecha_hoy: bool,
}

impl EstadoDeSeguimiento {
    /// `gestiones`: las vigentes del pedido en su proceso, de la más vieja a la más nueva. Cuentan las
    /// registradas desde que entró a su grupo (`desde`).
    pub(crate) fn de(gestiones: &[GestionDeSeguimiento], desde: Timestamp, hoy: Date) -> Self {
        let mut estado = Self::default();
        for g in gestiones.iter().filter(|g| g.registrada_en >= desde) {
            estado.gestiones += 1;
            if g.fecha == hoy {
                estado.hecha_hoy = true;
            }
            match g.resultado {
                ResultadoDeSeguimiento::Aviso1 => estado.aviso = estado.aviso.max(1),
                ResultadoDeSeguimiento::Aviso2 => estado.aviso = 2,
                _ => {}
            }
            estado.programada_para = g.programada_para;
            estado.ultima = Some(g.clone());
        }
        estado
    }

    /// La última gestión, si cerró el seguimiento (solucionado o devolución pedida).
    pub(crate) fn cierre(&self) -> Option<&GestionDeSeguimiento> {
        self.ultima.as_ref().filter(|g| g.resultado.cierra())
    }

    /// En oficina, el aviso que sigue: sin avisos, el 1; después del 1, el 2; después del 2, ninguno.
    pub(crate) fn siguiente_aviso(&self) -> Option<ResultadoDeSeguimiento> {
        match self.aviso {
            0 => Some(ResultadoDeSeguimiento::Aviso1),
            1 => Some(ResultadoDeSeguimiento::Aviso2),
            _ => None,
        }
    }

    /// Programado para otro día: se esconde hasta ese día.
    pub(crate) fn programado_despues_de(&self, hoy: Date) -> bool {
        self.programada_para.is_some_and(|dia| dia > hoy)
    }
}

/// El turno de un pedido en la lista: primero lo que falta seguir hoy, luego lo seguido hoy, después lo
/// programado para otro día y al final lo cerrado (esperando a Dropi). Dentro de cada uno, el que lleva más
/// tiempo en el grupo primero (`desde`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Turno {
    PorSeguir,
    SeguidoHoy,
    Programado,
    Cerrado,
}

impl Turno {
    pub(crate) fn de(estado: &EstadoDeSeguimiento, hoy: Date) -> Self {
        if estado.cierre().is_some() {
            Self::Cerrado
        } else if estado.programado_despues_de(hoy) {
            Self::Programado
        } else if estado.hecha_hoy {
            Self::SeguidoHoy
        } else {
            Self::PorSeguir
        }
    }

    /// Clave para la API.
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::PorSeguir => "por_seguir",
            Self::SeguidoHoy => "seguido_hoy",
            Self::Programado => "programado",
            Self::Cerrado => "cerrado",
        }
    }
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::{date, time};

    use super::*;

    const HOY: Date = date(2026, 12, 12);

    fn en(dia: Date, hora: i8) -> Timestamp {
        nucleo::ZONA_HORARIA
            .to_timestamp(dia.to_datetime(time(hora, 0, 0, 0)))
            .unwrap()
    }

    fn seguimiento(id: i64, resultado: ResultadoDeSeguimiento, dia: Date, hora: i8) -> GestionDeSeguimiento {
        GestionDeSeguimiento {
            id,
            pedido: 1,
            proceso: Proceso::Oficina,
            resultado,
            usuario: IdUsuario::nuevo(7),
            registrada_en: en(dia, hora),
            fecha: dia,
            hora: time(hora, 0, 0, 0),
            programada_para: None,
            nota: None,
        }
    }

    #[test]
    fn las_claves_van_y_vuelven_y_cada_proceso_sigue_su_grupo() {
        for r in ResultadoDeSeguimiento::TODOS {
            assert_eq!(ResultadoDeSeguimiento::desde_clave(r.clave()), Some(r));
        }
        for p in Proceso::TODOS {
            assert_eq!(Proceso::desde_clave(p.clave()), Some(p));
            assert_eq!(Proceso::del_grupo(p.grupo()), Some(p));
        }
        assert_eq!(Proceso::del_grupo("pendiente_confirmacion"), None);
        assert_eq!(Proceso::desde_clave("confirmacion"), None);
    }

    #[test]
    fn cada_proceso_acepta_sus_resultados() {
        use ResultadoDeSeguimiento as R;
        assert!(DatosSeguimiento::nuevos(Proceso::Novedad, R::Solucionado, None, None, HOY).is_ok());
        assert!(DatosSeguimiento::nuevos(Proceso::Oficina, R::Aviso2, None, None, HOY).is_ok());
        for (proceso, resultado) in [
            (Proceso::Novedad, R::Aviso1),
            (Proceso::Oficina, R::Solucionado),
            (Proceso::Oficina, R::Programado),
        ] {
            let errores = DatosSeguimiento::nuevos(
                proceso,
                resultado,
                (resultado == R::Programado).then(|| date(2026, 12, 14)),
                None,
                HOY,
            )
            .unwrap_err();
            assert_eq!(errores[0].campo, "resultado", "{proceso:?} {resultado:?}");
        }
    }

    #[test]
    fn el_programado_lleva_dia_y_la_nota_su_largo() {
        use ResultadoDeSeguimiento as R;
        let datos = DatosSeguimiento::nuevos(
            Proceso::Novedad,
            R::Programado,
            Some(date(2026, 12, 15)),
            Some("  Lo recibe el lunes  "),
            HOY,
        )
        .unwrap();
        assert_eq!(datos.nota.as_deref(), Some("Lo recibe el lunes"));
        let larga = "x".repeat(LARGO_NOTA + 1);
        let errores = DatosSeguimiento::nuevos(Proceso::Novedad, R::Programado, Some(HOY), Some(&larga), HOY)
            .unwrap_err();
        let campos: Vec<&str> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["programada_para", "nota"], "todos los errores juntos");
        let errores = DatosSeguimiento::nuevos(
            Proceso::Novedad,
            R::Contactado,
            Some(date(2026, 12, 15)),
            None,
            HOY,
        )
        .unwrap_err();
        assert_eq!(errores[0].campo, "programada_para");
    }

    #[test]
    fn solo_cuenta_lo_registrado_desde_que_entro_y_los_avisos_suben() {
        use ResultadoDeSeguimiento as R;
        let antes = seguimiento(1, R::Aviso2, date(2026, 12, 1), 9);
        let aviso_1 = seguimiento(2, R::Aviso1, date(2026, 12, 11), 9);
        let entro = en(date(2026, 12, 10), 8);
        let estado = EstadoDeSeguimiento::de(&[antes.clone(), aviso_1.clone()], entro, HOY);
        assert_eq!(estado.gestiones, 1, "lo de la vez anterior no cuenta");
        assert_eq!(estado.aviso, 1);
        assert_eq!(estado.siguiente_aviso(), Some(R::Aviso2));
        assert!(!estado.hecha_hoy);
        assert_eq!(Turno::de(&estado, HOY), Turno::PorSeguir);

        let aviso_2 = seguimiento(3, R::Aviso2, HOY, 10);
        let estado = EstadoDeSeguimiento::de(&[antes, aviso_1, aviso_2.clone()], entro, HOY);
        assert_eq!(estado.aviso, 2);
        assert_eq!(estado.siguiente_aviso(), None);
        assert_eq!(estado.ultima, Some(aviso_2));
        assert_eq!(Turno::de(&estado, HOY), Turno::SeguidoHoy);
    }

    #[test]
    fn solucionado_cierra_y_el_programado_espera_su_dia() {
        use ResultadoDeSeguimiento as R;
        let entro = en(date(2026, 12, 10), 8);
        let mut programado = seguimiento(1, R::Programado, date(2026, 12, 11), 9);
        programado.programada_para = Some(date(2026, 12, 14));
        let estado = EstadoDeSeguimiento::de(std::slice::from_ref(&programado), entro, HOY);
        assert_eq!(Turno::de(&estado, HOY), Turno::Programado);
        assert_eq!(
            Turno::de(&estado, date(2026, 12, 14)),
            Turno::PorSeguir,
            "el día que pidió vuelve a la lista"
        );

        let solucionado = seguimiento(2, R::Solucionado, HOY, 11);
        let estado = EstadoDeSeguimiento::de(&[programado, solucionado.clone()], entro, HOY);
        assert_eq!(estado.cierre(), Some(&solucionado));
        assert_eq!(estado.programada_para, None, "otra gestión quita el programado");
        assert_eq!(Turno::de(&estado, HOY), Turno::Cerrado);
        assert!(Turno::PorSeguir < Turno::SeguidoHoy && Turno::Programado < Turno::Cerrado);
    }
}
