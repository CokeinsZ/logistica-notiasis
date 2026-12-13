//! Qué es un problema de operación. Reglas puras: reciben lo leído y la hora de la revisión.
//!
//! Grave es lo que pide actuar: sin respaldos recientes, una restauración que no sirve, la copia externa
//! detenida, el worker parado o atascado, trabajos que fallan, o una empresa activa que no sincroniza con Dropi.
//! Lo demás (un respaldo que falló y se va a reintentar, una cuenta en pausa) solo se muestra.

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;
use trabajos::ResumenDeLaCola;
use utoipa::ToSchema;

use super::{EmpresaEnOperacion, LecturaRespaldos, Paso};

/// Cada hora sale un respaldo; si falla, se reintenta a los 5 minutos.
const RESPALDO_MAXIMO: SignedDuration = SignedDuration::from_hours(2);
/// La prueba de restauración es semanal; si falla, se repite al día siguiente.
const PRUEBA_MAXIMA: SignedDuration = SignedDuration::from_hours(8 * 24);
/// La copia externa va con cada respaldo.
const REMOTO_MAXIMO: SignedDuration = SignedDuration::from_hours(3);
/// El worker termina un trabajo por minuto (la revisión de los cortes programados).
const WORKER_MAXIMO: SignedDuration = SignedDuration::from_mins(5);
/// De noche, una cuenta de Dropi da una vuelta cada 30 minutos a lo sumo.
const DROPI_MAXIMO: SignedDuration = SignedDuration::from_hours(2);

/// Un problema de operación.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Problema {
    /// Estable mientras dura: `respaldo`, `prueba`, `remoto`, `worker`, `cola`, `fallidos`, `fallidos.dropi`,
    /// `dropi.<cuenta>`.
    pub clave: String,
    /// Se avisa a los superadministradores; si es de los respaldos o del worker, también pone en 503
    /// `/api/salud/operacion`.
    pub grave: bool,
    pub titulo: String,
    pub detalle: Option<String>,
}

fn grave(clave: impl Into<String>, titulo: impl Into<String>, detalle: Option<String>) -> Problema {
    Problema {
        clave: clave.into(),
        grave: true,
        titulo: titulo.into(),
        detalle,
    }
}

fn leve(clave: impl Into<String>, titulo: impl Into<String>, detalle: Option<String>) -> Problema {
    Problema {
        grave: false,
        ..grave(clave, titulo, detalle)
    }
}

/// «hace 5 min», «hace 3 h», «hace 2 días».
pub(crate) fn hace(ahora: Timestamp, momento: Timestamp) -> String {
    match ahora.duration_since(momento).as_mins().max(0) {
        0 => "hace menos de un minuto".into(),
        m @ 1..=59 => format!("hace {m} min"),
        m @ 60..=2879 => format!("hace {} h", m / 60),
        m => format!("hace {} días", m / 1440),
    }
}

/// Nunca salió bien, o la última vez fue hace más de `maximo`.
fn vencido(ultimo_ok: Option<Timestamp>, ahora: Timestamp, maximo: SignedDuration) -> bool {
    ultimo_ok.is_none_or(|t| ahora.duration_since(t) > maximo)
}

/// «Sin respaldos desde hace 3 h» o, si nunca salió bien, «Sin respaldos: ninguno ha salido bien».
fn sin_exito(que: &str, ultimo_ok: Option<Timestamp>, ahora: Timestamp) -> String {
    match ultimo_ok {
        Some(t) => format!("{que} desde {}", hace(ahora, t)),
        None => format!("{que}: ninguno ha salido bien"),
    }
}

/// El error de la última vez, si falló.
fn error_de(paso: &Paso) -> Option<String> {
    (!paso.ok)
        .then(|| paso.error.clone())
        .flatten()
        .filter(|e| !e.trim().is_empty())
}

