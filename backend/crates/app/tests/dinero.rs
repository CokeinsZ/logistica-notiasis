//! DIN-01 a DIN-07 (fase 11) · El dinero en los reportes con PostgreSQL real, el rol `notiasis_app` (RLS) y la API
//! completa, con un caso hecho a mano: el valor de cada grupo y los promedios del periodo (la ganancia exacta donde
//! llegó y la estimada donde no), lo de «Ahora mismo», la rentabilidad por producto (un pedido con dos productos se
//! reparte según su costo), cada moneda aparte, solo con `ver_valores`, la tienda de trabajo, y lo mismo después del
//! borrado mensual.

#![allow(clippy::unwrap_used)]

mod comun;

use std::path::Path;

use app::borrado::borrar_empresa;
use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, carpeta_de_archivos, pedido_recibido};
use jiff::civil::date;
use jiff::tz::TimeZone;
use nucleo::{IdEmpresa, Telefono};
use pedidos::api::{DineroRecibido, Fuente, LineaRecibida, PedidoRecibido};
use serde_json::{Value, json};

async fn get(e: &Entorno, ruta: &str, quien: &Persona) -> Value {
    let r = e.pedir(Method::GET, ruta, None, Some(quien)).await;
    assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
    r.cuerpo
}

fn linea(producto: i64, nombre: &str, cantidad: u32, costo: Option<i64>) -> LineaRecibida {
    LineaRecibida {
        producto_id_externo: Some(producto),
        nombre: nombre.into(),
        cantidad,
        costo,
        costo_del_pedido: false,
    }
}

fn crema(cantidad: u32, costo: Option<i64>) -> Vec<LineaRecibida> {
    vec![linea(555, "Crema facial", cantidad, costo)]
}

/// Un pedido creado el 10 de septiembre de 2026 a las 10:00 de Bogotá.
fn pedido(id: i64, estado: &str, total: i64, flete: i64, lineas: Vec<LineaRecibida>) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: "2026-09-10T15:00:00Z".parse().unwrap(),
        estado: estado.into(),
        total,
        flete,
        lineas,
        celular: Telefono::guardado(format!("57300{id:07}")),
        ..pedido_recibido(id)
    }
}

/// Siete pedidos de Colombia y uno de Guatemala (en quetzales con centavos). Devuelve las dos tiendas.
async fn pedidos_con_dinero(e: &Entorno, empresa: i64) -> (Fuente, Fuente) {
    let colombia = e.fuente(empresa, "Cuenta Colombia").await;
    e.registrar(
        &colombia,
        &[
            // Ganancia estimada: total − costo × cantidad − flete.
            pedido(
                9101,
                "PENDIENTE CONFIRMACION",
                100_000,
                20_000,
                crema(1, Some(40_000)),
            ), // 40.000
            pedido(9102, "CANCELADO", 90_000, 18_000, crema(1, Some(36_000))), // 36.000
            pedido(9103, "EN BODEGA DROPI", 120_000, 22_000, crema(2, Some(25_000))), // 48.000
            // La exacta de Dropi (con 2.000 de comisión) manda sobre la estimada (39.000).
            PedidoRecibido {
                dinero: Some(DineroRecibido {
                    ganancia: Some(37_000),
                    comision: Some(2_000),
                }),
                ..pedido(9104, "ENTREGADO", 100_000, 21_000, crema(1, Some(40_000)))
            },
            // Sin costo: no tiene ganancia.
            pedido(9105, "ENTREGADO", 110_000, 23_000, crema(1, None)),
            pedido(9106, "DEVOLUCION", 90_000, 24_000, crema(1, Some(36_000))), // 30.000
            // Dos productos: 50.000 + 25.000 de costo, así que la crema se lleva 2/3 del pedido y el serum 1/3.
            pedido(
                9107,
                "ENTREGADO",
                150_000,
                20_000,
                vec![
                    linea(555, "Crema facial", 1, Some(50_000)),
                    linea(777, "Serum", 1, Some(25_000)),
                ],
            ), // 55.000
        ],
    )
    .await;
    let id_empresa = IdEmpresa::nuevo(empresa);
    let mut c = e.como_sistema(empresa).await;
    let id = pedidos::api::crear_fuente(&mut c, id_empresa, "Cuenta Guatemala", "GT")
        .await
        .unwrap();
    c.confirmar().await.unwrap();
    let guatemala = Fuente {
        empresa: id_empresa,
        id,
        moneda: "GTQ".into(),
        zona: TimeZone::get("America/Guatemala").unwrap(),
    };
    e.registrar(
        &guatemala,
        &[PedidoRecibido {
            creado_en: "2026-09-10T16:00:00Z".parse().unwrap(),
            departamento: "GUATEMALA".into(),
            ciudad: "GUATEMALA".into(),
            celular: Telefono::guardado("50212345678"),
            ..pedido(
                9201,
                "ENTREGADO",
                22_950,
                3_654,
                vec![linea(34_322, "CREMA FACIAL NOCTURNA", 1, Some(9_180))],
            )
        }],
    )
    .await;
    (colombia, guatemala)
}

