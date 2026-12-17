//! ENV-09 · Los usos de las oficinas y las oficinas propuestas, con PostgreSQL real y el rol `notiasis_app` (RLS): los
//! pedidos guardados con «RECLAMA EN OFICINA - …» son usos de la oficina de su ciudad (también las de ejemplo) o, si
//! no hay ninguna, se proponen desde 2 pedidos; quien edita envíos las ve, las descarta o agrega la oficina (que se
//! queda con sus pedidos), una por una o todas a la vez; el worker revisa cada empresa; y otra empresa no ve nada.

#![allow(clippy::unwrap_used)]

mod comun;

use app::worker::RevisarOficinas;
use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use nucleo::IdEmpresa;
use pedidos::api::{Fuente, PedidoRecibido};
use serde_json::{Value, json};

/// La oficina de ejemplo de Medellín (ENV-07).
const DE_EJEMPLO: &str = "RECLAMA EN OFICINA - COL/MEDELLIN/ANT/COL/OF. PRINC CL 30 A 65 B 59";
/// Una de Yarumal que no está en la lista (la de ejemplo de Yarumal es otra).
const YARUMAL: &str = "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51";
const OTRA_DE_YARUMAL: &str = "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/KR 1 1 1";

fn con_direccion(id: i64, direccion: &str, ciudad: &str) -> PedidoRecibido {
    PedidoRecibido {
        direccion: direccion.into(),
        ciudad: ciudad.into(),
        transportadora: "INTERRAPIDISIMO".into(),
        ..pedido_recibido(id)
    }
}

async fn pedir(
    e: &Entorno,
    metodo: Method,
    ruta: &str,
    cuerpo: Option<Value>,
    quien: &Persona,
) -> comun::Respuesta {
    e.pedir(metodo, ruta, cuerpo, Some(quien)).await
}

async fn get(e: &Entorno, ruta: &str, quien: &Persona) -> Value {
    let r = pedir(e, Method::GET, ruta, None, quien).await;
    assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
    r.cuerpo
}

async fn revisar(e: &Entorno, quien: &Persona) -> Value {
    let r = pedir(
        e,
        Method::POST,
        "/api/v1/envios/oficinas/propuestas/revisar",
        None,
        quien,
    )
    .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    r.cuerpo
}

/// Los usos de las oficinas de una ciudad, en el orden de la lista.
async fn usos_en(e: &Entorno, ciudad: &str, quien: &Persona) -> Vec<(String, i64)> {
    let oficinas = get(e, "/api/v1/envios/oficinas", quien).await;
    oficinas
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["ciudad"] == ciudad)
        .map(|o| {
            (
                o["direccion"].as_str().unwrap().to_owned(),
                o["usos"].as_i64().unwrap(),
            )
        })
        .collect()
}

