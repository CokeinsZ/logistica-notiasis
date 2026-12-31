//! El reporte del periodo y los costos del mes (fase 14, CAJ-01 a CAJ-06) con PostgreSQL real, el rol `notiasis_app`
//! (RLS) y la API completa, con un caso armado a mano: los costos por tienda con su versión y su auditoría; la
//! proyección y la caja, con los mismos pedidos y el mismo dinero del tablero y de la logística; el dinero solo con
//! `ver_valores`; el Excel con lo de la pantalla; y los mismos números después del borrado mensual.

#![allow(clippy::unwrap_used)]

mod comun;

use std::path::Path;

use app::borrado::borrar_empresa;
use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, carpeta_de_archivos, pedido_recibido};
use jiff::civil::date;
use nucleo::IdEmpresa;
use pedidos::api::{Fuente, LineaRecibida, PedidoRecibido};
use serde_json::{Value, json};

/// Un pedido de 100.000 con 20.000 de flete y un producto de 50.000: deja 30.000.
fn pedido(id: i64, dia: &str, estado: &str) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: format!("{dia}T15:00:00Z").parse().unwrap(),
        estado: estado.into(),
        total: 100_000,
        flete: 20_000,
        lineas: vec![LineaRecibida {
            producto_id_externo: Some(555),
            nombre: "Crema facial".into(),
            cantidad: 1,
            costo: Some(50_000),
            costo_del_pedido: false,
        }],
        ..pedido_recibido(id)
    }
}

struct Caso {
    e: Entorno,
    dueno: Persona,
    empresa: i64,
    colombia: Fuente,
    guatemala: i64,
}

/// Septiembre de 2026 en la cuenta de Colombia: 2 pendientes, 2 cancelados, 2 en camino, 5 entregados y 1 devuelto; y
/// una cuenta de Guatemala sin pedidos.
async fn caso() -> Caso {
    let e = Entorno::nuevo().await;
    let dueno = e.empresa_con_propietario("Reportes", "dueno").await;
    let empresa = dueno.empresa.unwrap();
    let colombia = e.fuente(empresa, "Cuenta Colombia").await;
    let mut c = e.como_sistema(empresa).await;
    let guatemala = pedidos::api::crear_fuente(&mut c, IdEmpresa::nuevo(empresa), "Cuenta Guatemala", "GT")
        .await
        .unwrap();
    c.confirmar().await.unwrap();
    let mut pedidos = Vec::new();
    for (estado, n) in [
        ("PENDIENTE CONFIRMACION", 2),
        ("CANCELADO", 2),
        ("EN TRANSITO", 2),
        ("ENTREGADO", 5),
        ("DEVOLUCION", 1),
    ] {
        for _ in 0..n {
            let id = 7001 + i64::try_from(pedidos.len()).unwrap();
            let dia = if id % 2 == 0 { "2026-09-10" } else { "2026-09-20" };
            pedidos.push(pedido(id, dia, estado));
        }
    }
    e.registrar(&colombia, &pedidos).await;
    Caso {
        e,
        dueno,
        empresa,
        colombia,
        guatemala,
    }
}

impl Caso {
    async fn get(&self, ruta: &str, quien: &Persona) -> Value {
        let r = self.e.pedir(Method::GET, ruta, None, Some(quien)).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
        r.cuerpo
    }

    async fn guardar(&self, cuerpo: Value, quien: &Persona) -> (StatusCode, Value) {
        let r = self
            .e
            .pedir(Method::PUT, "/api/v1/costos-del-mes", Some(cuerpo), Some(quien))
            .await;
        (r.estado, r.cuerpo)
    }

    /// Los costos de septiembre de Colombia: 300.000 administrativos y 600.000 de publicidad.
    async fn con_costos(self) -> Self {
        let (estado, cuerpo) = self
            .guardar(
                json!({ "tienda_id": self.colombia.id, "mes": "2026-09", "administrativos": 300_000,
                        "publicidad": 600_000 }),
                &self.dueno,
            )
            .await;
        assert_eq!(estado, StatusCode::OK, "{cuerpo:?}");
        self
    }

