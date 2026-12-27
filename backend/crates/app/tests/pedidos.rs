//! PED-01 a PED-09 · Los pedidos como los registra la sincronización y como los ven las pantallas, con
//! PostgreSQL real, el rol `notiasis_app` (RLS) y la API completa.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::civil::{Date, date};
use nucleo::IdEmpresa;
use pedidos::api::{Fuente, LineaRecibida, PedidoRecibido, Registro, Retiro};
use serde_json::{Value, json};

fn momento(texto: &str) -> jiff::Timestamp {
    texto.parse().unwrap()
}

/// Una fila de `pedidos.pedido` leída con el rol dueño (sin RLS).
#[derive(Debug, sqlx::FromRow)]
struct Guardado {
    fecha: String,
    grupo: String,
    moneda: String,
    cliente_id: Option<i64>,
    municipio_id: Option<i32>,
    transportadora_id: Option<i16>,
    direccion: String,
    resumen_productos: String,
    unidades: i32,
    retirado: bool,
    /// Texto: basta para saber si cambió.
    actualizado_en: String,
}

async fn guardado(e: &Entorno, fuente: &Fuente, id_externo: i64) -> Guardado {
    sqlx::query_as(
        "SELECT fecha_creacion::text AS fecha, grupo::text AS grupo, moneda, cliente_id, municipio_id, \
                transportadora_id, direccion, resumen_productos, unidades::int AS unidades, \
                retirado_en IS NOT NULL AS retirado, actualizado_en::text AS actualizado_en \
         FROM pedidos.pedido WHERE fuente_id = $1 AND id_externo = $2",
    )
    .bind(fuente.id)
    .bind(id_externo)
    .fetch_one(&e.base.propietario)
    .await
    .unwrap()
}

/// El historial de grupos de un pedido: (grupo, anterior, ocurrido_en, fecha).
async fn historial(
    e: &Entorno,
    fuente: &Fuente,
    id_externo: i64,
) -> Vec<(String, Option<String>, String, String)> {
    sqlx::query_as(
        "SELECT h.grupo::text, h.grupo_anterior::text, \
                to_char(h.ocurrido_en AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), h.fecha::text \
         FROM pedidos.historial_estado h JOIN pedidos.pedido p ON p.id = h.pedido_id \
         WHERE p.fuente_id = $1 AND p.id_externo = $2 ORDER BY h.ocurrido_en, h.id",
    )
    .bind(fuente.id)
    .bind(id_externo)
    .fetch_all(&e.base.propietario)
    .await
    .unwrap()
}

async fn retirar(e: &Entorno, fuente: &Fuente, dia: Date, presentes: &[i64]) -> Retiro {
    let mut c = e.como_sistema(fuente.empresa.valor()).await;
    let retiro = pedidos::api::retirar_ausentes(&mut c, fuente.empresa, fuente.id, dia, presentes)
        .await
        .unwrap();
    c.confirmar().await.unwrap();
    retiro
}

async fn id_interno(e: &Entorno, fuente: &Fuente, id_externo: i64) -> i64 {
    sqlx::query_scalar("SELECT id FROM pedidos.pedido WHERE fuente_id = $1 AND id_externo = $2")
        .bind(fuente.id)
        .bind(id_externo)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap()
}

/// Los números (en Dropi) de lo que encuentra una búsqueda, en el orden en que llegan.
async fn buscar(e: &Entorno, quien: &Persona, texto: &str) -> Vec<i64> {
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/pedidos?q={texto}"),
            None,
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{texto}: {:?}", r.cuerpo);
    r.cuerpo["pedidos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id_externo"].as_i64().unwrap())
        .collect()
}

/// Un confirmador de la empresa con solo estos permisos.
async fn confirmador(e: &Entorno, administrador: &Persona, usuario: &str, permisos: &[&str]) -> Persona {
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

// ---------------------------------------------------------------------------------------------------
// Registro (PED-01 a PED-03, PED-05 y CLI-01)
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn registrar_crea_los_nuevos_y_solo_toca_los_que_cambiaron() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta principal").await;

    // 1003 se creó a las 23:30 del 1 de diciembre en Bogotá (04:30 del 2 en UTC). 1004 llega dos veces en
    // la misma página (las páginas se solapan): vale la última.
    let mut tarde = pedido_recibido(1003);
    tarde.creado_en = momento("2026-12-02T04:30:00Z");
    let mut repetido = pedido_recibido(1004);
    repetido.direccion = "Primera dirección".into();
    let mut repetido_despues = repetido.clone();
    repetido_despues.direccion = "Dirección corregida".into();
    let mut sin_celular = pedido_recibido(1005);
    sin_celular.telefono = "12345".into();
    sin_celular.celular = None;
    let pagina = [
        pedido_recibido(1001),
        pedido_recibido(1002),
        tarde,
        repetido,
        repetido_despues,
        sin_celular,
    ];
    let registro = e.registrar(&fuente, &pagina).await;
    assert_eq!(
        registro,
        Registro {
            nuevos: 5,
            actualizados: 0,
            cambios_de_grupo: 0,
            estados_nuevos: vec!["PENDIENTE CONFIRMACION".into()],
            dinero_sin_avisar: false,
        }
    );

    let p = guardado(&e, &fuente, 1001).await;
    assert_eq!(p.fecha, "2026-12-01");
    assert_eq!(p.grupo, "pendiente_confirmacion");
    assert_eq!(p.moneda, "COP", "la moneda de la cuenta");
    assert!(
        p.municipio_id.is_some(),
        "MEDELLIN de ANTIOQUIA es Medellín del catálogo"
    );
    assert!(
        p.transportadora_id.is_some(),
        "COORDINADORA es Coordinadora del catálogo"
    );
    assert_eq!(
        (p.resumen_productos.as_str(), p.unidades),
        ("2 x Crema facial", 2)
    );
    assert_eq!(
        guardado(&e, &fuente, 1003).await.fecha,
        "2026-12-01",
        "el día es el de Bogotá"
    );
    assert_eq!(guardado(&e, &fuente, 1004).await.direccion, "Dirección corregida");

    // El cliente se reconoce por su celular con el prefijo del país: los cuatro con 3001112233 son uno.
    let cliente = p.cliente_id.unwrap();
    for id in [1002, 1003, 1004] {
        assert_eq!(guardado(&e, &fuente, id).await.cliente_id, Some(cliente));
    }
    assert_eq!(
        guardado(&e, &fuente, 1005).await.cliente_id,
        None,
        "un número que no se lee no es cliente"
    );
    let celular: String = sqlx::query_scalar("SELECT telefono FROM clientes.cliente WHERE id = $1")
        .bind(cliente)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(celular, "573001112233");

    // La misma página otra vez no cambia nada (ni la hora de actualización).
    let antes = guardado(&e, &fuente, 1002).await.actualizado_en;
    assert_eq!(e.registrar(&fuente, &pagina).await, Registro::default());
    assert_eq!(guardado(&e, &fuente, 1002).await.actualizado_en, antes);

    // Solo se actualiza el que cambió.
    let mut cambiado = pedido_recibido(1002);
    cambiado.direccion = "Carrera 7 # 8-9".into();
    let registro = e.registrar(&fuente, &[pedido_recibido(1001), cambiado]).await;
    assert_eq!((registro.nuevos, registro.actualizados), (0, 1));
    assert_ne!(guardado(&e, &fuente, 1002).await.actualizado_en, antes);
    e.terminar().await;
}