fn codigo(r: &comun::Respuesta) -> &str {
    r.cuerpo["codigo"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn los_pedidos_cuentan_los_usos_de_las_oficinas_y_proponen_las_que_faltan() {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let perfil = e.perfil_confirmador(&admin).await;
    // El perfil Confirmador trae `editar_envios`: quien confirma también cuida las oficinas.
    let carla = e.invitar(&admin, "carla", "confirmador", Some(perfil)).await;
    let pepe = e.invitar(&admin, "pepe", "confirmador", None).await;
    let fuente: Fuente = e.fuente(admin.empresa.unwrap(), "Tienda Colombia").await;
    e.registrar(
        &fuente,
        &[
            con_direccion(9001, DE_EJEMPLO, "MEDELLIN"),
            con_direccion(
                9002,
                "reclama en oficina - col/medellin/ant/col/of. princ cl 30 a 65 b 59",
                "MEDELLIN",
            ),
            con_direccion(9003, &format!("{DE_EJEMPLO} - Centro"), "MEDELLIN"),
            con_direccion(9004, YARUMAL, "YARUMAL"),
            con_direccion(9005, YARUMAL, "YARUMAL"),
            con_direccion(9006, OTRA_DE_YARUMAL, "YARUMAL"),
            // La oficina del trabajo del cliente: no es una oficina para reclamar.
            con_direccion(9007, "Edificio Torre Sur oficina 502", "MEDELLIN"),
        ],
    )
    .await;
    // Otra empresa con la misma dirección de Yarumal: su propuesta es suya.
    let dueno_b = e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let fuente_b = e.fuente(dueno_b.empresa.unwrap(), "Tienda B").await;
    e.registrar(
        &fuente_b,
        &[
            con_direccion(9101, YARUMAL, "YARUMAL"),
            con_direccion(9102, YARUMAL, "YARUMAL"),
        ],
    )
    .await;
    // Una oficina más en Medellín: sin usos, va después de la de ejemplo aunque su dirección vaya antes.
    let r = pedir(
        &e,
        Method::POST,
        "/api/v1/envios/oficinas",
        Some(json!({ "departamento": "Antioquia", "ciudad": "Medellín", "direccion": "Carrera 43A # 1-50" })),
        &admin,
    )
    .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["usos"], 0);

    // Sin `editar_envios` no se ven, no se revisan y no se descartan.
    for (metodo, ruta) in [
        (Method::GET, "/api/v1/envios/oficinas/propuestas"),
        (Method::POST, "/api/v1/envios/oficinas/propuestas/revisar"),
        (Method::DELETE, "/api/v1/envios/oficinas/propuestas/1"),
    ] {
        let r = pedir(&e, metodo, ruta, None, &pepe).await;
        assert_eq!(r.estado, StatusCode::FORBIDDEN, "{ruta}");
        assert_eq!(codigo(&r), "sin_permiso");
    }
    assert_eq!(
        get(&e, "/api/v1/envios/oficinas/propuestas", &admin).await,
        json!([])
    );

    assert_eq!(
        revisar(&e, &admin).await,
        json!({ "pedidos": 6, "en_la_lista": 3, "propuestas": 1 })
    );

    assert_eq!(
        usos_en(&e, "Medellín", &pepe).await,
        [(DE_EJEMPLO.to_owned(), 3), ("Carrera 43A # 1-50".to_owned(), 0)]
    );
    let propuestas = get(&e, "/api/v1/envios/oficinas/propuestas", &carla).await;
    let [propuesta] = propuestas.as_array().unwrap().as_slice() else {
        panic!("una propuesta: {propuestas}");
    };
    assert_eq!(propuesta["direccion"], YARUMAL);
    assert_eq!(propuesta["ciudad"], "YARUMAL");
    assert_eq!(propuesta["departamento"], "ANTIOQUIA");
    assert_eq!(propuesta["municipio"]["nombre"], "Yarumal");
    assert_eq!(propuesta["transportadora"]["nombre"], "Interrapidísimo");
    assert_eq!(propuesta["transportadora"]["de_la_empresa"], true);
    assert_eq!(propuesta["pedidos"], 2);
    assert_eq!(propuesta["ultimo_pedido_en"], "2026-12-01T15:00:00Z");
    let de_a = propuesta["id"].as_i64().unwrap();

    // La otra empresa ve la suya y no descarta la de A.
    assert_eq!(revisar(&e, &dueno_b).await["propuestas"], 1);
    let de_b = get(&e, "/api/v1/envios/oficinas/propuestas", &dueno_b).await;
    assert_ne!(de_b[0]["id"], de_a);
    let ajena = pedir(
        &e,
        Method::DELETE,
        &format!("/api/v1/envios/oficinas/propuestas/{de_a}"),
        None,
        &dueno_b,
    )
    .await;
    assert_eq!(ajena.estado, StatusCode::NOT_FOUND);
    assert_eq!(codigo(&ajena), "propuesta_no_encontrada");

    // Agregarla como oficina: se queda con sus pedidos y deja de ser propuesta.
    let transportadora = propuesta["transportadora"]["id"].clone();
    let r = pedir(
        &e,
        Method::POST,
        "/api/v1/envios/oficinas",
        Some(
            json!({ "departamento": "Antioquia", "ciudad": "Yarumal", "direccion": YARUMAL,
                     "transportadora_id": transportadora }),
        ),
        &admin,
    )
    .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["usos"], 2);
    assert_eq!(
        get(&e, "/api/v1/envios/oficinas/propuestas", &admin).await,
        json!([])
    );
    assert_eq!(
        revisar(&e, &admin).await,
        json!({ "pedidos": 6, "en_la_lista": 5, "propuestas": 0 })
    );
    let yarumal = usos_en(&e, "Yarumal", &admin).await;
    assert_eq!(
        yarumal[0],
        (YARUMAL.to_owned(), 2),
        "la más usada primero: {yarumal:?}"
    );

    // Otro pedido con la otra dirección de Yarumal: el worker la propone; descartada, no vuelve.
    e.registrar(&fuente, &[con_direccion(9008, OTRA_DE_YARUMAL, "YARUMAL")])
        .await;
    let worker = RevisarOficinas {
        pool: e.base.app.clone(),
    };
    let revision = worker
        .revisar_en(IdEmpresa::nuevo(admin.empresa.unwrap()))
        .await
        .unwrap();
    assert_eq!(
        (revision.pedidos, revision.propuestas, revision.hubo_cambios),
        (7, 1, true)
    );
    let otra = get(&e, "/api/v1/envios/oficinas/propuestas", &admin).await[0].clone();
    assert_eq!(otra["direccion"], OTRA_DE_YARUMAL);
    let ruta = format!("/api/v1/envios/oficinas/propuestas/{}", otra["id"]);
    assert_eq!(
        pedir(&e, Method::DELETE, &ruta, None, &admin).await.estado,
        StatusCode::NO_CONTENT
    );
    let otra_vez = pedir(&e, Method::DELETE, &ruta, None, &admin).await;
    assert_eq!(otra_vez.estado, StatusCode::NOT_FOUND);
    assert_eq!(codigo(&otra_vez), "propuesta_no_encontrada");
    let revision = worker
        .revisar_en(IdEmpresa::nuevo(admin.empresa.unwrap()))
        .await
        .unwrap();
    assert_eq!((revision.propuestas, revision.hubo_cambios), (0, false));
    assert_eq!(
        get(&e, "/api/v1/envios/oficinas/propuestas", &admin).await,
        json!([])
    );

    let auditoria = get(&e, "/api/v1/auditoria", &admin).await;
    let descarte = auditoria
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["accion"] == "oficina_propuesta.descartada")
        .unwrap_or_else(|| panic!("el descarte en la auditoría: {auditoria}"));
    // Sin la dirección (sale de los pedidos: podría ser la del cliente).
    assert_eq!(descarte["antes"]["ciudad"], "YARUMAL");
    assert_eq!(descarte["antes"]["pedidos"], 2);
    assert!(descarte["antes"].get("direccion").is_none(), "{descarte}");
    e.terminar().await;
}

