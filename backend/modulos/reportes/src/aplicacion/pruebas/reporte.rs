//! CAJ-01 a CAJ-06 · Los costos del mes y el reporte del periodo con sus dobles en memoria. Las cuentas de la proyección
//! y de la caja se prueban en `dominio`; aquí, los permisos, las tiendas, las monedas, los porcentajes que se usan, la
//! concurrencia, la auditoría y que el Excel traiga lo mismo que la pantalla.

use std::net::{IpAddr, Ipv4Addr};

use super::super::costos::CostosEscritos;
use super::*;
use crate::dominio::costos::Costos;
use crate::dominio::proyeccion::{Porcentaje, Porcentajes};

const IP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const COLOMBIA: i64 = 7;
const GUATEMALA: i64 = 8;

fn diciembre() -> Mes {
    Mes::de(HOY)
}

fn tienda(id: i64, nombre: &str, moneda: &str) -> Tienda {
    Tienda {
        completa_desde: None,
        id,
        nombre: nombre.into(),
        moneda: moneda.into(),
    }
}

fn costo(tienda: i64, moneda: &str, administrativos: i64, publicidad: i64) -> CostoGuardado {
    CostoGuardado {
        tienda,
        mes: diciembre(),
        moneda: moneda.into(),
        costos: Costos {
            administrativos,
            publicidad,
        },
        version: 1,
    }
}

/// Colombia, del 1 al 5 de diciembre: 2 pendientes, 2 cancelados, 2 en camino, 5 entregados y 1 devuelto, cada uno de
/// 100.000 con 20.000 de flete y 50.000 de costo (30.000 de ganancia). Guatemala: una tienda sin pedidos.
fn doble() -> Doble {
    let doble = Doble::default();
    {
        let mut d = doble.0.lock().unwrap();
        let grupos: Vec<(&str, u32, i64, i64, Option<i64>)> = [
            ("pendiente_confirmacion", 2),
            ("cancelado", 2),
            ("en_camino", 2),
            ("entregado", 5),
            ("devolucion", 1),
        ]
        .into_iter()
        .map(|(g, n)| {
            let todos = |valor: i64| valor * i64::from(n);
            (g, n, todos(100_000), todos(20_000), Some(todos(50_000)))
        })
        .collect();
        d.por_moneda = vec![moneda("COP", &grupos)];
        let total = d.por_moneda[0].conteos().unwrap();
        d.agregados = Agregados {
            total,
            dias: vec![(HOY, total)],
            ..Agregados::default()
        };
        d.las_tiendas = vec![
            tienda(COLOMBIA, "Cuenta Colombia", "COP"),
            tienda(GUATEMALA, "Cuenta Guatemala", "GTQ"),
        ];
        // Al 1–5 de diciembre le tocan 5 de 31 días: 10.000 y 20.000.
        d.costos = vec![costo(COLOMBIA, "COP", 62_000, 124_000)];
        d.valor_de_cancelados = vec![ValorDeMotivo {
            motivo: Some("Muy caro".into()),
            moneda: "COP".into(),
            valor: 100_000,
        }];
    }
    doble.cancelar(1, DALIA, HOY, time(9, 0, 0, 0), Some("Muy caro"));
    doble.cancelar(2, DALIA, HOY, time(10, 0, 0, 0), None);
    doble
}

fn cinco_dias(esperado: Porcentajes) -> ConsultaDeReporte {
    ConsultaDeReporte {
        desde: Some(date(2026, 12, 1)),
        hasta: Some(HOY),
        esperado,
    }
}

fn escritos(tienda: i64, mes: Mes, version: Option<i32>) -> CostosEscritos {
    CostosEscritos {
        tienda,
        mes,
        administrativos: 500,
        publicidad: 700,
        version,
    }
}

