//! La logística (fase 13, LOG-01 a LOG-10) con PostgreSQL real y el rol `notiasis_app` (RLS), con un caso armado a mano:
//! el árbol suma lo mismo que sus hojas en todas las vistas, los conteos son los del tablero y de ENV-10, los tiempos
//! se promedian ponderados, el dinero sale solo con `ver_valores`, la comparación usa el mismo rango del mes elegido, los
//! filtros y el rango dejan lo elegido, el detalle del producto y el Excel traen lo de la pantalla.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::Timestamp;
use pedidos::api::{DineroRecibido, EntradaDeHistorial, Fuente, LineaRecibida, PedidoRecibido};
use serde_json::{Value, json};

fn hora(texto: &str) -> Timestamp {
    texto.parse().unwrap()
}

fn linea(producto: i64, nombre: &str, cantidad: u32, costo: i64) -> LineaRecibida {
    LineaRecibida {
        producto_id_externo: Some(producto),
        nombre: nombre.into(),
        cantidad,
        costo: Some(costo),
        costo_del_pedido: false,
    }
}

/// Un pedido creado `creado` con un estado desde `desde`.
fn pedido(
    id: i64,
    creado: &str,
    estado: &str,
    desde: &str,
    transportadora: &str,
    ciudad: &str,
) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: hora(creado),
        estado: estado.into(),
        estado_desde: Some(hora(desde)),
        transportadora: transportadora.into(),
        ciudad: ciudad.into(),
        total: 100_000,
        flete: 20_000,
        con_recaudo: Some(true),
        lineas: vec![linea(555, "Crema facial", 1, 30_000)],
        ..pedido_recibido(id)
    }
}

struct Caso {
    e: Entorno,
    dueno: Persona,
    fuente: Fuente,
}

impl Caso {
    async fn registrar(&self, pedidos: &[PedidoRecibido]) {
        self.e.registrar(&self.fuente, pedidos).await;
    }

    async fn nivel(&self, cuerpo: Value, quien: &Persona) -> Value {
        let r = self
            .e
            .pedir(Method::POST, "/api/v1/logistica", Some(cuerpo), Some(quien))
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        r.cuerpo
    }
}

const CREADO: &str = "2026-12-01T15:00:00Z";