#[tokio::test]
async fn todas_las_propuestas_se_agregan_de_una_vez_con_sus_pedidos() {
    const RIONEGRO: &str = "RECLAMA EN OFICINA - AGE/RIONEGRO/ANT/COL/CL 49 50 20";
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let pepe = e.invitar(&admin, "pepe", "confirmador", None).await;
    let fuente = e.fuente(admin.empresa.unwrap(), "Tienda Colombia").await;
    e.registrar(
        &fuente,
        &[
            con_direccion(9001, YARUMAL, "YARUMAL"),
            con_direccion(9002, YARUMAL, "YARUMAL"),
            // La misma dirección con el barrio: queda en la oficina de la corta.
            con_direccion(9003, &format!("{YARUMAL} - Centro"), "YARUMAL"),
            con_direccion(9004, &format!("{YARUMAL} - Centro"), "YARUMAL"),
            con_direccion(9005, RIONEGRO, "RIONEGRO"),
            con_direccion(9006, RIONEGRO, "RIONEGRO"),
        ],
    )
    .await;
    let dueno_b = e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let fuente_b = e.fuente(dueno_b.empresa.unwrap(), "Tienda B").await;
    e.registrar(
        &fuente_b,
        &[
            con_direccion(9101, YARUMAL, "YARUMAL"),
            con_direccion(9102, YARUMAL, "YARUMAL"),
        ],
    )
    .await;
    assert_eq!(revisar(&e, &admin).await["propuestas"], 3);
    assert_eq!(revisar(&e, &dueno_b).await["propuestas"], 1);
    let ids = |propuestas: &Value| -> Vec<i64> {
        propuestas
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["id"].as_i64().unwrap())
            .collect()
    };
    let mut todas = ids(&get(&e, "/api/v1/envios/oficinas/propuestas", &admin).await);
    let de_b = ids(&get(&e, "/api/v1/envios/oficinas/propuestas", &dueno_b).await);
    let agregar = "/api/v1/envios/oficinas/propuestas/agregar";

    let r = pedir(
        &e,
        Method::POST,
        agregar,
        Some(json!({ "propuestas": todas })),
        &pepe,
    )
    .await;
    assert_eq!((r.estado, codigo(&r)), (StatusCode::FORBIDDEN, "sin_permiso"));
    let r = pedir(
        &e,
        Method::POST,
        agregar,
        Some(json!({ "propuestas": [] })),
        &admin,
    )
    .await;
    assert_eq!(codigo(&r), "datos_invalidos");
    assert_eq!(r.cuerpo["errores"][0]["campo"], "propuestas");

    // La de la otra empresa no se ve: cuenta como una que ya no estaba, y sigue siendo suya.
    todas.extend(&de_b);
    let r = pedir(
        &e,
        Method::POST,
        agregar,
        Some(json!({ "propuestas": todas })),
        &admin,
    )
    .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        r.cuerpo,
        json!({ "agregadas": 2, "unidas": 1, "ya_no_estaban": 1, "omitidas": [] })
    );
    assert_eq!(
        get(&e, "/api/v1/envios/oficinas/propuestas", &admin).await,
        json!([])
    );
    // Junto a las de ejemplo de su ciudad, primero por ser las más usadas.
    assert_eq!(usos_en(&e, "Yarumal", &admin).await[0], (YARUMAL.to_owned(), 4));
    assert_eq!(usos_en(&e, "Rionegro", &admin).await[0], (RIONEGRO.to_owned(), 2));
    let oficinas = get(&e, "/api/v1/envios/oficinas", &admin).await;
    let rionegro = oficinas
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["direccion"] == RIONEGRO)
        .unwrap();
    assert_eq!(rionegro["departamento"], "Antioquia");
    assert_eq!(rionegro["transportadora"]["nombre"], "Interrapidísimo");
    assert_eq!(
        ids(&get(&e, "/api/v1/envios/oficinas/propuestas", &dueno_b).await),
        de_b
    );
    assert_eq!(
        revisar(&e, &admin).await,
        json!({ "pedidos": 6, "en_la_lista": 6, "propuestas": 0 })
    );
    let creadas: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auditoria.registro WHERE empresa_id = $1 AND accion = 'oficina.creada'",
    )
    .bind(admin.empresa.unwrap())
    .fetch_one(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(creadas, 2);
    e.terminar().await;
}
