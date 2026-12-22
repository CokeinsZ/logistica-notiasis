//! Casos de uso con dobles en memoria (`C = ()`). El doble del repositorio calcula los resultados desde las
//! gestiones con las mismas reglas que las consultas (uno por pedido, día y persona; confirmado gana a cancelado
//! y este a gestionado; entre iguales, el último), así que estas pruebas también fijan esas reglas.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use contratos::acceso::{ActorDeEmpresa, Permiso, Rol};
use jiff::Timestamp;
use jiff::civil::{Date, Time, date, time};
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario, RelojFijo, SinTransaccion};

use super::puertos::{
    Agregados, AjustesDeLaEmpresa, Ciudad, ConfirmadosDe, Duplicados, FilaDeResultados, RepositorioReportes,
    SinMarcar, ValorPorMoneda,
};
use super::{CasosDeUso, ErrorReportes};
use crate::api::Equipo;
use crate::dominio::cancelaciones::{FilaDeCancelados, MotivoContado, ProductoDelOrigen, ValorDeMotivo};
use crate::dominio::dinero::{PedidosDeMoneda, Sumas};
use crate::dominio::novedades::ConteosDeNovedades;
use crate::dominio::rendimiento::{Cruce, TiempoDeEntrega};
use crate::dominio::rentabilidad::FilaDeRentabilidad;
use crate::dominio::{Cifras, Periodo, PorGrupo, Resultado};

const HOY: Date = date(2026, 12, 5);
const AYER: Date = date(2026, 12, 4);
const EMPRESA: IdEmpresa = IdEmpresa::nuevo(1);
const DALIA: IdUsuario = IdUsuario::nuevo(7);
const EVA: IdUsuario = IdUsuario::nuevo(8);
const ADMIN: IdUsuario = IdUsuario::nuevo(1);
/// Salió de la empresa: ya no confirma, pero sus gestiones siguen contando.
const ANTIGUA: IdUsuario = IdUsuario::nuevo(9);

/// 15:42:30 en Bogotá.
fn ahora() -> Timestamp {
    "2026-12-05T20:42:30Z".parse().unwrap()
}

#[derive(Debug, Clone, Copy)]
struct Gestion {
    pedido: i64,
    usuario: IdUsuario,
    fecha: Date,
    hora: Time,
    resultado: Resultado,
    /// Solo en un cancelado.
    motivo: Option<&'static str>,
}

fn prioridad(r: Resultado) -> u8 {
    match r {
        Resultado::Confirmado => 3,
        Resultado::Cancelado => 2,
        Resultado::Gestionado => 1,
    }
}

fn franja(hora: Time) -> usize {
    if hora < time(12, 0, 0, 0) {
        0
    } else if hora < time(18, 0, 0, 0) {
        1
    } else {
        2
    }
}

#[derive(Debug, Default)]
struct Datos {
    /// En el orden en que se registraron.
    gestiones: Vec<Gestion>,
    sin_marcar: Vec<(Date, SinMarcar)>,
    agregados: Agregados,
    /// Los periodos de las consultas de resultados.
    consultas: Vec<Periodo>,
    /// La tienda que se pidió en cada consulta (la base filtra).
    tiendas: Vec<Option<i64>>,
    /// Los productos de cada pedido (id externo y nombre), como en `pedidos.v_linea`.
    productos: HashMap<i64, Vec<(Option<i64>, &'static str)>>,
    /// ENV-10.
    cruces: Vec<Cruce>,
    tiempos: Vec<TiempoDeEntrega>,
    /// REP-06.
    confirmados: Vec<ConfirmadosDe>,
    /// CAL-05, DIN-04 y DIN-05.
    por_moneda: Vec<PedidosDeMoneda>,
    /// DIN-06.
    valor_de_cancelados: Vec<ValorDeMotivo>,
    /// DIN-07.
    rentabilidad: Vec<FilaDeRentabilidad>,
    /// NOV-02 a NOV-05.
    novedades: ConteosDeNovedades,
}

#[derive(Debug, Clone, Default)]
struct Doble(Arc<Mutex<Datos>>);

impl Doble {
    fn registrar(&self, pedido: i64, usuario: IdUsuario, fecha: Date, hora: Time, resultado: Resultado) {
        self.0.lock().unwrap().gestiones.push(Gestion {
            pedido,
            usuario,
            fecha,
            hora,
            resultado,
            motivo: None,
        });
    }

