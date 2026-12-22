//! Qué le toca a una cuenta y qué días recorre cada estrategia (ADR 0006). Todo se decide en la zona horaria
//! del país de la cuenta (ADR 0014): ahí están «hoy», «el día» y «la noche».
//!
//! | Estrategia | Qué trae | Cuándo |
//! |---|---|---|
//! | Pedidos | Uno por uno: los que una persona pidió traer (DRO-07) y los que el sistema dejó para verificar (los que dejaron la lista de pendientes y los ausentes que la regla del 70 % no deja retirar) | En la siguiente vuelta, de a 20 |
//! | Pendientes | `PENDIENTE CONFIRMACION` de los últimos 7 días | Cada 2 min de día |
//! | Nuevos | Creados hoy (y ayer, hasta la 01:00) | Cada 2 min de día, 15 de noche |
//! | Cambios | Con cambio de estado hoy (y ayer, hasta la 01:00), de cualquier antigüedad | Cada 5 min de día, 30 de noche |
//! | Conciliación | Los 7 días anteriores y 3 que rotan hasta 75 días atrás | Una vez por noche, o a pedido |
//! | Historial | Día por día hacia atrás, hasta la fecha configurada | De noche, o también de día al conectar la cuenta |
//! | Detalle | El pedido completo (ganancia exacta y costo del día del pedido) de los que lo necesitan, con lo que sobra del límite | Cada 2 min mientras haya (DIN-03) |
//!
//! «Traer de Dropi» (`forzada_en`) hace correr pendientes, nuevos y cambios aunque no les toque.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};

use super::Configuracion;

/// Días hacia atrás de la estrategia de pendientes (hoy incluido).
pub(crate) const DIAS_PENDIENTES: i32 = 7;
/// La conciliación revisa los días anteriores a hoy…
pub(crate) const DIAS_CONCILIACION: i32 = 7;
/// …y otros que rotan, hasta esta antigüedad…
pub(crate) const DIAS_ROTACION: i32 = 75;
/// …de a tantos por noche.
pub(crate) const DIAS_ROTANDO_POR_NOCHE: i32 = 3;
/// Hasta esta hora local, «hoy» incluye también ayer (los pedidos de las 23:59 que llegan tarde).
const HORA_QUE_INCLUYE_AYER: i8 = 1;
/// DIN-03 · Cada cuánto, de día y de noche, se piden pedidos completos mientras haya pedidos que los necesiten.
pub(crate) const MINUTOS_DETALLE: i64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Estrategia {
    Pedidos,
    Pendientes,
    Nuevos,
    Cambios,
    Conciliacion,
    Historial,
    Detalle,
}

impl Estrategia {
    pub(crate) const TODAS: [Self; 7] = [
        Self::Pedidos,
        Self::Pendientes,
        Self::Nuevos,
        Self::Cambios,
        Self::Conciliacion,
        Self::Historial,
        Self::Detalle,
    ];

    /// Clave estable (la de `dropi.ejecucion.estrategias` y la API).
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Pedidos => "pedidos",
            Self::Pendientes => "pendientes",
            Self::Nuevos => "nuevos",
            Self::Cambios => "cambios",
            Self::Conciliacion => "conciliacion",
            Self::Historial => "historial",
            Self::Detalle => "detalle",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|e| e.clave() == clave)
    }
}

/// Lo que se sabe de una cuenta para decidir qué le toca.
#[derive(Debug, Clone)]
pub(crate) struct Situacion {
    pub(crate) configuracion: Configuracion,
    pub(crate) zona: TimeZone,
    /// La última vez que una persona pidió «Traer de Dropi».
    pub(crate) forzada_en: Option<Timestamp>,
    pub(crate) nuevos_en: Option<Timestamp>,
    pub(crate) cambios_en: Option<Timestamp>,
    pub(crate) pendientes_en: Option<Timestamp>,
    pub(crate) conciliacion_en: Option<Timestamp>,
    /// Quedan días de una conciliación empezada (la de anoche o una pedida).
    pub(crate) conciliacion_empezada: bool,
    /// Hay fecha de historial y todavía no se llegó a ella.
    pub(crate) historial_pendiente: bool,
    /// El historial corre también de día (al conectar la cuenta o al recargarlo).
    pub(crate) historial_ya: bool,
    /// Hay pedidos que alguien pidió traer.
    pub(crate) refrescos: bool,
    /// DIN-03 · Cuándo empezó la última pasada de «detalle».
    pub(crate) detalle_en: Option<Timestamp>,
    /// DIN-03 · Al terminar la última vuelta había pedidos que necesitaban el pedido completo.
    pub(crate) detalles_pendientes: bool,
}