#[tokio::test]
async fn los_costos_del_mes_son_solo_de_administradores_y_salen_por_tienda() {
    let doble = doble();
    let c = casos(&doble);
    let casi = con(&[Permiso::VerPedidos, Permiso::VerValores, Permiso::Exportar]);
    assert!(matches!(
        c.costos_del_mes(&casi, None).await,
        Err(ErrorReportes::SinPermiso)
    ));
    assert!(matches!(
        c.guardar_costos_del_mes(&casi, escritos(COLOMBIA, diciembre(), Some(1)), IP)
            .await,
        Err(ErrorReportes::SinPermiso)
    ));

    let m = c.costos_del_mes(&administrador(), None).await.unwrap();
    assert_eq!((m.hoy, m.mes), (HOY, diciembre()), "sin elegir: el mes de hoy");
    let [colombia, guatemala] = &m.tiendas[..] else {
        panic!("dos tiendas")
    };
    assert_eq!(colombia.guardado, Some(costo(COLOMBIA, "COP", 62_000, 124_000)));
    assert_eq!(colombia.valor_creado, 1_200_000);
    assert_eq!((&guatemala.guardado, guatemala.valor_creado), (&None, 0));
    assert_eq!(
        doble.0.lock().unwrap().consultas.last(),
        Some(&Periodo {
            desde: date(2026, 12, 1),
            hasta: date(2026, 12, 31)
        }),
        "el valor es el de todo el mes"
    );

    let solo_una = administrador().con_tienda(Some(GUATEMALA));
    let m = c.costos_del_mes(&solo_una, None).await.unwrap();
    assert_eq!(m.tiendas.len(), 1);
}

#[tokio::test]
async fn guardar_los_costos_pide_la_version_queda_en_la_auditoria_y_avisa() {
    let doble = doble();
    let auditoria = Arc::new(AuditoriaEnMemoria::default());
    let eventos = Arc::new(NotificacionesEnMemoria::default());
    let c = casos_con(&doble, auditoria.clone(), eventos.clone());
    let admin = administrador();

    // Guatemala no tenía: sin versión. En su moneda, no en la que diga nadie.
    let g = c
        .guardar_costos_del_mes(&admin, escritos(GUATEMALA, diciembre(), None), IP)
        .await
        .unwrap()
        .guardado
        .unwrap();
    assert_eq!(
        (g.moneda.as_str(), g.version, g.costos.total()),
        ("GTQ", 1, 1_200)
    );
    // Otra persona que tampoco los vio, o que leyó una versión vieja.
    for version in [None, Some(9)] {
        assert!(matches!(
            c.guardar_costos_del_mes(&admin, escritos(GUATEMALA, diciembre(), version), IP)
                .await,
            Err(ErrorReportes::Cambiado)
        ));
    }
    let g = c
        .guardar_costos_del_mes(&admin, escritos(COLOMBIA, diciembre(), Some(1)), IP)
        .await
        .unwrap();
    assert_eq!(g.guardado.unwrap().version, 2);
    assert_eq!(eventos.temas(), ["costos", "costos"], "solo lo que sí se guardó");
    let entradas = auditoria.entradas();
    assert_eq!(entradas.len(), 2);
    let e = &entradas[1];
    assert_eq!(
        (e.accion, e.entidad_id.as_str()),
        ("costos_del_mes.guardados", "7:2026-12")
    );
    assert_eq!(e.antes.as_ref().unwrap()["administrativos"], 62_000);
    assert_eq!(e.despues.as_ref().unwrap()["administrativos"], 500);
    assert_eq!(entradas[0].antes, None);
}

#[tokio::test]
async fn no_se_guardan_costos_de_otra_tienda_de_un_mes_que_no_empieza_ni_negativos() {
    let doble = doble();
    let c = casos(&doble);
    let admin = administrador();
    assert!(matches!(
        c.guardar_costos_del_mes(&admin, escritos(99, diciembre(), None), IP)
            .await,
        Err(ErrorReportes::TiendaNoEncontrada)
    ));
    let enero = Mes::de(date(2027, 1, 1));
    assert!(matches!(
        c.guardar_costos_del_mes(&admin, escritos(COLOMBIA, enero, None), IP)
            .await,
        Err(ErrorReportes::Datos(_))
    ));
    let negativos = CostosEscritos {
        publicidad: -1,
        ..escritos(COLOMBIA, diciembre(), Some(1))
    };
    assert!(matches!(
        c.guardar_costos_del_mes(&admin, negativos, IP).await,
        Err(ErrorReportes::Datos(_))
    ));
}

