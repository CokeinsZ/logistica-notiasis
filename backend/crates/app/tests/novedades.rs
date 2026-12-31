//! El análisis de novedades (fase 12, NOV-01 a NOV-05) con PostgreSQL real y el rol `notiasis_app` (RLS), con un caso
//! armado a mano: las novedades que se ven en las listas y las exactas del historial del pedido completo, la solución en
//! Dropi y en el seguimiento (contada una vez), los motivos con las reglas de la empresa, los filtros, los textos sin
//! motivo y el detalle que se vuelve a pedir una vez para leer el historial (con sus novedades y sus momentos, LOG-02).

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, pedido_recibido};
use jiff::Timestamp;
use nucleo::IdEmpresa;
use pedidos::api::{DineroRecibido, EntradaDeHistorial, Fuente, PedidoRecibido};
use serde_json::{Value, json};

fn hora(texto: &str) -> Timestamp {
    texto.parse().unwrap()
}

/// Un pedido creado el 01/12/2026 como llega en una lista, con su estado, cuándo cambió y la novedad que trae.
fn en_lista(
    id: i64,
    transportadora: &str,
    estado: &str,
    cambio: &str,
    novedad: Option<&str>,
) -> PedidoRecibido {
    PedidoRecibido {
        transportadora: transportadora.into(),
        estado: estado.into(),
        actualizado_en: Some(hora(cambio)),
        novedad: novedad.map(Into::into),
        soluciona_novedad: estado.contains("SOLUCIONADA"),
        ..pedido_recibido(id)
    }
}

fn entrada(estado: &str, en: &str, novedad: Option<&str>) -> EntradaDeHistorial {
    EntradaDeHistorial {
        estado: estado.into(),
        en: hora(en),
        novedad: novedad.map(Into::into),
        soluciona_novedad: estado.contains("SOLUCIONADA"),
    }
}

/// Una novedad como la guarda `pedidos`: hora, texto, motivo, si se solucionó en Dropi y si es del historial.
type Guardada = (Timestamp, Option<String>, Option<String>, bool, bool);

struct Caso {
    e: Entorno,
    dueno: Persona,
    fuente: Fuente,
}

impl Caso {
    async fn get(&self, ruta: &str) -> Value {
        let r = self.e.pedir(Method::GET, ruta, None, Some(&self.dueno)).await;
        assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
        r.cuerpo
    }

    async fn analisis(&self, filtros: &str) -> Value {
        self.get(&format!(
            "/api/v1/novedades/analisis?desde=2026-12-01&hasta=2026-12-31{filtros}"
        ))
        .await
    }

    async fn seguir(&self, id_externo: i64, resultado: &str) {
        let pedido = self.e.id_del_pedido(id_externo, &self.dueno).await;
        let r = self
            .e
            .pedir(
                Method::POST,
                &format!("/api/v1/pedidos/{pedido}/seguimientos"),
                Some(json!({ "proceso": "novedad", "resultado": resultado })),
                Some(&self.dueno),
            )
            .await;
        assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    }

    /// Las novedades de un pedido como las guarda `pedidos`: hora, texto, motivo, solución y si son del historial.
    async fn novedades_de(&self, id_externo: i64) -> Vec<Guardada> {
        #[allow(clippy::type_complexity)]
        let filas: Vec<(i64, Option<String>, Option<String>, bool, bool)> = sqlx::query_as(
            "SELECT extract(epoch FROM n.ocurrida_en)::bigint, n.texto, m.nombre, n.solucionada_en IS NOT NULL, \
                    n.del_historial \
             FROM pedidos.novedad n JOIN pedidos.pedido p ON p.id = n.pedido_id \
             LEFT JOIN pedidos.motivo_novedad m ON m.id = n.motivo_id \
             WHERE p.empresa_id = $1 AND p.id_externo = $2 ORDER BY n.ocurrida_en",
        )
        .bind(self.fuente.empresa.valor())
        .bind(id_externo)
        .fetch_all(&self.e.base.propietario)
        .await
        .unwrap();
        filas
            .into_iter()
            .map(|(en, t, m, s, h)| (Timestamp::from_second(en).unwrap(), t, m, s, h))
            .collect()
    }

    /// Los pedidos de la tienda que necesitan su detalle (`pedidos::api::sin_detalle`).
    async fn sin_detalle(&self) -> Vec<i64> {
        let empresa = self.fuente.empresa.valor();
        let mut t = self.e.como_sistema(empresa).await;
        let ids = pedidos::api::sin_detalle(&mut t, IdEmpresa::nuevo(empresa), self.fuente.id, 100)
            .await
            .unwrap();
        t.confirmar().await.unwrap();
        ids
    }
}

