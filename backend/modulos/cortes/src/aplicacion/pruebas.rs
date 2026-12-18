//! Casos de uso con dobles en memoria (`C = ()`): una empresa con sus horas, sus cortes, las gestiones y salidas
//! de hoy y los números de sus pedidos. Las reglas finas (horas, semáforo, filas) están en `dominio`; aquí,
//! permisos, cuál corte se toma, lo «del corte» y los efectos (auditoría y eventos).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use auditoria::api::AuditoriaEnMemoria;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use jiff::civil::{Date, Time, date, time};
use jiff::tz::TimeZone;
use notificaciones::api::NotificacionesEnMemoria;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, RelojFijo, SinTransaccion};

use super::puertos::{AjustesDeLaEmpresa, Corte, NuevoCorte, PedidosAhora, RepositorioCortes};
use super::toma::tomar_programados;
use super::{CasosDeUso, ErrorCortes};
use crate::api::Equipo;
use crate::dominio::{Fila, GestionDelDia, Horas, SalidaDelDia, Tipo};

const HOY: Date = date(2026, 12, 5);
const EMPRESA: IdEmpresa = IdEmpresa::nuevo(1);
const DALIA: IdUsuario = IdUsuario::nuevo(7);
const EVA: IdUsuario = IdUsuario::nuevo(8);
const ADMIN: IdUsuario = IdUsuario::nuevo(1);
const IP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Un instante de hoy en Bogotá.
fn a_las(hora: i8, minuto: i8) -> Timestamp {
    nucleo::ZONA_HORARIA
        .to_ambiguous_timestamp(HOY.at(hora, minuto, 0, 0))
        .compatible()
        .unwrap()
}

#[derive(Debug, Default)]
struct Datos {
    horas: Horas,
    cortes: Vec<Corte>,
    /// Con el instante en que se registró.
    gestiones: Vec<(GestionDelDia, Timestamp)>,
    /// Con el instante en que se supo.
    salidas: Vec<(SalidaDelDia, Timestamp)>,
    pedidos: PedidosAhora,
    tiendas: Vec<i64>,
}

#[derive(Debug, Clone, Default)]
struct Doble(Arc<Mutex<Datos>>);

impl Doble {
    fn nuevo() -> Self {
        let doble = Self::default();
        doble.0.lock().unwrap().horas = Horas::de_omision();
        doble
    }

    fn gestion(&self, usuario: IdUsuario, pedido: i64, resultado: &str, registrada: Timestamp) {
        self.0.lock().unwrap().gestiones.push((
            GestionDelDia {
                usuario,
                pedido,
                resultado: resultado.to_owned(),
                esperando_anticipo: false,
                en_corte: false,
                tienda: None,
            },
            registrada,
        ));
    }

    fn salida(&self, usuario: Option<IdUsuario>, confirmado: bool, sabida: Timestamp) {
        self.0.lock().unwrap().salidas.push((
            SalidaDelDia {
                usuario,
                confirmado,
                en_corte: false,
                tienda: None,
            },
            sabida,
        ));
    }

    fn cortes(&self) -> Vec<Corte> {
        self.0.lock().unwrap().cortes.clone()
    }
}

#[async_trait]
impl RepositorioCortes<()> for Doble {
    async fn horas(&self, _c: &mut (), _empresa: IdEmpresa) -> Result<Horas, ErrorPersistencia> {
        Ok(self.0.lock().unwrap().horas.clone())
    }

    async fn guardar_horas(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        horas: &Horas,
    ) -> Result<(), ErrorPersistencia> {
        self.0.lock().unwrap().horas = horas.clone();
        Ok(())
    }