#[tokio::test]
async fn el_reporte_proyecta_con_lo_real_o_con_lo_escrito_y_cierra_la_caja() {
    let doble = doble();
    let c = casos(&doble);
    let r = c
        .reporte(&administrador(), cinco_dias(Porcentajes::default()))
        .await
        .unwrap();
    assert_eq!((r.total.total(), r.dias.len(), &r.tienda), (12, 1, &None));
    let monedas = r.dinero.unwrap();
    assert_eq!(monedas.len(), 1, "sin pedidos ni costos en quetzales, no salen");
    let d = &monedas[0];
    // Reales: 8 de 10 decididos y 1 de 6 terminados.
    assert_eq!(d.esperado, d.real);
    assert_eq!(d.real.confirmacion.unwrap().valor(), 80.0);
    assert_eq!(d.real.devolucion.unwrap().valor(), 16.7);
    assert_eq!((d.caja.ingreso, d.caja.devoluciones_cobradas), (150_000, 20_000));
    assert_eq!(
        (d.caja.costos.administrativos, d.caja.costos.publicidad),
        (10_000, 20_000),
        "5 de los 31 días de diciembre"
    );
    assert_eq!(d.caja.utilidad_recibida(), 100_000);
    assert!(d.meses_sin_costos.is_empty());

    // Escritos: se confirman todos los pendientes y no se devuelve nada más.
    let escrito = Porcentajes {
        confirmacion: Porcentaje::nuevo(100.0),
        devolucion: Porcentaje::nuevo(0.0),
    };
    let r = c.reporte(&administrador(), cinco_dias(escrito)).await.unwrap();
    let d = &r.dinero.unwrap()[0];
    let p = d.proyeccion.unwrap();
    assert_eq!((p.entregas.pedidos, p.utilidad()), (4, 120_000));
    assert_eq!(d.caja.utilidad_proyectada(), Some(220_000));
    assert_ne!(d.esperado, d.real);
}

#[tokio::test]
async fn una_tienda_que_gasto_sin_vender_tambien_sale_y_se_avisa_de_la_que_falta() {
    let doble = doble();
    {
        let mut d = doble.0.lock().unwrap();
        d.costos.push(costo(GUATEMALA, "GTQ", 3_100, 0));
        d.las_tiendas.push(tienda(9, "Otra de Colombia", "COP"));
    }
    let r = casos(&doble)
        .reporte(&administrador(), cinco_dias(Porcentajes::default()))
        .await
        .unwrap();
    let monedas = r.dinero.unwrap();
    let [cop, gtq] = &monedas[..] else {
        panic!("dos monedas")
    };
    assert_eq!(
        cop.meses_sin_costos,
        [diciembre()],
        "a la otra de Colombia le faltan"
    );
    assert_eq!(
        (gtq.pedidos.moneda.as_str(), gtq.pedidos.todos().pedidos),
        ("GTQ", 0)
    );
    assert_eq!(gtq.caja.utilidad_recibida(), -500);
    assert_eq!(gtq.proyeccion, None);
}

#[tokio::test]
async fn cada_parte_del_reporte_pide_su_permiso() {
    let doble = doble();
    let c = casos(&doble);
    let consulta = cinco_dias(Porcentajes::default());
    assert!(matches!(
        c.reporte(&con(&[Permiso::VerValores, Permiso::VerDesempeno]), consulta)
            .await,
        Err(ErrorReportes::SinPermiso)
    ));
    let r = c.reporte(&con(&[Permiso::VerPedidos]), consulta).await.unwrap();
    assert_eq!((r.total.total(), r.dinero, r.cancelaciones), (12, None, None));

    let r = c
        .reporte(&con(&[Permiso::VerPedidos, Permiso::VerDesempeno]), consulta)
        .await
        .unwrap();
    let cancelaciones = r.cancelaciones.unwrap();
    assert_eq!((cancelaciones.cancelados, cancelaciones.valores), (2, None));
    assert!(matches!(
        c.exportar_reporte(&con(&[Permiso::VerPedidos]), consulta).await,
        Err(ErrorReportes::SinPermiso)
    ));

    let de_colombia = administrador().con_tienda(Some(COLOMBIA));
    let r = c.reporte(&de_colombia, consulta).await.unwrap();
    assert_eq!(r.tienda.as_deref(), Some("Cuenta Colombia"));
}

