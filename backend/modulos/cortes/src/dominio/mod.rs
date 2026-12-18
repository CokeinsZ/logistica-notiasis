//! Reglas de los cortes, sin base de datos: las horas programadas, cuál toca tomar, el semáforo de los pendientes
//! y las filas de gestión por persona.
//!
//! Las fórmulas son las del sistema anterior (`legado/google-sheets.txt`: `horas_`, `cortesPendientes_`,
//! `color_` y `tomarCortes_`), para que den los mismos números con los mismos pedidos y gestiones.

use std::collections::{BTreeMap, HashSet};

use jiff::civil::{Date, Time};
use nucleo::{ErrorDeCampo, IdUsuario};

/// Los dos cortes: el de gestión (por persona) y el de plataforma (los números de los pedidos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Tipo {
    Gestion,
    Plataforma,
}

impl Tipo {
    pub(crate) const TODOS: [Self; 2] = [Self::Gestion, Self::Plataforma];

    pub(crate) fn clave(self) -> &'static str {
        match self {
            Self::Gestion => "gestion",
            Self::Plataforma => "plataforma",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "gestion" => Some(Self::Gestion),
            "plataforma" => Some(Self::Plataforma),
            _ => None,
        }
    }
}

/// Cuántas horas puede tener cada tipo.
pub(crate) const MAXIMO_HORAS: usize = 12;

/// Las horas a las que se toman solos los cortes de una empresa, en su zona.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Horas {
    /// Ordenadas y sin repetir.
    pub(crate) gestion: Vec<Time>,
    pub(crate) plataforma: Vec<Time>,
}

/// Una hora «HH:MM» (o «H:MM»), como las aceptaba el sistema anterior.
pub(crate) fn hora(texto: &str) -> Option<Time> {
    let (h, m) = texto.trim().split_once(':')?;
    let todo_digitos = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !(todo_digitos(h) && h.len() <= 2 && todo_digitos(m) && m.len() == 2) {
        return None;
    }
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

/// «08:00».
pub(crate) fn texto(hora: Time) -> String {
    hora.strftime("%H:%M").to_string()
}

impl Horas {
    /// Las de una empresa nueva (las del sistema anterior).
    pub(crate) fn de_omision() -> Self {
        let h = |hh, mm| Time::constant(hh, mm, 0, 0);
        Self {
            gestion: vec![h(8, 0), h(12, 0), h(18, 0)],
            plataforma: vec![h(8, 0), h(12, 0), h(18, 0), h(23, 55)],
        }
    }

    /// Valida las horas escritas: cada una «HH:MM», hasta 12 por tipo. Las repetidas se juntan y quedan en orden.
    pub(crate) fn nuevas(gestion: &[String], plataforma: &[String]) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let mut leer = |textos: &[String], campo: &str| {
            let mut horas = Vec::new();
            for t in textos {
                match hora(t) {
                    Some(h) => horas.push(h),
                    None => {
                        errores.push(ErrorDeCampo::nuevo(
                            campo,
                            "Escribe cada hora como HH:MM, por ejemplo 08:00 o 18:30.",
                        ));
                        return horas;
                    }
                }
            }
            horas.sort_unstable();
            horas.dedup();
            if horas.len() > MAXIMO_HORAS {
                errores.push(ErrorDeCampo::nuevo(campo, "Puedes programar hasta 12 horas."));
            }
            horas
        };
        let gestion = leer(gestion, "gestion");
        let plataforma = leer(plataforma, "plataforma");
        if errores.is_empty() {
            Ok(Self { gestion, plataforma })
        } else {
            Err(errores)
        }
    }

    pub(crate) fn de(&self, tipo: Tipo) -> &[Time] {
        match tipo {
            Tipo::Gestion => &self.gestion,
            Tipo::Plataforma => &self.plataforma,
        }
    }

    /// Una huella de las horas: al guardar se envía la que se leyó, y si otra persona las cambió, no se pisan.
    pub(crate) fn version(&self) -> String {
        // FNV-1a de 64 bits sobre «gestion=08:00,12:00;plataforma=…».
        let lista = |horas: &[Time]| horas.iter().map(|h| texto(*h)).collect::<Vec<_>>().join(",");
        let canonico = format!(
            "gestion={};plataforma={}",
            lista(&self.gestion),
            lista(&self.plataforma)
        );
        let huella = canonico.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        format!("{huella:016x}")
    }
}

