//! REP-01 a REP-05 y CLI-03 · El tablero y el desempeño con PostgreSQL real, el rol `notiasis_app` (RLS) y la API
//! completa: las mismas cuentas que el sistema anterior (los confirmados son el total sin los pendientes ni los
//! cancelados, los valores por moneda, los duplicados por cliente, el resultado que gana por pedido y las franjas).

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::civil::{Date, Time, time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use nucleo::{IdEmpresa, Telefono};
use pedidos::api::{Fuente, PedidoRecibido};
use serde_json::{Value, json};

fn bogota() -> TimeZone {
    TimeZone::get("America/Bogota").unwrap()
}

async fn get(e: &Entorno, ruta: &str, quien: &Persona) -> Value {
    let r = e.pedir(Method::GET, ruta, None, Some(quien)).await;
    assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
    r.cuerpo
}

/// Un confirmador de la empresa con solo estos permisos.
async fn con_permisos(e: &Entorno, administrador: &Persona, usuario: &str, permisos: &[&str]) -> Persona {
    let persona = e.invitar(administrador, usuario, "confirmador", None).await;
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/miembros/{}/permisos", persona.id),
            Some(json!({ "permisos": permisos })),
            Some(administrador),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    persona
}

/// Un pedido creado ese día a las 10:00 de Bogotá.
fn del_dia(id: i64, dia: &str, estado: &str) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: format!("{dia}T15:00:00Z").parse().unwrap(),
        estado: estado.into(),
        ..pedido_recibido(id)
    }
}

/// Los pedidos del tablero: siete de Colombia entre el 27 de noviembre y el 2 de diciembre (Laura con tres y Pedro
/// con dos; uno sin celular) y uno entregado de Guatemala, en quetzales.
async fn pedidos_del_tablero(e: &Entorno, empresa: i64) {
    let fuente = e.fuente(empresa, "Cuenta Colombia").await;
    let pedro = |p: PedidoRecibido| PedidoRecibido {
        nombre_cliente: "Pedro Ruiz".into(),
        telefono: "315 999 8877".into(),
        celular: Telefono::guardado("573159998877"),
        ..p
    };
    e.registrar(
        &fuente,
        &[
            del_dia(8001, "2026-11-28", "PENDIENTE CONFIRMACION"),
            pedro(PedidoRecibido {
                transportadora: String::new(),
                departamento: "VALLE DEL CAUCA".into(),
                ciudad: "CALI".into(),
                total: 50_000,
                ..del_dia(8002, "2026-11-29", "ENTREGADO")
            }),
            PedidoRecibido {
                transportadora: "INTERRAPIDISIMO".into(),
                total: 70_000,
                ..del_dia(8003, "2026-11-29", "ENTREGADO")
            },
            pedro(PedidoRecibido {
                departamento: "CUNDINAMARCA".into(),
                ciudad: "BOGOTA".into(),
                total: 30_000,
                ..del_dia(8004, "2026-12-01", "CANCELADO")
            }),
            del_dia(8005, "2026-12-02", "EN BODEGA DROPI"),
            PedidoRecibido {
                nombre_cliente: "Sin celular".into(),
                telefono: "123".into(),
                celular: None,
                ..del_dia(8006, "2026-12-02", "PENDIENTE CONFIRMACION")
            },
            PedidoRecibido {
                nombre_cliente: "Ana Mora".into(),
                celular: Telefono::guardado("573005556677"),
                ..del_dia(8007, "2026-11-27", "ENTREGADO")
            },
        ],
    )
    .await;

    // Una cuenta de Guatemala: su moneda y su zona.
    let empresa = IdEmpresa::nuevo(empresa);
    let mut c = e.como_sistema(empresa.valor()).await;
    let id = pedidos::api::crear_fuente(&mut c, empresa, "Cuenta Guatemala", "GT")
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
            creado_en: "2026-12-01T16:00:00Z".parse().unwrap(),
            estado: "ENTREGADO".into(),
            nombre_cliente: "José Pérez".into(),
            telefono: "1234 5678".into(),
            celular: Telefono::guardado("50212345678"),
            departamento: "GUATEMALA".into(),
            ciudad: "GUATEMALA".into(),
            transportadora: "CARGO EXPRESO".into(),
            total: 12_345,
            ..pedido_recibido(8008)
        }],
    )
    .await;
}