const PERIODO: &str = "desde=2026-09-01&hasta=2026-09-30";

/// Lo que se compara de los tres reportes de dinero.
async fn reportes(e: &Entorno, quien: &Persona) -> Value {
    json!({
        "periodo": get(e, &format!("/api/v1/tablero/periodo?{PERIODO}"), quien).await["dinero"],
        "ahora": get(e, "/api/v1/tablero/ahora", quien).await["dinero"],
        "rentabilidad": get(e, &format!("/api/v1/tablero/rentabilidad?{PERIODO}"), quien).await["productos"],
        "calculadora": get(e, &format!("/api/v1/calculadora/cifras?{PERIODO}"), quien).await["monedas"],
    })
}

#[tokio::test]
async fn el_dinero_de_los_reportes_cuadra_a_mano_cada_moneda_aparte_y_sigue_igual_despues_del_borrado() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let empresa = a.empresa.unwrap();
    let (colombia, guatemala) = pedidos_con_dinero(&e, empresa).await;

    // DIN-04 · El valor de cada grupo y los promedios de los confirmados (9103 a 9107).
    let periodo = get(&e, &format!("/api/v1/tablero/periodo?{PERIODO}"), &a).await;
    let cop = &periodo["dinero"][0];
    assert_eq!(cop["moneda"], "COP");
    assert_eq!(
        (
            &cop["valor"]["pendiente_confirmacion"],
            &cop["valor"]["cancelado"],
            &cop["valor"]["en_camino"]
        ),
        (&json!(100_000), &json!(90_000), &json!(120_000))
    );
    assert_eq!(
        (
            &cop["valor"]["entregado"],
            &cop["valor"]["devolucion"],
            &cop["valor"]["total"],
            &cop["valor"]["confirmados"]
        ),
        (&json!(360_000), &json!(90_000), &json!(760_000), &json!(570_000))
    );
    // Ticket: 570.000 ÷ 5; flete: 110.000 ÷ 5; costo: (50.000 + 40.000 + 36.000 + 75.000) ÷ 4 (el 9105 no tiene);
    // ganancia: (48.000 + 37.000 + 30.000 + 55.000) ÷ 4, con la exacta del 9104.
    assert_eq!(
        (
            &cop["ticket_promedio"],
            &cop["flete_promedio"],
            &cop["costo_promedio"],
            &cop["ganancia_promedio"]
        ),
        (&json!(114_000), &json!(22_000), &json!(50_250), &json!(42_500))
    );
    assert_eq!(
        (&cop["confirmados"], &cop["con_ganancia"], &cop["exactas"]),
        (&json!(5), &json!(4), &json!(1))
    );
    let gtq = &periodo["dinero"][1];
    assert_eq!(gtq["moneda"], "GTQ", "nunca se suman monedas");
    assert_eq!(
        (
            &gtq["ticket_promedio"],
            &gtq["costo_promedio"],
            &gtq["ganancia_promedio"]
        ),
        (&json!(22_950), &json!(9_180), &json!(10_116))
    );

    // DIN-05 · «Ahora mismo»: el pendiente con lo que dejaría, y el que sigue en camino con su flete y su ganancia.
    let ahora = get(&e, "/api/v1/tablero/ahora", &a).await;
    assert_eq!(
        ahora["dinero"][0],
        json!({
            "moneda": "COP",
            "pendientes": { "pedidos": 1, "valor": 100_000, "fletes": 20_000, "ganancia": 40_000, "con_ganancia": 1, "exactas": 0 },
            "en_curso": { "pedidos": 1, "valor": 120_000, "fletes": 22_000, "ganancia": 48_000, "con_ganancia": 1, "exactas": 0 }
        })
    );
    assert_eq!(ahora["dinero"][1]["en_curso"]["pedidos"], 0);

    // DIN-07 · La rentabilidad: la crema se lleva 2/3 del 9107 y el serum 1/3 (los fletes, redondeados por día).
    let r = get(&e, &format!("/api/v1/tablero/rentabilidad?{PERIODO}"), &a).await;
    assert_eq!(
        r["productos"],
        json!([
            {
                "producto_id_externo": 555, "nombre": "Crema facial", "moneda": "COP",
                "pedidos": 7, "confirmados": 5, "entregados": 3, "devueltos": 1, "en_curso": 1,
                // 100.000 + 110.000 + 100.000; el costo, sin el 9105: 40.000 + 50.000; fletes: 21.000 + 23.000 + 13.333.
                "ventas": 310_000, "costo": 90_000, "fletes": 57_333,
                // (37.000 + 36.666,67) − 24.000 del devuelto.
                "devoluciones_cobradas": 24_000, "ganancia_neta": 49_667,
                "entregados_sin_ganancia": 1, "exactas": 1
            },
            {
                "producto_id_externo": 34_322, "nombre": "CREMA FACIAL NOCTURNA", "moneda": "GTQ",
                "pedidos": 1, "confirmados": 1, "entregados": 1, "devueltos": 0, "en_curso": 0,
                "ventas": 22_950, "costo": 9_180, "fletes": 3_654,
                "devoluciones_cobradas": 0, "ganancia_neta": 10_116,
                "entregados_sin_ganancia": 0, "exactas": 0
            },
            {
                "producto_id_externo": 777, "nombre": "Serum", "moneda": "COP",
                "pedidos": 1, "confirmados": 1, "entregados": 1, "devueltos": 0, "en_curso": 0,
                "ventas": 50_000, "costo": 25_000, "fletes": 6_667,
                "devoluciones_cobradas": 0, "ganancia_neta": 18_333,
                "entregados_sin_ganancia": 0, "exactas": 0
            }
        ])
    );
    assert_eq!(r["otros_productos"], 0);

    // CAL-05 · La calculadora se llena también con el costo promedio.
    let cifras = get(&e, &format!("/api/v1/calculadora/cifras?{PERIODO}"), &a).await;
    assert_eq!(cifras["monedas"][0]["costo_promedio"], 50_250);

    // Sin `ver_valores`, nada de dinero (la rentabilidad es toda dinero).
    let lector = e.invitar(&a, "lector", "confirmador", None).await;
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/miembros/{}/permisos", lector.id),
            Some(json!({ "permisos": ["ver_pedidos"] })),
            Some(&a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        get(&e, &format!("/api/v1/tablero/periodo?{PERIODO}"), &lector).await["dinero"],
        Value::Null
    );
    assert_eq!(
        get(&e, "/api/v1/tablero/ahora", &lector).await["dinero"],
        Value::Null
    );
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/tablero/rentabilidad?{PERIODO}"),
            None,
            Some(&lector),
        )
        .await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN, "{:?}", r.cuerpo);

    // Con una tienda de trabajo, solo lo suyo.
    let r = e
        .pedir_en_tienda(
            Method::GET,
            &format!("/api/v1/tablero/rentabilidad?{PERIODO}"),
            None,
            &a,
            &guatemala.id.to_string(),
        )
        .await;
    let monedas: Vec<&str> = r.cuerpo["productos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["moneda"].as_str().unwrap())
        .collect();
    assert_eq!(monedas, ["GTQ"]);
    let r = e
        .pedir_en_tienda(
            Method::GET,
            &format!("/api/v1/tablero/periodo?{PERIODO}"),
            None,
            &a,
            &colombia.id.to_string(),
        )
        .await;
    assert_eq!(r.cuerpo["dinero"].as_array().unwrap().len(), 1);
    assert_eq!(r.cuerpo["dinero"][0]["moneda"], "COP");

    // El borrado mensual guarda el dinero de lo que borra: los mismos números, también los redondeos por producto.
    let antes = reportes(&e, &a).await;
    std::fs::create_dir_all(carpeta_de_archivos()).unwrap();
    let borrado = borrar_empresa(
        &e.base.app,
        IdEmpresa::nuevo(empresa),
        date(2026, 9, 30),
        Path::new(&carpeta_de_archivos()),
        false,
    )
    .await
    .unwrap();
    assert_eq!(borrado.pedidos, 8, "{borrado:?}");
    let dinero: i64 = sqlx::query_scalar("SELECT count(*) FROM pedidos.dinero WHERE empresa_id = $1")
        .bind(empresa)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(dinero, 0, "el dinero de los pedidos se borra con ellos");
    assert_eq!(reportes(&e, &a).await, antes);
    e.terminar().await;
}