impl Situacion {
    fn local(&self, ahora: Timestamp) -> DateTime {
        self.zona.to_datetime(ahora)
    }

    pub(crate) fn es_de_dia(&self, ahora: Timestamp) -> bool {
        let hora = self.local(ahora).hour();
        i16::from(self.configuracion.dia_desde) <= i16::from(hora)
            && i16::from(hora) < i16::from(self.configuracion.dia_hasta)
    }

    /// Cuándo empezó la noche en curso (sirve de noche: la conciliación corre una vez por noche).
    fn inicio_de_la_noche(&self, ahora: Timestamp) -> Timestamp {
        let local = self.local(ahora);
        let hasta = i32::from(self.configuracion.dia_hasta);
        let dia = if i32::from(local.hour()) >= hasta {
            local.date()
        } else {
            local.date().saturating_sub(1.day())
        };
        let inicio = dia
            .to_datetime(jiff::civil::Time::midnight())
            .saturating_add(hasta.hours());
        self.zona
            .to_ambiguous_timestamp(inicio)
            .compatible()
            .unwrap_or(ahora)
    }

    /// `ultima` vencida: nunca corrió, ya pasó su intervalo o alguien pidió traer después.
    fn vencida(&self, ultima: Option<Timestamp>, minutos: u16, ahora: Timestamp) -> bool {
        match ultima {
            None => true,
            Some(t) => {
                ahora.duration_since(t) >= SignedDuration::from_mins(i64::from(minutos))
                    || self.forzada_en.is_some_and(|f| f > t)
            }
        }
    }

    /// Lo que toca ahora, en el orden en que se hace: lo que pidió una persona, lo que más importa a Mi día
    /// y luego lo demás.
    pub(crate) fn tareas(&self, ahora: Timestamp) -> Vec<Estrategia> {
        let c = &self.configuracion;
        let de_dia = self.es_de_dia(ahora);
        let forzada = self
            .forzada_en
            .is_some_and(|f| self.pendientes_en.is_none_or(|p| f > p));
        let mut tareas = Vec::new();
        if self.refrescos {
            tareas.push(Estrategia::Pedidos);
        }
        if (de_dia && self.vencida(self.pendientes_en, c.pendientes_dia_min, ahora)) || forzada {
            tareas.push(Estrategia::Pendientes);
        }
        let (nuevos, cambios) = if de_dia {
            (c.nuevos_dia_min, c.cambios_dia_min)
        } else {
            (c.nuevos_noche_min, c.cambios_noche_min)
        };
        if self.vencida(self.nuevos_en, nuevos, ahora) {
            tareas.push(Estrategia::Nuevos);
        }
        if self.vencida(self.cambios_en, cambios, ahora) {
            tareas.push(Estrategia::Cambios);
        }
        let toca_conciliar = !de_dia
            && self
                .conciliacion_en
                .is_none_or(|t| t < self.inicio_de_la_noche(ahora));
        if self.conciliacion_empezada || toca_conciliar {
            tareas.push(Estrategia::Conciliacion);
        }
        if self.historial_pendiente && (self.historial_ya || !de_dia) {
            tareas.push(Estrategia::Historial);
        }
        // Al final: usa lo que sobra del límite. «Traer de Dropi» no la apura.
        let detalle_vencido = self
            .detalle_en
            .is_none_or(|t| ahora.duration_since(t) >= SignedDuration::from_mins(MINUTOS_DETALLE));
        if self.detalles_pendientes && detalle_vencido {
            tareas.push(Estrategia::Detalle);
        }
        tareas
    }