pub(crate) fn de_los_respaldos(lectura: &LecturaRespaldos, ahora: Timestamp) -> Vec<Problema> {
    let estado = match lectura {
        LecturaRespaldos::SinArchivo => {
            return vec![grave(
                "respaldo",
                "No hay registro de respaldos",
                Some(
                    "El servicio respaldo no ha terminado ninguno, o este proceso no ve su volumen \
                     estado_respaldos."
                        .into(),
                ),
            )];
        }
        LecturaRespaldos::Ilegible(error) => {
            return vec![grave(
                "respaldo",
                "No se puede leer el estado de los respaldos",
                Some(error.clone()),
            )];
        }
        LecturaRespaldos::Leido(estado) => estado,
    };
    let mut problemas = Vec::new();
    // La copia externa sale después de cada respaldo: si no hay respaldos, el problema es ese.
    let sin_respaldos = estado
        .respaldo
        .as_ref()
        .is_none_or(|p| vencido(p.ultimo_ok, ahora, RESPALDO_MAXIMO));
    match &estado.respaldo {
        None => problemas.push(grave("respaldo", "No hay respaldos todavía", None)),
        Some(p) if sin_respaldos => problemas.push(grave(
            "respaldo",
            sin_exito("Sin respaldos", p.ultimo_ok, ahora),
            error_de(p),
        )),
        Some(p) if !p.ok => problemas.push(leve(
            "respaldo",
            "El último respaldo falló: se reintenta a los 5 minutos",
            error_de(p),
        )),
        Some(_) => {}
    }
    match &estado.prueba {
        None => problemas.push(leve(
            "prueba",
            "Aún no se ha probado una restauración",
            Some("Se prueba sola con el primer respaldo del día.".into()),
        )),
        Some(p) if !p.ok => problemas.push(grave("prueba", "La prueba de restauración falló", error_de(p))),
        Some(p) if vencido(p.ultimo_ok, ahora, PRUEBA_MAXIMA) => problemas.push(grave(
            "prueba",
            sin_exito("Sin probar una restauración", p.ultimo_ok, ahora),
            None,
        )),
        Some(_) => {}
    }
    match &estado.remoto {
        None => problemas.push(leve(
            "remoto",
            "Sin copia externa: si se pierde el servidor, se pierden los respaldos",
            Some("Se configura con NOTIASIS_RESPALDO_REMOTO (docs/respaldos.md).".into()),
        )),
        Some(p) if !sin_respaldos && vencido(p.ultimo_ok, ahora, REMOTO_MAXIMO) => problemas.push(grave(
            "remoto",
            sin_exito("Sin copia externa", p.ultimo_ok, ahora),
            error_de(p),
        )),
        Some(p) if !p.ok => problemas.push(leve("remoto", "La última copia externa falló", error_de(p))),
        Some(_) => {}
    }
    problemas
}

