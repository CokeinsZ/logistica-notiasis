//! La tienda de trabajo (17/12/2026) con PostgreSQL real, el rol `notiasis_app` (RLS) y la API completa: con
//! `X-Notiasis-Tienda`, Mi día, «Por pasar a Dropi», el reparto, la búsqueda, las listas y sus descargas, los
//! productos sin catálogo, el tablero, el desempeño y los cortes son solo de esa tienda; sin ella, de todas. Una
//! tienda mal escrita no existe; una de otra empresa no trae nada. El borrado mensual deja los reportes de cada tienda
//! con los mismos números.

#![allow(clippy::unwrap_used)]

mod comun;

use std::path::Path;

use app::borrado::borrar_empresa;
use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, carpeta_de_archivos, pedido_recibido};
use jiff::civil::date;
use nucleo::IdEmpresa;
use pedidos::api::{Fuente, PedidoRecibido};
use serde_json::{Value, json};

struct Empresa {
    e: Entorno,
    admin: Persona,
    uno: Fuente,
    dos: Fuente,
}

async fn empresa() -> Empresa {
    let e = Entorno::nuevo().await;
    let admin = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let id = admin.empresa.unwrap();
    let uno = e.fuente(id, "Tienda Uno").await;
    let dos = e.fuente(id, "Tienda Dos").await;
    Empresa { e, admin, uno, dos }
}

/// Un pedido como llega de Dropi, con otro estado.
fn en_estado(id_externo: i64, estado: &str) -> PedidoRecibido {
    PedidoRecibido {
        estado: estado.into(),
        ..pedido_recibido(id_externo)
    }
}

impl Empresa {
    /// La respuesta de pedir con una tienda de trabajo (`None`: todas).
    async fn pedir(
        &self,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
        tienda: Option<&Fuente>,
    ) -> comun::Respuesta {
        match tienda {
            Some(t) => {
                self.e
                    .pedir_en_tienda(metodo, ruta, cuerpo, &self.admin, &t.id.to_string())
                    .await
            }
            None => self.e.pedir(metodo, ruta, cuerpo, Some(&self.admin)).await,
        }
    }

    async fn get(&self, ruta: &str, tienda: Option<&Fuente>) -> Value {
        let r = self.pedir(Method::GET, ruta, None, tienda).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
        r.cuerpo
    }

    async fn pedido(&self, fuente: &Fuente, p: PedidoRecibido) -> i64 {
        let id_externo = p.id_externo;
        self.e.registrar(fuente, &[p]).await;
        self.e.id_del_pedido(id_externo, &self.admin).await
    }

    async fn gestionar(&self, pedido: i64, resultado: &str) {
        let r = self
            .pedir(
                Method::POST,
                &format!("/api/v1/pedidos/{pedido}/gestiones"),
                Some(json!({ "resultado": resultado })),
                None,
            )
            .await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    }

    /// Los pedidos de las tarjetas de Mi día del equipo, por ID.
    async fn mi_dia(&self, tienda: Option<&Fuente>) -> Vec<i64> {
        let dia = self.get("/api/v1/mi-dia", tienda).await;
        ids(&dia["tarjetas"], "pedido")
    }

    /// Cuántas filas tiene la descarga en CSV de todos los pedidos.
    async fn filas_descargadas(&self, tienda: Option<&Fuente>) -> usize {
        let id = tienda.map(|t| t.id.to_string());
        let (estado, _, bytes) = self
            .e
            .descargar_de("/api/v1/pedidos/exportacion.csv", &self.admin, id.as_deref())
            .await;
        assert_eq!(estado, StatusCode::OK);
        // Los encabezados y el final de la última línea no son pedidos.
        String::from_utf8(bytes).unwrap().split("\r\n").count() - 2
    }
}