    async fn tomadas(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Vec<(Tipo, Time)>, ErrorPersistencia> {
        Ok(self
            .cortes()
            .into_iter()
            .filter(|c| c.datos.fecha == fecha)
            .filter_map(|c| c.datos.hora_programada.map(|h| (c.datos.tipo, h)))
            .collect())
    }

    async fn ultimo_de_gestion(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        fecha: Date,
    ) -> Result<Option<Timestamp>, ErrorPersistencia> {
        Ok(self
            .cortes()
            .into_iter()
            .filter(|c| c.datos.fecha == fecha && c.datos.tipo == Tipo::Gestion)
            .map(|c| c.datos.tomado_en)
            .max())
    }

    async fn tiendas(&self, _c: &mut (), _empresa: IdEmpresa) -> Result<Vec<i64>, ErrorPersistencia> {
        Ok(self.0.lock().unwrap().tiendas.clone())
    }

    async fn pedidos_ahora(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        _hoy: Date,
    ) -> Result<PedidosAhora, ErrorPersistencia> {
        Ok(self.0.lock().unwrap().pedidos.clone())
    }

    async fn gestiones_del_dia(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        _fecha: Date,
        desde: Option<Timestamp>,
    ) -> Result<Vec<GestionDelDia>, ErrorPersistencia> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .gestiones
            .iter()
            .map(|(g, registrada)| GestionDelDia {
                en_corte: desde.is_none_or(|d| *registrada > d),
                ..g.clone()
            })
            .collect())
    }

    async fn salidas_del_dia(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        _fecha: Date,
        desde: Option<Timestamp>,
    ) -> Result<Vec<SalidaDelDia>, ErrorPersistencia> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .salidas
            .iter()
            .map(|(s, sabida)| SalidaDelDia {
                en_corte: desde.is_none_or(|d| *sabida > d),
                ..*s
            })
            .collect())
    }

    async fn guardar(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        corte: &NuevoCorte,
    ) -> Result<Option<i64>, ErrorPersistencia> {
        let mut datos = self.0.lock().unwrap();
        let repetido = corte.hora_programada.is_some()
            && datos.cortes.iter().any(|c| {
                c.datos.tipo == corte.tipo
                    && c.datos.fecha == corte.fecha
                    && c.datos.hora_programada == corte.hora_programada
            });
        if repetido {
            return Ok(None);
        }
        let id = i64::try_from(datos.cortes.len()).unwrap() + 1;
        datos.cortes.push(Corte {
            id,
            datos: corte.clone(),
        });
        Ok(Some(id))
    }

    async fn cortes(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        desde: Date,
        hasta: Date,
        tienda: Option<i64>,
    ) -> Result<Vec<Corte>, ErrorPersistencia> {
        let mut cortes: Vec<Corte> = self
            .cortes()
            .into_iter()
            .filter(|c| c.datos.fecha >= desde && c.datos.fecha <= hasta)
            .map(|mut c| {
                if let Some(tienda) = tienda {
                    c.datos.filas = c
                        .datos
                        .por_tienda
                        .iter()
                        .find(|(t, _)| *t == tienda)
                        .map(|(_, filas)| filas.clone())
                        .unwrap_or_default();
                }
                c.datos.por_tienda.clear();
                c
            })
            .collect();
        cortes.sort_by(|a, b| b.datos.tomado_en.cmp(&a.datos.tomado_en).then(b.id.cmp(&a.id)));
        Ok(cortes)
    }
}

#[async_trait]
impl AjustesDeLaEmpresa<()> for Doble {
    async fn zona(&self, _c: &mut (), _empresa: IdEmpresa) -> Result<TimeZone, ErrorPersistencia> {
        Ok(nucleo::ZONA_HORARIA.clone())
    }
}

#[async_trait]
impl Equipo<()> for Doble {
    async fn nombres(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        usuarios: &[IdUsuario],
    ) -> Result<HashMap<IdUsuario, String>, ErrorPersistencia> {
        Ok([(DALIA, "Dalia"), (EVA, "Eva"), (ADMIN, "Ana")]
            .into_iter()
            .filter(|(u, _)| usuarios.contains(u))
            .map(|(u, n)| (u, n.to_owned()))
            .collect())
    }

    async fn quienes_gestionan(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
    ) -> Result<Vec<(IdUsuario, String)>, ErrorPersistencia> {
        Ok(vec![(DALIA, "Dalia".to_owned()), (EVA, "Eva".to_owned())])
    }
}

struct Entorno {
    doble: Doble,
    casos: CasosDeUso<()>,
    auditoria: Arc<AuditoriaEnMemoria>,
    eventos: Arc<NotificacionesEnMemoria>,
}