/// `{grupo: n}` de un conteo por grupo, solo con los que tienen pedidos (y el total y los confirmados).
fn grupos(conteo: &Value) -> Value {
    let mut con_pedidos = serde_json::Map::new();
    for (grupo, n) in conteo.as_object().unwrap() {
        if n != 0 {
            con_pedidos.insert(grupo.clone(), n.clone());
        }
    }
    Value::Object(con_pedidos)
}

#[tokio::test]
async fn el_tablero_cuenta_como_el_sistema_anterior_con_cada_moneda_aparte() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    pedidos_del_tablero(&e, a.empresa.unwrap()).await;

    // «Ahora mismo»: todos, o los creados entre dos días.
    let ahora = get(&e, "/api/v1/tablero/ahora", &a).await;
    assert_eq!(
        grupos(&ahora["grupos"]),
        json!({ "pendiente_confirmacion": 2, "cancelado": 1, "en_camino": 1, "entregado": 4, "total": 8, "confirmados": 5 })
    );
    let ahora = get(&e, "/api/v1/tablero/ahora?desde=2026-11-29&hasta=2026-12-01", &a).await;
    assert_eq!(
        grupos(&ahora["grupos"]),
        json!({ "cancelado": 1, "entregado": 3, "total": 4, "confirmados": 3 })
    );

    let t = get(
        &e,
        "/api/v1/tablero/periodo?desde=2026-11-28&hasta=2026-12-02",
        &a,
    )
    .await;
    assert_eq!(
        (&t["desde"], &t["hasta"]),
        (&json!("2026-11-28"), &json!("2026-12-02"))
    );
    assert_eq!(
        grupos(&t["total"]),
        json!({ "pendiente_confirmacion": 2, "cancelado": 1, "en_camino": 1, "entregado": 3, "total": 7, "confirmados": 4 })
    );
    // Nunca se suman monedas distintas.
    assert_eq!(
        t["valor_entregado"],
        json!([{ "moneda": "COP", "total": 120_000 }, { "moneda": "GTQ", "total": 12_345 }])
    );
    // Solo los días con pedidos, del más viejo al más nuevo (el de Guatemala, en su día).
    let dias: Vec<(Value, Value)> = t["dias"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["fecha"].clone(), grupos(&d["grupos"])))
        .collect();
    assert_eq!(
        dias,
        [
            (
                json!("2026-11-28"),
                json!({ "pendiente_confirmacion": 1, "total": 1 })
            ),
            (
                json!("2026-11-29"),
                json!({ "entregado": 2, "total": 2, "confirmados": 2 })
            ),
            (
                json!("2026-12-01"),
                json!({ "cancelado": 1, "entregado": 1, "total": 2, "confirmados": 1 })
            ),
            (
                json!("2026-12-02"),
                json!({ "pendiente_confirmacion": 1, "en_camino": 1, "total": 2, "confirmados": 1 })
            ),
        ]
    );
    // De más a menos pedidos; sin transportadora, «Sin transportadora».
    let transportadoras: Vec<(&str, &Value)> = t["transportadoras"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["nombre"].as_str().unwrap(), &x["grupos"]["total"]))
        .collect();
    assert_eq!(
        transportadoras,
        [
            ("COORDINADORA", &json!(4)),
            ("CARGO EXPRESO", &json!(1)),
            ("INTERRAPIDISIMO", &json!(1)),
            ("Sin transportadora", &json!(1)),
        ]
    );
    let medellin = &t["ciudades"][0];
    assert_eq!(
        (
            &medellin["ciudad"],
            &medellin["departamento"],
            &medellin["grupos"]["total"]
        ),
        (&json!("MEDELLIN"), &json!("ANTIOQUIA"), &json!(4))
    );
    assert!(medellin["municipio_id"].is_i64(), "reconocida: {medellin:?}");
    assert_eq!(t["ciudades"].as_array().unwrap().len(), 4);
    // Los estados de los dos países con el mismo nombre van juntos.
    assert_eq!(
        t["estados"][0],
        json!({ "estado": "ENTREGADO", "grupo": "entregado", "pedidos": 3 })
    );
    assert_eq!(
        t["estados"][1],
        json!({ "estado": "PENDIENTE CONFIRMACION", "grupo": "pendiente_confirmacion", "pedidos": 2 })
    );

    // CLI-03 · Duplicados: los pedidos de más de cada cliente (por su celular), el de primer pedido más reciente
    // primero y sus pedidos del más viejo al más nuevo.
    let d = &t["duplicados"];
    assert_eq!(
        (&d["pedidos"], &d["clientes"], &d["sin_telefono"]),
        (&json!(3), &json!(2), &json!(1))
    );
    let lista: Vec<(Value, Vec<i64>)> = d["lista"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["ciudad"].clone(),
                c["pedidos"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p["id_externo"].as_i64().unwrap())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        lista,
        [
            (json!("CALI"), vec![8002, 8004]),
            (json!("MEDELLIN"), vec![8001, 8003, 8005]),
        ]
    );
    let primero = &d["lista"][1]["pedidos"][0];
    assert_eq!(
        (
            &primero["fecha_hora"],
            &primero["estado"],
            &primero["grupo"],
            &primero["productos"]
        ),
        (
            &json!("2026-11-28 10:00"),
            &json!("PENDIENTE CONFIRMACION"),
            &json!("pendiente_confirmacion"),
            &json!("2 x Crema facial")
        )
    );
    assert!(
        !d.to_string().contains("Laura"),
        "los duplicados no traen datos personales"
    );

    // Sin `ver_valores`, el valor entregado no sale; sin `ver_pedidos`, el tablero tampoco.
    let lector = con_permisos(&e, &a, "lector", &["ver_pedidos"]).await;
    let t = get(
        &e,
        "/api/v1/tablero/periodo?desde=2026-11-28&hasta=2026-12-02",
        &lector,
    )
    .await;
    assert_eq!(t["valor_entregado"], Value::Null);
    assert_eq!(t["total"]["total"], 7);
    let otro = con_permisos(&e, &a, "otro", &["ver_valores", "ver_desempeno"]).await;
    for ruta in ["/api/v1/tablero/ahora", "/api/v1/tablero/periodo"] {
        let r = e.pedir(Method::GET, ruta, None, Some(&otro)).await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::FORBIDDEN, "sin_permiso"),
            "{ruta}"
        );
    }

    // Periodos que no se entienden.
    for consulta in [
        "desde=2026-12-05&hasta=2026-12-01",
        "desde=2024-01-01&hasta=2026-12-02",
        "desde=ayer",
    ] {
        let r = e
            .pedir(
                Method::GET,
                &format!("/api/v1/tablero/periodo?{consulta}"),
                None,
                Some(&a),
            )
            .await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos"),
            "{consulta}"
        );
    }
    // Sin fechas, hoy.
    let t = get(&e, "/api/v1/tablero/periodo", &a).await;
    assert_eq!((&t["desde"], &t["hasta"]), (&t["hoy"], &t["hoy"]));
    e.terminar().await;
}