#[tokio::test]
async fn cada_cambio_de_grupo_queda_en_el_historial_con_su_hora() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta principal").await;

    // Nuevo y pendiente: está en su grupo desde que se creó.
    let mut p = pedido_recibido(2001);
    e.registrar(&fuente, &[p.clone()]).await;
    assert_eq!(
        historial(&e, &fuente, 2001).await,
        [(
            "pendiente_confirmacion".into(),
            None,
            "2026-12-01T15:00:00Z".into(),
            "2026-12-01".into()
        )]
    );

    // Cambia a un estado nuevo de otro grupo: el estado se registra con su grupo sugerido.
    p.estado = "GUIA_GENERADA".into();
    p.actualizado_en = Some(momento("2026-12-02T04:10:00Z"));
    let registro = e.registrar(&fuente, &[p.clone()]).await;
    assert_eq!((registro.actualizados, registro.cambios_de_grupo), (1, 1));
    assert_eq!(registro.estados_nuevos, ["GUIA_GENERADA"]);
    assert_eq!(guardado(&e, &fuente, 2001).await.grupo, "por_despachar");

    // Otro estado del mismo grupo: el pedido se actualiza, el historial no.
    p.estado = "EN PROCESAMIENTO".into();
    p.actualizado_en = Some(momento("2026-12-02T15:00:00Z"));
    let registro = e.registrar(&fuente, &[p.clone()]).await;
    assert_eq!((registro.actualizados, registro.cambios_de_grupo), (1, 0));

    // Sin estado: queda «(sin estado)», en su grupo.
    p.estado = "  ".into();
    p.actualizado_en = Some(momento("2026-12-02T16:00:00Z"));
    let registro = e.registrar(&fuente, &[p]).await;
    assert_eq!(registro.estados_nuevos, ["(sin estado)"]);
    assert_eq!(
        historial(&e, &fuente, 2001).await,
        [
            (
                "pendiente_confirmacion".into(),
                None,
                "2026-12-01T15:00:00Z".into(),
                "2026-12-01".into()
            ),
            (
                "por_despachar".into(),
                Some("pendiente_confirmacion".into()),
                "2026-12-02T04:10:00Z".into(),
                "2026-12-01".into()
            ),
            (
                "sin_estado".into(),
                Some("por_despachar".into()),
                "2026-12-02T16:00:00Z".into(),
                "2026-12-02".into()
            ),
        ],
        "la fecha es el día en Bogotá"
    );

    // Uno que llega ya entregado empieza su historial cuando llegó a ese estado, si el origen lo dice.
    let mut entregado = pedido_recibido(2002);
    entregado.estado = "ENTREGADO".into();
    entregado.estado_desde = Some(momento("2026-12-03T14:00:00Z"));
    entregado.actualizado_en = Some(momento("2026-12-03T14:05:00Z"));
    e.registrar(&fuente, &[entregado]).await;
    assert_eq!(
        historial(&e, &fuente, 2002).await,
        [(
            "entregado".into(),
            None,
            "2026-12-03T14:00:00Z".into(),
            "2026-12-03".into()
        )]
    );
    e.terminar().await;
}

// ---------------------------------------------------------------------------------------------------
// Grupos de los estados (PED-04)
// ---------------------------------------------------------------------------------------------------

