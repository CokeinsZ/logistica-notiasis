//! COR-01 a COR-03 y CFG-02 · Los cortes con PostgreSQL real, el rol `notiasis_app` (RLS) y la API completa: la foto de
//! la plataforma (los pendientes con su semáforo, lo creado hoy, cada grupo, lo entregado y devuelto hoy y las
//! salidas de pendiente), una fila por persona en los de gestión con lo «del corte» y lo «del día», los programados
//! que toma el worker (una vez y solo la última hora que pasó) y las horas que decide el administrador.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::civil::{Date, time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use nucleo::IdEmpresa;
use pedidos::api::{Fuente, PedidoRecibido};
use serde_json::{Value, json};

fn bogota() -> TimeZone {
    TimeZone::get("America/Bogota").unwrap()
}

async fn pedir_ok(e: &Entorno, metodo: Method, ruta: &str, cuerpo: Option<Value>, quien: &Persona) -> Value {
    let r = e.pedir(metodo.clone(), ruta, cuerpo, Some(quien)).await;
    assert!(
        r.estado.is_success(),
        "{metodo} {ruta}: {} {:?}",
        r.estado,
        r.cuerpo
    );
    r.cuerpo
}

/// Un pedido creado hace `dias` días (desde este instante) con ese estado.
fn de_hace(id: i64, dias: i64, estado: &str) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: Timestamp::now() - SignedDuration::from_hours(24 * dias),
        estado: estado.into(),
        ..pedido_recibido(id)
    }
}

/// Lo que Dropi cambia de un pedido que ya llegó (el cambio ocurre ahora).
async fn dropi_lo_cambia(e: &Entorno, fuente: &Fuente, pedido: PedidoRecibido, estado: &str) {
    e.registrar(
        fuente,
        &[PedidoRecibido {
            estado: estado.into(),
            ..pedido
        }],
    )
    .await;
}

async fn gestionar(e: &Entorno, pedido: i64, resultado: &str, quien: &Persona) {
    let r = e
        .pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pedido}/gestiones"),
            Some(json!({ "resultado": resultado })),
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{resultado}: {:?}", r.cuerpo);
}

/// El corte de ese tipo más nuevo de una respuesta con cortes.
fn corte<'a>(cuerpo: &'a Value, tipo: &str) -> &'a Value {
    cuerpo["cortes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["tipo"] == tipo)
        .unwrap_or_else(|| panic!("sin corte de {tipo}: {cuerpo:?}"))
}

/// Las filas de un corte de gestión: el nombre y sus cuentas, sin los resultados.
fn filas(corte: &Value) -> Vec<(String, [u64; 7])> {
    corte["filas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let n = |k: &str| f[k].as_u64().unwrap();
            (
                f["nombre"].as_str().unwrap().to_owned(),
                [
                    n("gestionados_corte"),
                    n("gestionados_dia"),
                    n("registros_dia"),
                    n("confirmados_corte"),
                    n("confirmados_dia"),
                    n("cancelados_corte"),
                    n("cancelados_dia"),
                ],
            )
        })
        .collect()
}