    fn cancelar(
        &self,
        pedido: i64,
        usuario: IdUsuario,
        fecha: Date,
        hora: Time,
        motivo: Option<&'static str>,
    ) {
        self.0.lock().unwrap().gestiones.push(Gestion {
            pedido,
            usuario,
            fecha,
            hora,
            resultado: Resultado::Cancelado,
            motivo,
        });
    }
}

/// El ganador de cada pedido, por (día, persona) y por día para el equipo (`None`): confirmado gana a cancelado y
/// este a gestionado; entre iguales, el último.
fn ganadores(gestiones: &[Gestion], periodo: Periodo) -> BTreeMap<(Date, Option<IdUsuario>, i64), Gestion> {
    let mut ganadores: BTreeMap<(Date, Option<IdUsuario>, i64), Gestion> = BTreeMap::new();
    for g in gestiones
        .iter()
        .filter(|g| g.fecha >= periodo.desde && g.fecha <= periodo.hasta)
    {
        for clave in [(g.fecha, Some(g.usuario), g.pedido), (g.fecha, None, g.pedido)] {
            let gana = ganadores
                .get(&clave)
                .is_none_or(|a| prioridad(g.resultado) >= prioridad(a.resultado));
            if gana {
                ganadores.insert(clave, *g);
            }
        }
    }
    ganadores
}

#[async_trait]
impl RepositorioReportes<()> for Doble {
    async fn por_grupo(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        _desde: Option<Date>,
        _hasta: Option<Date>,
        tienda: Option<i64>,
    ) -> Result<PorGrupo, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        Ok(self.0.lock().unwrap().agregados.total)
    }

    async fn agregados(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        _periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Agregados, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        Ok(self.0.lock().unwrap().agregados.clone())
    }