/// El estado de la lista de `GET /estados-dropi` con ese nombre.
async fn estado_dropi(e: &Entorno, quien: &Persona, nombre: &str) -> Value {
    let r = e
        .pedir(Method::GET, "/api/v1/estados-dropi", None, Some(quien))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    r.cuerpo
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["nombre"] == nombre)
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn el_administrador_cambia_el_grupo_de_un_estado_y_sus_pedidos_lo_siguen() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta principal").await;
    let en_bodega = |id| PedidoRecibido {
        estado: "EN BODEGA DROPI".into(),
        ..pedido_recibido(id)
    };
    e.registrar(
        &fuente,
        &[en_bodega(3001), en_bodega(3002), pedido_recibido(3003)],
    )
    .await;
    let historial_antes = historial(&e, &fuente, 3001).await;

    let estado = estado_dropi(&e, &a, "EN BODEGA DROPI").await;
    assert_eq!(
        (
            &estado["pais"],
            &estado["grupo_sugerido"],
            &estado["grupo_asignado"],
            &estado["grupo"]
        ),
        (
            &json!("CO"),
            &json!("en_camino"),
            &Value::Null,
            &json!("en_camino")
        )
    );
    assert_eq!((&estado["pedidos"], &estado["version"]), (&json!(2), &json!(1)));
    let ruta = format!("/api/v1/estados-dropi/{}", estado["id"]);

    // Un confirmador, aunque tenga todos los permisos, no decide los grupos.
    let todos = [
        "gestionar_pedidos",
        "ver_pedidos",
        "ver_clientes",
        "ver_valores",
        "exportar",
        "editar_envios",
        "borrar_notas",
        "gestionar_productos",
    ];
    let c = confirmador(&e, &a, "conf.a", &todos).await;
    let r = e
        .pedir(Method::GET, "/api/v1/estados-dropi", None, Some(&c))
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));
    let cambio = json!({ "version": 1, "grupo_asignado": "por_despachar" });
    let r = e.pedir(Method::PUT, &ruta, Some(cambio.clone()), Some(&c)).await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    let r = e.pedir(Method::PUT, &ruta, Some(cambio.clone()), Some(&a)).await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        (
            &r.cuerpo["grupo_asignado"],
            &r.cuerpo["grupo"],
            &r.cuerpo["version"]
        ),
        (&json!("por_despachar"), &json!("por_despachar"), &json!(2))
    );
    for id in [3001, 3002] {
        assert_eq!(guardado(&e, &fuente, id).await.grupo, "por_despachar");
    }
    assert_eq!(
        guardado(&e, &fuente, 3003).await.grupo,
        "pendiente_confirmacion",
        "otro estado no cambia"
    );
    assert_eq!(
        historial(&e, &fuente, 3001).await,
        historial_antes,
        "no es un cambio del pedido"
    );

    // Con la versión vieja: otra persona lo cambió.
    let r = e.pedir(Method::PUT, &ruta, Some(cambio), Some(&a)).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::CONFLICT, "registro_cambiado")
    );
    let r = e
        .pedir(
            Method::PUT,
            &ruta,
            Some(json!({ "version": 2, "grupo_asignado": "otro" })),
            Some(&a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY, "{:?}", r.cuerpo);

    // Lo que llega después con ese estado entra en el grupo asignado.
    e.registrar(&fuente, &[en_bodega(3004)]).await;
    assert_eq!(guardado(&e, &fuente, 3004).await.grupo, "por_despachar");

    // Volver al sugerido.
    let r = e
        .pedir(
            Method::PUT,
            &ruta,
            Some(json!({ "version": 2, "grupo_asignado": null })),
            Some(&a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        (&r.cuerpo["grupo_asignado"], &r.cuerpo["grupo"]),
        (&Value::Null, &json!("en_camino"))
    );
    assert_eq!(guardado(&e, &fuente, 3004).await.grupo, "en_camino");

    let acciones: Vec<String> = sqlx::query_scalar(
        "SELECT accion FROM auditoria.registro WHERE empresa_id = $1 AND entidad = 'estado_externo' ORDER BY id",
    )
    .bind(a.empresa.unwrap())
    .fetch_all(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(acciones, ["estado.grupo_cambiado", "estado.grupo_cambiado"]);
    e.terminar().await;
}

// ---------------------------------------------------------------------------------------------------
// Retiro (PED-06)
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn se_retiran_los_que_desaparecen_del_origen_si_llego_al_menos_el_70_por_ciento() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let empresa = a.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta principal").await;
    let otra_cuenta = e.fuente(empresa, "Cuenta secundaria").await;
    let dia = date(2026, 12, 1);
    let diez: Vec<PedidoRecibido> = (4001..=4010).map(pedido_recibido).collect();
    e.registrar(&fuente, &diez).await;
    e.registrar(&otra_cuenta, &[pedido_recibido(4009)]).await;

    // De los 10 del día, el origen trajo 7 (con uno repetido): se retiran los otros 3.
    let presentes = [4001, 4002, 4003, 4004, 4005, 4006, 4007, 4007];
    assert_eq!(
        retirar(&e, &fuente, dia, &presentes).await,
        Retiro {
            guardados: 10,
            retirados: 3
        }
    );
    assert!(guardado(&e, &fuente, 4009).await.retirado);
    assert!(
        !guardado(&e, &otra_cuenta, 4009).await.retirado,
        "solo los de esa cuenta"
    );
    assert!(!guardado(&e, &fuente, 4001).await.retirado);

    // Un retirado no sale en las búsquedas; su ficha sí lo muestra.
    assert_eq!(buscar(&e, &a, "4009").await, [4009], "el de la otra cuenta");
    let ficha = e
        .pedir(
            Method::GET,
            &format!("/api/v1/pedidos/{}", id_interno(&e, &fuente, 4009).await),
            None,
            Some(&a),
        )
        .await;
    assert_eq!(ficha.cuerpo["retirado"], true);

    // Con menos del 70 % de lo guardado no se retira nada (la respuesta pudo venir incompleta).
    assert_eq!(
        retirar(&e, &fuente, dia, &[4001, 4002, 4003, 4004]).await,
        Retiro {
            guardados: 7,
            retirados: 0
        }
    );
    assert_eq!(
        retirar(&e, &fuente, dia, &[]).await.retirados,
        0,
        "un día vacío nunca retira"
    );
    assert_eq!(
        retirar(&e, &fuente, date(2026, 12, 2), &[4001]).await,
        Retiro {
            guardados: 0,
            retirados: 0
        },
        "solo cuenta el día pedido"
    );

    // Un retirado que vuelve a llegar deja de estar retirado.
    let registro = e.registrar(&fuente, &[pedido_recibido(4009)]).await;
    assert_eq!(registro.actualizados, 1);
    assert!(!guardado(&e, &fuente, 4009).await.retirado);

    let mut c = e.como_sistema(empresa).await;
    let por_dia = pedidos::api::guardados_por_dia(&mut c, IdEmpresa::nuevo(empresa), fuente.id, dia, dia)
        .await
        .unwrap();
    c.confirmar().await.unwrap();
    assert_eq!(por_dia.get(&dia), Some(&8));
    e.terminar().await;
}

#[tokio::test]
async fn los_ausentes_se_consultan_por_estado_y_se_retiran_uno_por_uno() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let empresa = a.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta principal").await;
    let otra_cuenta = e.fuente(empresa, "Cuenta secundaria").await;
    let dia = date(2026, 12, 1);
    let mut pedidos: Vec<PedidoRecibido> = (5001..=5004).map(pedido_recibido).collect();
    pedidos[3].estado = "PENDIENTE".into();
    e.registrar(&fuente, &pedidos).await;
    e.registrar(&otra_cuenta, &[pedido_recibido(5002)]).await;
    let ausentes = |estado: Option<&'static str>, presentes: &'static [i64]| {
        let e = &e;
        let fuente = &fuente;
        async move {
            let mut c = e.como_sistema(empresa).await;
            let ids =
                pedidos::api::ausentes(&mut c, fuente.empresa, fuente.id, (dia, dia), estado, presentes)
                    .await
                    .unwrap();
            c.confirmar().await.unwrap();
            ids
        }
    };

    // De los guardados del día, los que no están en la lista; con estado, solo los de ese estado.
    assert_eq!(ausentes(None, &[5001]).await, [5002, 5003, 5004]);
    assert_eq!(
        ausentes(Some("pendiente confirmacion"), &[5001]).await,
        [5002, 5003],
        "el estado se compara normalizado"
    );

    // Retirar uno por uno: solo los de esa cuenta y sin la regla del 70 %; los ya retirados no cuentan.
    let mut c = e.como_sistema(empresa).await;
    let empresa_id = IdEmpresa::nuevo(empresa);
    assert_eq!(
        pedidos::api::retirar(&mut c, empresa_id, fuente.id, &[5002, 9999])
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        pedidos::api::retirar(&mut c, empresa_id, fuente.id, &[5002])
            .await
            .unwrap(),
        0
    );
    c.confirmar().await.unwrap();
    assert!(guardado(&e, &fuente, 5002).await.retirado);
    assert!(!guardado(&e, &otra_cuenta, 5002).await.retirado);
    assert_eq!(
        ausentes(None, &[5001]).await,
        [5003, 5004],
        "un retirado ya no falta"
    );
    e.terminar().await;
}