fn desenlace(entregados: u32, devueltos: u32, en_curso: u32, perdidos: u32) -> Value {
    json!({ "entregados": entregados, "devueltos": devueltos, "en_curso": en_curso, "perdidos": perdidos })
}

/// Envía ENVIA 3 y Servientrega 2; uno más sigue pendiente (no se envió):
///
/// - 101 (Envía): novedad «No contesta Cliente», solucionada en Dropi y entregada.
/// - 102 (Envía): novedad «DESTINATARIO SE REHUSA A RECIBIR»; el equipo contactó al cliente; devuelta.
/// - 103 (Envía): del pedido completo, dos novedades: «Dirección incompleta» (solucionada en Dropi) y un texto libre con
///   el nombre de una persona (ninguna regla); sigue en novedad y el equipo la solucionó en el seguimiento.
/// - 104 (Servientrega): en camino, sin novedad.
/// - 105 (Servientrega): novedad sin texto, solucionada en Dropi y en el seguimiento (cuenta una vez) y entregada.
async fn caso() -> Caso {
    let e = Entorno::nuevo().await;
    let dueno = e.empresa_con_propietario("Novedades", "dueno").await;
    let fuente = e.fuente(dueno.empresa.unwrap(), "Tienda").await;
    let c = Caso { e, dueno, fuente };
    c.e.registrar(
        &c.fuente,
        &[
            en_lista(101, "ENVIA", "EN TRANSITO", "2026-12-02T13:00:00Z", None),
            en_lista(102, "ENVIA", "EN TRANSITO", "2026-12-02T13:00:00Z", None),
            en_lista(103, "ENVIA", "EN TRANSITO", "2026-12-02T13:00:00Z", None),
            en_lista(104, "SERVIENTREGA", "EN TRANSITO", "2026-12-02T13:00:00Z", None),
            en_lista(105, "SERVIENTREGA", "EN TRANSITO", "2026-12-02T13:00:00Z", None),
            pedido_recibido(106),
        ],
    )
    .await;
    c.e.registrar(
        &c.fuente,
        &[
            en_lista(
                101,
                "ENVIA",
                "NOVEDAD",
                "2026-12-03T15:00:00Z",
                Some("No contesta Cliente"),
            ),
            en_lista(102, "ENVIA", "NOVEDAD", "2026-12-03T15:00:00Z", None),
            en_lista(105, "SERVIENTREGA", "NOVEDAD", "2026-12-03T15:00:00Z", None),
        ],
    )
    .await;
    // El texto llega en la vuelta siguiente: es el de la misma novedad.
    c.e.registrar(
        &c.fuente,
        &[en_lista(
            102,
            "ENVIA",
            "NOVEDAD",
            "2026-12-03T16:00:00Z",
            Some("DESTINATARIO SE REHUSA A RECIBIR"),
        )],
    )
    .await;
    c.seguir(102, "contactado").await;
    c.seguir(105, "solucionado").await;
    c.e.registrar(
        &c.fuente,
        &[
            en_lista(
                101,
                "ENVIA",
                "NOVEDAD SOLUCIONADA",
                "2026-12-04T14:00:00Z",
                Some("No contesta Cliente"),
            ),
            en_lista(
                102,
                "ENVIA",
                "DEVOLUCION",
                "2026-12-04T14:00:00Z",
                Some("DESTINATARIO SE REHUSA A RECIBIR"),
            ),
            en_lista(
                105,
                "SERVIENTREGA",
                "NOVEDAD SOLUCIONADA",
                "2026-12-04T14:00:00Z",
                None,
            ),
        ],
    )
    .await;
    c.e.registrar(
        &c.fuente,
        &[
            en_lista(
                101,
                "ENVIA",
                "ENTREGADO",
                "2026-12-05T14:00:00Z",
                Some("No contesta Cliente"),
            ),
            en_lista(105, "SERVIENTREGA", "ENTREGADO", "2026-12-05T14:00:00Z", None),
        ],
    )
    .await;
    // 103, del pedido completo (la estrategia «detalle»): su historial manda.
    let libre = "El cliente dijo que no estaba Pedro";
    c.e.registrar(
        &c.fuente,
        &[PedidoRecibido {
            actualizado_en: None,
            estado_desde: Some(hora("2026-12-05T14:00:00Z")),
            dinero: Some(DineroRecibido::default()),
            historial: Some(vec![
                entrada("PENDIENTE CONFIRMACION", "2026-12-01T15:00:00Z", None),
                entrada("EN TRANSITO", "2026-12-02T13:00:00Z", None),
                entrada("NOVEDAD", "2026-12-03T13:00:00Z", Some("Dirección incompleta")),
                entrada("NOVEDAD SOLUCIONADA", "2026-12-03T20:00:00Z", None),
                entrada("EN REPARTO", "2026-12-04T13:00:00Z", None),
                entrada("NOVEDAD", "2026-12-05T14:00:00Z", None),
            ]),
            ..en_lista(103, "ENVIA", "NOVEDAD", "2026-12-05T14:00:00Z", Some(libre))
        }],
    )
    .await;
    c.seguir(103, "solucionado").await;
    c
}