#[tokio::test]
async fn un_corte_guarda_la_foto_de_la_plataforma_y_una_fila_por_persona() {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Tienda A", "dueno").await;
    let empresa = admin.empresa.unwrap();
    let perfil = e.perfil_confirmador(&admin).await;
    let uno = e.invitar(&admin, "conf.uno", "confirmador", Some(perfil)).await;
    let dos = e.invitar(&admin, "conf.dos", "confirmador", Some(perfil)).await;
    let fuente = e.fuente(empresa, "Cuenta A").await;

    let pendiente = "PENDIENTE CONFIRMACION";
    let p3 = de_hace(8203, 1, pendiente);
    let p4 = de_hace(8204, 2, pendiente);
    let p11 = de_hace(8211, 10, "EN BODEGA DROPI");
    let p12 = de_hace(8212, 10, "EN BODEGA DROPI");
    e.registrar(
        &fuente,
        &[
            de_hace(8201, 0, pendiente),
            de_hace(8202, 0, pendiente),
            p3.clone(),
            p4.clone(),
            de_hace(8205, 5, pendiente),
            de_hace(8206, 0, "EN BODEGA DROPI"),
            de_hace(8207, 0, "CANCELADO"),
            de_hace(8208, 3, "GUIA_GENERADA"),
            de_hace(8209, 1, pendiente),
            de_hace(8210, 2, pendiente),
            p11.clone(),
            p12.clone(),
            de_hace(8213, 4, "RECLAME EN OFICINA"),
            de_hace(8214, 4, "NOVEDAD"),
        ],
    )
    .await;
    let id = |n: i64| {
        let e = &e;
        let admin = &admin;
        async move { e.id_del_pedido(n, admin).await }
    };
    let (p1, p2, p3_id) = (id(8201).await, id(8202).await, id(8203).await);

    // Hoy: Uno avisa dos veces a P1 y una a P2; Dos confirma P3 y Dropi lo refleja; P4 se cancela sin que nadie lo
    // marque; P11 se entrega y P12 se devuelve.
    gestionar(&e, p1, "aviso_1", &uno).await;
    gestionar(&e, p1, "aviso_2", &uno).await;
    gestionar(&e, p2, "aviso_1", &uno).await;
    gestionar(&e, p3_id, "confirmado", &dos).await;
    dropi_lo_cambia(&e, &fuente, p3, "EN BODEGA DROPI").await;
    dropi_lo_cambia(&e, &fuente, p4, "CANCELADO").await;
    dropi_lo_cambia(&e, &fuente, p11, "ENTREGADO").await;
    dropi_lo_cambia(&e, &fuente, p12, "DEVOLUCION").await;

    // Solo un administrador toma un corte; ver los cortes pide `ver_desempeno`.
    let r = e.pedir(Method::POST, "/api/v1/cortes", None, Some(&uno)).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let r = e.pedir(Method::GET, "/api/v1/cortes", None, Some(&uno)).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    let tomados = pedir_ok(&e, Method::POST, "/api/v1/cortes", None, &admin).await;
    assert_eq!(tomados["cortes"].as_array().unwrap().len(), 2, "uno de cada tipo");
    let hoy = bogota().to_datetime(Timestamp::now()).date();
    assert_eq!(tomados["hoy"], hoy.to_string());

    // La foto de la plataforma (igual en los dos).
    let plataforma = corte(&tomados, "plataforma");
    let numeros = |c: &Value| -> Vec<u64> {
        [
            "pendientes",
            "verde",
            "amarillo",
            "naranja",
            "rojo",
            "creados_dia",
            "confirmados_de_creados",
            "cancelados_de_creados",
            "por_despachar",
            "en_camino",
            "en_oficina",
            "novedad",
            "entregados_dia",
            "devoluciones_dia",
            "confirmados_dia",
            "cancelados_dia",
        ]
        .iter()
        .map(|k| c[*k].as_u64().unwrap())
        .collect()
    };
    assert_eq!(
        numeros(plataforma),
        [5, 2, 1, 1, 1, 4, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1]
    );
    let gestion = corte(&tomados, "gestion");
    assert_eq!(numeros(gestion), numeros(plataforma));
    assert_eq!(plataforma["filas"], json!([]));
    assert_eq!(
        (
            &gestion["hora_programada"],
            &gestion["tomado_por"],
            &gestion["fecha"]
        ),
        (&Value::Null, &json!("Dueño de Tienda A"), &json!(hoy.to_string()))
    );

    // Las filas: quienes confirman por nombre, «Sin marcar» y «Equipo».
    //           [gestionados corte, día, registros, confirmados corte, día, cancelados corte, día]
    assert_eq!(
        filas(gestion),
        [
            ("Persona conf.dos".into(), [0, 0, 0, 1, 1, 0, 0]),
            ("Persona conf.uno".into(), [2, 2, 3, 0, 0, 0, 0]),
            ("Sin marcar".into(), [0, 0, 0, 0, 0, 1, 1]),
            ("Equipo".into(), [2, 2, 3, 1, 1, 1, 1]),
        ]
    );
    assert_eq!(
        gestion["filas"][1]["resultados"],
        json!([{ "resultado": "aviso_1", "registros": 2 }, { "resultado": "aviso_2", "registros": 1 }])
    );
    assert_eq!(gestion["filas"][1]["usuario_id"], uno.id);
    assert_eq!(gestion["filas"][3]["fila"], "equipo");

    // Lo «del corte» empieza después del corte de gestión anterior de hoy.
    gestionar(&e, p2, "aviso_2", &uno).await;
    let tomados = pedir_ok(&e, Method::POST, "/api/v1/cortes", None, &admin).await;
    assert_eq!(
        filas(corte(&tomados, "gestion")),
        [
            ("Persona conf.dos".into(), [0, 0, 0, 0, 1, 0, 0]),
            ("Persona conf.uno".into(), [1, 2, 4, 0, 0, 0, 0]),
            ("Sin marcar".into(), [0, 0, 0, 0, 0, 0, 1]),
            ("Equipo".into(), [1, 2, 4, 0, 1, 0, 1]),
        ]
    );

    // El listado, del más nuevo al más viejo, y la auditoría.
    let listado = pedir_ok(&e, Method::GET, "/api/v1/cortes", None, &admin).await;
    assert_eq!(listado["cortes"].as_array().unwrap().len(), 4);
    assert_eq!(
        (&listado["desde"], &listado["hasta"]),
        (
            &json!((hoy - jiff::Span::new().days(6)).to_string()),
            &json!(hoy.to_string())
        )
    );
    let auditoria = pedir_ok(&e, Method::GET, "/api/v1/auditoria?limite=50", None, &admin).await;
    let tomas = auditoria
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["accion"] == "cortes.tomado")
        .count();
    assert_eq!(tomas, 2);

    // Quien tiene `ver_desempeno` los ve, pero no los toma.
    let lector = e.invitar(&admin, "lector", "confirmador", None).await;
    pedir_ok(
        &e,
        Method::PUT,
        &format!("/api/v1/miembros/{}/permisos", lector.id),
        Some(json!({ "permisos": ["ver_desempeno"] })),
        &admin,
    )
    .await;
    let r = e.pedir(Method::GET, "/api/v1/cortes", None, Some(&lector)).await;
    assert_eq!(r.estado, StatusCode::OK);
    let r = e.pedir(Method::POST, "/api/v1/cortes", None, Some(&lector)).await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);

    // Periodos: al revés no; más de 120 días, desde 120 días antes del último.
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/cortes?desde={hoy}&hasta={}", hoy.yesterday().unwrap()),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY);
    let largo = pedir_ok(
        &e,
        Method::GET,
        &format!("/api/v1/cortes?desde=2020-01-01&hasta={hoy}"),
        None,
        &admin,
    )
    .await;
    assert_eq!(largo["desde"], (hoy - jiff::Span::new().days(120)).to_string());
    e.terminar().await;
}