// ---------------------------------------------------------------------------------------------------
// Búsqueda y ficha (PED-07)
// ---------------------------------------------------------------------------------------------------

#[tokio::test]
async fn se_busca_por_numero_celular_nombre_producto_ciudad_y_guia_solo_en_la_empresa() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let b = e.empresa_con_propietario("Tienda B", "beto").await;
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta principal").await;
    let fuente_b = e.fuente(b.empresa.unwrap(), "Cuenta B").await;

    let laura = pedido_recibido(5001);
    let pedro = PedidoRecibido {
        creado_en: momento("2026-12-02T15:00:00Z"),
        nombre_cliente: "Pedro Ruiz".into(),
        telefono: "+57 315 999 8877".into(),
        celular: None,
        departamento: "VALLE DEL CAUCA".into(),
        ciudad: "CALI".into(),
        guia: Some("GU777123".into()),
        lineas: vec![LineaRecibida {
            producto_id_externo: None,
            nombre: "Jabón de avena".into(),
            cantidad: 1,
            costo: None,
            costo_del_pedido: false,
        }],
        ..pedido_recibido(5002)
    };
    e.registrar(&fuente, &[laura, pedro]).await;
    e.registrar(&fuente_b, &[pedido_recibido(9001)]).await;

    assert_eq!(buscar(&e, &a, "5001").await, [5001], "por número");
    assert_eq!(buscar(&e, &a, "1112233").await, [5001], "por celular");
    assert_eq!(buscar(&e, &a, "9998877").await, [5002], "por celular con prefijo");
    assert_eq!(
        buscar(&e, &a, "GOMEZ").await,
        [5001],
        "por nombre, sin tildes ni mayúsculas"
    );
    assert_eq!(buscar(&e, &a, "jabon").await, [5002], "por producto");
    assert_eq!(buscar(&e, &a, "cali").await, [5002], "por ciudad");
    assert_eq!(buscar(&e, &a, "777123").await, [5002], "por guía");
    assert_eq!(
        buscar(&e, &a, "%25%25%25").await,
        Vec::<i64>::new(),
        "el % no es comodín"
    );
    assert_eq!(
        buscar(&e, &a, "Tienda").await,
        Vec::<i64>::new(),
        "la tienda no se busca"
    );
    assert_eq!(buscar(&e, &b, "laura").await, [9001], "B solo ve lo suyo");

    assert_eq!(buscar(&e, &a, "laura%20gomez").await, [5001]);
    assert_eq!(
        buscar(&e, &a, "500").await,
        [5002, 5001],
        "del más nuevo al más viejo"
    );

    let r = e.pedir(Method::GET, "/api/v1/pedidos?q=ab", None, Some(&a)).await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );

    // Quien solo ve pedidos no ve los datos del cliente ni los valores.
    let solo_pedidos = confirmador(&e, &a, "conf.a", &["ver_pedidos"]).await;
    let r = e
        .pedir(Method::GET, "/api/v1/pedidos?q=laura", None, Some(&solo_pedidos))
        .await;
    let pedido = &r.cuerpo["pedidos"][0];
    assert_eq!(
        (&pedido["cliente"], &pedido["valores"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(pedido["productos"], "2 x Crema facial");
    let r = e
        .pedir(Method::GET, "/api/v1/pedidos?q=laura", None, Some(&a))
        .await;
    let pedido = &r.cuerpo["pedidos"][0];
    assert_eq!(pedido["cliente"]["nombre"], "Laura Gómez");
    assert_eq!(
        pedido["valores"],
        json!({ "moneda": "COP", "total": 99000, "flete": 0 })
    );
    assert_eq!(r.cuerpo["hay_mas"], false);

    // La ficha: líneas, historial y cuenta; la de otra empresa no existe.
    let id = id_interno(&e, &fuente, 5001).await;
    let r = e
        .pedir(Method::GET, &format!("/api/v1/pedidos/{id}"), None, Some(&a))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["pedido"]["fuente"], "Cuenta principal");
    assert_eq!(r.cuerpo["pedido"]["fecha"], "2026-12-01");
    assert_eq!(r.cuerpo["lineas"][0]["nombre"], "Crema facial");
    assert_eq!(r.cuerpo["lineas"][0]["producto"], Value::Null);
    assert_eq!(r.cuerpo["historial"][0]["grupo"], "pendiente_confirmacion");
    let r = e
        .pedir(Method::GET, &format!("/api/v1/pedidos/{id}"), None, Some(&b))
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::NOT_FOUND, "pedido_no_encontrado")
    );
    e.terminar().await;
}