/// COR-01 · La hora programada que toca tomar ahora: la última que ya pasó, si no se ha tomado. Las anteriores que
/// quedaron atrasadas (el worker estuvo detenido) ya no se toman, como en el sistema anterior.
pub(crate) fn que_toca(horas: &[Time], tomadas: &[Time], ahora: Time) -> Option<Time> {
    let ultima = horas.iter().copied().filter(|h| *h <= ahora).max()?;
    (!tomadas.contains(&ultima)).then_some(ultima)
}

/// Los pendientes por los días que llevan: 0 (verde), 1 (amarillo), 2 (naranja) y 3 o más (rojo).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Semaforo {
    pub(crate) verde: u32,
    pub(crate) amarillo: u32,
    pub(crate) naranja: u32,
    pub(crate) rojo: u32,
}

impl Semaforo {
    /// `pendientes`: cuántos pendientes se crearon cada día.
    pub(crate) fn de(hoy: Date, pendientes: &[(Date, u32)]) -> Self {
        let mut s = Self::default();
        for (fecha, n) in pendientes {
            let dias = (hoy - *fecha).get_days();
            match dias {
                ..=0 => s.verde += n,
                1 => s.amarillo += n,
                2 => s.naranja += n,
                _ => s.rojo += n,
            }
        }
        s
    }

    pub(crate) fn total(&self) -> u32 {
        self.verde + self.amarillo + self.naranja + self.rojo
    }
}

/// Los números de la plataforma en el momento del corte (los mismos en los dos tipos).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Plataforma {
    pub(crate) pendientes: u32,
    pub(crate) semaforo: Semaforo,
    pub(crate) creados_dia: u32,
    /// De los creados hoy, los que avanzaron (ni pendientes ni cancelados).
    pub(crate) confirmados_de_creados: u32,
    pub(crate) cancelados_de_creados: u32,
    pub(crate) por_despachar: u32,
    pub(crate) en_camino: u32,
    pub(crate) en_oficina: u32,
    pub(crate) novedad: u32,
    /// Los que pasaron hoy a entregado (por su historial de estados).
    pub(crate) entregados_dia: u32,
    pub(crate) devoluciones_dia: u32,
    /// Las salidas de pendiente de hoy, marcadas o no.
    pub(crate) confirmados_dia: u32,
    pub(crate) cancelados_dia: u32,
}

/// Una gestión de hoy que no es una marca (un aviso o un programado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GestionDelDia {
    pub(crate) usuario: IdUsuario,
    pub(crate) pedido: i64,
    /// `aviso_1`, `aviso_2` o `programado`.
    pub(crate) resultado: String,
    pub(crate) esperando_anticipo: bool,
    /// Se registró después del corte de gestión anterior de hoy.
    pub(crate) en_corte: bool,
    /// La tienda del pedido (su fuente).
    pub(crate) tienda: Option<i64>,
}

/// Una salida de pendiente de hoy (un pedido que pasó a confirmado o cancelado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SalidaDelDia {
    /// Quien la marcó; `None`: nadie la marcó.
    pub(crate) usuario: Option<IdUsuario>,
    pub(crate) confirmado: bool,
    /// Se supo después del corte de gestión anterior de hoy.
    pub(crate) en_corte: bool,
    /// La tienda del pedido (su fuente).
    pub(crate) tienda: Option<i64>,
}

/// De quién es una fila del corte de gestión.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Fila {
    Persona(IdUsuario),
    /// Las salidas que nadie marcó.
    SinMarcar,
    /// Todo el equipo (un pedido trabajado por dos personas cuenta una vez).
    Equipo,
}

/// Lo que se cuenta de cada quien en el corte de gestión.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Cuentas {
    /// Pedidos distintos con avisos o programados desde el corte de gestión anterior de hoy.
    pub(crate) gestionados_corte: u32,
    /// Pedidos distintos con avisos o programados hoy.
    pub(crate) gestionados_dia: u32,
    /// Cuántos avisos y programados registró hoy.
    pub(crate) registros_dia: u32,
    pub(crate) confirmados_corte: u32,
    pub(crate) cancelados_corte: u32,
    pub(crate) confirmados_dia: u32,
    pub(crate) cancelados_dia: u32,
    /// Cuántos registros de cada resultado (`aviso_1`, `aviso_2`, `programado`) y cuántos esperando anticipo.
    pub(crate) resultados: BTreeMap<String, u32>,
}