pub(crate) fn del_worker(cola: &ResumenDeLaCola, ahora: Timestamp) -> Vec<Problema> {
    let revise = || Some("Revise que el contenedor worker esté corriendo y su log.".to_owned());
    let mut problemas = Vec::new();
    match cola.ultimo_terminado {
        None => problemas.push(grave(
            "worker",
            "El worker no ha terminado ningún trabajo",
            revise(),
        )),
        Some(t) if ahora.duration_since(t) > WORKER_MAXIMO => problemas.push(grave(
            "worker",
            format!("El worker no termina trabajos desde {}", hace(ahora, t)),
            revise(),
        )),
        Some(_) => {}
    }
    if cola.atrasados > 0 {
        problemas.push(grave(
            "cola",
            format!("{} trabajos esperan hace más de 10 minutos", cola.atrasados),
            Some("El worker no da abasto o está detenido.".into()),
        ));
    }
    // Las vueltas de Dropi que fallan se ven en cada cuenta: aquí solo se muestran.
    let (de_dropi, otros): (Vec<_>, Vec<_>) = cola
        .fallidos
        .iter()
        .partition(|(tipo, _)| tipo.starts_with("dropi."));
    let lista = |fallidos: &[&(String, i64)]| {
        fallidos
            .iter()
            .map(|(tipo, cuantos)| format!("{tipo}: {cuantos}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !otros.is_empty() {
        problemas.push(grave(
            "fallidos",
            "Trabajos que fallaron en las últimas 24 horas",
            Some(format!(
                "{}. El error de cada uno está en el log del worker.",
                lista(&otros)
            )),
        ));
    }
    if !de_dropi.is_empty() {
        problemas.push(leve(
            "fallidos.dropi",
            "Vueltas de Dropi que fallaron en las últimas 24 horas",
            Some(lista(&de_dropi)),
        ));
    }
    problemas
}

/// Las cuentas encendidas de las empresas activas: un token rechazado o una cuenta que no da vueltas es grave; una
/// pausa por fallas (que se levanta sola) solo se muestra.
pub(crate) fn de_dropi(empresas: &[EmpresaEnOperacion], ahora: Timestamp) -> Vec<Problema> {
    let mut problemas = Vec::new();
    for e in empresas.iter().filter(|e| e.empresa.estado == "activa") {
        for c in e.cuentas.iter().filter(|c| c.activa) {
            let clave = format!("dropi.{}", c.id);
            let empresa = &e.empresa.nombre;
            let en_pausa = c.pausada_hasta.is_some_and(|h| h > ahora);
            if c.token_rechazado_en.is_some() {
                problemas.push(grave(
                    clave,
                    format!("«{empresa}»: Dropi rechazó el token de la cuenta «{}»", c.nombre),
                    Some(
                        "Sus administradores ya tienen el aviso: deben pegar un token nuevo en la pantalla Dropi."
                            .into(),
                    ),
                ));
            } else if vencido(c.ultima_vuelta, ahora, DROPI_MAXIMO)
                && ahora.duration_since(c.creada_en) > DROPI_MAXIMO
            {
                let desde = c
                    .ultima_vuelta
                    .map_or_else(|| "todavía".to_owned(), |t| format!("desde {}", hace(ahora, t)));
                let mut detalle = Vec::new();
                if en_pausa {
                    detalle.push(format!("En pausa por {} fallas seguidas.", c.fallos_seguidos));
                }
                detalle.extend(c.ultimo_error.clone());
                problemas.push(grave(
                    clave,
                    format!("«{empresa}»: la cuenta «{}» no sincroniza {desde}", c.nombre),
                    (!detalle.is_empty()).then(|| detalle.join(" ")),
                ));
            } else if en_pausa {
                problemas.push(leve(
                    clave,
                    format!(
                        "«{empresa}»: la cuenta «{}» está en pausa por {} fallas seguidas",
                        c.nombre, c.fallos_seguidos
                    ),
                    c.ultimo_error.clone(),
                ));
            }
        }
    }
    problemas
}

#[cfg(test)]
mod pruebas {
    use dropi::api::EstadoDeCuenta;
    use empresas::api::ResumenDeEmpresa;
    use nucleo::IdEmpresa;

    use super::super::EstadoRespaldos;
    use super::*;

    fn en(texto: &str) -> Timestamp {
        texto.parse().unwrap()
    }

    const AHORA: &str = "2026-12-06T15:30:00Z";

    fn paso(ok: bool, fin: &str, ultimo_ok: Option<&str>, error: Option<&str>) -> Paso {
        Paso {
            ok,
            fin: en(fin),
            ultimo_ok: ultimo_ok.map(en),
            error: error.map(str::to_owned),
            archivo: None,
            bytes: None,
            filas: None,
        }
    }

    fn bien(fin: &str) -> Paso {
        paso(true, fin, Some(fin), None)
    }

    fn claves(problemas: &[Problema]) -> Vec<(&str, bool)> {
        problemas.iter().map(|p| (p.clave.as_str(), p.grave)).collect()
    }

    fn respaldos(respaldo: Option<Paso>, prueba: Option<Paso>, remoto: Option<Paso>) -> Vec<Problema> {
        de_los_respaldos(
            &LecturaRespaldos::Leido(Box::new(EstadoRespaldos {
                respaldo,
                prueba,
                remoto,
            })),
            en(AHORA),
        )
    }

    #[test]
    fn los_respaldos_al_dia_no_son_problema() {
        let todo_bien = respaldos(
            Some(bien("2026-12-06T15:00:05Z")),
            Some(bien("2026-12-01T08:01:00Z")),
            Some(bien("2026-12-06T15:00:40Z")),
        );
        assert_eq!(todo_bien, []);
    }

    #[test]
    fn sin_respaldo_reciente_es_grave_y_un_fallo_que_se_reintenta_no() {
        let viejo = respaldos(
            Some(paso(
                false,
                "2026-12-06T15:00:05Z",
                Some("2026-12-06T12:00:05Z"),
                Some("pg_dump: sin conexión"),
            )),
            Some(bien("2026-12-01T08:01:00Z")),
            Some(bien("2026-12-06T12:00:40Z")),
        );
        assert_eq!(claves(&viejo), [("respaldo", true)]);
        assert_eq!(viejo[0].titulo, "Sin respaldos desde hace 3 h");
        assert_eq!(viejo[0].detalle.as_deref(), Some("pg_dump: sin conexión"));

        let reintento = respaldos(
            Some(paso(
                false,
                "2026-12-06T15:00:05Z",
                Some("2026-12-06T14:00:05Z"),
                Some("pg_dump: sin conexión"),
            )),
            Some(bien("2026-12-01T08:01:00Z")),
            Some(bien("2026-12-06T14:00:40Z")),
        );
        assert_eq!(claves(&reintento), [("respaldo", false)]);

        let nunca = respaldos(
            Some(paso(false, "2026-12-06T15:00:05Z", None, Some("disco lleno"))),
            None,
            None,
        );
        assert_eq!(
            claves(&nunca),
            [("respaldo", true), ("prueba", false), ("remoto", false)]
        );
        assert_eq!(nunca[0].titulo, "Sin respaldos: ninguno ha salido bien");
    }

    #[test]
    fn una_restauracion_fallida_o_vieja_es_grave() {
        let fallida = respaldos(
            Some(bien("2026-12-06T15:00:05Z")),
            Some(paso(
                false,
                "2026-12-06T08:01:00Z",
                Some("2026-11-29T08:01:00Z"),
                Some("faltan filas en gestion.gestion"),
            )),
            Some(bien("2026-12-06T15:00:40Z")),
        );
        assert_eq!(claves(&fallida), [("prueba", true)]);
        assert_eq!(
            fallida[0].detalle.as_deref(),
            Some("faltan filas en gestion.gestion")
        );

        let vieja = respaldos(
            Some(bien("2026-12-06T15:00:05Z")),
            Some(bien("2026-11-27T08:01:00Z")),
            Some(bien("2026-12-06T15:00:40Z")),
        );
        assert_eq!(claves(&vieja), [("prueba", true)]);
        assert_eq!(vieja[0].titulo, "Sin probar una restauración desde hace 9 días");
    }

    #[test]
    fn la_copia_externa_detenida_es_grave_y_sin_configurar_solo_se_muestra() {
        let detenida = respaldos(
            Some(bien("2026-12-06T15:00:05Z")),
            Some(bien("2026-12-01T08:01:00Z")),
            Some(paso(
                false,
                "2026-12-06T15:00:40Z",
                Some("2026-12-06T11:00:40Z"),
                Some("rclone: 403"),
            )),
        );
        assert_eq!(claves(&detenida), [("remoto", true)]);
        assert_eq!(detenida[0].titulo, "Sin copia externa desde hace 4 h");

        let sin_configurar = respaldos(
            Some(bien("2026-12-06T15:00:05Z")),
            Some(bien("2026-12-01T08:01:00Z")),
            None,
        );
        assert_eq!(claves(&sin_configurar), [("remoto", false)]);
    }

    #[test]
    fn sin_el_estado_de_los_respaldos_es_grave() {
        let ahora = en(AHORA);
        assert_eq!(
            claves(&de_los_respaldos(&LecturaRespaldos::SinArchivo, ahora)),
            [("respaldo", true)]
        );
        assert_eq!(
            claves(&de_los_respaldos(
                &LecturaRespaldos::Ilegible("permiso denegado".into()),
                ahora
            )),
            [("respaldo", true)]
        );
    }

    #[test]
    fn el_worker_parado_atascado_o_con_fallas() {
        let ahora = en(AHORA);
        let al_dia = ResumenDeLaCola {
            ultimo_terminado: Some(en("2026-12-06T15:29:10Z")),
            pendientes: 2,
            ..ResumenDeLaCola::default()
        };
        assert_eq!(del_worker(&al_dia, ahora), []);

        let parado = ResumenDeLaCola {
            ultimo_terminado: Some(en("2026-12-06T15:10:00Z")),
            atrasados: 4,
            ..ResumenDeLaCola::default()
        };
        let problemas = del_worker(&parado, ahora);
        assert_eq!(claves(&problemas), [("worker", true), ("cola", true)]);
        assert_eq!(
            problemas[0].titulo,
            "El worker no termina trabajos desde hace 20 min"
        );
        assert_eq!(
            claves(&del_worker(&ResumenDeLaCola::default(), ahora)),
            [("worker", true)]
        );

        let con_fallas = ResumenDeLaCola {
            fallidos: vec![
                ("dropi.sincronizar".into(), 3),
                ("mantenimiento.limpiar".into(), 1),
            ],
            ..al_dia
        };
        let problemas = del_worker(&con_fallas, ahora);
        assert_eq!(
            claves(&problemas),
            [("fallidos", true), ("fallidos.dropi", false)]
        );
        assert_eq!(
            problemas[0].detalle.as_deref(),
            Some("mantenimiento.limpiar: 1. El error de cada uno está en el log del worker.")
        );
        assert_eq!(problemas[1].detalle.as_deref(), Some("dropi.sincronizar: 3"));
    }

    fn cuenta(id: i64, ultima_vuelta: Option<&str>) -> EstadoDeCuenta {
        EstadoDeCuenta {
            empresa: IdEmpresa::nuevo(1),
            id,
            nombre: "Principal".into(),
            activa: true,
            token_rechazado_en: None,
            pausada_hasta: None,
            fallos_seguidos: 0,
            ultimo_error: None,
            ultima_vuelta: ultima_vuelta.map(en),
            historial_completo: true,
            creada_en: en("2026-11-01T10:00:00Z"),
        }
    }

    fn empresa(estado: &str, cuentas: Vec<EstadoDeCuenta>) -> EmpresaEnOperacion {
        EmpresaEnOperacion {
            empresa: ResumenDeEmpresa {
                id: IdEmpresa::nuevo(1),
                nombre: "Tienda Notiasis".into(),
                estado: estado.into(),
                miembros_activos: 3,
            },
            pedidos_semana: 0,
            gestiones_semana: 0,
            cuentas,
        }
    }

    #[test]
    fn una_empresa_activa_que_no_sincroniza_es_grave() {
        let ahora = en(AHORA);
        let rechazada = EstadoDeCuenta {
            token_rechazado_en: Some(en("2026-12-06T09:00:00Z")),
            ..cuenta(1, Some("2026-12-06T09:00:00Z"))
        };
        let en_pausa = EstadoDeCuenta {
            pausada_hasta: Some(en("2026-12-06T15:45:00Z")),
            fallos_seguidos: 5,
            ultimo_error: Some("Dropi respondió 502".into()),
            ..cuenta(2, Some("2026-12-06T15:00:00Z"))
        };
        let quieta = EstadoDeCuenta {
            pausada_hasta: Some(en("2026-12-06T16:00:00Z")),
            fallos_seguidos: 9,
            ultimo_error: Some("Dropi respondió 502".into()),
            ..cuenta(3, Some("2026-12-06T12:00:00Z"))
        };
        let nueva = EstadoDeCuenta {
            creada_en: en("2026-12-06T15:00:00Z"),
            ..cuenta(4, None)
        };
        let apagada = EstadoDeCuenta {
            activa: false,
            ..cuenta(5, None)
        };
        let problemas = de_dropi(
            &[empresa(
                "activa",
                vec![
                    rechazada,
                    en_pausa,
                    quieta,
                    nueva,
                    apagada,
                    cuenta(6, Some("2026-12-06T15:20:00Z")),
                ],
            )],
            ahora,
        );
        assert_eq!(
            claves(&problemas),
            [("dropi.1", true), ("dropi.2", false), ("dropi.3", true)]
        );
        assert_eq!(
            problemas[2].titulo,
            "«Tienda Notiasis»: la cuenta «Principal» no sincroniza desde hace 3 h"
        );
        assert_eq!(
            problemas[2].detalle.as_deref(),
            Some("En pausa por 9 fallas seguidas. Dropi respondió 502")
        );

        // Una empresa inhabilitada no sincroniza a propósito.
        let suspendida = empresa("suspendida", vec![cuenta(7, None)]);
        assert_eq!(de_dropi(&[suspendida], ahora), []);
    }

    #[test]
    fn hace_cuanto_en_palabras() {
        let ahora = en(AHORA);
        assert_eq!(hace(ahora, en("2026-12-06T15:29:30Z")), "hace menos de un minuto");
        assert_eq!(hace(ahora, en("2026-12-06T15:05:00Z")), "hace 25 min");
        assert_eq!(hace(ahora, en("2026-12-05T16:00:00Z")), "hace 23 h");
        assert_eq!(hace(ahora, en("2026-12-03T15:30:00Z")), "hace 3 días");
        assert_eq!(hace(ahora, en("2026-12-06T16:00:00Z")), "hace menos de un minuto");
    }
}