// ---------------------------------------------------------------------------------------------------
// Catálogo (PED-08 y PED-09)
// ---------------------------------------------------------------------------------------------------

/// Un pedido con una sola línea, creado a esa hora (UTC) del 1 de diciembre.
fn con_linea(id: i64, hora: i8, producto_id_externo: Option<i64>, nombre: &str) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: momento(&format!("2026-12-01T{hora:02}:00:00Z")),
        lineas: vec![LineaRecibida {
            producto_id_externo,
            nombre: nombre.into(),
            cantidad: 1,
            costo: None,
            costo_del_pedido: false,
        }],
        ..pedido_recibido(id)
    }
}

/// El producto del catálogo de la primera línea de un pedido.
async fn producto_de_la_linea(e: &Entorno, fuente: &Fuente, id_externo: i64) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT l.producto_id FROM pedidos.linea l JOIN pedidos.pedido p ON p.id = l.pedido_id \
         WHERE p.fuente_id = $1 AND p.id_externo = $2 AND l.posicion = 1",
    )
    .bind(fuente.id)
    .bind(id_externo)
    .fetch_one(&e.base.propietario)
    .await
    .unwrap()
}

async fn sin_catalogo(e: &Entorno, quien: &Persona) -> Vec<(Value, String, u64)> {
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/pedidos/productos-sin-catalogo",
            None,
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    r.cuerpo
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["producto_id_externo"].clone(),
                p["nombre"].as_str().unwrap().to_owned(),
                p["pedidos"].as_u64().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn registrar_un_producto_relaciona_las_lineas_que_lo_traen() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta principal").await;
    e.registrar(
        &fuente,
        &[
            con_linea(6001, 15, Some(555), "Crema facial"),
            con_linea(6002, 16, Some(555), "Crema facial x 2"),
            con_linea(6003, 17, Some(777), "Crema facial"),
            con_linea(6004, 18, None, "Jabón de avena"),
        ],
    )
    .await;

    // Agrupados por ID de Dropi (con el nombre del pedido más reciente) y, sin él, por nombre; primero los
    // de más pedidos y, entre iguales, los más recientes.
    assert_eq!(
        sin_catalogo(&e, &a).await,
        [
            (json!(555), "Crema facial x 2".into(), 2),
            (Value::Null, "Jabón de avena".into(), 1),
            (json!(777), "Crema facial".into(), 1),
        ]
    );
    let solo_pedidos = confirmador(&e, &a, "conf.a", &["ver_pedidos", "gestionar_pedidos"]).await;
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/pedidos/productos-sin-catalogo",
            None,
            Some(&solo_pedidos),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    // Registrar «Crema facial» con el ID 555: toma las que traen el 555 y la que se llama igual.
    let crema = json!({ "nombre": "Crema facial", "ids_dropi": [555], "precios": [{ "cantidad": 1, "precio": 50000 }] });
    let r = e
        .pedir(Method::POST, "/api/v1/productos", Some(crema), Some(&a))
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let crema = r.cuerpo["id"].as_i64().unwrap();
    for id in [6001, 6002, 6003] {
        assert_eq!(producto_de_la_linea(&e, &fuente, id).await, Some(crema), "{id}");
    }
    let jabon = json!({ "nombre": "JABON DE AVENA", "ids_dropi": [], "precios": [] });
    let r = e
        .pedir(Method::POST, "/api/v1/productos", Some(jabon), Some(&a))
        .await;
    let jabon = r.cuerpo["id"].as_i64().unwrap();
    assert_eq!(
        producto_de_la_linea(&e, &fuente, 6004).await,
        Some(jabon),
        "por nombre sin tildes"
    );
    assert!(sin_catalogo(&e, &a).await.is_empty());

    // La ficha muestra el producto del catálogo.
    let id = id_interno(&e, &fuente, 6001).await;
    let ficha = e
        .pedir(Method::GET, &format!("/api/v1/pedidos/{id}"), None, Some(&a))
        .await;
    assert_eq!(
        ficha.cuerpo["lineas"][0]["producto"],
        json!({ "id": crema, "nombre": "Crema facial" })
    );

    // Cambiarle el nombre suelta la que solo coincidía por nombre; las del ID siguen.
    let editado = json!({ "version": 1, "nombre": "Crema premium", "ids_dropi": [555], "precios": [{ "cantidad": 1, "precio": 50000 }] });
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/productos/{crema}"),
            Some(editado),
            Some(&a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(producto_de_la_linea(&e, &fuente, 6001).await, Some(crema));
    assert_eq!(producto_de_la_linea(&e, &fuente, 6003).await, None);
    assert_eq!(
        sin_catalogo(&e, &a).await,
        [(json!(777), "Crema facial".into(), 1)]
    );

    // Lo que llega después ya viene relacionado.
    e.registrar(&fuente, &[con_linea(6005, 19, Some(555), "Otro nombre en Dropi")])
        .await;
    assert_eq!(producto_de_la_linea(&e, &fuente, 6005).await, Some(crema));
    e.terminar().await;
}

#[tokio::test]
async fn agregar_de_una_vez_los_que_no_estan_en_el_catalogo_relaciona_sus_pedidos() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta principal").await;
    e.registrar(
        &fuente,
        &[
            con_linea(6101, 15, Some(555), "Crema facial"),
            con_linea(6102, 16, Some(555), "Crema facial x 2"),
            con_linea(6103, 17, Some(777), "Crema facial"),
            con_linea(6104, 18, None, "Jabón de avena"),
        ],
    )
    .await;
    // Como los manda la pantalla: uno por fila, con su nombre, su país y su ID.
    let lote = json!({ "productos": [
        { "nombre": "Crema facial x 2", "pais": "CO", "ids_dropi": [555] },
        { "nombre": "Jabón de avena", "pais": "CO", "ids_dropi": [] },
        { "nombre": "Crema facial", "pais": "CO", "ids_dropi": [777] },
        { "nombre": "Gorra", "pais": "CO", "ids_dropi": [555] },
    ] });
    let solo_pedidos = confirmador(&e, &a, "conf.a", &["ver_pedidos", "gestionar_pedidos"]).await;
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/productos/varios",
            Some(lote.clone()),
            Some(&solo_pedidos),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    let r = e
        .pedir(Method::POST, "/api/v1/productos/varios", Some(lote), Some(&a))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let agregados: Vec<(&str, Value, usize)> = r.cuerpo["agregados"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["nombre"].as_str().unwrap(),
                p["ids_dropi"].clone(),
                p["precios"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        agregados,
        [
            ("Crema facial x 2", json!([555]), 0),
            ("Jabón de avena", json!([]), 0),
            ("Crema facial", json!([777]), 0),
        ]
    );
    assert_eq!(
        r.cuerpo["omitidos"],
        json!([{ "nombre": "Gorra", "pais": "CO",
                 "motivo": "Estos IDs de Dropi ya son de otro producto: 555 (Crema facial x 2)." }])
    );
    let id = |i: usize| r.cuerpo["agregados"][i]["id"].as_i64();
    assert_eq!(producto_de_la_linea(&e, &fuente, 6101).await, id(0));
    assert_eq!(producto_de_la_linea(&e, &fuente, 6102).await, id(0));
    assert_eq!(producto_de_la_linea(&e, &fuente, 6103).await, id(2));
    assert_eq!(producto_de_la_linea(&e, &fuente, 6104).await, id(1));
    assert!(sin_catalogo(&e, &a).await.is_empty());
    let auditados: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auditoria.registro WHERE modulo = 'productos' AND accion = 'producto.creado' AND empresa_id = $1",
    )
    .bind(a.empresa.unwrap())
    .fetch_one(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(auditados, 3);

    // Ninguno, o más de los que caben en la lista, no es válido.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/productos/varios",
            Some(json!({ "productos": [] })),
            Some(&a),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );
    e.terminar().await;
}