    async fn con_permisos(&self, permisos: Value) -> Persona {
        let quien = self.e.invitar(&self.dueno, "lector", "confirmador", None).await;
        let r = self
            .e
            .pedir(
                Method::PUT,
                &format!("/api/v1/miembros/{}/permisos", quien.id),
                Some(json!({ "permisos": permisos })),
                Some(&self.dueno),
            )
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        quien
    }
}

const SEPTIEMBRE: &str = "desde=2026-09-01&hasta=2026-09-30";

#[tokio::test]
async fn los_costos_del_mes_se_escriben_por_tienda_con_su_version_y_quedan_en_la_auditoria() {
    let c = caso().await;
    let mes = c.get("/api/v1/costos-del-mes?mes=2026-09", &c.dueno).await;
    assert_eq!(mes["mes"], "2026-09");
    assert_eq!(
        mes["tiendas"],
        json!([
            { "tienda_id": c.colombia.id, "tienda": "Cuenta Colombia", "moneda": "COP", "administrativos": null,
              "publicidad": null, "version": null, "valor_creado": 1_200_000 },
            { "tienda_id": c.guatemala, "tienda": "Cuenta Guatemala", "moneda": "GTQ", "administrativos": null,
              "publicidad": null, "version": null, "valor_creado": 0 },
        ])
    );

    let costos = |version: Value, publicidad: i64| {
        json!({ "tienda_id": c.colombia.id, "mes": "2026-09", "administrativos": 300_000, "publicidad": publicidad,
                "version": version })
    };
    let (estado, guardado) = c.guardar(costos(Value::Null, 600_000), &c.dueno).await;
    assert_eq!((estado, &guardado["version"]), (StatusCode::OK, &json!(1)));
    let (estado, otra_vez) = c.guardar(costos(Value::Null, 1), &c.dueno).await;
    assert_eq!(
        (estado, &otra_vez["codigo"]),
        (StatusCode::CONFLICT, &json!("registro_cambiado")),
        "otra persona ya los había escrito"
    );
    let (estado, guardado) = c.guardar(costos(json!(1), 700_000), &c.dueno).await;
    assert_eq!((estado, &guardado["version"]), (StatusCode::OK, &json!(2)));
    let (estado, _) = c.guardar(costos(json!(1), 1), &c.dueno).await;
    assert_eq!(estado, StatusCode::CONFLICT);
    let mes = c.get("/api/v1/costos-del-mes?mes=2026-09", &c.dueno).await;
    assert_eq!(mes["tiendas"][0]["publicidad"], 700_000);

    let registros: Vec<(Option<Value>, Option<Value>)> = sqlx::query_as(
        "SELECT antes, despues FROM auditoria.registro \
         WHERE empresa_id = $1 AND accion = 'costos_del_mes.guardados' ORDER BY id",
    )
    .bind(c.empresa)
    .fetch_all(&c.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(registros.len(), 2, "solo lo que se guardó");
    assert_eq!(registros[1].0.as_ref().unwrap()["publicidad"], 600_000);
    assert_eq!(registros[1].1.as_ref().unwrap()["publicidad"], 700_000);

    // Una tienda que no es suya, un mes que no empieza, un valor negativo y un mes mal escrito.
    for (cambio, valor, esperado) in [
        ("tienda_id", json!(999_999), StatusCode::NOT_FOUND),
        ("mes", json!("2999-01"), StatusCode::UNPROCESSABLE_ENTITY),
        ("mes", json!("septiembre"), StatusCode::UNPROCESSABLE_ENTITY),
        ("administrativos", json!(-1), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let mut cuerpo = costos(json!(2), 1);
        cuerpo[cambio] = valor;
        let (estado, r) = c.guardar(cuerpo, &c.dueno).await;
        assert_eq!(estado, esperado, "{cambio}: {r:?}");
    }

    // Solo administradores.
    let lector = c
        .con_permisos(json!(["ver_pedidos", "ver_valores", "exportar"]))
        .await;
    let (estado, _) = c.guardar(costos(json!(2), 1), &lector).await;
    assert_eq!(estado, StatusCode::FORBIDDEN);
    let r =
        c.e.pedir(Method::GET, "/api/v1/costos-del-mes", None, Some(&lector))
            .await;
    assert_eq!(r.estado, StatusCode::FORBIDDEN);
    c.e.terminar().await;
}

#[tokio::test]
async fn el_reporte_cuadra_con_el_tablero_y_la_logistica_y_proyecta_lo_que_falta() {
    let c = caso().await.con_costos().await;
    let ruta = format!("/api/v1/reporte?{SEPTIEMBRE}&confirmacion=50&devolucion=25");
    let r = c.get(&ruta, &c.dueno).await;
    let tablero = c
        .get(&format!("/api/v1/tablero/periodo?{SEPTIEMBRE}"), &c.dueno)
        .await;
    assert_eq!((&r["total"], &r["dias"]), (&tablero["total"], &tablero["dias"]));
    assert_eq!(r["dinero"].as_array().unwrap().len(), 1);
    let d = &r["dinero"][0];
    assert_eq!(d["periodo"], tablero["dinero"][0]);
    assert_eq!(d["real"], json!({ "confirmacion": 80.0, "devolucion": 16.7 }));
    assert_eq!(d["esperado"], json!({ "confirmacion": 50.0, "devolucion": 25.0 }));
    // El 25 % de 8 confirmados son 2 devueltos; ya hay 1: de los 2 en curso se devuelve 1. De los 2 pendientes se
    // confirma 1, y de ese se devolvería una cuarta parte.
    assert_eq!(
        d["proyeccion"],
        json!({
            "confirmaciones": { "pedidos": 1, "valor": 100_000 },
            "entregas": { "pedidos": 2, "valor": 175_000 },
            "devoluciones": { "pedidos": 1, "valor": 125_000 },
            "ganancia": 52_500, "fletes": 25_000, "utilidad": 27_500, "sin_ganancia": 0
        })
    );
    assert_eq!(
        d["caja"],
        json!({
            "ingreso": 150_000, "devoluciones_cobradas": 20_000, "administrativos": 300_000, "publicidad": 600_000,
            "utilidad_recibida": -770_000, "recibida_sobre_la_inversion": -85.6,
            "utilidad_proyectada": -742_500, "proyectada_sobre_la_inversion": -82.5, "entregados_sin_ganancia": 0
        })
    );
    assert_eq!(d["meses_sin_costos"], json!([]));

    // Lo mismo que dice la logística de esos pedidos, y el valor con el que se simula un producto.
    let detalle = c
        .get(
            &format!("/api/v1/logistica/producto?{SEPTIEMBRE}&producto=555"),
            &c.dueno,
        )
        .await;
    let t = &detalle["total"];
    assert_eq!(t["ganancia_de_entregados"], d["caja"]["ingreso"]);
    assert_eq!(t["devoluciones_cobradas"], d["caja"]["devoluciones_cobradas"]);
    assert_eq!(t["valor"], d["periodo"]["valor"]["confirmados"]);
    assert_eq!(t["fletes_en_curso"], d["sin_terminar"]["en_curso"]["fletes"]);
    assert_eq!(t["ganancia_en_curso"], d["sin_terminar"]["en_curso"]["ganancia"]);

    // A 10 días de los 30 de septiembre les toca un tercio de los costos.
    let r = c
        .get("/api/v1/reporte?desde=2026-09-11&hasta=2026-09-20", &c.dueno)
        .await;
    let caja = &r["dinero"][0]["caja"];
    assert_eq!(
        (&caja["administrativos"], &caja["publicidad"]),
        (&json!(100_000), &json!(200_000))
    );
    // De octubre nadie ha escrito los costos.
    let r = c
        .get("/api/v1/reporte?desde=2026-09-01&hasta=2026-10-31", &c.dueno)
        .await;
    assert_eq!(r["dinero"][0]["meses_sin_costos"], json!(["2026-10"]));

    // Con la tienda de Guatemala de trabajo, nada de Colombia.
    let r =
        c.e.pedir_en_tienda(Method::GET, &ruta, None, &c.dueno, &c.guatemala.to_string())
            .await;
    assert_eq!(r.cuerpo["tienda"], "Cuenta Guatemala");
    assert_eq!(
        (&r.cuerpo["total"]["total"], &r.cuerpo["dinero"]),
        (&json!(0), &json!([]))
    );

    for malo in [
        "confirmacion=101",
        "devolucion=-1",
        "desde=2026-09-30&hasta=2026-09-01",
    ] {
        let r =
            c.e.pedir(
                Method::GET,
                &format!("/api/v1/reporte?{malo}"),
                None,
                Some(&c.dueno),
            )
            .await;
        assert_eq!(
            r.estado,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{malo}: {:?}",
            r.cuerpo
        );
    }
    c.e.terminar().await;
}

#[tokio::test]
async fn sin_permisos_el_reporte_no_trae_dinero_ni_motivos_y_el_excel_pide_exportar() {
    let c = caso().await.con_costos().await;
    let ruta = format!("/api/v1/reporte?{SEPTIEMBRE}");
    let excel = format!("/api/v1/reporte/exportacion.xlsx?{SEPTIEMBRE}");
    let (estado, cabeceras, bytes) = c.e.descargar(&excel, &c.dueno).await;
    assert_eq!(estado, StatusCode::OK);
    assert!(
        cabeceras["content-disposition"]
            .to_str()
            .unwrap()
            .contains("reporte_2026-09-01_2026-09-30.xlsx")
    );
    let hojas = plataforma::libro::leer(bytes);
    let nombres: Vec<&str> = hojas.iter().map(|h| h.0.as_str()).collect();
    assert_eq!(nombres, ["Resumen", "Pedidos por día", "Cancelaciones"]);
    let recibida = hojas[0]
        .1
        .iter()
        .find(|f| f[1].starts_with("Utilidad recibida"))
        .unwrap();
    assert_eq!(recibida[4], "#-770000");

    let lector = c.con_permisos(json!(["ver_pedidos"])).await;
    let r = c.get(&ruta, &lector).await;
    assert_eq!(r["total"]["total"], 12);
    assert_eq!((&r["dinero"], &r["cancelaciones"]), (&Value::Null, &Value::Null));
    let (estado, _, _) = c.e.descargar(&excel, &lector).await;
    assert_eq!(estado, StatusCode::FORBIDDEN);
    c.e.terminar().await;
}

/// Los días en curso de la logística se miden hasta ahora: de lo borrado no hay (LOG-04), ni en cuántos se midieron.
fn sin_dias_en_curso(mut cuerpo: Value) -> Value {
    fn quitar(medidas: &mut Value) {
        let medidas = medidas.as_object_mut().unwrap();
        medidas.remove("dias_en_curso");
        medidas.remove("medidos_en_curso");
    }
    cuerpo.get_mut("total").filter(|t| t.is_object()).map(quitar);
    let filas = cuerpo.get_mut("por_transportadora").and_then(Value::as_array_mut);
    for fila in filas.into_iter().flatten() {
        quitar(&mut fila["medidas"]);
    }
    cuerpo
}

#[tokio::test]
async fn el_reporte_da_lo_mismo_despues_del_borrado_mensual() {
    let c = caso().await.con_costos().await;
    let rutas = [
        format!("/api/v1/reporte?{SEPTIEMBRE}&confirmacion=50&devolucion=25"),
        "/api/v1/costos-del-mes?mes=2026-09".to_owned(),
        format!("/api/v1/logistica/producto?{SEPTIEMBRE}&producto=555"),
    ];
    let mut antes = Vec::new();
    for ruta in &rutas {
        antes.push(sin_dias_en_curso(c.get(ruta, &c.dueno).await));
    }
    std::fs::create_dir_all(carpeta_de_archivos()).unwrap();
    let borrado = borrar_empresa(
        &c.e.base.app,
        IdEmpresa::nuevo(c.empresa),
        date(2026, 9, 30),
        Path::new(&carpeta_de_archivos()),
        false,
    )
    .await
    .unwrap();
    assert_eq!(borrado.pedidos, 12);
    for (ruta, antes) in rutas.iter().zip(antes) {
        let despues = sin_dias_en_curso(c.get(ruta, &c.dueno).await);
        assert_eq!(despues, antes, "{ruta}");
    }
    c.e.terminar().await;
}