/// Del 1 de diciembre (todos en pesos, en Antioquia):
///
/// - 401: dos líneas (2 cremas y 1 sérum): su producto es la crema. Envía, Medellín. Confirmado a la hora de creado,
///   despachado 23 horas después, entregado 2 días después.
/// - 402: crema, Envía, Medellín. Confirmado a las 2 horas, despachado 24 horas después, devuelto 4 días después.
/// - 403: sérum, Servientrega, Bello, sin recaudo: confirmado y en camino.
/// - 404 sigue pendiente y 405 se canceló: no son confirmados.
///
/// Y del 2 de noviembre, 406: crema, Envía, Medellín, entregado.
async fn caso() -> Caso {
    let e = Entorno::nuevo().await;
    let dueno = e.empresa_con_propietario("Logistica", "dueno").await;
    let fuente = e.fuente(dueno.empresa.unwrap(), "Tienda").await;
    let c = Caso { e, dueno, fuente };
    let pendiente = |id: i64| PedidoRecibido {
        creado_en: hora(CREADO),
        ..pedido_recibido(id)
    };
    c.registrar(&[
        pendiente(401),
        pendiente(402),
        pendiente(403),
        pendiente(404),
        pendiente(405),
    ])
    .await;
    let con_dos = |p: PedidoRecibido| PedidoRecibido {
        lineas: vec![
            linea(555, "Crema facial", 2, 30_000),
            linea(556, "Sérum", 1, 20_000),
        ],
        total: 150_000,
        ..p
    };
    let serum = |p: PedidoRecibido| PedidoRecibido {
        lineas: vec![linea(556, "Sérum", 1, 20_000)],
        con_recaudo: Some(false),
        ..p
    };
    c.registrar(&[
        con_dos(pedido(
            401,
            CREADO,
            "PENDIENTE",
            "2026-12-01T16:00:00Z",
            "ENVIA",
            "MEDELLIN",
        )),
        pedido(
            402,
            CREADO,
            "PENDIENTE",
            "2026-12-01T17:00:00Z",
            "ENVIA",
            "MEDELLIN",
        ),
        serum(pedido(
            403,
            CREADO,
            "PENDIENTE",
            "2026-12-01T18:00:00Z",
            "SERVIENTREGA",
            "BELLO",
        )),
        PedidoRecibido {
            estado: "CANCELADO".into(),
            ..pendiente(405)
        },
    ])
    .await;
    c.registrar(&[
        con_dos(pedido(
            401,
            CREADO,
            "EN TRANSITO",
            "2026-12-02T15:00:00Z",
            "ENVIA",
            "MEDELLIN",
        )),
        pedido(
            402,
            CREADO,
            "EN TRANSITO",
            "2026-12-02T17:00:00Z",
            "ENVIA",
            "MEDELLIN",
        ),
        serum(pedido(
            403,
            CREADO,
            "EN TRANSITO",
            "2026-12-02T18:00:00Z",
            "SERVIENTREGA",
            "BELLO",
        )),
    ])
    .await;
    c.registrar(&[
        con_dos(pedido(
            401,
            CREADO,
            "ENTREGADO",
            "2026-12-04T15:00:00Z",
            "ENVIA",
            "MEDELLIN",
        )),
        pedido(
            402,
            CREADO,
            "DEVOLUCION",
            "2026-12-06T17:00:00Z",
            "ENVIA",
            "MEDELLIN",
        ),
    ])
    .await;
    let noviembre = "2026-11-02T15:00:00Z";
    c.registrar(&[PedidoRecibido {
        creado_en: hora(noviembre),
        ..pedido_recibido(406)
    }])
    .await;
    c.registrar(&[pedido(
        406,
        noviembre,
        "ENTREGADO",
        "2026-11-05T15:00:00Z",
        "ENVIA",
        "MEDELLIN",
    )])
    .await;
    c
}

fn diciembre(mas: Value) -> Value {
    let mut cuerpo = json!({ "desde": "2026-12-01", "hasta": "2026-12-05" });
    cuerpo
        .as_object_mut()
        .unwrap()
        .extend(mas.as_object().unwrap().clone());
    cuerpo
}

fn casi(a: &Value, b: f64) -> bool {
    a.as_f64().is_some_and(|a| (a - b).abs() < 1e-6)
}