// ---------------------------------------------------------------------------------------------------
// Listas (PED-10) y descargas (PED-11)
// ---------------------------------------------------------------------------------------------------

/// Una página de una lista: los números (en Dropi), el total y el cursor de la siguiente.
async fn pagina(e: &Entorno, quien: &Persona, consulta: &str) -> (Vec<i64>, Value, Option<String>) {
    let r = e
        .pedir(
            Method::GET,
            &format!("/api/v1/pedidos?{consulta}"),
            None,
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{consulta}: {:?}", r.cuerpo);
    let numeros = r.cuerpo["pedidos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id_externo"].as_i64().unwrap())
        .collect();
    assert_eq!(
        r.cuerpo["hay_mas"].as_bool().unwrap(),
        r.cuerpo["siguiente"].is_string()
    );
    let siguiente = r.cuerpo["siguiente"].as_str().map(str::to_owned);
    (numeros, r.cuerpo["total"].clone(), siguiente)
}

/// Los pedidos de las listas: 205 pendientes del 1 de diciembre (de dos en dos a la misma hora), 3 en camino del
/// 2 (uno de Pedro, con un nombre que una hoja de cálculo tomaría por fórmula) y 1 entregado del 3. B tiene uno.
async fn pedidos_de_las_listas(e: &Entorno, a: &Persona, b: &Persona) {
    let fuente = e.fuente(a.empresa.unwrap(), "Cuenta principal").await;
    let fuente_b = e.fuente(b.empresa.unwrap(), "Cuenta B").await;
    let base = momento("2026-12-01T13:00:00Z");
    let pendientes: Vec<PedidoRecibido> = (0..205_i64)
        .map(|i| PedidoRecibido {
            creado_en: base + jiff::SignedDuration::from_secs(i / 2 * 60),
            ..pedido_recibido(7001 + i)
        })
        .collect();
    for lote in pendientes.chunks(100) {
        e.registrar(&fuente, lote).await;
    }
    let en_camino = |id: i64, hora: &str| PedidoRecibido {
        creado_en: momento(&format!("2026-12-02T{hora}:00Z")),
        estado: "EN BODEGA DROPI".into(),
        ..pedido_recibido(id)
    };
    let pedro = PedidoRecibido {
        nombre_cliente: "=HYPERLINK(\"http://malo.example\",\"Pedro\")".into(),
        guia: Some("GU-7303".into()),
        notas: Some("Pedro Ruiz; entregar \"rápido\"".into()),
        ..en_camino(7303, "17:30")
    };
    let entregado = PedidoRecibido {
        creado_en: momento("2026-12-03T15:00:00Z"),
        estado: "ENTREGADO".into(),
        ..pedido_recibido(7401)
    };
    e.registrar(
        &fuente,
        &[
            en_camino(7301, "15:00"),
            en_camino(7302, "16:00"),
            pedro,
            entregado,
        ],
    )
    .await;
    e.registrar(&fuente_b, &[pedido_recibido(9001)]).await;
}