fn cuentas<'a>(
    gestiones: impl Iterator<Item = &'a GestionDelDia>,
    salidas: impl Iterator<Item = &'a SalidaDelDia>,
) -> Cuentas {
    let mut c = Cuentas::default();
    let mut en_corte = HashSet::new();
    let mut en_dia = HashSet::new();
    for g in gestiones {
        c.registros_dia += 1;
        en_dia.insert(g.pedido);
        if g.en_corte {
            en_corte.insert(g.pedido);
        }
        *c.resultados.entry(g.resultado.clone()).or_default() += 1;
        if g.esperando_anticipo {
            *c.resultados.entry("esperando_anticipo".to_owned()).or_default() += 1;
        }
    }
    c.gestionados_corte = u32::try_from(en_corte.len()).unwrap_or(u32::MAX);
    c.gestionados_dia = u32::try_from(en_dia.len()).unwrap_or(u32::MAX);
    for s in salidas {
        match (s.confirmado, s.en_corte) {
            (true, true) => {
                c.confirmados_dia += 1;
                c.confirmados_corte += 1;
            }
            (true, false) => c.confirmados_dia += 1,
            (false, true) => {
                c.cancelados_dia += 1;
                c.cancelados_corte += 1;
            }
            (false, false) => c.cancelados_dia += 1,
        }
    }
    c
}