    async fn duplicados(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        _periodo: Periodo,
        _limite: u32,
        tienda: Option<i64>,
    ) -> Result<Duplicados, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        Ok(Duplicados::default())
    }

    async fn resultados(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeResultados>, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        let mut datos = self.0.lock().unwrap();
        datos.consultas.push(periodo);
        let mut filas: BTreeMap<(Date, Option<IdUsuario>, u8, usize), u32> = BTreeMap::new();
        for ((fecha, usuario, _), g) in ganadores(&datos.gestiones, periodo) {
            *filas
                .entry((fecha, usuario, prioridad(g.resultado), franja(g.hora)))
                .or_default() += 1;
        }
        Ok(filas
            .into_iter()
            .map(|((fecha, usuario, p, franja), pedidos)| FilaDeResultados {
                fecha,
                usuario,
                resultado: match p {
                    3 => Resultado::Confirmado,
                    2 => Resultado::Cancelado,
                    _ => Resultado::Gestionado,
                },
                franja,
                pedidos,
            })
            .collect())
    }

    async fn sin_marcar(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<(Date, SinMarcar)>, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        Ok(self
            .0
            .lock()
            .unwrap()
            .sin_marcar
            .iter()
            .filter(|(f, _)| *f >= periodo.desde && *f <= periodo.hasta)
            .copied()
            .collect())
    }

    async fn cancelados(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeCancelados>, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        let datos = self.0.lock().unwrap();
        let mut filas: BTreeMap<(Option<ProductoDelOrigen>, Option<String>), u32> = BTreeMap::new();
        for ((_, usuario, pedido), g) in ganadores(&datos.gestiones, periodo) {
            if usuario.is_some() || g.resultado != Resultado::Cancelado {
                continue;
            }
            let motivo = g.motivo.map(str::to_owned);
            *filas.entry((None, motivo.clone())).or_default() += 1;
            let mut productos = datos.productos.get(&pedido).cloned().unwrap_or_default();
            productos.sort_unstable();
            productos.dedup();
            for (id_externo, nombre) in productos {
                let producto = ProductoDelOrigen {
                    id_externo,
                    nombre: nombre.to_owned(),
                };
                *filas.entry((Some(producto), motivo.clone())).or_default() += 1;
            }
        }
        Ok(filas
            .into_iter()
            .map(|((producto, motivo), pedidos)| FilaDeCancelados {
                producto,
                motivo,
                pedidos,
            })
            .collect())
    }

    async fn confirmados_por_persona(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<ConfirmadosDe>, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        let mut datos = self.0.lock().unwrap();
        datos.consultas.push(periodo);
        Ok(datos.confirmados.clone())
    }

    async fn cruces(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<Cruce>, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        let mut datos = self.0.lock().unwrap();
        datos.consultas.push(periodo);
        Ok(datos.cruces.clone())
    }

    async fn tiempos_de_entrega(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        _periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<TiempoDeEntrega>, ErrorPersistencia> {
        self.0.lock().unwrap().tiendas.push(tienda);
        Ok(self.0.lock().unwrap().tiempos.clone())
    }

    async fn por_moneda(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        desde: Option<Date>,
        hasta: Option<Date>,
        tienda: Option<i64>,
    ) -> Result<Vec<PedidosDeMoneda>, ErrorPersistencia> {
        let mut datos = self.0.lock().unwrap();
        datos.tiendas.push(tienda);
        if let (Some(desde), Some(hasta)) = (desde, hasta) {
            datos.consultas.push(Periodo { desde, hasta });
        }
        Ok(datos.por_moneda.clone())
    }

    async fn valor_de_cancelados(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<ValorDeMotivo>, ErrorPersistencia> {
        let mut datos = self.0.lock().unwrap();
        datos.tiendas.push(tienda);
        datos.consultas.push(periodo);
        Ok(datos.valor_de_cancelados.clone())
    }

    async fn rentabilidad(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<Vec<FilaDeRentabilidad>, ErrorPersistencia> {
        let mut datos = self.0.lock().unwrap();
        datos.tiendas.push(tienda);
        datos.consultas.push(periodo);
        Ok(datos.rentabilidad.clone())
    }

    async fn novedades(
        &self,
        _c: &mut (),
        _empresa: IdEmpresa,
        periodo: Periodo,
        tienda: Option<i64>,
    ) -> Result<ConteosDeNovedades, ErrorPersistencia> {
        let mut datos = self.0.lock().unwrap();
        datos.tiendas.push(tienda);
        datos.consultas.push(periodo);
        Ok(datos.novedades.clone())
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
        let todos = [
            (DALIA, "Dalia"),
            (EVA, "Eva"),
            (ADMIN, "Ana (admin)"),
            (ANTIGUA, "Zoe"),
        ];
        Ok(todos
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
        Ok(vec![(EVA, "Eva".to_owned()), (DALIA, "Dalia".to_owned())])
    }
}

fn casos(doble: &Doble) -> CasosDeUso<()> {
    CasosDeUso {
        transacciones: Arc::new(SinTransaccion),
        repositorio: Arc::new(doble.clone()),
        ajustes: Arc::new(doble.clone()),
        equipo: Arc::new(doble.clone()),
        reloj: Arc::new(RelojFijo(ahora())),
    }
}

fn con(permisos: &[Permiso]) -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(EMPRESA, DALIA, Rol::Confirmador, false, permisos.iter().copied())
}

fn administrador() -> ActorDeEmpresa {
    ActorDeEmpresa::nuevo(EMPRESA, ADMIN, Rol::Administrador, true, [])
}

fn cifras(gestionados: u32, confirmados: u32, cancelados: u32) -> Cifras {
    Cifras {
        gestionados,
        confirmados,
        cancelados,
    }
}

#[tokio::test]
async fn el_tablero_pide_ver_pedidos_y_el_desempeno_ver_desempeno() {
    let doble = Doble::default();
    let casos = casos(&doble);
    let sin_nada = con(&[]);
    assert!(matches!(
        casos.tablero_ahora(&sin_nada, None, None).await,
        Err(ErrorReportes::SinPermiso)
    ));
    assert!(matches!(
        casos.tablero_del_periodo(&sin_nada, None, None).await,
        Err(ErrorReportes::SinPermiso)
    ));
    let lector = con(&[Permiso::VerPedidos]);
    assert!(casos.tablero_ahora(&lector, None, None).await.is_ok());
    assert!(matches!(
        casos.desempeno_de_hoy(&lector).await,
        Err(ErrorReportes::SinPermiso)
    ));
    assert!(matches!(
        casos.desempeno_por_dia(&lector, None, None).await,
        Err(ErrorReportes::SinPermiso)
    ));
    let jefe = con(&[Permiso::VerDesempeno]);
    assert!(casos.desempeno_de_hoy(&jefe).await.is_ok());
    assert!(matches!(
        casos.tablero_ahora(&jefe, None, None).await,
        Err(ErrorReportes::SinPermiso)
    ));
}

#[tokio::test]
async fn cada_consulta_lleva_la_tienda_de_trabajo() {
    let doble = Doble::default();
    let casos = casos(&doble);
    // La base filtra: aquí se mira que cada consulta pida la tienda de quien pregunta.
    let en_una = administrador().con_tienda(Some(7));
    casos.tablero_ahora(&en_una, None, None).await.unwrap();
    casos.tablero_del_periodo(&en_una, None, None).await.unwrap();
    casos
        .rendimiento_de_transportadoras(&en_una, None, None)
        .await
        .unwrap();
    casos.desempeno_de_hoy(&en_una).await.unwrap();
    casos.desempeno_por_dia(&en_una, None, None).await.unwrap();
    casos.motivos_de_cancelacion(&en_una, None, None).await.unwrap();
    casos.efectividad_real(&en_una, None, None).await.unwrap();
    casos.cifras_de_la_calculadora(&en_una, None, None).await.unwrap();
    casos.rentabilidad(&en_una, None, None).await.unwrap();
    let tiendas = std::mem::take(&mut doble.0.lock().unwrap().tiendas);
    // Con `ver_valores`, «Ahora mismo», el periodo y los motivos piden también su dinero.
    assert_eq!(tiendas.len(), 15, "{tiendas:?}");
    assert!(tiendas.iter().all(|t| *t == Some(7)), "{tiendas:?}");

    casos.tablero_ahora(&administrador(), None, None).await.unwrap();
    casos.desempeno_de_hoy(&administrador()).await.unwrap();
    assert_eq!(
        doble.0.lock().unwrap().tiendas,
        [None, None, None],
        "sin tienda, toda la empresa (con el dinero de «Ahora mismo»)"
    );
}

#[tokio::test]
async fn el_periodo_va_de_hoy_por_omision_y_rechaza_fechas_al_reves_o_de_mas_de_dos_anos() {
    let doble = Doble::default();
    let casos = casos(&doble);
    let lector = con(&[Permiso::VerPedidos]);
    let t = casos.tablero_del_periodo(&lector, None, None).await.unwrap();
    assert_eq!((t.hoy, t.periodo.desde, t.periodo.hasta), (HOY, HOY, HOY));
    let Err(ErrorReportes::Datos(errores)) = casos.tablero_del_periodo(&lector, Some(HOY), Some(AYER)).await
    else {
        panic!("debía rechazar las fechas al revés");
    };
    assert_eq!(errores[0].campo, "desde");
    assert!(matches!(
        casos.tablero_ahora(&lector, Some(HOY), Some(AYER)).await,
        Err(ErrorReportes::Datos(_))
    ));
    let Err(ErrorReportes::Datos(errores)) = casos
        .tablero_del_periodo(&lector, Some(date(2024, 12, 4)), Some(HOY))
        .await
    else {
        panic!("debía rechazar más de dos años");
    };
    assert_eq!(errores[0].mensaje, "El periodo puede ser de hasta dos años.");
}

#[tokio::test]
async fn el_valor_entregado_solo_sale_con_ver_valores_y_las_ciudades_son_las_60_primeras() {
    let doble = Doble::default();
    {
        let mut datos = doble.0.lock().unwrap();
        datos.agregados.valor_entregado = vec![ValorPorMoneda {
            moneda: "COP".to_owned(),
            total: 109_900,
        }];
        datos.agregados.ciudades = (0..70)
            .map(|i| Ciudad {
                ciudad: format!("CIUDAD {i}"),
                departamento: "CHOCO".to_owned(),
                municipio_id: None,
                grupos: PorGrupo::default(),
            })
            .collect();
    }
    let casos = casos(&doble);
    let t = casos
        .tablero_del_periodo(&con(&[Permiso::VerPedidos]), None, None)
        .await
        .unwrap();
    assert!(!t.valores);
    assert!(t.agregados.valor_entregado.is_empty());
    assert_eq!(t.agregados.ciudades.len(), 60);
    assert_eq!(t.agregados.ciudades[59].ciudad, "CIUDAD 59");
    let t = casos
        .tablero_del_periodo(&con(&[Permiso::VerPedidos, Permiso::VerValores]), None, None)
        .await
        .unwrap();
    assert!(t.valores);
    assert_eq!(t.agregados.valor_entregado[0].total, 109_900);
}

#[tokio::test]
async fn hoy_cuenta_solo_lo_de_hoy_del_equipo_y_de_cada_persona() {
    let doble = Doble::default();
    // Ayer no cuenta.
    doble.registrar(1, DALIA, AYER, time(10, 0, 0, 0), Resultado::Confirmado);
    // Hoy: Dalia y Eva trabajan el mismo pedido (el equipo lo cuenta una vez, con el mejor resultado).
    doble.registrar(4, DALIA, HOY, time(9, 0, 0, 0), Resultado::Gestionado);
    doble.registrar(4, EVA, HOY, time(13, 0, 0, 0), Resultado::Confirmado);
    doble.registrar(5, ANTIGUA, HOY, time(19, 0, 0, 0), Resultado::Cancelado);
    let casos = casos(&doble);
    let d = casos.desempeno_de_hoy(&administrador()).await.unwrap();

    assert_eq!((d.hoy, d.hora.hour(), d.hora.minute()), (HOY, 15, 42));
    let consultas = doble.0.lock().unwrap().consultas.clone();
    assert_eq!(
        consultas,
        [Periodo {
            desde: HOY,
            hasta: HOY
        }]
    );

    // Por nombre: quienes confirman y quien tiene resultados aunque ya no confirme.
    let nombres: Vec<&str> = d.personas.iter().map(|(_, n)| n.as_str()).collect();
    assert_eq!(nombres, ["Dalia", "Eva", "Zoe"]);

    assert_eq!(d.equipo.total, cifras(0, 1, 1));
    assert_eq!(d.equipo.franjas[1], cifras(0, 1, 0));
    assert_eq!(d.equipo.franjas[2], cifras(0, 0, 1));

    let dalia = d.por_persona[0];
    assert_eq!(dalia.total, cifras(1, 0, 0));
    assert_eq!(dalia.franjas[0], cifras(1, 0, 0));
    assert_eq!(d.por_persona[1].total, cifras(0, 1, 0));
    assert_eq!(d.por_persona[2].total, cifras(0, 0, 1));
}

#[tokio::test]
async fn entre_dos_resultados_iguales_gana_el_ultimo_y_su_hora_decide_la_franja() {
    let doble = Doble::default();
    doble.registrar(1, DALIA, HOY, time(11, 0, 0, 0), Resultado::Confirmado);
    doble.registrar(1, DALIA, HOY, time(12, 30, 0, 0), Resultado::Gestionado);
    doble.registrar(1, DALIA, HOY, time(13, 0, 0, 0), Resultado::Confirmado);
    let casos = casos(&doble);
    let d = casos.desempeno_de_hoy(&administrador()).await.unwrap();
    assert_eq!(d.equipo.total, cifras(0, 1, 0));
    assert_eq!(d.equipo.franjas[0], Cifras::default());
    assert_eq!(d.equipo.franjas[1], cifras(0, 1, 0));
}

#[tokio::test]
async fn el_desempeno_por_dia_trae_todos_los_dias_del_mas_nuevo_al_mas_viejo() {
    let doble = Doble::default();
    doble.registrar(1, DALIA, AYER, time(10, 0, 0, 0), Resultado::Confirmado);
    doble.registrar(2, EVA, AYER, time(10, 0, 0, 0), Resultado::Cancelado);
    doble.registrar(
        3,
        EVA,
        date(2026, 12, 1),
        time(10, 0, 0, 0),
        Resultado::Gestionado,
    );
    doble.0.lock().unwrap().sin_marcar = vec![(
        AYER,
        SinMarcar {
            confirmados: 2,
            cancelados: 1,
        },
    )];
    let casos = casos(&doble);
    let d = casos
        .desempeno_por_dia(&con(&[Permiso::VerDesempeno]), None, None)
        .await
        .unwrap();
    assert_eq!((d.periodo.desde, d.periodo.hasta), (date(2026, 11, 29), HOY));
    let fechas: Vec<Date> = d.dias.iter().map(|x| x.fecha).collect();
    assert_eq!(fechas.len(), 7);
    assert_eq!((fechas[0], fechas[6]), (HOY, date(2026, 11, 29)));

    let ayer = &d.dias[1];
    assert_eq!(ayer.equipo, cifras(0, 1, 1));
    assert_eq!(
        ayer.por_persona,
        [(DALIA, cifras(0, 1, 0)), (EVA, cifras(0, 0, 1))]
    );
    assert_eq!(ayer.sin_marcar.confirmados, 2);
    let hoy = &d.dias[0];
    assert_eq!(hoy.equipo, Cifras::default());
    assert!(hoy.por_persona.is_empty());
    assert_eq!(d.dias[4].por_persona, [(EVA, cifras(1, 0, 0))]);

    // Más de 120 días: empieza 120 días antes de `hasta`.
    let d = casos
        .desempeno_por_dia(&administrador(), Some(date(2026, 1, 1)), Some(HOY))
        .await
        .unwrap();
    assert_eq!(d.dias.len(), 121);
    assert!(matches!(
        casos
            .desempeno_por_dia(&administrador(), Some(HOY), Some(AYER))
            .await,
        Err(ErrorReportes::Datos(_))
    ));
}

#[tokio::test]
async fn los_motivos_de_cancelacion_cuentan_el_cancelado_que_gano_cada_dia() {
    let doble = Doble::default();
    let diez = time(10, 0, 0, 0);
    let once = time(11, 0, 0, 0);
    doble.cancelar(1, DALIA, AYER, diez, Some("Ya no lo quiere"));
    // Confirmado gana a cancelado: no cuenta.
    doble.cancelar(2, EVA, AYER, diez, Some("No contesta"));
    doble.registrar(2, DALIA, AYER, once, Resultado::Confirmado);
    // Entre dos cancelados, el último y su motivo.
    doble.cancelar(3, EVA, AYER, diez, Some("No contesta"));
    doble.cancelar(3, DALIA, AYER, once, Some("Ya no lo quiere"));
    doble.cancelar(4, EVA, date(2026, 12, 1), diez, None);
    doble.cancelar(5, EVA, HOY, diez, Some("No contesta"));
    doble.0.lock().unwrap().productos = HashMap::from([
        (
            1,
            vec![
                (Some(55), "CREMA FACIAL"),
                (Some(56), "SERUM"),
                (Some(55), "CREMA FACIAL"),
            ],
        ),
        (3, vec![(Some(55), "CREMA FACIAL")]),
        (4, vec![(Some(55), "Crema facial")]),
    ]);
    let casos = casos(&doble);
    assert!(matches!(
        casos
            .motivos_de_cancelacion(&con(&[Permiso::VerPedidos]), None, None)
            .await,
        Err(ErrorReportes::SinPermiso)
    ));
    let jefe = con(&[Permiso::VerDesempeno]);
    let m = casos.motivos_de_cancelacion(&jefe, None, None).await.unwrap();
    assert_eq!((m.periodo.desde, m.periodo.hasta), (date(2026, 11, 29), HOY));
    let contado = |motivo: Option<&str>, pedidos| MotivoContado {
        motivo: motivo.map(str::to_owned),
        pedidos,
    };
    assert_eq!(m.resumen.cancelados, 4);
    assert_eq!(
        m.resumen.motivos,
        [
            contado(Some("Ya no lo quiere"), 2),
            contado(Some("No contesta"), 1),
            contado(None, 1)
        ]
    );
    let crema = &m.resumen.productos[0];
    assert_eq!((crema.nombre.as_str(), crema.pedidos), ("CREMA FACIAL", 3));
    assert_eq!(
        crema.motivos,
        [contado(Some("Ya no lo quiere"), 2), contado(None, 1)]
    );
    assert_eq!(m.resumen.productos[1].nombre, "SERUM");

    // El total es el de los cancelados del equipo en el desempeño.
    let d = casos.desempeno_por_dia(&jefe, None, None).await.unwrap();
    let del_desempeno: u32 = d.dias.iter().map(|dia| dia.equipo.cancelados).sum();
    assert_eq!(del_desempeno, m.resumen.cancelados);

    let hoy = casos
        .motivos_de_cancelacion(&jefe, Some(HOY), Some(HOY))
        .await
        .unwrap();
    assert_eq!(hoy.resumen.motivos, [contado(Some("No contesta"), 1)]);
    assert!(hoy.resumen.productos.is_empty());
}

#[tokio::test]
async fn el_rendimiento_por_ciudad_pide_ver_pedidos_y_usa_el_periodo_del_tablero() {
    let doble = Doble::default();
    {
        let mut datos = doble.0.lock().unwrap();
        let mut grupos = PorGrupo::default();
        assert!(grupos.sumar("entregado", 3));
        assert!(grupos.sumar("devolucion", 1));
        datos.cruces = vec![Cruce {
            ciudad: "MEDELLIN".into(),
            departamento: "ANTIOQUIA".into(),
            municipio_id: Some(5001),
            transportadora: "ENVIA".into(),
            grupos,
        }];
        datos.tiempos = vec![TiempoDeEntrega {
            ciudad: "MEDELLIN".into(),
            departamento: "ANTIOQUIA".into(),
            transportadora: "ENVIA".into(),
            mediana_dias: 1.5,
            pedidos: 3,
        }];
    }
    let casos = casos(&doble);
    assert!(matches!(
        casos.rendimiento_de_transportadoras(&con(&[]), None, None).await,
        Err(ErrorReportes::SinPermiso)
    ));
    let lector = con(&[Permiso::VerPedidos]);
    assert!(matches!(
        casos
            .rendimiento_de_transportadoras(&lector, Some(HOY), Some(AYER))
            .await,
        Err(ErrorReportes::Datos(_))
    ));
    let r = casos
        .rendimiento_de_transportadoras(&lector, Some(date(2026, 9, 1)), Some(HOY))
        .await
        .unwrap();
    assert_eq!(
        (r.hoy, r.periodo.desde, r.periodo.hasta),
        (HOY, date(2026, 9, 1), HOY)
    );
    let [medellin] = r.ciudades.as_slice() else {
        panic!("una ciudad: {:?}", r.ciudades);
    };
    let [envia] = medellin.transportadoras.as_slice() else {
        panic!("una transportadora: {:?}", medellin.transportadoras);
    };
    assert_eq!((envia.despachados, envia.efectividad), (4, Some(0.75)));
    assert_eq!(envia.dias_hasta_entregar, Some(1.5));
}

fn grupos(lista: &[(&str, u32)]) -> PorGrupo {
    let mut g = PorGrupo::default();
    for (grupo, n) in lista {
        assert!(g.sumar(grupo, *n), "{grupo}");
    }
    g
}

#[tokio::test]
async fn la_efectividad_real_pide_ver_desempeno_y_va_por_persona_con_lo_sin_marcar_y_el_equipo() {
    let doble = Doble::default();
    doble.0.lock().unwrap().confirmados = vec![
        ConfirmadosDe {
            usuario: Some(EVA),
            grupos: grupos(&[("entregado", 2), ("devolucion", 1), ("en_camino", 1)]),
        },
        // Ya salió de la empresa: lo que confirmó sigue contando, con su nombre.
        ConfirmadosDe {
            usuario: Some(ANTIGUA),
            grupos: grupos(&[("cancelado", 1)]),
        },
        ConfirmadosDe {
            usuario: Some(DALIA),
            grupos: grupos(&[("entregado", 3)]),
        },
        ConfirmadosDe {
            usuario: None,
            grupos: grupos(&[("entregado", 1), ("por_despachar", 1)]),
        },
    ];
    let casos = casos(&doble);
    assert!(matches!(
        casos
            .efectividad_real(&con(&[Permiso::VerPedidos]), None, None)
            .await,
        Err(ErrorReportes::SinPermiso)
    ));
    let jefe = con(&[Permiso::VerDesempeno]);
    assert!(matches!(
        casos.efectividad_real(&jefe, Some(HOY), Some(AYER)).await,
        Err(ErrorReportes::Datos(_))
    ));

    // Por omisión, los últimos 7 días, como el desempeño por día.
    let e = casos.efectividad_real(&jefe, None, None).await.unwrap();
    assert_eq!(
        (e.hoy, e.periodo.desde, e.periodo.hasta),
        (HOY, date(2026, 11, 29), HOY)
    );
    let nombres: Vec<&str> = e.personas.iter().map(|(_, n, _)| n.as_str()).collect();
    assert_eq!(nombres, ["Dalia", "Eva", "Zoe"], "por nombre");
    let eva = e.personas[1].2;
    assert_eq!((eva.confirmados, eva.terminados(), eva.en_curso), (4, 3, 1));
    assert_eq!(eva.real(), Some(2.0 / 3.0));
    assert_eq!(e.personas[2].2.real(), Some(0.0), "lo canceló la tienda después");
    assert_eq!((e.sin_marcar.confirmados, e.sin_marcar.real()), (2, Some(1.0)));
    // El equipo: todos, cada pedido una vez.
    assert_eq!(
        (
            e.equipo.confirmados,
            e.equipo.entregados,
            e.equipo.terminados(),
            e.equipo.en_curso
        ),
        (10, 6, 8, 2)
    );
    assert_eq!(e.equipo.real(), Some(0.75));

    // Hasta 120 días antes de `hasta`.
    let e = casos
        .efectividad_real(&jefe, Some(date(2026, 1, 1)), Some(HOY))
        .await
        .unwrap();
    assert_eq!(e.periodo.desde, date(2026, 8, 7));
    assert_eq!(doble.0.lock().unwrap().consultas.last(), Some(&e.periodo));
}

/// Los pedidos de una moneda: por grupo, cuántos, su valor, su flete y su costo (la ganancia, la estimada).
fn moneda(codigo: &str, grupos: &[(&str, u32, i64, i64, Option<i64>)]) -> PedidosDeMoneda {
    PedidosDeMoneda {
        moneda: codigo.to_owned(),
        grupos: grupos
            .iter()
            .map(|(grupo, n, valor, flete, costo)| {
                (
                    (*grupo).to_owned(),
                    Sumas {
                        pedidos: *n,
                        valor: *valor,
                        flete: *flete,
                        con_flete: *n,
                        costo: costo.unwrap_or(0),
                        con_costo: if costo.is_some() { *n } else { 0 },
                        ganancia: costo.map_or(0, |c| valor - flete - c),
                        con_ganancia: if costo.is_some() { *n } else { 0 },
                        exactas: 0,
                    },
                )
            })
            .collect(),
    }
}

#[tokio::test]
async fn las_cifras_de_la_calculadora_piden_ver_pedidos_y_el_dinero_ver_valores() {
    let doble = Doble::default();
    doble.0.lock().unwrap().por_moneda = vec![
        moneda(
            "COP",
            &[
                ("pendiente_confirmacion", 1, 100_000, 22_000, Some(40_000)),
                ("cancelado", 1, 100_000, 22_000, Some(40_000)),
                ("en_camino", 1, 100_000, 22_000, Some(40_000)),
                ("entregado", 2, 200_000, 44_000, Some(80_000)),
                ("devolucion", 1, 100_000, 22_000, None),
            ],
        ),
        moneda("GTQ", &[("entregado", 1, 12_345, 2_500, Some(4_938))]),
    ];
    let casos = casos(&doble);
    assert!(matches!(
        casos
            .cifras_de_la_calculadora(&con(&[Permiso::VerDesempeno]), None, None)
            .await,
        Err(ErrorReportes::SinPermiso)
    ));

    // Sin `ver_valores`: los porcentajes sí, el precio y el flete no.
    let c = casos
        .cifras_de_la_calculadora(&con(&[Permiso::VerPedidos]), None, None)
        .await
        .unwrap();
    assert!(!c.valores);
    assert_eq!((c.hoy, c.periodo.desde, c.periodo.hasta), (HOY, HOY, HOY));
    let cop = &c.monedas[0];
    // 4 confirmados de 5 decididos; 2 entregados de 3 terminados.
    assert_eq!((cop.confirmacion, cop.entrega), (Some(80.0), Some(66.7)));
    assert_eq!(
        (cop.precio_promedio, cop.flete_promedio, cop.costo_promedio),
        (None, None, None)
    );

    let c = casos
        .cifras_de_la_calculadora(
            &con(&[Permiso::VerPedidos, Permiso::VerValores]),
            Some(AYER),
            Some(HOY),
        )
        .await
        .unwrap();
    assert!(c.valores);
    assert_eq!((c.periodo.desde, c.periodo.hasta), (AYER, HOY));
    let monedas: Vec<_> = c.monedas.iter().map(|m| m.moneda.as_str()).collect();
    assert_eq!(monedas, ["COP", "GTQ"], "cada moneda aparte");
    assert_eq!(
        (
            c.monedas[0].precio_promedio,
            c.monedas[0].flete_promedio,
            c.monedas[0].costo_promedio
        ),
        (Some(100_000), Some(22_000), Some(40_000)),
        "el costo, de los 3 confirmados que lo tienen"
    );
    assert_eq!(
        (c.monedas[1].precio_promedio, c.monedas[1].flete_promedio),
        (Some(12_345), Some(2_500))
    );

    // Las fechas al revés o de más de dos años, como en el tablero.
    assert!(matches!(
        casos
            .cifras_de_la_calculadora(&administrador(), Some(HOY), Some(AYER))
            .await,
        Err(ErrorReportes::Datos(_))
    ));
    assert!(matches!(
        casos
            .cifras_de_la_calculadora(&administrador(), Some(date(2024, 12, 4)), Some(HOY))
            .await,
        Err(ErrorReportes::Datos(_))
    ));
}

#[tokio::test]
async fn el_dinero_del_tablero_y_de_los_motivos_solo_sale_con_ver_valores() {
    let doble = Doble::default();
    {
        let mut datos = doble.0.lock().unwrap();
        datos.por_moneda = vec![moneda(
            "COP",
            &[
                ("pendiente_confirmacion", 2, 200_000, 44_000, Some(80_000)),
                ("en_camino", 1, 100_000, 22_000, Some(40_000)),
                ("entregado", 1, 100_000, 22_000, Some(40_000)),
            ],
        )];
        datos.valor_de_cancelados = vec![ValorDeMotivo {
            motivo: Some("No contesta".into()),
            moneda: "COP".into(),
            valor: 99_000,
        }];
    }
    let casos = casos(&doble);
    let lector = con(&[Permiso::VerPedidos, Permiso::VerDesempeno]);
    assert_eq!(
        casos.tablero_ahora(&lector, None, None).await.unwrap().dinero,
        None
    );
    assert_eq!(
        casos
            .tablero_del_periodo(&lector, None, None)
            .await
            .unwrap()
            .dinero,
        None
    );
    assert_eq!(
        casos
            .motivos_de_cancelacion(&lector, None, None)
            .await
            .unwrap()
            .valores,
        None
    );

    let con_valores = con(&[Permiso::VerPedidos, Permiso::VerDesempeno, Permiso::VerValores]);
    let ahora = casos.tablero_ahora(&con_valores, None, None).await.unwrap();
    let dinero = ahora.dinero.unwrap();
    assert_eq!(dinero[0].del_grupo("pendiente_confirmacion").valor, 200_000);
    // Lo que sigue en curso: el que va en camino (el entregado ya terminó).
    let en_curso = dinero[0].en_curso();
    assert_eq!(
        (en_curso.pedidos, en_curso.valor, en_curso.fletes()),
        (1, 100_000, Some(22_000))
    );
    assert_eq!(en_curso.ganancia(), Some(38_000), "100.000 − 22.000 − 40.000");
    let periodo = casos.tablero_del_periodo(&con_valores, None, None).await.unwrap();
    let confirmados = periodo.dinero.unwrap()[0].confirmados();
    assert_eq!(
        (confirmados.ticket_promedio(), confirmados.costo_promedio()),
        (Some(100_000), Some(40_000))
    );
    let motivos = casos
        .motivos_de_cancelacion(&con_valores, None, None)
        .await
        .unwrap();
    assert_eq!(motivos.valores.unwrap()[0].valor, 99_000);
}

#[tokio::test]
async fn la_rentabilidad_pide_ver_pedidos_y_ver_valores_y_usa_el_periodo_del_tablero() {
    let doble = Doble::default();
    doble.0.lock().unwrap().rentabilidad = vec![FilaDeRentabilidad {
        producto: ProductoDelOrigen {
            id_externo: Some(555),
            nombre: "Crema facial".into(),
        },
        moneda: "COP".into(),
        grupo: "entregado".into(),
        sumas: Sumas {
            pedidos: 2,
            valor: 200_000,
            flete: 44_000,
            con_flete: 2,
            costo: 80_000,
            con_costo: 2,
            ganancia: 76_000,
            con_ganancia: 2,
            exactas: 1,
        },
    }];
    let casos = casos(&doble);
    for sin in [con(&[Permiso::VerPedidos]), con(&[Permiso::VerValores])] {
        assert!(matches!(
            casos.rentabilidad(&sin, None, None).await,
            Err(ErrorReportes::SinPermiso)
        ));
    }
    let r = casos
        .rentabilidad(
            &con(&[Permiso::VerPedidos, Permiso::VerValores]),
            Some(AYER),
            Some(HOY),
        )
        .await
        .unwrap();
    assert_eq!((r.periodo.desde, r.periodo.hasta), (AYER, HOY));
    let p = &r.rentabilidad.productos[0];
    assert_eq!(
        (p.entregados, p.ventas, p.ganancia_neta, p.exactas),
        (2, 200_000, Some(76_000), 1)
    );
    assert!(matches!(
        casos
            .rentabilidad(&administrador(), Some(date(2024, 12, 4)), Some(HOY))
            .await,
        Err(ErrorReportes::Datos(_))
    ));
}