#[tokio::test]
async fn las_listas_van_por_grupos_dias_y_texto_en_paginas_y_solo_con_lo_de_la_empresa() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let b = e.empresa_con_propietario("Tienda B", "beto").await;
    pedidos_de_las_listas(&e, &a, &b).await;

    // Todos, de 100 en 100: el total en la primera página y el cursor para la siguiente.
    let (primera, total, siguiente) = pagina(&e, &a, "").await;
    assert_eq!((primera.len(), total), (100, json!(209)));
    assert_eq!(
        &primera[..4],
        [7401, 7303, 7302, 7301],
        "del más nuevo al más viejo"
    );
    // 7203 y 7204 se crearon a la misma hora: va primero el último que llegó.
    assert_eq!(&primera[4..7], [7205, 7204, 7203]);
    let (segunda, total, siguiente) = pagina(&e, &a, &format!("cursor={}", siguiente.unwrap())).await;
    assert_eq!((segunda.len(), total), (100, Value::Null));
    let (tercera, _, siguiente) = pagina(&e, &a, &format!("cursor={}", siguiente.unwrap())).await;
    assert_eq!(siguiente, None);
    let mut todos: Vec<i64> = [primera, segunda, tercera].concat();
    assert_eq!(todos.len(), 209);
    assert_eq!(*todos.last().unwrap(), 7001);
    todos.sort_unstable();
    todos.dedup();
    assert_eq!(todos.len(), 209, "ninguno se repite entre páginas");
    assert!(!todos.contains(&9001), "nada de B");

    // Por grupos y días (los dos extremos incluidos).
    let consultas: [(&str, &[i64]); 5] = [
        ("grupos=en_camino", &[7303, 7302, 7301]),
        ("grupos=entregado,en_camino&desde=2026-12-03", &[7401]),
        ("desde=2026-12-02&hasta=2026-12-03", &[7401, 7303, 7302, 7301]),
        ("grupos=cancelado", &[]),
        ("grupos=pendiente_confirmacion&q=7105", &[7105]),
    ];
    for (consulta, esperados) in consultas {
        let (numeros, total, siguiente) = pagina(&e, &a, consulta).await;
        assert_eq!(numeros, esperados, "{consulta}");
        assert_eq!(total, json!(esperados.len()), "{consulta}");
        assert_eq!(siguiente, None);
    }
    let (_, total, _) = pagina(&e, &a, "hasta=2026-12-01").await;
    assert_eq!(total, json!(205));
    let (_, total, _) = pagina(&e, &a, "grupos=pendiente_confirmacion&q=laura%20gomez").await;
    assert_eq!(
        total,
        json!(205),
        "el texto como en la búsqueda: sin tildes ni mayúsculas"
    );
    let (numeros, _, _) = pagina(&e, &a, "grupos=en_camino&q=hyperlink").await;
    assert_eq!(numeros, [7303]);
    let (numeros, _, _) = pagina(&e, &a, "grupos=en_camino&q=1112233").await;
    assert_eq!(numeros, [7303, 7302, 7301], "por celular");
    let (numeros, _, _) = pagina(&e, &a, "grupos=entregado&q=GU-7303").await;
    assert_eq!(numeros, Vec::<i64>::new(), "el texto se suma a los grupos");

    // Solo con el texto sigue siendo la búsqueda (sin total ni páginas).
    let r = e
        .pedir(Method::GET, "/api/v1/pedidos?q=7105", None, Some(&a))
        .await;
    assert_eq!(
        (&r.cuerpo["total"], &r.cuerpo["siguiente"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(r.cuerpo["pedidos"][0]["id_externo"], 7105);

    // Lo que no se entiende.
    for (consulta, campo) in [
        ("grupos=otro", "grupos"),
        ("desde=2026-13-01", "desde"),
        ("desde=2026-12-05&hasta=2026-12-01", "desde"),
        ("grupos=en_camino&q=ab", "q"),
        ("cursor=xyz", "cursor"),
    ] {
        let r = e
            .pedir(
                Method::GET,
                &format!("/api/v1/pedidos?{consulta}"),
                None,
                Some(&a),
            )
            .await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos"),
            "{consulta}"
        );
        assert_eq!(
            r.cuerpo["errores"][0]["campo"], campo,
            "{consulta}: {:?}",
            r.cuerpo
        );
    }

    // Según permiso: sin `ver_clientes` ni `ver_valores` esos datos no salen; sin ver pedidos, nada.
    let solo_pedidos = confirmador(&e, &a, "conf.a", &["ver_pedidos"]).await;
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/pedidos?grupos=en_camino",
            None,
            Some(&solo_pedidos),
        )
        .await;
    assert!(
        r.cuerpo["pedidos"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["cliente"].is_null() && p["valores"].is_null())
    );
    let sin_ver = confirmador(&e, &a, "conf.b", &["ver_clientes", "exportar"]).await;
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/pedidos?grupos=en_camino",
            None,
            Some(&sin_ver),
        )
        .await;
    assert_eq!((r.estado, r.codigo()), (StatusCode::FORBIDDEN, "sin_permiso"));

    // B solo ve lo suyo.
    let (numeros, total, _) = pagina(&e, &b, "").await;
    assert_eq!((numeros, total), (vec![9001], json!(1)));
    e.terminar().await;
}

