//! CAL-05 · Las cifras reales de la calculadora con PostgreSQL real, el rol `notiasis_app` (RLS) y la API completa:
//! el % de confirmación (de los decididos), el % de entrega (de los terminados) y el precio y el flete promedio de
//! los confirmados, cada moneda aparte; los mismos pedidos del tablero; el dinero solo con `ver_valores`; la tienda
//! de trabajo, y los mismos números después del borrado mensual (también con lo borrado antes, que no guardó el
//! flete).

#![allow(clippy::unwrap_used)]

mod comun;

use std::path::Path;

use app::borrado::borrar_empresa;
use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, carpeta_de_archivos, pedido_recibido};
use jiff::civil::date;
use jiff::tz::TimeZone;
use nucleo::{IdEmpresa, Telefono};
use pedidos::api::{Fuente, PedidoRecibido};
use serde_json::{Value, json};

async fn get(e: &Entorno, ruta: &str, quien: &Persona) -> Value {
    let r = e.pedir(Method::GET, ruta, None, Some(quien)).await;
    assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
    r.cuerpo
}

/// Un pedido creado ese día a las 10:00 de Bogotá, con su estado, su total y su flete.
fn pedido(id: i64, dia: &str, estado: &str, total: i64, flete: i64) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: format!("{dia}T15:00:00Z").parse().unwrap(),
        estado: estado.into(),
        total,
        flete,
        celular: Telefono::guardado(format!("57300{id:07}")),
        ..pedido_recibido(id)
    }
}

/// Seis pedidos de Colombia creados ese día (uno de cada clase que importa) y uno de Guatemala, en quetzales.
async fn pedidos_del_dia(e: &Entorno, empresa: i64, colombia: &Fuente, dia: &str, base: i64) -> Fuente {
    e.registrar(
        colombia,
        &[
            pedido(base + 1, dia, "PENDIENTE CONFIRMACION", 99_000, 20_000),
            pedido(base + 2, dia, "CANCELADO", 50_000, 18_000),
            pedido(base + 3, dia, "EN BODEGA DROPI", 120_000, 22_000),
            pedido(base + 4, dia, "ENTREGADO", 100_000, 21_000),
            pedido(base + 5, dia, "ENTREGADO", 110_000, 23_000),
            pedido(base + 6, dia, "DEVOLUCION", 90_000, 24_000),
        ],
    )
    .await;
    let empresa = IdEmpresa::nuevo(empresa);
    let mut c = e.como_sistema(empresa.valor()).await;
    let id = pedidos::api::crear_fuente(&mut c, empresa, &format!("Cuenta Guatemala {base}"), "GT")
        .await
        .unwrap();
    c.confirmar().await.unwrap();
    let guatemala = Fuente {
        empresa,
        id,
        moneda: "GTQ".into(),
        zona: TimeZone::get("America/Guatemala").unwrap(),
    };
    e.registrar(
        &guatemala,
        &[PedidoRecibido {
            // 10:00 en Guatemala.
            creado_en: format!("{dia}T16:00:00Z").parse().unwrap(),
            estado: "ENTREGADO".into(),
            departamento: "GUATEMALA".into(),
            ciudad: "GUATEMALA".into(),
            celular: Telefono::guardado(format!("5021{base:07}")),
            total: 12_345,
            flete: 2_500,
            ..pedido_recibido(base + 50)
        }],
    )
    .await;
    guatemala
}

/// Lo que se compara de una moneda.
fn moneda(m: &Value) -> Value {
    json!({
        "moneda": m["moneda"],
        "confirmados": m["grupos"]["confirmados"],
        "decididos": m["decididos"],
        "terminados": m["terminados"],
        "confirmacion": m["porcentaje_confirmacion"],
        "entrega": m["porcentaje_entrega"],
        "precio": m["precio_promedio"],
        "flete": m["flete_promedio"],
    })
}

fn monedas(cifras: &Value) -> Vec<Value> {
    cifras["monedas"].as_array().unwrap().iter().map(moneda).collect()
}

fn esperado() -> Vec<Value> {
    vec![
        // 4 confirmados de 5 decididos (el pendiente no cuenta); 2 entregados de 3 terminados. Precio: 420.000 ÷ 4;
        // flete: 90.000 ÷ 4.
        json!({ "moneda": "COP", "confirmados": 4, "decididos": 5, "terminados": 3, "confirmacion": 80.0,
                "entrega": 66.7, "precio": 105_000, "flete": 22_500 }),
        json!({ "moneda": "GTQ", "confirmados": 1, "decididos": 1, "terminados": 1, "confirmacion": 100.0,
                "entrega": 100.0, "precio": 12_345, "flete": 2_500 }),
    ]
}