/// Una gestión escrita directamente en la base (con el rol dueño), a una hora del día de la empresa.
#[allow(clippy::too_many_arguments)]
async fn gestion(
    e: &Entorno,
    empresa: i64,
    pedido: i64,
    quien: &Persona,
    resultado: &str,
    dia: Date,
    hora: Time,
    anulada: bool,
) {
    let registrada_en = bogota()
        .to_ambiguous_timestamp(dia.to_datetime(hora))
        .compatible()
        .unwrap();
    let programada = (resultado == "programado").then(|| dia.tomorrow().unwrap());
    sqlx::query(
        "INSERT INTO gestion.gestion (empresa_id, pedido_id, resultado, usuario_id, registrada_en, fecha_operacion, \
             hora_operacion, programada_para, anulada_en, anulada_por) \
         VALUES ($1, $2, $3::gestion.resultado, $4, $5::timestamptz, $6::date, $7::time, $8::date, \
                 CASE WHEN $9 THEN $5::timestamptz END, CASE WHEN $9 THEN $4 END)",
    )
    .bind(empresa)
    .bind(pedido)
    .bind(resultado)
    .bind(quien.id)
    .bind(registrada_en.to_string())
    .bind(dia.to_string())
    .bind(hora.to_string())
    .bind(programada.map(|d| d.to_string()))
    .bind(anulada)
    .execute(&e.base.propietario)
    .await
    .unwrap();
}