#[tokio::test]
async fn el_arbol_cuenta_los_confirmados_con_sus_tiempos_y_suma_lo_mismo_que_sus_hojas() {
    let c = caso().await;
    let n = c.nivel(diciembre(json!({ "vista": "producto" })), &c.dueno).await;
    assert_eq!(
        (&n["dimension"], &n["debajo"], &n["moneda"]),
        (&json!("producto"), &json!(3), &json!("COP"))
    );
    let filas = n["filas"].as_array().unwrap();
    assert_eq!(
        filas
            .iter()
            .map(|f| (
                f["nombre"].as_str().unwrap(),
                f["medidas"]["confirmados"].as_u64().unwrap()
            ))
            .collect::<Vec<_>>(),
        [("Crema facial", 2), ("Sérum", 1)],
        "el de dos productos va con el de más unidades"
    );
    let crema = &filas[0]["medidas"];
    assert_eq!(
        (&crema["entregados"], &crema["devueltos"], &crema["en_curso"]),
        (&json!(1), &json!(1), &json!(0))
    );
    assert!(casi(&crema["efectividad"], 50.0) && casi(&crema["devolucion"], 50.0));
    // Ponderados: confirmar 1 h y 2 h; despachar 23 h y 24 h; entregar 2 días; devolver 4 días.
    assert!(casi(&crema["dias_hasta_confirmar"], 1.5 / 24.0), "{crema}");
    assert!(casi(&crema["dias_hasta_despachar"], 23.5 / 24.0), "{crema}");
    assert!(casi(&crema["dias_hasta_entregar"], 2.0) && casi(&crema["dias_hasta_devolver"], 4.0));
    assert!(crema["dias_en_curso"].is_null());
    assert!(
        n["filas"][1]["medidas"]["dias_en_curso"].as_f64().unwrap() > 0.0,
        "el sérum sigue en camino"
    );
    // El dinero, con `ver_valores` (la dueña): flete promedio y la ganancia de los entregados menos lo cobrado.
    assert_eq!(crema["flete_promedio"], 20_000);
    assert_eq!(
        (&crema["con_recaudo"], &crema["sin_recaudo"]),
        (&json!(2), &json!(0))
    );
    // 401: 150.000 − (2 × 30.000 + 20.000) − 20.000 = 50.000; menos el flete de 402 (devuelto).
    assert_eq!(crema["ganancia_neta"], 50_000 - 20_000);
    assert_eq!(n["total"]["confirmados"], 3);

    // Cada nivel suma lo mismo que su fila de arriba, en las cuatro vistas.
    for vista in ["producto", "transportadora", "departamento", "ciudad"] {
        let arriba = c.nivel(diciembre(json!({ "vista": vista })), &c.dueno).await;
        assert_eq!(arriba["total"]["confirmados"], 3, "{vista}");
        for f in arriba["filas"].as_array().unwrap() {
            let abajo = c
                .nivel(
                    diciembre(json!({ "vista": vista, "ruta": [f["clave"]] })),
                    &c.dueno,
                )
                .await;
            // Los días en curso se miden hasta ahora: entre una petición y la otra puede cambiar el segundo.
            let sin_reloj = |medidas: &Value| {
                let mut m = medidas.as_object().unwrap().clone();
                m.remove("dias_en_curso");
                m
            };
            assert_eq!(
                sin_reloj(&abajo["total"]),
                sin_reloj(&f["medidas"]),
                "{vista} {}",
                f["nombre"]
            );
        }
    }
    let ciudades = c.nivel(diciembre(json!({ "vista": "ciudad" })), &c.dueno).await;
    assert_eq!(ciudades["filas"][0]["detalle"], "ANTIOQUIA");
    c.e.terminar().await;
}

#[tokio::test]
async fn los_conteos_son_los_del_tablero_y_de_envios_por_ciudad() {
    let c = caso().await;
    let tablero =
        c.e.pedir(
            Method::GET,
            "/api/v1/tablero/periodo?desde=2026-12-01&hasta=2026-12-05",
            None,
            Some(&c.dueno),
        )
        .await
        .cuerpo;
    let n = c
        .nivel(diciembre(json!({ "vista": "transportadora" })), &c.dueno)
        .await;
    assert_eq!(n["total"]["confirmados"], tablero["total"]["confirmados"]);
    for t in tablero["transportadoras"].as_array().unwrap() {
        let fila = n["filas"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["nombre"] == t["nombre"])
            .map_or(json!(0), |f| f["medidas"]["confirmados"].clone());
        assert_eq!(fila, t["grupos"]["confirmados"], "{}", t["nombre"]);
    }
    let envios =
        c.e.pedir(
            Method::GET,
            "/api/v1/tablero/transportadoras-por-ciudad?desde=2026-12-01&hasta=2026-12-05",
            None,
            Some(&c.dueno),
        )
        .await
        .cuerpo;
    for ciudad in envios["ciudades"].as_array().unwrap() {
        for t in ciudad["transportadoras"].as_array().unwrap() {
            let ruta = json!([
                t["nombre"],
                "ANTIOQUIA",
                format!("{}\u{1f}ANTIOQUIA", ciudad["ciudad"].as_str().unwrap())
            ]);
            let fila = c
                .nivel(
                    diciembre(json!({ "vista": "transportadora", "ruta": ruta })),
                    &c.dueno,
                )
                .await;
            let m = &fila["total"];
            assert_eq!(
                (&m["entregados"], &m["devueltos"]),
                (&t["entregados"], &t["devueltos"]),
                "{} en {}",
                t["nombre"],
                ciudad["ciudad"]
            );
        }
    }
    c.e.terminar().await;
}