#[tokio::test]
async fn las_cifras_salen_de_los_pedidos_del_tablero_cada_moneda_aparte_y_el_dinero_con_ver_valores() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let empresa = a.empresa.unwrap();
    let colombia = e.fuente(empresa, "Cuenta Colombia").await;
    let guatemala = pedidos_del_dia(&e, empresa, &colombia, "2026-12-02", 9000).await;

    let ruta = "/api/v1/calculadora/cifras?desde=2026-12-01&hasta=2026-12-03";
    let cifras = get(&e, ruta, &a).await;
    assert_eq!(
        (&cifras["desde"], &cifras["hasta"], &cifras["valores"]),
        (&json!("2026-12-01"), &json!("2026-12-03"), &json!(true))
    );
    assert_eq!(monedas(&cifras), esperado());

    // Los mismos pedidos del tablero: sus confirmados son la suma de los de cada moneda.
    let tablero = get(
        &e,
        "/api/v1/tablero/periodo?desde=2026-12-01&hasta=2026-12-03",
        &a,
    )
    .await;
    assert_eq!(tablero["total"]["confirmados"], 5);
    assert_eq!(tablero["total"]["total"], 7);

    // Otro periodo, sin pedidos: nada.
    let vacio = get(
        &e,
        "/api/v1/calculadora/cifras?desde=2026-11-01&hasta=2026-11-30",
        &a,
    )
    .await;
    assert_eq!(vacio["monedas"], json!([]));

    // Sin `ver_valores`, los porcentajes sí y el dinero no; sin `ver_pedidos`, nada.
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
    let sin_valores = get(&e, ruta, &lector).await;
    assert_eq!(sin_valores["valores"], false);
    let cop = moneda(&sin_valores["monedas"][0]);
    assert_eq!(
        (&cop["confirmacion"], &cop["entrega"]),
        (&json!(80.0), &json!(66.7))
    );
    assert_eq!((&cop["precio"], &cop["flete"]), (&Value::Null, &Value::Null));
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/miembros/{}/permisos", lector.id),
            Some(json!({ "permisos": ["ver_valores", "ver_desempeno"] })),
            Some(&a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let r = e.pedir(Method::GET, ruta, None, Some(&lector)).await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN, "{:?}", r.cuerpo);

    // Con una tienda de trabajo, solo lo suyo.
    for (tienda, esperada) in [(colombia.id, &esperado()[0]), (guatemala.id, &esperado()[1])] {
        let r = e
            .pedir_en_tienda(Method::GET, ruta, None, &a, &tienda.to_string())
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        assert_eq!(monedas(&r.cuerpo), std::slice::from_ref(esperada));
    }

    // Fechas al revés o mal escritas.
    for mala in [
        "/api/v1/calculadora/cifras?desde=2026-12-03&hasta=2026-12-01",
        "/api/v1/calculadora/cifras?desde=ayer",
    ] {
        let r = e.pedir(Method::GET, mala, None, Some(&a)).await;
        assert_eq!(
            r.estado,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{mala}: {:?}",
            r.cuerpo
        );
    }
    e.terminar().await;
}

#[tokio::test]
async fn el_borrado_mensual_deja_las_mismas_cifras_y_lo_borrado_sin_flete_no_cuenta_en_su_promedio() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let empresa = a.empresa.unwrap();
    let colombia = e.fuente(empresa, "Cuenta Colombia").await;
    let guatemala = pedidos_del_dia(&e, empresa, &colombia, "2026-09-10", 9000).await;

    let ruta = "/api/v1/calculadora/cifras?desde=2026-09-01&hasta=2026-09-30";
    let antes = get(&e, ruta, &a).await;
    assert_eq!(monedas(&antes), esperado());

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
    assert_eq!(borrado.pedidos, 7, "{borrado:?}");
    let pedidos: i64 = sqlx::query_scalar("SELECT count(*) FROM pedidos.pedido WHERE empresa_id = $1")
        .bind(empresa)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(pedidos, 0);
    assert_eq!(get(&e, ruta, &a).await, antes, "lo borrado da lo mismo");
    for (tienda, esperada) in [(colombia.id, &esperado()[0]), (guatemala.id, &esperado()[1])] {
        let r = e
            .pedir_en_tienda(Method::GET, ruta, None, &a, &tienda.to_string())
            .await;
        assert_eq!(
            monedas(&r.cuerpo),
            std::slice::from_ref(esperada),
            "la tienda {tienda}"
        );
    }

    // Lo borrado antes del 18/12/2026 no guardó la suma de los fletes: cuenta en el precio, no en el flete.
    sqlx::query(
        "INSERT INTO reportes.pedidos_borrados \
           (empresa_id, fecha, fuente_id, grupo, estado, transportadora, departamento, ciudad, moneda, pedidos, total) \
         VALUES ($1, '2026-09-20', $2, 'entregado', 'ENTREGADO', 'COORDINADORA', 'ANTIOQUIA', 'MEDELLIN', 'COP', \
                 2, 290000)",
    )
    .bind(empresa)
    .bind(colombia.id)
    .execute(&e.base.propietario)
    .await
    .unwrap();
    let con_lo_viejo = get(&e, ruta, &a).await;
    let cop = moneda(&con_lo_viejo["monedas"][0]);
    // 6 confirmados de 7 decididos; 4 entregados de 5 terminados; precio (420.000 + 290.000) ÷ 6 = 118.333,3; el
    // flete sigue siendo el de los 4 que lo tienen.
    assert_eq!(
        cop,
        json!({ "moneda": "COP", "confirmados": 6, "decididos": 7, "terminados": 5, "confirmacion": 85.7,
                "entrega": 80.0, "precio": 118_333, "flete": 22_500 })
    );
    e.terminar().await;
}