/// Las cifras sin las franjas.
fn cifras(c: &Value) -> (u64, u64, u64, u64) {
    let n = |k: &str| c[k].as_u64().unwrap();
    (n("gestionados"), n("confirmados"), n("cancelados"), n("total"))
}

#[tokio::test]
async fn el_desempeno_cuenta_el_resultado_que_gana_por_pedido() {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Tienda A", "dueno").await;
    let empresa = admin.empresa.unwrap();
    let perfil = e.perfil_confirmador(&admin).await;
    let uno = e.invitar(&admin, "conf.uno", "confirmador", Some(perfil)).await;
    let dos = e.invitar(&admin, "conf.dos", "confirmador", Some(perfil)).await;
    let fuente = e.fuente(empresa, "Cuenta A").await;
    let numeros = [8101, 8102, 8103, 8104, 8105, 8106];
    e.registrar(&fuente, &numeros.map(pedido_recibido)).await;
    let mut ids = Vec::new();
    for n in numeros {
        ids.push(e.id_del_pedido(n, &admin).await);
    }
    let [x, y, z, w, ..] = ids[..] else { unreachable!() };

    let ahora = bogota().to_datetime(Timestamp::now());
    let hoy = ahora.date();
    let ayer = hoy.yesterday().unwrap();
    // Hoy: X tiene un aviso y un confirmado de Uno y un cancelado de Dos; Y, un aviso de Uno (su confirmado se
    // anuló) y una gestión de novedades (no cuenta).
    gestion(&e, empresa, x, &uno, "aviso_1", hoy, time(9, 0, 0, 0), false).await;
    gestion(&e, empresa, x, &uno, "confirmado", hoy, time(13, 0, 0, 0), false).await;
    gestion(&e, empresa, x, &dos, "cancelado", hoy, time(10, 0, 0, 0), false).await;
    gestion(&e, empresa, y, &uno, "aviso_2", hoy, time(19, 0, 0, 0), false).await;
    gestion(&e, empresa, y, &uno, "confirmado", hoy, time(8, 0, 0, 0), true).await;
    sqlx::query(
        "INSERT INTO gestion.gestion (empresa_id, pedido_id, proceso, resultado, usuario_id, fecha_operacion, hora_operacion) \
         VALUES ($1, $2, 'novedad', 'contactado', $3, $4::date, '11:00')",
    )
    .bind(empresa)
    .bind(y)
    .bind(uno.id)
    .bind(hoy.to_string())
    .execute(&e.base.propietario)
    .await
    .unwrap();
    // Ayer: Dos confirmó Z a las 00:00 y canceló W a las 23:59:30 (después de avisarle).
    gestion(&e, empresa, z, &dos, "confirmado", ayer, time(0, 0, 0, 0), false).await;
    gestion(&e, empresa, w, &dos, "aviso_1", ayer, time(23, 0, 0, 0), false).await;
    gestion(
        &e,
        empresa,
        w,
        &dos,
        "cancelado",
        ayer,
        time(23, 59, 30, 0),
        false,
    )
    .await;
    // Dos salidas de pendiente hoy que nadie marcó.
    e.registrar(
        &fuente,
        &[
            PedidoRecibido {
                estado: "EN BODEGA DROPI".into(),
                ..pedido_recibido(8105)
            },
            PedidoRecibido {
                estado: "CANCELADO".into(),
                ..pedido_recibido(8106)
            },
        ],
    )
    .await;

    let d = get(&e, "/api/v1/desempeno/hoy", &admin).await;
    assert_eq!(d["hoy"], hoy.to_string());
    // Quienes confirman, por nombre.
    let personas: Vec<&Value> = d["personas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["id"])
        .collect();
    assert_eq!(personas, [&json!(dos.id), &json!(uno.id)]);

    // El equipo: X cuenta una vez, como confirmado (gana sobre el cancelado y el aviso), en la franja de las 13:00.
    // Lo de ayer no cuenta en el recuadro de hoy.
    let equipo = &d["equipo"];
    assert_eq!(cifras(equipo), (1, 1, 0, 2));
    let franjas: Vec<(u64, u64, u64, u64)> =
        equipo["franjas"].as_array().unwrap().iter().map(cifras).collect();
    assert_eq!(franjas, [(0, 0, 0, 0), (0, 1, 0, 1), (1, 0, 0, 1)]);
    // Cada persona, con su resultado que gana.
    let dos_hoy = &d["por_persona"][0]["hoy"];
    assert_eq!(d["por_persona"][0]["usuario_id"], dos.id);
    assert_eq!(cifras(dos_hoy), (0, 0, 1, 1));
    assert_eq!(
        cifras(&dos_hoy["franjas"][0]),
        (0, 0, 1, 1),
        "canceló a las 10:00"
    );
    assert_eq!(cifras(&d["por_persona"][1]["hoy"]), (1, 1, 0, 2));

    // Día por día, del más nuevo al más viejo, con lo que nadie marcó.
    let p = get(&e, &format!("/api/v1/desempeno?desde={ayer}&hasta={hoy}"), &admin).await;
    let dias = p["dias"].as_array().unwrap();
    assert_eq!(
        (&dias[0]["fecha"], &dias[1]["fecha"]),
        (&json!(hoy.to_string()), &json!(ayer.to_string()))
    );
    assert_eq!(cifras(&dias[0]["equipo"]), (1, 1, 0, 2));
    assert_eq!(
        dias[0]["sin_marcar"],
        json!({ "confirmados": 1, "cancelados": 1 })
    );
    let por_persona: Vec<(Value, (u64, u64, u64, u64))> = dias[0]["por_persona"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["usuario_id"].clone(), cifras(c)))
        .collect();
    assert_eq!(
        por_persona,
        [(json!(dos.id), (0, 0, 1, 1)), (json!(uno.id), (1, 1, 0, 2))]
    );
    assert_eq!(cifras(&dias[1]["equipo"]), (0, 1, 1, 2));
    assert_eq!(
        dias[1]["sin_marcar"],
        json!({ "confirmados": 0, "cancelados": 0 })
    );
    assert_eq!(
        dias[1]["por_persona"].as_array().unwrap().len(),
        1,
        "solo Dos hizo algo ayer"
    );

    // Por omisión, los últimos 7 días; hasta 120 días antes del último.
    let p = get(&e, "/api/v1/desempeno", &admin).await;
    assert_eq!(p["dias"].as_array().unwrap().len(), 7);
    assert_eq!(p["desde"], (hoy - 6.days()).to_string());
    let p = get(
        &e,
        &format!("/api/v1/desempeno?desde=2020-01-01&hasta={hoy}"),
        &admin,
    )
    .await;
    assert_eq!(p["desde"], (hoy - 120.days()).to_string());
    assert_eq!(p["dias"].as_array().unwrap().len(), 121);

    // Pide `ver_desempeno` (el perfil Confirmador no lo trae).
    for ruta in ["/api/v1/desempeno/hoy", "/api/v1/desempeno"] {
        let r = e.pedir(Method::GET, ruta, None, Some(&uno)).await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::FORBIDDEN, "sin_permiso"),
            "{ruta}"
        );
    }
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/desempeno?desde={hoy}&hasta={ayer}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY);
    e.terminar().await;
}
