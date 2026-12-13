//! REP-06 · La efectividad real con PostgreSQL real, el rol `notiasis_app` (RLS) y la API completa: de los pedidos que
//! salieron de pendiente como confirmados con la marca de cada persona (la atribución que deja la sincronización),
//! cómo van hoy. Cada pedido cuenta una vez, en su última salida confirmada.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use pedidos::api::PedidoRecibido;
use serde_json::{Value, json};

async fn get(e: &Entorno, ruta: &str, quien: &Persona) -> Value {
    let r = e.pedir(Method::GET, ruta, None, Some(quien)).await;
    assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
    r.cuerpo
}

/// Una marca de confirmación escrita directamente en la base (con el rol dueño), registrada ahora.
async fn marca(e: &Entorno, empresa: i64, pedido: i64, quien: &Persona, resultado: &str) {
    sqlx::query(
        "INSERT INTO gestion.gestion (empresa_id, pedido_id, resultado, usuario_id, fecha_operacion, hora_operacion) \
         VALUES ($1, $2, $3::gestion.resultado, $4, current_date, '09:00')",
    )
    .bind(empresa)
    .bind(pedido)
    .bind(resultado)
    .bind(quien.id)
    .execute(&e.base.propietario)
    .await
    .unwrap();
}

fn en(id: i64, estado: &str) -> PedidoRecibido {
    PedidoRecibido {
        estado: estado.into(),
        ..pedido_recibido(id)
    }
}

/// Las cifras sin la efectividad (que es un número con fracción).
fn cifras(c: &Value) -> [u64; 7] {
    [
        "confirmados",
        "entregados",
        "devueltos",
        "perdidos",
        "cancelados",
        "en_curso",
        "terminados",
    ]
    .map(|k| c[k].as_u64().unwrap())
}

fn efectividad(c: &Value) -> Option<f64> {
    c["efectividad"].as_f64()
}

#[tokio::test]
async fn de_lo_que_confirmo_cada_persona_cuanto_se_entrego() {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Tienda A", "dueno").await;
    let empresa = admin.empresa.unwrap();
    let perfil = e.perfil_confirmador(&admin).await;
    let uno = e.invitar(&admin, "conf.uno", "confirmador", Some(perfil)).await;
    let dos = e.invitar(&admin, "conf.dos", "confirmador", Some(perfil)).await;
    let fuente = e.fuente(empresa, "Cuenta A").await;
    let numeros = [8201, 8202, 8203, 8204, 8205, 8206, 8207, 8208, 8209];
    e.registrar(&fuente, &numeros.map(pedido_recibido)).await;
    let mut ids = std::collections::HashMap::new();
    for n in numeros {
        ids.insert(n, e.id_del_pedido(n, &admin).await);
    }

    // Uno confirmó cinco y Dos dos; Dos canceló uno (no cuenta: no salió confirmado). 8207 sale sin marca.
    for n in [8201, 8202, 8203, 8204, 8209] {
        marca(&e, empresa, ids[&n], &uno, "confirmado").await;
    }
    for n in [8205, 8206] {
        marca(&e, empresa, ids[&n], &dos, "confirmado").await;
    }
    marca(&e, empresa, ids[&8208], &dos, "cancelado").await;
    let mut salen: Vec<PedidoRecibido> = [8201, 8202, 8203, 8204, 8205, 8206, 8207, 8209]
        .map(|n| en(n, "PENDIENTE"))
        .to_vec();
    salen.push(en(8208, "CANCELADO"));
    e.registrar(&fuente, &salen).await;

    // 8209 vuelve a pendiente y Dos lo confirma otra vez: cuenta una vez, para Dos.
    e.registrar(&fuente, &[en(8209, "PENDIENTE CONFIRMACION")]).await;
    marca(&e, empresa, ids[&8209], &dos, "confirmado").await;
    e.registrar(&fuente, &[en(8209, "PENDIENTE")]).await;

    // Cómo van: entregados, uno devuelto, uno en camino, uno cancelado después de confirmarlo y uno perdido.
    e.registrar(
        &fuente,
        &[
            en(8201, "ENTREGADO"),
            en(8202, "ENTREGADO"),
            en(8203, "DEVOLUCION"),
            en(8204, "EN REPARTO"),
            en(8205, "CANCELADO"),
            en(8206, "SINIESTRO"),
            en(8207, "ENTREGADO"),
            en(8209, "ENTREGADO"),
        ],
    )
    .await;

    let zona = TimeZone::get("America/Bogota").unwrap();
    let hoy = zona.to_datetime(Timestamp::now()).date();
    let ayer = hoy.yesterday().unwrap();
    let ruta = format!("/api/v1/desempeno/efectividad?desde={ayer}&hasta={hoy}");
    let r = get(&e, &ruta, &admin).await;
    assert_eq!(
        (&r["hoy"], &r["desde"], &r["hasta"]),
        (
            &json!(hoy.to_string()),
            &json!(ayer.to_string()),
            &json!(hoy.to_string())
        )
    );
    let personas = r["personas"].as_array().unwrap();
    let quienes: Vec<&Value> = personas.iter().map(|p| &p["usuario_id"]).collect();
    assert_eq!(quienes, [&json!(dos.id), &json!(uno.id)], "por nombre");
    // [confirmados, entregados, devueltos, perdidos, cancelados, en curso, terminados]
    let de_dos = &personas[0]["cifras"];
    assert_eq!(cifras(de_dos), [3, 1, 0, 1, 1, 0, 3]);
    assert!((efectividad(de_dos).unwrap() - 1.0 / 3.0).abs() < 1e-9);
    let de_uno = &personas[1]["cifras"];
    assert_eq!(cifras(de_uno), [4, 2, 1, 0, 0, 1, 3]);
    assert!((efectividad(de_uno).unwrap() - 2.0 / 3.0).abs() < 1e-9);
    assert_eq!(cifras(&r["sin_marcar"]), [1, 1, 0, 0, 0, 0, 1]);
    assert_eq!(efectividad(&r["sin_marcar"]), Some(1.0));
    assert_eq!(cifras(&r["equipo"]), [8, 4, 1, 1, 1, 1, 7]);
    assert!((efectividad(&r["equipo"]).unwrap() - 4.0 / 7.0).abs() < 1e-9);

    // Sin fechas, los últimos 7 días (también hoy).
    let r = get(&e, "/api/v1/desempeno/efectividad", &admin).await;
    assert_eq!(cifras(&r["equipo"])[0], 8);
    // Otro periodo: nada todavía, sin efectividad.
    let r = get(
        &e,
        "/api/v1/desempeno/efectividad?desde=2026-01-01&hasta=2026-01-31",
        &admin,
    )
    .await;
    assert_eq!(r["personas"], json!([]));
    assert_eq!(cifras(&r["equipo"]), [0; 7]);
    assert_eq!(r["equipo"]["efectividad"], Value::Null);

    // Quien confirma no ve el desempeño; las fechas al revés no sirven.
    let r = e.pedir(Method::GET, &ruta, None, Some(&uno)).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/desempeno/efectividad?desde={hoy}&hasta={ayer}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );
    e.terminar().await;
}