#[tokio::test]
async fn sin_ver_valores_no_sale_el_dinero_y_los_filtros_y_el_rango_dejan_lo_elegido() {
    let c = caso().await;
    // El perfil «Confirmador» trae `ver_pedidos` y no `ver_valores`: ve la logística sin el dinero.
    let perfil = c.e.perfil_confirmador(&c.dueno).await;
    let dalia = c.e.invitar(&c.dueno, "dalia", "confirmador", Some(perfil)).await;
    let n = c.nivel(diciembre(json!({ "vista": "producto" })), &dalia).await;
    assert_eq!(n["valores"], false);
    let crema = &n["filas"][0]["medidas"];
    assert_eq!(crema["confirmados"], 2);
    for dinero in ["flete_promedio", "con_recaudo", "sin_recaudo", "ganancia_neta"] {
        assert!(crema[dinero].is_null(), "{dinero}");
    }
    // Sin perfil no tiene `ver_pedidos`: la logística no sale.
    let pepe = c.e.invitar(&c.dueno, "pepe", "confirmador", None).await;
    let r =
        c.e.pedir(
            Method::POST,
            "/api/v1/logistica",
            Some(diciembre(json!({ "vista": "producto" }))),
            Some(&pepe),
        )
        .await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);

    let solo_servientrega = c
        .nivel(
            diciembre(json!({ "vista": "producto", "filtros": { "transportadoras": ["SERVIENTREGA"] } })),
            &c.dueno,
        )
        .await;
    assert_eq!(solo_servientrega["total"]["confirmados"], 1);
    assert_eq!(solo_servientrega["filas"][0]["nombre"], "Sérum");
    let rango = c
        .nivel(
            diciembre(json!({ "vista": "producto", "rango": { "cifra": "devolucion", "minimo": 40, "maximo": 60 } })),
            &c.dueno,
        )
        .await;
    assert_eq!(
        rango["filas"].as_array().unwrap().len(),
        1,
        "solo la crema (50 % de devolución)"
    );
    assert_eq!(rango["total"]["confirmados"], 2);
    let opciones =
        c.e.pedir(
            Method::GET,
            "/api/v1/logistica/opciones?desde=2026-12-01&hasta=2026-12-05",
            None,
            Some(&c.dueno),
        )
        .await
        .cuerpo;
    assert_eq!(
        opciones["transportadoras"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["nombre"].clone())
            .collect::<Vec<_>>(),
        [json!("ENVIA"), json!("SERVIENTREGA")]
    );
    assert_eq!(opciones["productos"].as_array().unwrap().len(), 2);
    let r =
        c.e.pedir(
            Method::POST,
            "/api/v1/logistica",
            Some(diciembre(json!({ "vista": "producto", "comparar": "2026-12" }))),
            Some(&c.dueno),
        )
        .await;
    assert_eq!(
        r.estado,
        StatusCode::UNPROCESSABLE_ENTITY,
        "se compara con un mes anterior"
    );
    c.e.terminar().await;
}

#[tokio::test]
async fn la_comparacion_usa_el_mismo_rango_del_mes_elegido() {
    let c = caso().await;
    let n = c
        .nivel(
            diciembre(json!({ "vista": "producto", "comparar": "2026-11" })),
            &c.dueno,
        )
        .await;
    assert_eq!(
        (&n["comparado_desde"], &n["comparado_hasta"]),
        (&json!("2026-11-01"), &json!("2026-11-05"))
    );
    assert_eq!(n["total_antes"]["confirmados"], 1);
    assert_eq!(n["filas"][0]["antes"]["entregados"], 1, "la crema de noviembre");
    assert_eq!(n["filas"][1]["antes"]["confirmados"], 0, "el sérum no tenía");
    c.e.terminar().await;
}