#[tokio::test]
async fn cada_novedad_queda_con_su_hora_su_motivo_y_su_solucion() {
    let c = caso().await;
    assert_eq!(
        c.novedades_de(101).await,
        [(
            hora("2026-12-03T15:00:00Z"),
            Some("No contesta Cliente".into()),
            Some("No contesta".into()),
            true,
            false
        )],
        "vista en la lista: entró en novedad y luego se solucionó en Dropi"
    );
    assert_eq!(
        c.novedades_de(102).await,
        [(
            hora("2026-12-03T15:00:00Z"),
            Some("DESTINATARIO SE REHUSA A RECIBIR".into()),
            Some("Rechaza el pedido".into()),
            false,
            false
        )],
        "el texto que llegó después es de la misma novedad"
    );
    assert_eq!(
        c.novedades_de(103).await,
        [
            (
                hora("2026-12-03T13:00:00Z"),
                Some("Dirección incompleta".into()),
                Some("Dirección errada o incompleta".into()),
                true,
                true
            ),
            (
                hora("2026-12-05T14:00:00Z"),
                Some("El cliente dijo que no estaba Pedro".into()),
                None,
                false,
                true
            ),
        ],
        "del historial: dos novedades; la última toma el texto del pedido"
    );
    assert!(c.novedades_de(104).await.is_empty());
    assert_eq!(c.novedades_de(105).await.len(), 1);
    c.e.terminar().await;
}