/// La fila de un dato de la hoja «Resumen», desde su moneda.
fn dato<'a>(filas: &'a [Vec<String>], parte: &str, nombre: &str) -> Vec<&'a str> {
    let fila = filas
        .iter()
        .find(|f| f[0] == parte && f[1] == nombre)
        .unwrap_or_else(|| panic!("falta {parte} · {nombre}"));
    fila[2..].iter().map(String::as_str).collect()
}

#[tokio::test]
async fn el_excel_trae_los_mismos_numeros_que_la_pantalla() {
    let doble = doble();
    let c = casos(&doble);
    let consulta = cinco_dias(Porcentajes::default());
    let archivo = c.exportar_reporte(&administrador(), consulta).await.unwrap();
    assert_eq!(archivo.nombre, "reporte_2026-12-01_2026-12-05.xlsx");
    let hojas = plataforma::libro::leer(archivo.contenido);
    let nombres: Vec<&str> = hojas.iter().map(|h| h.0.as_str()).collect();
    assert_eq!(nombres, ["Resumen", "Pedidos por día", "Cancelaciones"]);

    let r = c.reporte(&administrador(), consulta).await.unwrap();
    let d = &r.dinero.unwrap()[0];
    let p = d.proyeccion.unwrap();
    let resumen = &hojas[0].1;
    assert_eq!(resumen[1][1], "Tienda: Todas las tiendas");
    assert_eq!(
        dato(resumen, "Pedidos", "Creados"),
        ["COP", "#12", "#1200000", "#100"]
    );
    assert_eq!(
        dato(resumen, "Pedidos", "Entregados"),
        ["COP", "#5", "#500000", "#62.5"]
    );
    assert_eq!(
        dato(resumen, "Proyección", "Entregas")[1..3],
        [
            format!("#{}", p.entregas.pedidos),
            format!("#{}", p.entregas.valor)
        ]
    );
    assert_eq!(
        dato(resumen, "Caja", "Utilidad recibida (% sobre la inversión)"),
        ["COP", "", "#100000", "#333.3"]
    );
    assert_eq!(
        dato(resumen, "Caja", "Utilidad proyectada (% sobre la inversión)")[2],
        format!("#{}", d.caja.utilidad_proyectada().unwrap())
    );

    let dias = &hojas[1].1;
    assert_eq!(dias[1][..3], ["2026-12-05", "#12", "#2"]);
    assert_eq!(dias[2][..3], ["Total", "#12", "#2"]);
    let cancelaciones = &hojas[2].1;
    assert_eq!(cancelaciones[1], ["Muy caro", "#1", "#50", "COP", "#100000"]);
    assert_eq!(cancelaciones[2][..3], ["Sin motivo", "#1", "#50"]);

    // Sin `ver_valores` ni `ver_desempeno`: los conteos, sin dinero, sin proyección y sin la hoja de motivos.
    let sin = con(&[Permiso::VerPedidos, Permiso::Exportar]);
    let hojas = plataforma::libro::leer(c.exportar_reporte(&sin, consulta).await.unwrap().contenido);
    assert_eq!(hojas.len(), 2);
    let resumen = &hojas[0].1;
    assert_eq!(dato(resumen, "Pedidos", "Creados"), ["", "#12", "", "#100"]);
    assert!(resumen.iter().all(|f| f[0] != "Caja" && f[0] != "Proyección"));
}