#[tokio::test]
async fn el_detalle_del_producto_y_el_excel_traen_lo_de_la_pantalla() {
    let c = caso().await;
    let d =
        c.e.pedir(
            Method::GET,
            "/api/v1/logistica/producto?desde=2026-12-01&hasta=2026-12-05&producto=555",
            None,
            Some(&c.dueno),
        )
        .await;
    assert_eq!(d.estado, StatusCode::OK, "{:?}", d.cuerpo);
    assert_eq!(d.cuerpo["nombre"], "Crema facial");
    assert_eq!(d.cuerpo["total"]["confirmados"], 2);
    assert_eq!(d.cuerpo["por_transportadora"][0]["nombre"], "ENVIA");
    assert!(d.cuerpo["proveedor"].is_null(), "no está en el catálogo");

    let (estado, cabeceras, xlsx) = c
        .e
        .descargar_con(
            "/api/v1/logistica/exportacion.xlsx",
            diciembre(json!({ "vista": "producto", "columnas": ["confirmados", "porcentaje_del_total", "efectividad"] })),
            &c.dueno,
        )
        .await;
    assert_eq!(estado, StatusCode::OK);
    assert_eq!(
        cabeceras["content-disposition"],
        "attachment; filename=\"logistica_2026-12-01_2026-12-05.xlsx\""
    );
    let libro = plataforma::libro::leer(xlsx);
    let filas = &libro[0].1;
    assert_eq!(
        filas[0],
        [
            "Nivel",
            "Tipo",
            "Nombre",
            "Confirmados",
            "% del total",
            "Efectividad"
        ]
    );
    assert_eq!(filas[1], ["#1", "Producto", "Crema facial", "#2", "#66.7", "#50"]);
    assert_eq!(filas[2], ["#2", "Transportadora", "  ENVIA", "#2", "#100", "#50"]);
    assert_eq!(filas.last().unwrap(), &["", "", "Total", "#3", "#100", "#50"]);
    c.e.terminar().await;
}