fn entorno(ahora: Timestamp) -> Entorno {
    let doble = Doble::nuevo();
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let eventos = Arc::new(NotificacionesEnMemoria::default());
    Entorno {
        casos: CasosDeUso {
            transacciones: Arc::new(SinTransaccion),
            repositorio: Arc::new(doble.clone()),
            ajustes: Arc::new(doble.clone()),
            equipo: Arc::new(doble.clone()),
            auditoria: auditoria.clone(),
            eventos: eventos.clone(),
            reloj: Arc::new(RelojFijo(ahora)),
        },
        doble,
        auditoria,
        eventos,
    }
}

fn administrador() -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(EMPRESA, ADMIN, Rol::Administrador, true, [])
}

fn con(permisos: &[Permiso]) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(EMPRESA, DALIA, Rol::Confirmador, false, permisos.iter().copied())
}

fn textos(t: &[&str]) -> Vec<String> {
    t.iter().map(|s| (*s).to_owned()).collect()
}

async fn programados(e: &Entorno, ahora: Timestamp) -> u32 {
    tomar_programados(
        &e.doble,
        &e.doble,
        &e.doble,
        e.eventos.as_ref(),
        &mut (),
        EMPRESA,
        ahora,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn ver_pide_ver_desempeno_y_cambiar_o_tomar_es_de_administradores() {
    let e = entorno(a_las(12, 0));
    let jefe = con(&[Permiso::VerDesempeno]);
    assert!(e.casos.horas(&jefe).await.is_ok());
    assert!(e.casos.cortes(&jefe, None, None).await.is_ok());
    assert!(matches!(
        e.casos.horas(&con(&[])).await,
        Err(ErrorCortes::SinPermiso)
    ));
    assert!(matches!(
        e.casos.cortes(&con(&[Permiso::VerPedidos]), None, None).await,
        Err(ErrorCortes::SinPermiso)
    ));
    let version = e.casos.horas(&jefe).await.unwrap().version;
    assert!(matches!(
        e.casos.cambiar_horas(&jefe, &[], &[], &version, IP).await,
        Err(ErrorCortes::SoloAdministrador)
    ));
    assert!(matches!(
        e.casos.tomar_ahora(&jefe, IP).await,
        Err(ErrorCortes::SoloAdministrador)
    ));
    assert!(e.doble.cortes().is_empty());
}

#[tokio::test]
async fn las_horas_se_cambian_con_la_version_que_se_leyo() {
    let e = entorno(a_las(12, 0));
    let admin = administrador();
    let leidas = e.casos.horas(&admin).await.unwrap();
    assert_eq!(leidas.horas, Horas::de_omision());

    let nuevas = e
        .casos
        .cambiar_horas(
            &admin,
            &textos(&["9:00", "13:30"]),
            &textos(&["23:55"]),
            &leidas.version,
            IP,
        )
        .await
        .unwrap();
    assert_eq!(nuevas.horas.gestion, [time(9, 0, 0, 0), time(13, 30, 0, 0)]);
    assert_ne!(nuevas.version, leidas.version);
    assert_eq!(e.auditoria.acciones(), ["cortes.horas_cambiadas"]);
    assert_eq!(e.eventos.temas(), ["cortes"]);

    // Con la versión vieja: otra persona ya las cambió.
    assert!(matches!(
        e.casos.cambiar_horas(&admin, &[], &[], &leidas.version, IP).await,
        Err(ErrorCortes::Conflicto)
    ));
    // Una hora mal escrita.
    assert!(matches!(
        e.casos
            .cambiar_horas(&admin, &textos(&["9"]), &[], &nuevas.version, IP)
            .await,
        Err(ErrorCortes::Datos(_))
    ));
    // Las mismas horas: nada que auditar.
    e.casos
        .cambiar_horas(
            &admin,
            &textos(&["13:30", "09:00"]),
            &textos(&["23:55"]),
            &nuevas.version,
            IP,
        )
        .await
        .unwrap();
    assert_eq!(e.auditoria.acciones().len(), 1);
}

#[tokio::test]
async fn el_worker_toma_la_ultima_hora_que_paso_una_sola_vez() {
    let e = entorno(a_las(12, 0));
    assert_eq!(programados(&e, a_las(7, 59)).await, 0);
    // El worker estuvo detenido hasta las 12:05: toma los de las 12:00 (gestión y plataforma) y no los de las 8:00.
    assert_eq!(programados(&e, a_las(12, 5)).await, 2);
    let cortes = e.doble.cortes();
    assert!(
        cortes
            .iter()
            .all(|c| c.datos.hora_programada == Some(time(12, 0, 0, 0)) && c.datos.tomado_por.is_none())
    );
    assert_eq!(e.eventos.temas(), ["cortes"]);
    assert_eq!(programados(&e, a_las(12, 6)).await, 0);
    assert_eq!(programados(&e, a_las(17, 59)).await, 0);
    assert_eq!(programados(&e, a_las(18, 0)).await, 2);
    // A las 23:55 solo hay de plataforma.
    assert_eq!(programados(&e, a_las(23, 55)).await, 1);
    assert_eq!(e.doble.cortes().len(), 5);
}

#[tokio::test]
async fn lo_del_corte_es_lo_que_paso_despues_del_corte_de_gestion_anterior() {
    let e = entorno(a_las(12, 0));
    e.doble.gestion(DALIA, 1, "aviso_1", a_las(7, 30));
    e.doble.salida(Some(DALIA), true, a_las(7, 45));
    assert_eq!(programados(&e, a_las(8, 0)).await, 2);
    e.doble.gestion(DALIA, 2, "aviso_1", a_las(10, 0));
    e.doble.gestion(EVA, 3, "programado", a_las(11, 0));
    e.doble.salida(None, false, a_las(11, 30));

    // El corte manual de las 12:00 cuenta lo de después del de las 8:00.
    let tomados = e.casos.tomar_ahora(&administrador(), IP).await.unwrap();
    assert_eq!(tomados.cortes.len(), 2);
    assert_eq!(e.auditoria.acciones(), ["cortes.tomado"]);
    let gestion = tomados
        .cortes
        .iter()
        .find(|c| c.datos.tipo == Tipo::Gestion)
        .unwrap();
    assert_eq!(gestion.datos.tomado_por, Some(ADMIN));
    assert_eq!(gestion.datos.hora_programada, None);
    let fila = |f: Fila| {
        gestion
            .datos
            .filas
            .iter()
            .find(|(x, _)| *x == f)
            .map(|(_, c)| c.clone())
            .unwrap()
    };
    let dalia = fila(Fila::Persona(DALIA));
    assert_eq!(
        (
            dalia.gestionados_corte,
            dalia.gestionados_dia,
            dalia.registros_dia
        ),
        (1, 2, 2)
    );
    assert_eq!((dalia.confirmados_corte, dalia.confirmados_dia), (0, 1));
    let sin_marcar = fila(Fila::SinMarcar);
    assert_eq!((sin_marcar.cancelados_corte, sin_marcar.cancelados_dia), (1, 1));
    let equipo = fila(Fila::Equipo);
    assert_eq!((equipo.gestionados_corte, equipo.gestionados_dia), (2, 3));
    assert_eq!(gestion.datos.plataforma.confirmados_dia, 1);
    assert_eq!(gestion.datos.plataforma.cancelados_dia, 1);
    // Los nombres de quienes salen en los cortes.
    assert_eq!(tomados.nombres[&DALIA], "Dalia");
    assert_eq!(tomados.nombres[&ADMIN], "Ana");
}

#[tokio::test]
async fn la_foto_de_la_plataforma_lleva_el_semaforo_y_lo_creado_hoy() {
    let e = entorno(a_las(12, 0));
    e.doble.0.lock().unwrap().pedidos = PedidosAhora {
        pendientes_por_dia: vec![(HOY, 2), (date(2026, 12, 4), 1), (date(2026, 11, 20), 3)],
        creados_dia: 10,
        creados_pendientes: 2,
        creados_cancelados: 3,
        entregados_dia: 4,
        ..PedidosAhora::default()
    };
    e.casos.tomar_ahora(&administrador(), IP).await.unwrap();
    let p = e.doble.cortes()[1].datos.plataforma;
    assert_eq!(e.doble.cortes()[1].datos.tipo, Tipo::Plataforma);
    assert_eq!(
        (
            p.pendientes,
            p.semaforo.verde,
            p.semaforo.amarillo,
            p.semaforo.rojo
        ),
        (6, 2, 1, 3)
    );
    assert_eq!(
        (p.creados_dia, p.confirmados_de_creados, p.cancelados_de_creados),
        (10, 5, 3)
    );
    assert_eq!(p.entregados_dia, 4);
    assert!(e.doble.cortes()[1].datos.filas.is_empty());
}

#[tokio::test]
async fn los_cortes_se_consultan_por_periodo() {
    let e = entorno(a_las(19, 0));
    programados(&e, a_las(12, 0)).await;
    programados(&e, a_las(18, 0)).await;
    let jefe = con(&[Permiso::VerDesempeno]);
    let p = e.casos.cortes(&jefe, None, None).await.unwrap();
    assert_eq!((p.desde, p.hasta), (date(2026, 11, 29), HOY));
    assert_eq!(p.cortes.len(), 4);
    assert_eq!(p.cortes[0].datos.hora_programada, Some(time(18, 0, 0, 0)));
    assert!(p.nombres.contains_key(&EVA));
    let p = e
        .casos
        .cortes(&jefe, Some(date(2026, 1, 1)), Some(HOY))
        .await
        .unwrap();
    assert_eq!(p.desde, date(2026, 8, 7));
    assert!(matches!(
        e.casos.cortes(&jefe, Some(HOY), Some(date(2026, 12, 4))).await,
        Err(ErrorCortes::Datos(_))
    ));
    assert!(
        e.casos
            .cortes(&jefe, Some(date(2026, 12, 1)), Some(date(2026, 12, 4)))
            .await
            .unwrap()
            .cortes
            .is_empty()
    );
}

#[tokio::test]
async fn el_corte_de_gestion_guarda_las_filas_de_cada_tienda() {
    let e = entorno(a_las(12, 0));
    e.doble.0.lock().unwrap().tiendas = vec![10, 11];
    e.doble.gestion(DALIA, 1, "aviso_1", a_las(9, 0));
    e.doble.gestion(EVA, 2, "programado", a_las(10, 0));
    e.doble.salida(Some(EVA), true, a_las(10, 30));
    e.doble.salida(None, false, a_las(11, 0));
    {
        // El 1 y lo sin marcar son de la tienda 10; lo de Eva, de la 11.
        let mut datos = e.doble.0.lock().unwrap();
        datos.gestiones[0].0.tienda = Some(10);
        datos.gestiones[1].0.tienda = Some(11);
        datos.salidas[0].0.tienda = Some(11);
        datos.salidas[1].0.tienda = Some(10);
    }
    e.casos.tomar_ahora(&administrador(), IP).await.unwrap();
    let gestion = |tienda: Option<i64>| {
        let actor = con(&[Permiso::VerDesempeno]).con_tienda(tienda);
        let casos = &e.casos;
        async move {
            let p = casos.cortes(&actor, None, None).await.unwrap();
            let corte = p
                .cortes
                .into_iter()
                .find(|c| c.datos.tipo == Tipo::Gestion)
                .unwrap();
            corte
                .datos
                .filas
                .into_iter()
                .map(|(fila, c)| (fila, c.gestionados_dia, c.confirmados_dia, c.cancelados_dia))
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        gestion(None).await,
        [
            (Fila::Persona(DALIA), 1, 0, 0),
            (Fila::Persona(EVA), 1, 1, 0),
            (Fila::SinMarcar, 0, 0, 1),
            (Fila::Equipo, 2, 1, 1),
        ]
    );
    assert_eq!(
        gestion(Some(10)).await,
        [
            (Fila::Persona(DALIA), 1, 0, 0),
            (Fila::Persona(EVA), 0, 0, 0),
            (Fila::SinMarcar, 0, 0, 1),
            (Fila::Equipo, 1, 0, 1),
        ]
    );
    assert_eq!(
        gestion(Some(11)).await,
        [
            (Fila::Persona(DALIA), 0, 0, 0),
            (Fila::Persona(EVA), 1, 1, 0),
            (Fila::Equipo, 1, 1, 0),
        ]
    );
    assert!(
        gestion(Some(12)).await.is_empty(),
        "una tienda sin filas en ese corte"
    );
}