/// COR-01 · Las filas del corte de gestión: una por persona (quienes confirman, aunque no hayan hecho nada, y
/// quienes gestionaron o marcaron hoy), «Sin marcar» si hubo salidas sin marcar y «Equipo» al final.
pub(crate) fn filas_de_gestion(
    quienes_gestionan: &[IdUsuario],
    gestiones: &[GestionDelDia],
    salidas: &[SalidaDelDia],
) -> Vec<(Fila, Cuentas)> {
    let mut personas: Vec<IdUsuario> = quienes_gestionan.to_vec();
    personas.extend(gestiones.iter().map(|g| g.usuario));
    personas.extend(salidas.iter().filter_map(|s| s.usuario));
    let mut vistas = HashSet::new();
    personas.retain(|u| vistas.insert(*u));
    let mut filas: Vec<(Fila, Cuentas)> = personas
        .into_iter()
        .map(|u| {
            let c = cuentas(
                gestiones.iter().filter(|g| g.usuario == u),
                salidas.iter().filter(|s| s.usuario == Some(u)),
            );
            (Fila::Persona(u), c)
        })
        .collect();
    if salidas.iter().any(|s| s.usuario.is_none()) {
        let c = cuentas(std::iter::empty(), salidas.iter().filter(|s| s.usuario.is_none()));
        filas.push((Fila::SinMarcar, c));
    }
    filas.push((Fila::Equipo, cuentas(gestiones.iter(), salidas.iter())));
    filas
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::{date, time};

    use super::*;

    const DALIA: IdUsuario = IdUsuario::nuevo(7);
    const EVA: IdUsuario = IdUsuario::nuevo(8);
    const ADMIN: IdUsuario = IdUsuario::nuevo(1);

    fn textos(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn las_horas_se_escriben_como_hh_mm_y_quedan_en_orden_sin_repetir() {
        assert_eq!(hora("8:05"), Some(time(8, 5, 0, 0)));
        assert_eq!(hora(" 23:55 "), Some(time(23, 55, 0, 0)));
        for mala in ["24:00", "12:60", "12", "12:5", "a:00", "-1:00", "12:00:00", ""] {
            assert_eq!(hora(mala), None, "{mala}");
        }
        let h = Horas::nuevas(&textos(&["18:00", "08:00", "8:00"]), &[]).unwrap();
        assert_eq!(h.gestion, [time(8, 0, 0, 0), time(18, 0, 0, 0)]);
        assert!(h.plataforma.is_empty());
        let errores = Horas::nuevas(&textos(&["8"]), &textos(&["25:00"])).unwrap_err();
        let campos: Vec<&str> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["gestion", "plataforma"]);
        let muchas: Vec<String> = (0..13).map(|h| format!("{h:02}:00")).collect();
        assert!(Horas::nuevas(&muchas, &[]).is_err());
    }

    #[test]
    fn la_version_cambia_con_las_horas() {
        let a = Horas::de_omision();
        let mut b = a.clone();
        assert_eq!(a.version(), b.version());
        b.plataforma.pop();
        assert_ne!(a.version(), b.version());
        assert_eq!(a.version().len(), 16);
    }

    #[test]
    fn toca_la_ultima_hora_que_paso_si_no_se_ha_tomado() {
        let horas = Horas::de_omision().gestion;
        let (ocho, doce) = (time(8, 0, 0, 0), time(12, 0, 0, 0));
        assert_eq!(que_toca(&horas, &[], time(7, 59, 0, 0)), None);
        assert_eq!(que_toca(&horas, &[], time(8, 0, 0, 0)), Some(ocho));
        assert_eq!(que_toca(&horas, &[ocho], time(11, 0, 0, 0)), None);
        // El worker estuvo detenido de 7:00 a 12:05: solo se toma el de las 12:00, y el de las 8:00 ya no.
        assert_eq!(que_toca(&horas, &[], time(12, 5, 0, 0)), Some(doce));
        assert_eq!(que_toca(&horas, &[doce], time(12, 6, 0, 0)), None);
        assert_eq!(que_toca(&[], &[], time(12, 6, 0, 0)), None);
    }

    #[test]
    fn el_semaforo_cuenta_los_dias_desde_la_creacion() {
        let hoy = date(2026, 12, 5);
        let s = Semaforo::de(
            hoy,
            &[
                (hoy, 2),
                (date(2026, 12, 6), 1),
                (date(2026, 12, 4), 3),
                (date(2026, 12, 3), 4),
                (date(2026, 12, 2), 5),
                (date(2026, 11, 1), 6),
            ],
        );
        assert_eq!(
            s,
            Semaforo {
                verde: 3,
                amarillo: 3,
                naranja: 4,
                rojo: 11
            }
        );
        assert_eq!(s.total(), 21);
    }

    fn g(usuario: IdUsuario, pedido: i64, resultado: &str, anticipo: bool, en_corte: bool) -> GestionDelDia {
        GestionDelDia {
            usuario,
            pedido,
            resultado: resultado.to_owned(),
            esperando_anticipo: anticipo,
            en_corte,
            tienda: None,
        }
    }

    #[test]
    fn las_filas_de_gestion_cuentan_pedidos_distintos_registros_y_salidas() {
        let gestiones = [
            g(DALIA, 1, "aviso_1", false, false),
            g(DALIA, 1, "aviso_2", false, true),
            g(DALIA, 2, "programado", true, true),
            g(ADMIN, 2, "aviso_1", false, true),
        ];
        let salidas = [
            SalidaDelDia {
                usuario: Some(DALIA),
                confirmado: true,
                en_corte: true,
                tienda: None,
            },
            SalidaDelDia {
                usuario: Some(DALIA),
                confirmado: false,
                en_corte: false,
                tienda: None,
            },
            SalidaDelDia {
                usuario: None,
                confirmado: true,
                en_corte: false,
                tienda: None,
            },
        ];
        let filas = filas_de_gestion(&[EVA, DALIA], &gestiones, &salidas);
        let quienes: Vec<Fila> = filas.iter().map(|(f, _)| *f).collect();
        assert_eq!(
            quienes,
            [
                Fila::Persona(EVA),
                Fila::Persona(DALIA),
                Fila::Persona(ADMIN),
                Fila::SinMarcar,
                Fila::Equipo
            ]
        );
        assert_eq!(filas[0].1, Cuentas::default());
        let dalia = &filas[1].1;
        assert_eq!(
            (
                dalia.gestionados_corte,
                dalia.gestionados_dia,
                dalia.registros_dia
            ),
            (2, 2, 3)
        );
        assert_eq!(
            (
                dalia.confirmados_corte,
                dalia.cancelados_corte,
                dalia.confirmados_dia,
                dalia.cancelados_dia
            ),
            (1, 0, 1, 1)
        );
        assert_eq!(dalia.resultados["aviso_1"], 1);
        assert_eq!(dalia.resultados["esperando_anticipo"], 1);
        let sin_marcar = &filas[3].1;
        assert_eq!((sin_marcar.registros_dia, sin_marcar.confirmados_dia), (0, 1));
        let equipo = &filas[4].1;
        assert_eq!(
            (
                equipo.gestionados_corte,
                equipo.gestionados_dia,
                equipo.registros_dia
            ),
            (2, 2, 4)
        );
        assert_eq!((equipo.confirmados_dia, equipo.cancelados_dia), (2, 1));
        assert_eq!(equipo.resultados["aviso_1"], 2);

        // Sin salidas sin marcar, no hay fila «Sin marcar».
        let filas = filas_de_gestion(&[DALIA], &[], &[]);
        assert_eq!(filas.len(), 2);
    }

    #[test]
    fn los_tipos_tienen_su_clave() {
        for t in Tipo::TODOS {
            assert_eq!(Tipo::desde_clave(t.clave()), Some(t));
        }
        assert_eq!(Tipo::desde_clave("otro"), None);
    }
}