/// Un instante de hoy en Bogotá.
fn hoy_a_las(hoy: Date, h: i8, m: i8, s: i8) -> Timestamp {
    bogota()
        .to_ambiguous_timestamp(hoy.to_datetime(time(h, m, s, 0)))
        .compatible()
        .unwrap()
}

/// Lo que haría el worker a esa hora: tomar los programados que tocan.
async fn programados(e: &Entorno, empresa: i64, ahora: Timestamp) -> u32 {
    let mut c = e.como_sistema(empresa).await;
    let tomados = cortes::api::tomar_programados(
        &mut c,
        IdEmpresa::nuevo(empresa),
        ahora,
        &app::reacciones::EquipoApp,
    )
    .await
    .unwrap();
    c.confirmar().await.unwrap();
    tomados
}

#[tokio::test]
async fn el_worker_toma_cada_programado_una_vez_y_solo_la_ultima_hora_que_paso() {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Tienda A", "dueno").await;
    let empresa = admin.empresa.unwrap();
    let hoy = bogota().to_datetime(Timestamp::now()).date();

    // Las horas de omisión: gestión a las 08:00, 12:00 y 18:00; plataforma además a las 23:55.
    assert_eq!(programados(&e, empresa, hoy_a_las(hoy, 7, 59, 59)).await, 0);
    assert_eq!(programados(&e, empresa, hoy_a_las(hoy, 8, 0, 30)).await, 2);
    assert_eq!(
        programados(&e, empresa, hoy_a_las(hoy, 8, 0, 30)).await,
        0,
        "una vez"
    );
    assert_eq!(programados(&e, empresa, hoy_a_las(hoy, 12, 1, 0)).await, 2);
    // A las 23:56 toca el de gestión de las 18:00 y el de plataforma de las 23:55 (el de las 18:00 ya no).
    assert_eq!(programados(&e, empresa, hoy_a_las(hoy, 23, 56, 0)).await, 2);
    assert_eq!(programados(&e, empresa, hoy_a_las(hoy, 23, 59, 0)).await, 0);

    let listado = pedir_ok(&e, Method::GET, "/api/v1/cortes", None, &admin).await;
    let mut horas: Vec<(String, String)> = listado["cortes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            assert_eq!(c["tomado_por"], Value::Null, "los toma el sistema");
            (
                c["tipo"].as_str().unwrap().to_owned(),
                c["hora_programada"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    horas.sort();
    let esperadas: Vec<(String, String)> = [
        ("gestion", "08:00"),
        ("gestion", "12:00"),
        ("gestion", "18:00"),
        ("plataforma", "08:00"),
        ("plataforma", "12:00"),
        ("plataforma", "23:55"),
    ]
    .iter()
    .map(|(t, h)| ((*t).to_owned(), (*h).to_owned()))
    .collect();
    assert_eq!(horas, esperadas);
    // El de las 18:00 se tomó a las 23:56.
    let tarde = listado["cortes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["tipo"] == "gestion" && c["hora_programada"] == "18:00")
        .unwrap();
    assert_eq!(tarde["hora"], "23:56");
    e.terminar().await;
}

#[tokio::test]
async fn las_horas_las_cambia_un_administrador_con_la_version_que_leyo() {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Tienda A", "dueno").await;
    let empresa = admin.empresa.unwrap();
    let antes = pedir_ok(&e, Method::GET, "/api/v1/cortes/horas", None, &admin).await;
    assert_eq!(
        (&antes["gestion"], &antes["plataforma"]),
        (
            &json!(["08:00", "12:00", "18:00"]),
            &json!(["08:00", "12:00", "18:00", "23:55"])
        )
    );

    // Horas que no se entienden: no se guarda nada.
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/cortes/horas",
            Some(json!({ "gestion": ["8"], "plataforma": ["25:00"], "version": antes["version"] })),
            Some(&admin),
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY);
    let campos: Vec<&Value> = r.cuerpo["errores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| &x["campo"])
        .collect();
    assert_eq!(campos, [&json!("gestion"), &json!("plataforma")]);

    // En orden y sin repetir.
    let nuevas =
        json!({ "gestion": ["17:00", "9:30", "09:30"], "plataforma": [], "version": antes["version"] });
    let despues = pedir_ok(
        &e,
        Method::PUT,
        "/api/v1/cortes/horas",
        Some(nuevas.clone()),
        &admin,
    )
    .await;
    assert_eq!(
        (&despues["gestion"], &despues["plataforma"]),
        (&json!(["09:30", "17:00"]), &json!([]))
    );
    assert_ne!(despues["version"], antes["version"]);
    // Con la versión vieja: otra persona las cambió.
    let r = e
        .pedir(Method::PUT, "/api/v1/cortes/horas", Some(nuevas), Some(&admin))
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "registro_cambiado")
    );
    let auditoria = pedir_ok(&e, Method::GET, "/api/v1/auditoria?limite=50", None, &admin).await;
    assert_eq!(
        auditoria
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["accion"] == "cortes.horas_cambiadas")
            .count(),
        1
    );

    // El worker usa las horas nuevas: sin horas de plataforma, solo toma el de gestión.
    let hoy = bogota().to_datetime(Timestamp::now()).date();
    assert_eq!(programados(&e, empresa, hoy_a_las(hoy, 9, 31, 0)).await, 1);

    // Las ve quien tiene `ver_desempeno`; las cambia solo un administrador.
    let lector = e.invitar(&admin, "lector", "confirmador", None).await;
    pedir_ok(
        &e,
        Method::PUT,
        &format!("/api/v1/miembros/{}/permisos", lector.id),
        Some(json!({ "permisos": ["ver_desempeno"] })),
        &admin,
    )
    .await;
    let vistas = pedir_ok(&e, Method::GET, "/api/v1/cortes/horas", None, &lector).await;
    assert_eq!(vistas["gestion"], json!(["09:30", "17:00"]));
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/cortes/horas",
            Some(json!({ "gestion": [], "plataforma": [], "version": vistas["version"] })),
            Some(&lector),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let sin_permiso = e.invitar(&admin, "otro", "confirmador", None).await;
    let r = e
        .pedir(Method::GET, "/api/v1/cortes/horas", None, Some(&sin_permiso))
        .await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);
    e.terminar().await;
}