#[tokio::test]
async fn las_descargas_salen_sin_formulas_segun_permiso_y_quedan_en_la_auditoria() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "ana").await;
    let b = e.empresa_con_propietario("Tienda B", "beto").await;
    pedidos_de_las_listas(&e, &a, &b).await;

    let (estado, cabeceras, csv) = e
        .descargar(
            "/api/v1/pedidos/exportacion.csv?grupos=en_camino&desde=2026-12-02&hasta=2026-12-02",
            &a,
        )
        .await;
    assert_eq!(estado, StatusCode::OK, "{}", String::from_utf8_lossy(&csv));
    assert_eq!(cabeceras["content-type"], "text/csv; charset=utf-8");
    assert_eq!(
        cabeceras["content-disposition"],
        "attachment; filename=\"pedidos_2026-12-02.csv\""
    );
    assert_eq!(cabeceras["cache-control"], "no-store");
    let csv = String::from_utf8(csv).unwrap();
    let lineas: Vec<&str> = csv.split("\r\n").collect();
    assert_eq!(
        lineas[0],
        "\u{feff}\"Pedido\";\"Fecha\";\"Cliente\";\"Teléfono\";\"Departamento\";\"Ciudad\";\"Dirección\";\"Producto\";\"Cantidad\";\"Valor\";\"Moneda\";\"Transportadora\";\"Guía\";\"Estado\";\"Notas\""
    );
    // 17:30 UTC son las 12:30 en Bogotá. El nombre que parece fórmula va con un apóstrofo delante.
    assert_eq!(
        lineas[1],
        "\"7303\";\"2026-12-02 12:30\";\"'=HYPERLINK(\"\"http://malo.example\"\",\"\"Pedro\"\")\";\"300 111 2233\";\"ANTIOQUIA\";\"MEDELLIN\";\"Calle 10 # 20-30\";\"2 x Crema facial\";\"2\";\"99000\";\"COP\";\"COORDINADORA\";\"GU-7303\";\"EN BODEGA DROPI\";\"Pedro Ruiz; entregar \"\"rápido\"\"\""
    );
    assert_eq!(
        lineas.len(),
        5,
        "encabezados, 3 pedidos y el final de la última línea"
    );

    let (estado, cabeceras, xlsx) = e.descargar("/api/v1/pedidos/exportacion.xlsx?q=laura", &a).await;
    assert_eq!(estado, StatusCode::OK);
    assert_eq!(
        cabeceras["content-type"],
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    assert_eq!(
        cabeceras["content-disposition"],
        "attachment; filename=\"pedidos.xlsx\""
    );
    assert_eq!(&xlsx[..4], b"PK\x03\x04");

    // La auditoría dice qué se descargó, sin el texto de la búsqueda (puede ser un nombre o un celular).
    let auditoria = e
        .pedir(Method::GET, "/api/v1/auditoria?limite=50", None, Some(&a))
        .await
        .cuerpo;
    let descargas: Vec<&Value> = auditoria
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["accion"] == "pedidos.exportados")
        .collect();
    assert_eq!(descargas.len(), 2);
    assert_eq!(
        descargas[0]["despues"],
        json!({
            "formato": "xlsx", "grupos": [], "desde": null, "hasta": null, "con_texto": true,
            "pedidos": 208, "con_datos_de_clientes": true, "con_valores": true, "tienda": null
        })
    );
    assert_eq!(descargas[1]["despues"]["pedidos"], 3);
    assert_eq!(descargas[1]["usuario_id"], a.id);

    // Sin `exportar` no se descarga; sin `ver_clientes` ni `ver_valores`, esas columnas van vacías.
    let sin_exportar = confirmador(&e, &a, "conf.a", &["ver_pedidos", "ver_clientes"]).await;
    let (estado, _, _) = e
        .descargar("/api/v1/pedidos/exportacion.csv", &sin_exportar)
        .await;
    assert_eq!(estado, StatusCode::FORBIDDEN);
    let solo_pedidos = confirmador(&e, &a, "conf.b", &["ver_pedidos", "exportar"]).await;
    let (estado, _, csv) = e
        .descargar("/api/v1/pedidos/exportacion.csv?grupos=entregado", &solo_pedidos)
        .await;
    assert_eq!(estado, StatusCode::OK);
    assert_eq!(
        String::from_utf8(csv).unwrap().split("\r\n").nth(1).unwrap(),
        "\"7401\";\"2026-12-03 10:00\";\"\";\"\";\"ANTIOQUIA\";\"MEDELLIN\";\"\";\"2 x Crema facial\";\"2\";\"\";\"\";\"COORDINADORA\";\"\";\"ENTREGADO\";\"\""
    );
    let (estado, _, cuerpo) = e
        .descargar("/api/v1/pedidos/exportacion.csv?grupos=otro", &a)
        .await;
    assert_eq!(
        estado,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        String::from_utf8_lossy(&cuerpo)
    );

    // B descarga solo lo suyo.
    let (_, _, csv) = e.descargar("/api/v1/pedidos/exportacion.csv", &b).await;
    let csv = String::from_utf8(csv).unwrap();
    assert_eq!(csv.split("\r\n").count(), 3, "encabezados, 1 pedido y el final");
    assert!(csv.contains("\"9001\""));
    e.terminar().await;
}