/// Los IDs de una lista, ordenados: los de `objeto.id` o, sin objeto, los de `id`.
fn ids(lista: &Value, objeto: &str) -> Vec<i64> {
    let mut ids: Vec<i64> = lista
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x[objeto]["id"].as_i64().or_else(|| x["id"].as_i64()).unwrap())
        .collect();
    ids.sort_unstable();
    ids
}

#[tokio::test]
async fn con_una_tienda_cada_pantalla_muestra_solo_lo_suyo() {
    let a = empresa().await;
    // Tienda Uno: dos pendientes y uno entregado; Tienda Dos: un pendiente y un cancelado. Todos de Laura.
    let p1 = a.pedido(&a.uno, pedido_recibido(9001)).await;
    let p2 = a.pedido(&a.uno, pedido_recibido(9002)).await;
    a.pedido(&a.uno, en_estado(9003, "ENTREGADO")).await;
    let q1 = a.pedido(&a.dos, pedido_recibido(9101)).await;
    a.pedido(&a.dos, en_estado(9102, "CANCELADO")).await;
    let (uno, dos) = (Some(&a.uno), Some(&a.dos));

    // Las tiendas, por país y nombre: las ve cualquier miembro, aun sin permisos.
    let sin_permisos = a.e.invitar(&a.admin, "eva", "confirmador", None).await;
    let r =
        a.e.pedir(Method::GET, "/api/v1/tiendas", None, Some(&sin_permisos))
            .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        r.cuerpo,
        json!([
            { "id": a.dos.id, "nombre": "Tienda Dos", "pais": "CO" },
            { "id": a.uno.id, "nombre": "Tienda Uno", "pais": "CO" },
        ])
    );

    // Mi día y el reparto.
    assert_eq!(a.mi_dia(None).await, [p1, p2, q1]);
    assert_eq!(a.mi_dia(uno).await, [p1, p2]);
    assert_eq!(a.mi_dia(dos).await, [q1]);
    for (tienda, libres) in [(None, 3), (uno, 2), (dos, 1)] {
        let reparto = a.get("/api/v1/reparto", tienda).await;
        assert_eq!(reparto["libres"], libres, "{tienda:?}");
        assert_eq!(
            reparto["cuentas"].as_array().unwrap().len(),
            2,
            "las cuentas son todas: con ellas se arman las carteras"
        );
    }

    // La búsqueda, las listas, sus descargas y los productos sin catálogo.
    for (tienda, pedidos, pendientes, sin_catalogo) in [(None, 5, 3, 5), (uno, 3, 2, 3), (dos, 2, 1, 2)] {
        let encontrados = a.get("/api/v1/pedidos?q=laura", tienda).await;
        assert_eq!(
            encontrados["pedidos"].as_array().unwrap().len(),
            pedidos,
            "{tienda:?}"
        );
        let lista = a
            .get("/api/v1/pedidos?grupos=pendiente_confirmacion", tienda)
            .await;
        assert_eq!(lista["total"], pendientes, "{tienda:?}");
        assert_eq!(a.filas_descargadas(tienda).await, pedidos, "{tienda:?}");
        let productos = a.get("/api/v1/pedidos/productos-sin-catalogo", tienda).await;
        assert_eq!(productos[0]["pedidos"], sin_catalogo, "{tienda:?}");
    }
    let tiendas_exportadas: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT (despues->>'tienda')::bigint FROM auditoria.registro \
         WHERE accion = 'pedidos.exportados' ORDER BY id",
    )
    .fetch_all(&a.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(
        tiendas_exportadas,
        [None, Some(a.uno.id), Some(a.dos.id)],
        "la auditoría dice de qué tienda se descargó"
    );

    // El tablero de ahora.
    for (tienda, total, pendientes) in [(None, 5, 3), (uno, 3, 2), (dos, 2, 1)] {
        let ahora = a.get("/api/v1/tablero/ahora", tienda).await;
        assert_eq!(ahora["grupos"]["total"], total, "{tienda:?}");
        assert_eq!(
            ahora["grupos"]["pendiente_confirmacion"], pendientes,
            "{tienda:?}"
        );
    }

    // Hoy: un aviso en cada tienda y una marca en la Uno, que espera en «Por pasar a Dropi».
    a.gestionar(p1, "aviso_1").await;
    a.gestionar(q1, "aviso_1").await;
    a.gestionar(p2, "confirmado").await;
    for (tienda, resultados, por_pasar) in [(None, 3, 1), (uno, 2, 1), (dos, 1, 0)] {
        let dia = a.get("/api/v1/mi-dia", tienda).await;
        assert_eq!(dia["hoy_resultados"]["total"], resultados, "{tienda:?}");
        let desempeno = a.get("/api/v1/desempeno/hoy", tienda).await;
        assert_eq!(desempeno["equipo"]["total"], resultados, "{tienda:?}");
        let bandeja = a.get("/api/v1/por-pasar-a-dropi", tienda).await;
        assert_eq!(
            bandeja["pedidos"].as_array().unwrap().len(),
            por_pasar,
            "{tienda:?}"
        );
    }

    // Los cortes: el de gestión guarda las filas de todas las tiendas y las de cada una.
    let r = a.pedir(Method::POST, "/api/v1/cortes", None, dos).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    for (tienda, gestionados) in [(None, 2), (uno, 1), (dos, 1)] {
        let cortes = a.get("/api/v1/cortes", tienda).await;
        let gestion = cortes["cortes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["tipo"] == "gestion")
            .unwrap();
        let equipo = gestion["filas"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["fila"] == "equipo")
            .unwrap();
        assert_eq!(equipo["gestionados_dia"], gestionados, "{tienda:?}");
    }

    // Una tienda mal escrita no existe; una que no es de la empresa no trae nada.
    for mala in ["abc", "0", "-3"] {
        let r =
            a.e.pedir_en_tienda(Method::GET, "/api/v1/mi-dia", None, &a.admin, mala)
                .await;
        assert_eq!(r.estado, StatusCode::NOT_FOUND, "{mala}");
        assert_eq!(r.codigo(), "tienda_no_encontrada");
    }
    let b = a.e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let de_b = a.e.fuente(b.empresa.unwrap(), "Tienda B").await;
    a.e.registrar(&de_b, &[pedido_recibido(9201)]).await;
    let de_b = Some(&de_b);
    assert!(a.mi_dia(de_b).await.is_empty());
    assert_eq!(a.get("/api/v1/tablero/ahora", de_b).await["grupos"]["total"], 0);
    assert_eq!(a.get("/api/v1/pedidos?q=laura", de_b).await["pedidos"], json!([]));

    a.e.terminar().await;
}

/// Una gestión de confirmación escrita directamente en la base, a una hora del día de la empresa.
async fn gestion_vieja(e: &Entorno, empresa: i64, pedido: i64, quien: &Persona, resultado: &str, dia: &str) {
    sqlx::query(
        "INSERT INTO gestion.gestion (empresa_id, pedido_id, resultado, usuario_id, registrada_en, fecha_operacion, \
             hora_operacion) \
         VALUES ($1, $2, $3::gestion.resultado, $4, ($5 || ' 10:00 America/Bogota')::timestamptz, $5::date, '10:00')",
    )
    .bind(empresa)
    .bind(pedido)
    .bind(resultado)
    .bind(quien.id)
    .bind(dia)
    .execute(&e.base.propietario)
    .await
    .unwrap();
}

/// El tablero y el desempeño de agosto a diciembre de una tienda (sin los clientes duplicados).
async fn reportes_de(a: &Empresa, tienda: Option<&Fuente>) -> Value {
    let mut periodo = a
        .get(
            "/api/v1/tablero/periodo?desde=2026-08-01&hasta=2026-12-31",
            tienda,
        )
        .await;
    periodo.as_object_mut().unwrap().remove("duplicados");
    json!({
        "periodo": periodo,
        "ahora": a.get("/api/v1/tablero/ahora", tienda).await,
        "desempeno": a.get("/api/v1/desempeno?desde=2026-08-01&hasta=2026-11-28", tienda).await,
        "motivos": a.get("/api/v1/desempeno/motivos?desde=2026-08-01&hasta=2026-11-28", tienda).await,
        "efectividad": a
            .get("/api/v1/desempeno/efectividad?desde=2026-08-01&hasta=2026-11-28", tienda)
            .await,
        "rendimiento": a
            .get("/api/v1/tablero/transportadoras-por-ciudad?desde=2026-08-01&hasta=2026-12-31", tienda)
            .await,
    })
}

#[tokio::test]
async fn el_borrado_deja_los_reportes_de_cada_tienda_con_los_mismos_numeros() {
    let a = empresa().await;
    let empresa = a.admin.empresa.unwrap();
    let viejo = |id, dia: &str| PedidoRecibido {
        creado_en: format!("{dia}T15:00:00Z").parse().unwrap(),
        ..pedido_recibido(id)
    };
    // Agosto (se borra) y diciembre (se queda), en las dos tiendas.
    let u1 = a.pedido(&a.uno, viejo(9001, "2026-08-03")).await;
    let u2 = a
        .pedido(
            &a.uno,
            PedidoRecibido {
                estado: "ENTREGADO".into(),
                ..viejo(9002, "2026-08-04")
            },
        )
        .await;
    let d1 = a.pedido(&a.dos, viejo(9101, "2026-08-04")).await;
    a.pedido(&a.dos, viejo(9102, "2026-12-01")).await;
    a.pedido(&a.uno, viejo(9003, "2026-12-01")).await;
    // El 9101 sale de pendiente sin que nadie lo marque (una salida sin marcar de la Dos); el 9001 se confirma.
    a.e.registrar(
        &a.dos,
        &[PedidoRecibido {
            estado: "CANCELADO".into(),
            actualizado_en: Some("2026-08-05T15:00:00Z".parse().unwrap()),
            estado_desde: Some("2026-08-05T15:00:00Z".parse().unwrap()),
            ..viejo(9101, "2026-08-04")
        }],
    )
    .await;
    gestion_vieja(&a.e, empresa, u1, &a.admin, "aviso_1", "2026-08-03").await;
    gestion_vieja(&a.e, empresa, u1, &a.admin, "confirmado", "2026-08-04").await;
    gestion_vieja(&a.e, empresa, u2, &a.admin, "cancelado", "2026-08-04").await;
    gestion_vieja(&a.e, empresa, d1, &a.admin, "aviso_1", "2026-08-04").await;

    let antes = [
        reportes_de(&a, None).await,
        reportes_de(&a, Some(&a.uno)).await,
        reportes_de(&a, Some(&a.dos)).await,
    ];
    assert_ne!(antes[1], antes[2], "cada tienda tiene lo suyo");
    // `borrar_empresa` revisa además la huella de cada tienda: si una no diera lo mismo, no borraría.
    let borrado = borrar_empresa(
        &a.e.base.app,
        IdEmpresa::nuevo(empresa),
        date(2026, 9, 30),
        Path::new(&carpeta_de_archivos()),
        false,
    )
    .await
    .unwrap();
    assert_eq!(borrado.pedidos, 3);
    let despues = [
        reportes_de(&a, None).await,
        reportes_de(&a, Some(&a.uno)).await,
        reportes_de(&a, Some(&a.dos)).await,
    ];
    assert_eq!(antes, despues);
    let sin_tienda: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM reportes.pedidos_borrados WHERE fuente_id IS NULL) \
              + (SELECT count(*) FROM reportes.resultados_borrados WHERE fuente_id IS NULL) \
              + (SELECT count(*) FROM reportes.sin_marcar_borrados WHERE fuente_id IS NULL)",
    )
    .fetch_one(&a.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(sin_tienda, 0, "lo borrado queda con su tienda");

    a.e.terminar().await;
}