    /// El día de hoy en la zona de la cuenta.
    pub(crate) fn hoy(&self, ahora: Timestamp) -> Date {
        self.local(ahora).date()
    }

    /// Los días de «nuevos» y «cambios»: hoy y, hasta la 01:00, también ayer (del más viejo al más nuevo).
    pub(crate) fn dias_recientes(&self, ahora: Timestamp) -> Vec<Date> {
        let local = self.local(ahora);
        let hoy = local.date();
        if local.hour() < HORA_QUE_INCLUYE_AYER {
            vec![hoy.saturating_sub(1.day()), hoy]
        } else {
            vec![hoy]
        }
    }
}

/// Los días que recorre la estrategia de pendientes: los últimos 7, hoy incluido.
pub(crate) fn rango_de_pendientes(hoy: Date) -> (Date, Date) {
    (hoy.saturating_sub((DIAS_PENDIENTES - 1).days()), hoy)
}

/// Los días de la conciliación de esta noche: los 7 anteriores a hoy y 3 que rotan desde el 8.º hasta el 75.º
/// día atrás (luego vuelve a empezar). Devuelve los días, del más nuevo al más viejo, y dónde sigue la
/// rotación mañana.
pub(crate) fn dias_de_conciliacion(hoy: Date, cursor: Option<Date>) -> (Vec<Date>, Date) {
    let primero_rotando = hoy.saturating_sub((DIAS_CONCILIACION + 1).days());
    let ultimo_rotando = hoy.saturating_sub(DIAS_ROTACION.days());
    let mut dias: Vec<Date> = (1..=DIAS_CONCILIACION)
        .map(|n| hoy.saturating_sub(n.days()))
        .collect();
    let mut dia = cursor
        .filter(|c| *c <= primero_rotando && *c >= ultimo_rotando)
        .unwrap_or(primero_rotando);
    for _ in 0..DIAS_ROTANDO_POR_NOCHE {
        dias.push(dia);
        dia = dia.saturating_sub(1.day());
        if dia < ultimo_rotando {
            dia = primero_rotando;
        }
    }
    (dias, dia)
}

