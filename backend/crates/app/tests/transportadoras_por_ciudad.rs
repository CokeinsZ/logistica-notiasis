//! ENV-10 · Cómo le fue a cada transportadora en cada ciudad, con PostgreSQL real, el rol `notiasis_app` (RLS) y la API
//! completa: los despachados por grupo, la efectividad (entregados de los que terminaron) y la mediana de los días
//! desde que salió hasta que se entregó, con el historial que deja la sincronización.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use pedidos::api::PedidoRecibido;
use serde_json::{Value, json};

async fn get(e: &Entorno, ruta: &str, quien: &Persona) -> Value {
    let r = e.pedir(Method::GET, ruta, None, Some(quien)).await;
    assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
    r.cuerpo
}

/// Un pedido creado el 1 de diciembre, con esta transportadora y ciudad, en `estado` desde `desde`.
fn en(id: i64, transportadora: &str, ciudad: &str, estado: &str, desde: &str) -> PedidoRecibido {
    PedidoRecibido {
        transportadora: transportadora.into(),
        ciudad: ciudad.into(),
        estado: estado.into(),
        estado_desde: Some(desde.parse().unwrap()),
        ..pedido_recibido(id)
    }
}

const RUTA: &str = "/api/v1/tablero/transportadoras-por-ciudad?desde=2026-11-25&hasta=2026-12-05";

#[tokio::test]
async fn cada_transportadora_de_cada_ciudad_con_lo_que_entrego_y_cuanto_tardo() {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Tienda A", "ana").await;
    let empresa = admin.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta A").await;

    // Salen el 1 de diciembre; dos se entregan (a los 2 y a los 3 días), uno se devuelve y otro sigue en camino.
    let salen = "2026-12-01T20:00:00Z";
    e.registrar(
        &fuente,
        &[
            en(9001, "ENVIA", "MEDELLIN", "EN REPARTO", salen),
            en(9002, "ENVIA", "MEDELLIN", "EN REPARTO", salen),
            en(9003, "ENVIA", "MEDELLIN", "EN REPARTO", salen),
            en(9004, "ENVIA", "MEDELLIN", "EN REPARTO", salen),
            // No dice nada de la transportadora.
            en(
                9005,
                "ENVIA",
                "MEDELLIN",
                "PENDIENTE CONFIRMACION",
                "2026-12-01T15:00:00Z",
            ),
            // Llegó ya entregado (en el historial inicial): sin la hora en que salió.
            en(
                9006,
                "COORDINADORA",
                "MEDELLIN",
                "ENTREGADO",
                "2026-12-03T15:00:00Z",
            ),
            en(9007, "ENVIA", "CALI", "ENTREGADO", "2026-12-02T15:00:00Z"),
        ],
    )
    .await;
    e.registrar(
        &fuente,
        &[
            en(9001, "ENVIA", "MEDELLIN", "ENTREGADO", "2026-12-03T20:00:00Z"),
            en(9002, "ENVIA", "MEDELLIN", "ENTREGADO", "2026-12-04T20:00:00Z"),
            en(9003, "ENVIA", "MEDELLIN", "DEVOLUCION", "2026-12-05T20:00:00Z"),
        ],
    )
    .await;

    let r = get(&e, RUTA, &admin).await;
    assert_eq!(
        (r["desde"].as_str(), r["hasta"].as_str()),
        (Some("2026-11-25"), Some("2026-12-05"))
    );
    let ciudades = r["ciudades"].as_array().unwrap();
    let resumen: Vec<(&str, u64)> = ciudades
        .iter()
        .map(|c| (c["ciudad"].as_str().unwrap(), c["despachados"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        resumen,
        [("MEDELLIN", 5), ("CALI", 1)],
        "de más a menos despachos"
    );
    assert_eq!(
        ciudades[0]["transportadoras"],
        json!([
            { "nombre": "ENVIA", "despachados": 4, "en_curso": 1, "entregados": 2, "devueltos": 1, "perdidos": 0,
              "terminados": 3, "efectividad": 2.0 / 3.0, "dias_hasta_entregar": 2.5, "entregas_medidas": 2 },
            { "nombre": "COORDINADORA", "despachados": 1, "en_curso": 0, "entregados": 1, "devueltos": 0,
              "perdidos": 0, "terminados": 1, "efectividad": 1.0, "dias_hasta_entregar": null,
              "entregas_medidas": 0 },
        ])
    );

    // Solo con `ver_pedidos`, y solo lo de la empresa.
    let sin_permiso = e.invitar(&admin, "sin.permisos", "confirmador", None).await;
    let r = e.pedir(Method::GET, RUTA, None, Some(&sin_permiso)).await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN, "{:?}", r.cuerpo);
    let otra = e.empresa_con_propietario("Tienda B", "bea").await;
    assert_eq!(get(&e, RUTA, &otra).await["ciudades"], json!([]));

    // Un periodo al revés no se acepta.
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/tablero/transportadoras-por-ciudad?desde=2026-12-05&hasta=2026-12-01",
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.cuerpo);
    e.terminar().await;
}