#[tokio::test]
async fn el_analisis_cuenta_por_transportadora_motivo_solucion_gestion_y_desenlace() {
    let c = caso().await;
    let a = c.analisis("").await;
    assert_eq!(a["enviados"], 5, "el pendiente no se envió");
    assert_eq!(a["total"]["pedidos"], 4);
    assert_eq!(a["total"]["novedades"], 5, "103 entró dos veces en novedad");
    assert_eq!(a["total"]["desenlace"], desenlace(2, 1, 1, 0));
    // 105 se solucionó en Dropi y en el seguimiento: cuenta una vez. 103, en el seguimiento (su última novedad).
    assert_eq!(a["total"]["con_solucion"], desenlace(2, 0, 1, 0));
    assert_eq!(a["total"]["sin_solucion"], desenlace(0, 1, 0, 0));
    assert_eq!(a["total"]["gestionados"], desenlace(1, 1, 1, 0));
    assert_eq!(a["total"]["sin_gestion"], desenlace(1, 0, 0, 0));
    assert_eq!(a["transportadora_con_mas"], "ENVIA");
    // Tres motivos con un pedido cada uno: gana el primero por nombre.
    assert_eq!(a["motivo_mas_repetido"], "Dirección errada o incompleta");

    let envia = &a["transportadoras"][0];
    assert_eq!(
        (&envia["nombre"], &envia["enviados"], &envia["conteo"]["pedidos"]),
        (&json!("ENVIA"), &json!(3), &json!(3))
    );
    let motivos: Vec<(Value, Value, u64)> = envia["motivos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["motivo"]["tipo"].clone(),
                m["motivo"]["nombre"].clone(),
                m["conteo"]["pedidos"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        motivos,
        [
            (json!("regla"), json!("Dirección errada o incompleta"), 1),
            (json!("regla"), json!("No contesta"), 1),
            (json!("regla"), json!("Rechaza el pedido"), 1),
            (json!("otros"), Value::Null, 1),
        ],
        "103 cuenta en sus dos motivos"
    );
    let servientrega = &a["transportadoras"][1];
    assert_eq!(
        (&servientrega["enviados"], &servientrega["conteo"]["pedidos"]),
        (&json!(2), &json!(1))
    );
    assert_eq!(servientrega["motivos"][0]["motivo"]["tipo"], "sin_texto");
    assert_eq!(a["transportadoras_disponibles"], json!(["ENVIA", "SERVIENTREGA"]));
    assert_eq!(a["motivos"].as_array().unwrap().len(), 5);

    // Los filtros: un motivo, «sin texto» y una transportadora.
    let a = c.analisis("&motivo=No%20contesta").await;
    assert_eq!((&a["enviados"], &a["total"]["pedidos"]), (&json!(5), &json!(1)));
    assert_eq!(a["total"]["con_solucion"], desenlace(1, 0, 0, 0));
    let a = c.analisis("&sin_motivo=sin_texto").await;
    assert_eq!(a["total"]["pedidos"], 1);
    assert_eq!(a["transportadoras"][1]["conteo"]["pedidos"], 1);
    let a = c.analisis("&transportadora=SERVIENTREGA").await;
    assert_eq!((&a["enviados"], &a["total"]["pedidos"]), (&json!(2), &json!(1)));
    assert_eq!(a["transportadoras"].as_array().unwrap().len(), 1);
    assert_eq!(a["transportadora_con_mas"], "SERVIENTREGA");
    let r =
        c.e.pedir(
            Method::GET,
            "/api/v1/novedades/analisis?motivo=No%20contesta&sin_motivo=otros",
            None,
            Some(&c.dueno),
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNPROCESSABLE_ENTITY);

    // Otro periodo no trae nada.
    let a = c
        .get("/api/v1/novedades/analisis?desde=2026-11-01&hasta=2026-11-30")
        .await;
    assert_eq!((&a["enviados"], &a["total"]["pedidos"]), (&json!(0), &json!(0)));
    c.e.terminar().await;
}

#[tokio::test]
async fn cambiar_las_reglas_vuelve_a_clasificar_y_los_textos_sin_motivo_ayudan_a_armarlas() {
    let c = caso().await;
    c.e.registrar(
        &c.fuente,
        &[
            en_lista(
                201,
                "ENVIA",
                "NOVEDAD",
                "2026-12-06T15:00:00Z",
                Some("Cliente de viaje"),
            ),
            en_lista(
                202,
                "ENVIA",
                "NOVEDAD",
                "2026-12-06T15:00:00Z",
                Some("cliente DE VIAJE "),
            ),
            en_lista(
                204,
                "ENVIA",
                "NOVEDAD",
                "2026-12-06T15:00:00Z",
                Some("Cliente de viaje"),
            ),
        ],
    )
    .await;
    let textos = c.get("/api/v1/novedades/textos-sin-motivo").await;
    assert_eq!(
        textos,
        json!([{ "texto": "Cliente de viaje", "novedades": 3 }]),
        "solo los que se repiten (el texto libre de 103 sale una vez), como se escribe más"
    );
    let motivos = c.get("/api/v1/novedades/motivos").await;
    assert_eq!(motivos.as_array().unwrap().len(), 8, "los de siempre");
    assert_eq!(motivos[0]["nombre"], "No hay quien reciba");

    let r =
        c.e.pedir(
            Method::POST,
            "/api/v1/novedades/motivos",
            Some(json!({ "nombre": "De viaje", "palabras": ["de viaje", "no estaba"] })),
            Some(&c.dueno),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo["novedades"], 4, "201, 202, 204 y la segunda de 103");
    assert_eq!(r.cuerpo["orden"], 9, "al final");
    let de_viaje = r.cuerpo["id"].as_i64().unwrap();
    assert_eq!(c.get("/api/v1/novedades/textos-sin-motivo").await, json!([]));
    let a = c.analisis("&sin_motivo=otros").await;
    assert_eq!(a["total"]["pedidos"], 0);

    // Un nombre repetido no pasa.
    let r =
        c.e.pedir(
            Method::POST,
            "/api/v1/novedades/motivos",
            Some(json!({ "nombre": "de VIAJE", "palabras": ["x y"] })),
            Some(&c.dueno),
        )
        .await;
    assert_eq!(
        (r.estado, r.cuerpo["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("motivo_repetido"))
    );

    // Al principio, «De viaje» gana a «No contesta» en un texto que tenga las dos cosas.
    c.e.registrar(
        &c.fuente,
        &[en_lista(
            203,
            "ENVIA",
            "NOVEDAD",
            "2026-12-07T15:00:00Z",
            Some("No contesta, está de viaje"),
        )],
    )
    .await;
    assert_eq!(c.novedades_de(203).await[0].2.as_deref(), Some("No contesta"));
    let mut ids: Vec<i64> = c
        .get("/api/v1/novedades/motivos")
        .await
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect();
    ids.retain(|id| *id != de_viaje);
    ids.insert(0, de_viaje);
    let r =
        c.e.pedir(
            Method::PUT,
            "/api/v1/novedades/motivos-orden",
            Some(json!({ "ids": ids })),
            Some(&c.dueno),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(r.cuerpo[0]["nombre"], "De viaje");
    assert_eq!(c.novedades_de(203).await[0].2.as_deref(), Some("De viaje"));

    // Editar y borrar también vuelven a clasificar.
    let r =
        c.e.pedir(
            Method::PUT,
            &format!("/api/v1/novedades/motivos/{de_viaje}"),
            Some(json!({ "version": 2, "nombre": "De viaje", "palabras": ["de viaje"] })),
            Some(&c.dueno),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    assert_eq!(
        c.novedades_de(103).await[1].2,
        None,
        "«no estaba» ya no es de viaje"
    );
    let r =
        c.e.pedir(
            Method::DELETE,
            &format!("/api/v1/novedades/motivos/{de_viaje}"),
            None,
            Some(&c.dueno),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    assert_eq!(c.novedades_de(203).await[0].2.as_deref(), Some("No contesta"));
    assert_eq!(c.novedades_de(201).await[0].2, None);

    // La auditoría guarda los motivos, nunca los textos de las novedades.
    let auditoria: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(antes::text, '') || coalesce(despues::text, '') FROM auditoria.registro \
         WHERE empresa_id = $1 AND entidad = 'motivo_novedad'",
    )
    .bind(c.fuente.empresa.valor())
    .fetch_all(&c.e.base.propietario)
    .await
    .unwrap();
    assert_eq!(auditoria.len(), 4);
    assert!(auditoria.iter().all(|a| !a.contains("Pedro")));
    c.e.terminar().await;
}

#[tokio::test]
async fn el_detalle_se_vuelve_a_pedir_una_vez_para_leer_el_historial() {
    let c = caso().await;
    let empresa = c.fuente.empresa;
    // Como si a 101 y a 104 les hubieran pedido el detalle antes de que se guardara lo del historial.
    sqlx::query(
        "INSERT INTO pedidos.dinero (empresa_id, pedido_id, ganancia, comision, detalle_en, detalle_grupo) \
         SELECT empresa_id, id, NULL, NULL, now(), grupo FROM pedidos.pedido \
         WHERE empresa_id = $1 AND id_externo IN (101, 104)",
    )
    .bind(empresa.valor())
    .execute(&c.e.base.propietario)
    .await
    .unwrap();
    // 103 ya trajo su historial y 106 sigue pendiente. Primero los que no tienen su dinero (terminados, 102 y 105); luego
    // los que solo falta leer (el terminado, 101, antes que el que sigue en camino).
    assert_eq!(c.sin_detalle().await, [105, 102, 101, 104]);
    // Dropi no pudo dar el de 104: no se le vuelve a preguntar por eso.
    let mut t = c.e.como_sistema(empresa.valor()).await;
    pedidos::api::detalle_no_disponible(&mut t, empresa, c.fuente.id, 104, hora("2026-12-06T15:00:00Z"))
        .await
        .unwrap();
    t.confirmar().await.unwrap();
    // Llega completo: sus novedades exactas reemplazan a la que se vio en la lista.
    c.e.registrar(
        &c.fuente,
        &[PedidoRecibido {
            dinero: Some(DineroRecibido::default()),
            historial: Some(vec![
                entrada("NOVEDAD", "2026-12-03T14:30:00Z", Some("No contesta Cliente")),
                entrada("NOVEDAD SOLUCIONADA", "2026-12-04T13:00:00Z", None),
                entrada("ENTREGADO", "2026-12-05T14:00:00Z", None),
            ]),
            ..en_lista(
                101,
                "ENVIA",
                "ENTREGADO",
                "2026-12-05T14:00:00Z",
                Some("No contesta Cliente"),
            )
        }],
    )
    .await;
    assert_eq!(c.sin_detalle().await, [105, 102]);
    assert_eq!(
        c.novedades_de(101).await,
        [(
            hora("2026-12-03T14:30:00Z"),
            Some("No contesta Cliente".into()),
            Some("No contesta".into()),
            true,
            true
        )]
    );
    c.e.terminar().await;
}