/// LOG-02 · Un pedido que ya estaba entregado cuando se conectó la tienda no dice cuándo salió: no se mide. Cuando llega
/// completo, sus tiempos son los de su historial en Dropi, también en «Envíos por ciudad» (ENV-10), y el historial de
/// estados del equipo (los cortes y el desempeño) queda como estaba.
#[tokio::test]
async fn los_tiempos_salen_del_historial_de_dropi_aunque_no_se_vieran_los_cambios() {
    let c = caso().await;
    let entregado = |historial| PedidoRecibido {
        dinero: Some(DineroRecibido::default()),
        historial,
        ..pedido(
            410,
            "2026-12-02T15:00:00Z",
            "ENTREGADO",
            "2026-12-05T13:00:00Z",
            "TCC",
            "CALI",
        )
    };
    c.registrar(&[PedidoRecibido {
        dinero: None,
        ..entregado(None)
    }])
    .await;
    let de_tcc = async || {
        let ruta = diciembre(json!({ "vista": "transportadora", "ruta": ["TCC"] }));
        c.nivel(ruta, &c.dueno).await["total"].clone()
    };
    let historial_de_estados = async || {
        sqlx::query_as::<_, (String, String)>(
            "SELECT h.grupo::text, h.ocurrido_en::text FROM pedidos.historial_estado h \
             JOIN pedidos.pedido p ON p.id = h.pedido_id WHERE p.id_externo = 410 ORDER BY h.id",
        )
        .fetch_all(&c.e.base.propietario)
        .await
        .unwrap()
    };
    let t = de_tcc().await;
    assert_eq!(
        (&t["entregados"], &t["medidos_hasta_entregar"]),
        (&json!(1), &json!(0))
    );
    assert!(t["dias_hasta_entregar"].is_null(), "{t}");
    let visto = historial_de_estados().await;

    let cambio = |estado: &str, en: &str| EntradaDeHistorial {
        estado: estado.into(),
        en: hora(en),
        novedad: None,
        soluciona_novedad: false,
    };
    let completo = [entregado(Some(vec![
        cambio("PENDIENTE CONFIRMACION", "2026-12-02T15:00:00Z"),
        cambio("PENDIENTE", "2026-12-02T21:00:00Z"),
        cambio("EN TRANSITO", "2026-12-03T15:00:00Z"),
        cambio("ENTREGADO", "2026-12-05T03:00:00Z"),
    ]))];
    c.registrar(&completo).await;
    let t = de_tcc().await;
    for (tiempo, dias) in [("confirmar", 0.25), ("despachar", 0.75), ("entregar", 1.5)] {
        assert!(casi(&t[format!("dias_hasta_{tiempo}")], dias), "{tiempo}: {t}");
        assert_eq!(t[format!("medidos_hasta_{tiempo}")], 1, "{tiempo}");
    }
    assert_eq!(t["medidos_hasta_devolver"], 0);
    assert_eq!(historial_de_estados().await, visto, "el del equipo no cambia");

    let ruta = "/api/v1/tablero/transportadoras-por-ciudad?desde=2026-12-01&hasta=2026-12-05";
    let envios = c.e.pedir(Method::GET, ruta, None, Some(&c.dueno)).await.cuerpo;
    let ciudades = envios["ciudades"].as_array().unwrap();
    let tcc = &ciudades.iter().find(|x| x["ciudad"] == "CALI").unwrap()["transportadoras"][0];
    assert!(casi(&tcc["dias_hasta_entregar"], 1.5), "{tcc}");
    c.e.terminar().await;
}

/// LOG-05 · Si a la tienda no se le trajeron todos los pedidos del mes comparado, lo dice (y el Excel también).
#[tokio::test]
async fn avisa_cuando_al_mes_comparado_le_faltan_pedidos() {
    let c = caso().await;
    let comparando = |mas: Value| {
        let mut cuerpo = diciembre(json!({ "vista": "producto", "comparar": "2026-11" }));
        cuerpo
            .as_object_mut()
            .unwrap()
            .extend(mas.as_object().unwrap().clone());
        cuerpo
    };
    let n = c.nivel(comparando(json!({})), &c.dueno).await;
    assert_eq!(
        n["incompletas_antes"],
        json!([]),
        "sin cuenta de Dropi no se sabe"
    );
    sqlx::query(
        "INSERT INTO dropi.cuenta (empresa_id, fuente_id, pais, nombre, token_cifrado, token_final, completa_desde) \
         VALUES ($1, $2, 'CO', 'Tienda', decode(repeat('00', 40), 'hex'), '1234', '2026-11-02')",
    )
    .bind(c.fuente.empresa.valor())
    .bind(c.fuente.id)
    .execute(&c.e.base.propietario)
    .await
    .unwrap();
    let n = c.nivel(comparando(json!({})), &c.dueno).await;
    assert_eq!(n["incompletas"], json!([]), "diciembre está completo");
    assert_eq!(
        n["incompletas_antes"],
        json!([{ "nombre": "Tienda", "completa_desde": "2026-11-02" }])
    );
    let (estado, _, xlsx) =
        c.e.descargar_con(
            "/api/v1/logistica/exportacion.xlsx",
            comparando(json!({ "columnas": ["confirmados"] })),
            &c.dueno,
        )
        .await;
    assert_eq!(estado, StatusCode::OK);
    let filas = &plataforma::libro::leer(xlsx)[0].1;
    assert_eq!(
        filas.last().unwrap()[2],
        "Faltan pedidos del 2026-11-01 al 2026-11-05: los de Tienda están completos desde el 2026-11-02."
    );
    c.e.terminar().await;
}