/// Los días de una conciliación pedida (DRO-08): los 7 anteriores a hoy.
pub(crate) fn dias_de_conciliacion_pedida(hoy: Date) -> Vec<Date> {
    (1..=DIAS_CONCILIACION)
        .map(|n| hoy.saturating_sub(n.days()))
        .collect()
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;

    fn bogota() -> TimeZone {
        TimeZone::get("America/Bogota").unwrap()
    }

    /// Una hora de Bogotá del 3 de diciembre de 2026.
    fn a_las(hora: i8, minuto: i8) -> Timestamp {
        bogota()
            .to_timestamp(date(2026, 12, 3).at(hora, minuto, 0, 0))
            .unwrap()
    }

    fn situacion() -> Situacion {
        Situacion {
            configuracion: Configuracion::default(),
            zona: bogota(),
            forzada_en: None,
            nuevos_en: None,
            cambios_en: None,
            pendientes_en: None,
            conciliacion_en: None,
            conciliacion_empezada: false,
            historial_pendiente: false,
            historial_ya: false,
            refrescos: false,
            detalle_en: None,
            detalles_pendientes: false,
        }
    }

    /// Una cuenta que acaba de correr todo, a esa hora.
    fn al_dia(t: Timestamp) -> Situacion {
        Situacion {
            nuevos_en: Some(t),
            cambios_en: Some(t),
            pendientes_en: Some(t),
            conciliacion_en: Some(t),
            ..situacion()
        }
    }

    use Estrategia::*;

    #[test]
    fn una_cuenta_nueva_trae_todo_lo_de_su_momento() {
        assert_eq!(situacion().tareas(a_las(10, 0)), [Pendientes, Nuevos, Cambios]);
        assert_eq!(
            situacion().tareas(a_las(23, 0)),
            [Nuevos, Cambios, Conciliacion],
            "de noche no hay pendientes"
        );
    }

    #[test]
    fn de_dia_cada_estrategia_espera_su_intervalo() {
        let s = al_dia(a_las(10, 0));
        assert!(s.tareas(a_las(10, 1)).is_empty());
        assert_eq!(s.tareas(a_las(10, 2)), [Pendientes, Nuevos]);
        assert_eq!(s.tareas(a_las(10, 5)), [Pendientes, Nuevos, Cambios]);
    }

    #[test]
    fn de_noche_va_mas_despacio_y_concilia_una_vez() {
        let s = al_dia(a_las(21, 0));
        assert!(
            s.tareas(a_las(21, 14)).is_empty(),
            "la conciliación de las 21:00 ya es de esta noche"
        );
        assert_eq!(s.tareas(a_las(21, 15)), [Nuevos]);
        assert_eq!(s.tareas(a_las(21, 30)), [Nuevos, Cambios]);

        // La conciliación de anoche no cuenta para esta.
        let ayer_noche = bogota().to_timestamp(date(2026, 12, 2).at(23, 0, 0, 0)).unwrap();
        let s = Situacion {
            conciliacion_en: Some(ayer_noche),
            ..al_dia(a_las(21, 10))
        };
        assert_eq!(s.tareas(a_las(21, 11)), [Conciliacion]);
        // Pasada la medianoche sigue siendo la misma noche.
        let s = Situacion {
            conciliacion_en: Some(a_las(22, 0)),
            ..al_dia(a_las(21, 10))
        };
        let madrugada = bogota().to_timestamp(date(2026, 12, 4).at(3, 0, 0, 0)).unwrap();
        assert!(!s.tareas(madrugada).contains(&Conciliacion));
        assert!(
            !s.tareas(a_las(10, 0)).contains(&Conciliacion),
            "de día no concilia"
        );
    }

    #[test]
    fn traer_de_dropi_corre_lo_rapido_aunque_no_le_toque() {
        let s = Situacion {
            forzada_en: Some(a_las(10, 1)),
            ..al_dia(a_las(10, 0))
        };
        assert_eq!(s.tareas(a_las(10, 1)), [Pendientes, Nuevos, Cambios]);
        // También de noche, y una sola vez.
        let s = Situacion {
            forzada_en: Some(a_las(22, 1)),
            ..al_dia(a_las(22, 0))
        };
        assert_eq!(s.tareas(a_las(22, 1)), [Pendientes, Nuevos, Cambios]);
        let s = Situacion {
            pendientes_en: Some(a_las(22, 2)),
            nuevos_en: Some(a_las(22, 2)),
            cambios_en: Some(a_las(22, 2)),
            ..s
        };
        assert!(s.tareas(a_las(22, 3)).is_empty());
    }

    #[test]
    fn lo_pedido_va_primero_y_el_historial_de_noche_o_si_se_pidio() {
        let s = Situacion {
            refrescos: true,
            historial_pendiente: true,
            ..al_dia(a_las(10, 0))
        };
        assert_eq!(s.tareas(a_las(10, 1)), [Pedidos]);
        assert_eq!(
            s.tareas(a_las(22, 0)),
            [Pedidos, Nuevos, Cambios, Conciliacion, Historial]
        );
        let s = Situacion {
            historial_ya: true,
            ..s
        };
        assert_eq!(s.tareas(a_las(10, 1)), [Pedidos, Historial]);
        let s = Situacion {
            conciliacion_empezada: true,
            ..al_dia(a_las(10, 0))
        };
        assert_eq!(
            s.tareas(a_las(10, 1)),
            [Conciliacion],
            "una conciliación pedida corre de día"
        );
    }

    #[test]
    fn el_detalle_va_al_final_cada_2_minutos_mientras_haya_pedidos_que_lo_necesitan() {
        let s = Situacion {
            detalles_pendientes: true,
            ..al_dia(a_las(10, 0))
        };
        assert_eq!(s.tareas(a_las(10, 1)), [Detalle], "nunca corrió");
        let s = Situacion {
            detalle_en: Some(a_las(10, 0)),
            ..s
        };
        assert!(s.tareas(a_las(10, 1)).is_empty());
        assert_eq!(
            s.tareas(a_las(10, 2)),
            [Pendientes, Nuevos, Detalle],
            "después de lo demás"
        );
        // De noche también, y «Traer de Dropi» no la apura.
        let s = Situacion {
            forzada_en: Some(a_las(22, 1)),
            detalle_en: Some(a_las(22, 0)),
            ..Situacion {
                detalles_pendientes: true,
                ..al_dia(a_las(22, 0))
            }
        };
        assert_eq!(s.tareas(a_las(22, 1)), [Pendientes, Nuevos, Cambios]);
        // Sin pedidos que lo necesiten, no corre.
        let s = Situacion {
            detalles_pendientes: false,
            ..s
        };
        assert!(!s.tareas(a_las(23, 0)).contains(&Detalle));
    }

    #[test]
    fn el_dia_es_el_de_la_cuenta() {
        let s = Situacion {
            configuracion: Configuracion {
                dia_desde: 0,
                dia_hasta: 24,
                ..Configuracion::default()
            },
            ..situacion()
        };
        assert!(s.es_de_dia(a_las(0, 0)) && s.es_de_dia(a_las(23, 59)));
        assert!(!situacion().es_de_dia(a_las(6, 59)));
        assert!(situacion().es_de_dia(a_las(7, 0)));
        assert!(!situacion().es_de_dia(a_las(21, 0)));
        // A las 02:00 UTC del 4 son las 21:00 del 3 en Bogotá.
        assert_eq!(
            situacion().hoy("2026-12-04T02:00:00Z".parse().unwrap()),
            date(2026, 12, 3)
        );
    }

    #[test]
    fn hasta_la_una_hoy_incluye_ayer() {
        let s = situacion();
        let tres = date(2026, 12, 3);
        assert_eq!(s.dias_recientes(a_las(0, 59)), [date(2026, 12, 2), tres]);
        assert_eq!(s.dias_recientes(a_las(1, 0)), [tres]);
        assert_eq!(rango_de_pendientes(tres), (date(2026, 11, 27), tres));
    }

    #[test]
    fn la_conciliacion_revisa_7_dias_y_rota_3_hasta_75_atras() {
        let hoy = date(2026, 12, 3);
        let (dias, cursor) = dias_de_conciliacion(hoy, None);
        assert_eq!(dias.len(), 10);
        assert_eq!(
            dias[..7],
            (1..=7).map(|n| hoy.saturating_sub(n.days())).collect::<Vec<_>>()
        );
        assert_eq!(
            dias[7..],
            [date(2026, 11, 25), date(2026, 11, 24), date(2026, 11, 23)]
        );
        assert_eq!(cursor, date(2026, 11, 22));

        // Al llegar a 75 días atrás vuelve a empezar.
        let ultimo = hoy.saturating_sub(75.days());
        let (dias, cursor) = dias_de_conciliacion(hoy, Some(ultimo.saturating_add(1.day())));
        assert_eq!(
            dias[7..],
            [ultimo.saturating_add(1.day()), ultimo, date(2026, 11, 25)]
        );
        assert_eq!(cursor, date(2026, 11, 24));

        // Un cursor fuera de la rotación (la cuenta estuvo apagada) empieza de nuevo.
        let (dias, _) = dias_de_conciliacion(hoy, Some(date(2025, 1, 1)));
        assert_eq!(dias[7], date(2026, 11, 25));
        assert_eq!(dias_de_conciliacion_pedida(hoy), dias[..7]);
    }

    #[test]
    fn las_claves_van_y_vuelven() {
        for e in Estrategia::TODAS {
            assert_eq!(Estrategia::desde_clave(e.clave()), Some(e));
        }
        assert_eq!(Estrategia::desde_clave("rapida"), None);
    }
}
