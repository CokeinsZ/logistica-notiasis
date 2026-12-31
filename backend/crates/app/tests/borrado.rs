//! `notiasis borrar-pedidos-viejos` con PostgreSQL real y el rol `notiasis_app` (RLS): la retención de 3 meses borra los pedidos
//! viejos con todo lo que depende de ellos (clientes sin pedidos nuevos, gestiones, notas, anticipos y comprobantes,
//! también del disco), deja el tablero, el desempeño, los motivos de cancelación, el rendimiento de las
//! transportadoras y la efectividad real con los mismos números, no toca otra empresa, se puede repetir y la
//! sincronización ya no vuelve a traer esos pedidos. Fuera del contenedor de la API (sin los comprobantes en la
//! carpeta) no borra nada.

#![allow(clippy::unwrap_used)]

mod comun;

use std::path::{Path, PathBuf};

use app::borrado::{Borrado, borrar_empresa};
use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona, carpeta_de_archivos, pedido_recibido};
use jiff::civil::{Date, date};
use nucleo::{IdEmpresa, Telefono};
use pedidos::api::{DineroRecibido, EntradaDeHistorial, Fuente, PedidoRecibido};
use serde_json::{Value, json};

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1];

/// El último día que se borra en la prueba.
const HASTA: Date = date(2026, 9, 30);

/// Un pedido de un cliente, creado a una hora (UTC).
fn pedido(id: i64, creado: &str, celular: &str, nombre: &str) -> PedidoRecibido {
    PedidoRecibido {
        creado_en: creado.parse().unwrap(),
        nombre_cliente: nombre.into(),
        telefono: celular[2..].into(),
        celular: Telefono::guardado(celular),
        ..pedido_recibido(id)
    }
}

async fn get(e: &Entorno, ruta: &str, quien: &Persona) -> Value {
    let r = e.pedir(Method::GET, ruta, None, Some(quien)).await;
    assert_eq!(r.estado, StatusCode::OK, "{ruta}: {:?}", r.cuerpo);
    r.cuerpo
}

/// Lo que muestran el tablero y el desempeño de agosto a diciembre (sin los clientes duplicados, que necesitan los
/// datos personales).
async fn reportes(e: &Entorno, quien: &Persona) -> Value {
    let mut periodo = get(
        e,
        "/api/v1/tablero/periodo?desde=2026-08-01&hasta=2026-12-31",
        quien,
    )
    .await;
    periodo.as_object_mut().unwrap().remove("duplicados");
    let ahora = get(
        e,
        "/api/v1/tablero/ahora?desde=2026-08-01&hasta=2026-12-31",
        quien,
    )
    .await;
    let total = get(e, "/api/v1/tablero/ahora", quien).await;
    let desempeno = get(e, "/api/v1/desempeno?desde=2026-08-01&hasta=2026-11-28", quien).await;
    let motivos = get(
        e,
        "/api/v1/desempeno/motivos?desde=2026-08-01&hasta=2026-11-28",
        quien,
    )
    .await;
    let motivos_de_diciembre = get(
        e,
        "/api/v1/desempeno/motivos?desde=2026-12-01&hasta=2026-12-31",
        quien,
    )
    .await;
    json!({
        "periodo": periodo, "ahora": ahora, "total": total, "desempeno": desempeno, "motivos": motivos,
        "motivos_de_diciembre": motivos_de_diciembre
    })
}

async fn contar(e: &Entorno, consulta: &str, empresa: i64) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(consulta.to_owned()))
        .bind(empresa)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap()
}

/// Una gestión de confirmación escrita directamente en la base, a una hora del día de la empresa.
async fn gestion(
    e: &Entorno,
    empresa: i64,
    pedido: i64,
    quien: &Persona,
    resultado: &str,
    dia: &str,
    hora: &str,
) {
    sqlx::query(
        "INSERT INTO gestion.gestion (empresa_id, pedido_id, resultado, usuario_id, registrada_en, fecha_operacion, \
             hora_operacion) \
         VALUES ($1, $2, $3::gestion.resultado, $4, ($5 || ' ' || $6 || ' America/Bogota')::timestamptz, $5::date, \
                 $6::time)",
    )
    .bind(empresa)
    .bind(pedido)
    .bind(resultado)
    .bind(quien.id)
    .bind(dia)
    .bind(hora)
    .execute(&e.base.propietario)
    .await
    .unwrap();
}

/// Un cancelado (con su motivo, si lo tiene) escrito directamente en la base.
async fn cancelado(e: &Entorno, empresa: i64, pedido: i64, quien: &Persona, motivo: Option<i64>, dia: &str) {
    sqlx::query(
        "INSERT INTO gestion.gestion (empresa_id, pedido_id, resultado, usuario_id, registrada_en, fecha_operacion, \
             hora_operacion, motivo_id) \
         VALUES ($1, $2, 'cancelado', $3, ($4 || ' 20:00 America/Bogota')::timestamptz, $4::date, '20:00', $5)",
    )
    .bind(empresa)
    .bind(pedido)
    .bind(quien.id)
    .bind(dia)
    .bind(motivo)
    .execute(&e.base.propietario)
    .await
    .unwrap();
}

async fn crear_motivo(e: &Entorno, nombre: &str, quien: &Persona) -> i64 {
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/motivos",
            Some(json!({ "nombre": nombre })),
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    r.cuerpo["id"].as_i64().unwrap()
}

/// Sube un comprobante y devuelve su ID y dónde quedó en el disco.
async fn subir(e: &Entorno, quien: &Persona) -> (i64, PathBuf) {
    let r = e.subir("pago.jpg", JPEG.to_vec(), quien).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let id = r.cuerpo["id"].as_i64().unwrap();
    let ruta: String = sqlx::query_scalar("SELECT ruta FROM archivos.archivo WHERE id = $1")
        .bind(id)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    let completa = Path::new(&carpeta_de_archivos()).join(ruta);
    assert!(completa.is_file());
    (id, completa)
}

/// Una empresa con pedidos de agosto (que se borran) y de diciembre (que se quedan).
struct Escenario {
    a: Persona,
    empresa: i64,
    fuente: Fuente,
    /// El comprobante del anticipo de un pedido viejo, uno viejo que nadie usó y uno nuevo que nadie usó.
    comprobantes: [PathBuf; 3],
    /// Un motivo que solo tienen pedidos viejos.
    motivo_viejo: i64,
}

async fn escenario(e: &Entorno) -> Escenario {
    let a = e.empresa_con_propietario("Tienda A", "dueno.a").await;
    let empresa = a.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta A").await;
    let laura = "573001112233";
    let pedro = "573005556666";
    // Agosto: Laura (que vuelve a comprar en diciembre) y Pedro (que no).
    e.registrar(
        &fuente,
        &[
            pedido(7001, "2026-08-03T15:00:00Z", laura, "Laura Gómez"),
            pedido(7002, "2026-08-04T15:00:00Z", pedro, "Pedro Ruiz"),
            pedido(7003, "2026-08-04T16:00:00Z", pedro, "Pedro Ruiz"),
            pedido(7004, "2026-12-01T15:00:00Z", laura, "Laura Gómez"),
            pedido(7005, "2026-12-01T16:00:00Z", "573007778888", "Ana Díaz"),
        ],
    )
    .await;
    // El 7001 se canceló en Dropi el 5 de agosto sin que nadie lo marcara; el 7003 se borró en Dropi (retirado).
    e.registrar(
        &fuente,
        &[PedidoRecibido {
            estado: "CANCELADO".into(),
            actualizado_en: Some("2026-08-05T15:00:00Z".parse().unwrap()),
            estado_desde: Some("2026-08-05T15:00:00Z".parse().unwrap()),
            ..pedido(7001, "2026-08-03T15:00:00Z", laura, "Laura Gómez")
        }],
    )
    .await;
    let mut ids = Vec::new();
    for n in [7001, 7002, 7003, 7004, 7005] {
        ids.push(e.id_del_pedido(n, &a).await);
    }
    sqlx::query("UPDATE pedidos.pedido SET retirado_en = now() WHERE id = $1")
        .bind(ids[2])
        .execute(&e.base.propietario)
        .await
        .unwrap();

    // Gestiones: el 7002 se avisó en agosto y se confirmó el 2 de octubre (después del último día que se borra);
    // el 7004, en diciembre. Una nota en el 7002.
    gestion(e, empresa, ids[1], &a, "aviso_1", "2026-08-04", "09:00").await;
    gestion(e, empresa, ids[1], &a, "confirmado", "2026-10-02", "13:00").await;
    gestion(e, empresa, ids[3], &a, "aviso_1", "2026-12-01", "19:00").await;
    // Cancelados (REP-07): el 7002 en agosto con un motivo que solo usan pedidos viejos, el 7003 (retirado) sin
    // motivo y el 7004 en diciembre.
    let motivo_viejo = crear_motivo(e, "Ya no lo quiere", &a).await;
    let contesta = crear_motivo(e, "No contesta", &a).await;
    cancelado(e, empresa, ids[1], &a, Some(motivo_viejo), "2026-08-05").await;
    cancelado(e, empresa, ids[2], &a, None, "2026-08-04").await;
    cancelado(e, empresa, ids[3], &a, Some(contesta), "2026-12-01").await;
    sqlx::query(
        "INSERT INTO gestion.nota (empresa_id, pedido_id, usuario_id, texto) VALUES ($1, $2, $3, $4)",
    )
    .bind(empresa)
    .bind(ids[1])
    .bind(a.id)
    .bind("Pedro pide que lo llamen después de las 5")
    .execute(&e.base.propietario)
    .await
    .unwrap();
    // El 7002 sigue pendiente en Dropi y se lo asignaron a alguien (fase 8).
    sqlx::query(
        "INSERT INTO gestion.asignacion (pedido_id, empresa_id, usuario_id, origen, asignada_por) \
         VALUES ($1, $2, $3, 'manual', $3)",
    )
    .bind(ids[1])
    .bind(empresa)
    .bind(a.id)
    .execute(&e.base.propietario)
    .await
    .unwrap();

    // Un anticipo con su comprobante en el 7002, un comprobante viejo que nadie usó y uno nuevo que tampoco.
    let (del_anticipo, ruta_del_anticipo) = subir(e, &a).await;
    let r = e
        .pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{}/anticipos", ids[1]),
            Some(json!({ "monto": 20000, "medio": "nequi", "comprobante_id": del_anticipo })),
            Some(&a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let (viejo, ruta_vieja) = subir(e, &a).await;
    sqlx::query("UPDATE archivos.archivo SET subido_en = '2026-08-10 10:00 America/Bogota' WHERE id = $1")
        .bind(viejo)
        .execute(&e.base.propietario)
        .await
        .unwrap();
    let (_, ruta_nueva) = subir(e, &a).await;

    Escenario {
        a,
        empresa,
        fuente,
        comprobantes: [ruta_del_anticipo, ruta_vieja, ruta_nueva],
        motivo_viejo,
    }
}

async fn borrar(e: &Entorno, empresa: i64, simulacro: bool) -> Borrado {
    borrar_empresa(
        &e.base.app,
        IdEmpresa::nuevo(empresa),
        HASTA,
        Path::new(&carpeta_de_archivos()),
        simulacro,
    )
    .await
    .unwrap()
}

const PEDIDOS: &str = "SELECT count(*) FROM pedidos.pedido WHERE empresa_id = $1";

/// CLI-04 · Marca al cliente por su nombre; devuelve el ID del cliente y el de la marca.
async fn marcar(e: &Entorno, quien: &Persona, empresa: i64, nombre: &str, tipo: &str) -> (i64, i64) {
    let cliente: i64 =
        sqlx::query_scalar("SELECT id FROM clientes.cliente WHERE empresa_id = $1 AND nombre = $2")
            .bind(empresa)
            .bind(nombre)
            .fetch_one(&e.base.propietario)
            .await
            .unwrap();
    let r = e
        .pedir(
            Method::POST,
            &format!("/api/v1/clientes/{cliente}/marcas"),
            Some(json!({ "tipo": tipo, "motivo": "Lo dice la prueba" })),
            Some(quien),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    (cliente, r.cuerpo["id"].as_i64().unwrap())
}

#[tokio::test]
async fn borra_los_pedidos_viejos_con_lo_suyo_y_los_reportes_dan_lo_mismo() {
    let e = Entorno::nuevo().await;
    let s = escenario(&e).await;
    let empresa = s.empresa;
    // Otra empresa con un pedido viejo: no se toca.
    let b = e.empresa_con_propietario("Tienda B", "dueno.b").await;
    let fuente_b = e.fuente(b.empresa.unwrap(), "Cuenta B").await;
    e.registrar(
        &fuente_b,
        &[pedido(
            7001,
            "2026-08-03T15:00:00Z",
            "573001112233",
            "Laura Gómez",
        )],
    )
    .await;
    let antes = reportes(&e, &s.a).await;
    assert_eq!(antes["total"]["grupos"]["cancelado"], 1, "{antes}");
    assert_eq!(antes["motivos"]["cancelados"], 2, "{antes}");
    assert_eq!(
        antes["motivos"]["motivos"],
        json!([
            { "motivo": "Ya no lo quiere", "pedidos": 1, "valores": [{ "moneda": "COP", "total": 99_000 }] },
            // El retirado cuenta en los motivos, no en el valor (DIN-06).
            { "motivo": null, "pedidos": 1, "valores": [] }
        ])
    );
    assert_eq!(
        antes["motivos"]["productos"][0]["pedidos"], 1,
        "el retirado no cuenta por producto"
    );
    assert_eq!(antes["motivos_de_diciembre"]["cancelados"], 1);
    // Pedro (que se va) tiene una marca vigente y una quitada; Laura (que queda), una.
    let (pedro, quitada) = marcar(&e, &s.a, empresa, "Pedro Ruiz", "fraude").await;
    let r = e
        .pedir(
            Method::DELETE,
            &format!("/api/v1/clientes/{pedro}/marcas/{quitada}"),
            None,
            Some(&s.a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    marcar(&e, &s.a, empresa, "Pedro Ruiz", "no_despachar").await;
    marcar(&e, &s.a, empresa, "Laura Gómez", "requiere_anticipo").await;

    // El simulacro dice lo que borraría y no borra nada.
    let simulacro = borrar(&e, empresa, true).await;
    assert!(simulacro.simulacro);
    assert_eq!(
        (
            simulacro.pedidos,
            simulacro.retirados,
            simulacro.en_curso,
            simulacro.clientes
        ),
        (3, 1, 1, 1)
    );
    assert_eq!(simulacro.comprobantes, 2);
    assert_eq!(contar(&e, PEDIDOS, empresa).await, 5);
    assert!(s.comprobantes.iter().all(|r| r.is_file()));
    assert_eq!(
        contar(
            &e,
            "SELECT count(*) FROM pedidos.retencion WHERE empresa_id = $1",
            empresa
        )
        .await,
        0
    );
    assert_eq!(reportes(&e, &s.a).await, antes);

    let borrado = borrar(&e, empresa, false).await;
    assert_eq!(borrado.desde, Some(date(2026, 8, 3)));
    assert_eq!(
        (
            borrado.pedidos,
            borrado.retirados,
            borrado.en_curso,
            borrado.clientes
        ),
        (3, 1, 1, 1)
    );
    // El retirado no cuenta en los reportes.
    assert_eq!((borrado.totales.pedidos, borrado.totales.dias), (2, 2));
    assert_eq!(
        (
            borrado.gestion.gestiones,
            borrado.gestion.notas,
            borrado.gestion.anticipos
        ),
        (4, 1, 1)
    );
    assert_eq!(
        (borrado.comprobantes, borrado.faltan_en_disco, borrado.del_disco),
        (2, 0, 2)
    );
    assert!(borrado.errores_del_disco.is_empty());
    let informe = borrado.to_string();
    assert!(informe.contains("Pedidos: 3, desde el 2026-08-03"), "{informe}");
    assert!(
        !informe.contains("Laura") && !informe.contains("Pedro"),
        "{informe}"
    );

    // Quedan los de diciembre, con Laura (tiene uno) y Ana; Pedro, sus notas, su anticipo y sus comprobantes no.
    assert_eq!(contar(&e, PEDIDOS, empresa).await, 2);
    let clientes: Vec<String> =
        sqlx::query_scalar("SELECT nombre FROM clientes.cliente WHERE empresa_id = $1 ORDER BY nombre")
            .bind(empresa)
            .fetch_all(&e.base.propietario)
            .await
            .unwrap();
    assert_eq!(clientes, ["Ana Díaz", "Laura Gómez"]);
    let marcas: Vec<String> =
        sqlx::query_scalar("SELECT tipo::text FROM clientes.marca WHERE empresa_id = $1 ORDER BY id")
            .bind(empresa)
            .fetch_all(&e.base.propietario)
            .await
            .unwrap();
    assert_eq!(marcas, ["requiere_anticipo"], "las de Pedro se van con él");
    for tabla in [
        "gestion.nota",
        "gestion.anticipo",
        "gestion.atribucion",
        "gestion.asignacion",
    ] {
        let consulta = format!("SELECT count(*) FROM {tabla} WHERE empresa_id = $1");
        assert_eq!(contar(&e, &consulta, empresa).await, 0, "{tabla}");
    }
    let historial_viejo = contar(
        &e,
        "SELECT count(*) FROM pedidos.historial_estado WHERE empresa_id = $1 AND fecha <= '2026-09-30'",
        empresa,
    )
    .await;
    assert_eq!(historial_viejo, 0);
    assert_eq!(
        contar(
            &e,
            "SELECT count(*) FROM gestion.gestion WHERE empresa_id = $1",
            empresa
        )
        .await,
        2
    );
    let [del_anticipo, viejo, nuevo] = &s.comprobantes;
    assert!(!del_anticipo.exists() && !viejo.exists());
    assert!(nuevo.is_file(), "el comprobante nuevo se queda");
    assert_eq!(
        contar(
            &e,
            "SELECT count(*) FROM archivos.archivo WHERE empresa_id = $1",
            empresa
        )
        .await,
        1
    );
    // La otra empresa conserva su pedido viejo.
    assert_eq!(contar(&e, PEDIDOS, b.empresa.unwrap()).await, 1);

    // Los reportes dan lo mismo: los días borrados salen de los totales guardados.
    assert_eq!(reportes(&e, &s.a).await, antes);
    // El motivo que solo tenían pedidos borrados ya se puede borrar: los totales guardan su nombre.
    let r = e
        .pedir(
            Method::DELETE,
            &format!("/api/v1/motivos/{}", s.motivo_viejo),
            None,
            Some(&s.a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    assert_eq!(reportes(&e, &s.a).await, antes);
    let auditoria = contar(
        &e,
        "SELECT count(*) FROM auditoria.registro WHERE empresa_id = $1 AND accion = 'pedidos.borrados_por_retencion'",
        empresa,
    )
    .await;
    assert_eq!(auditoria, 1);

    // Repetirlo no borra ni suma nada.
    let otra_vez = borrar(&e, empresa, false).await;
    assert_eq!((otra_vez.pedidos, otra_vez.comprobantes), (0, 0));
    assert!(otra_vez.to_string().contains("Nada que borrar."));
    assert_eq!(reportes(&e, &s.a).await, antes);
    e.terminar().await;
}

#[tokio::test]
async fn la_sincronizacion_no_vuelve_a_traer_los_pedidos_borrados() {
    let e = Entorno::nuevo().await;
    let s = escenario(&e).await;
    borrar(&e, s.empresa, false).await;
    let antes = reportes(&e, &s.a).await;

    // Dropi trae otra vez un pedido de agosto (cambió de estado) y uno nuevo de diciembre: solo entra el nuevo.
    let registro = e
        .registrar(
            &s.fuente,
            &[
                PedidoRecibido {
                    estado: "ENTREGADO".into(),
                    ..pedido(7002, "2026-08-04T15:00:00Z", "573005556666", "Pedro Ruiz")
                },
                pedido(7006, "2026-12-02T15:00:00Z", "573009990000", "Eva Mora"),
            ],
        )
        .await;
    assert_eq!((registro.nuevos, registro.actualizados), (1, 0));
    assert_eq!(contar(&e, PEDIDOS, s.empresa).await, 3);
    let pedro = contar(
        &e,
        "SELECT count(*) FROM clientes.cliente WHERE empresa_id = $1 AND nombre = 'Pedro Ruiz'",
        s.empresa,
    )
    .await;
    assert_eq!(pedro, 0, "el cliente borrado no vuelve");

    // Lo de agosto sigue igual en los reportes; diciembre suma el nuevo.
    let despues = reportes(&e, &s.a).await;
    assert_eq!(despues["periodo"]["dias"][0], antes["periodo"]["dias"][0]);
    assert_eq!(despues["periodo"]["dias"][1], antes["periodo"]["dias"][1]);
    assert_eq!(
        despues["total"]["grupos"]["pendiente_confirmacion"]
            .as_u64()
            .unwrap(),
        antes["total"]["grupos"]["pendiente_confirmacion"]
            .as_u64()
            .unwrap()
            + 1
    );
    e.terminar().await;
}

#[tokio::test]
async fn sin_los_comprobantes_en_la_carpeta_no_borra_nada() {
    let e = Entorno::nuevo().await;
    let s = escenario(&e).await;
    let antes = reportes(&e, &s.a).await;

    // Como en el contenedor del worker: la carpeta existe (viene en la imagen), pero vacía.
    let vacia = std::env::temp_dir().join(format!(
        "notiasis-borrado-vacia-{}-{}",
        std::process::id(),
        s.empresa
    ));
    std::fs::create_dir_all(&vacia).unwrap();
    let error = borrar_empresa(&e.base.app, IdEmpresa::nuevo(s.empresa), HASTA, &vacia, false)
        .await
        .unwrap_err();
    std::fs::remove_dir_all(&vacia).unwrap();
    assert!(error.contains("contenedor de la API"), "{error}");
    assert!(error.contains("No se borró nada"), "{error}");
    assert_eq!(contar(&e, PEDIDOS, s.empresa).await, 5);
    assert_eq!(
        contar(
            &e,
            "SELECT count(*) FROM archivos.archivo WHERE empresa_id = $1",
            s.empresa
        )
        .await,
        3
    );
    assert!(s.comprobantes.iter().all(|r| r.is_file()));
    assert_eq!(reportes(&e, &s.a).await, antes);

    // Si solo falta alguno (se perdió), borra y lo dice.
    let [del_anticipo, viejo, nuevo] = &s.comprobantes;
    std::fs::remove_file(viejo).unwrap();
    let borrado = borrar(&e, s.empresa, false).await;
    assert_eq!(
        (borrado.comprobantes, borrado.faltan_en_disco, borrado.del_disco),
        (2, 1, 1)
    );
    assert!(
        borrado
            .to_string()
            .contains("1 de esos comprobantes ya no estaban en el disco."),
        "{borrado}"
    );
    assert!(!del_anticipo.exists() && nuevo.is_file());
    e.terminar().await;
}

/// ENV-10 · Un pedido de agosto (se borra) y uno de diciembre (se queda) salen con Coordinadora a Medellín y se
/// entregan: los conteos dan lo mismo y los días quedan solo con el de diciembre (lo borrado no guarda historial).
#[tokio::test]
async fn el_rendimiento_de_las_transportadoras_da_lo_mismo_y_los_dias_quedan_con_lo_que_se_guarda() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "dueno.a").await;
    let empresa = a.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta A").await;
    let en = |id: i64, creado: &str, estado: &str, desde: &str| PedidoRecibido {
        estado: estado.into(),
        estado_desde: Some(desde.parse().unwrap()),
        ..pedido(id, creado, "573001112233", "Laura Gómez")
    };
    e.registrar(
        &fuente,
        &[
            en(7101, "2026-08-03T15:00:00Z", "EN REPARTO", "2026-08-04T15:00:00Z"),
            en(7102, "2026-12-01T15:00:00Z", "EN REPARTO", "2026-12-02T15:00:00Z"),
        ],
    )
    .await;
    e.registrar(
        &fuente,
        &[
            en(7101, "2026-08-03T15:00:00Z", "ENTREGADO", "2026-08-06T15:00:00Z"),
            en(7102, "2026-12-01T15:00:00Z", "ENTREGADO", "2026-12-03T15:00:00Z"),
        ],
    )
    .await;
    let ruta = "/api/v1/tablero/transportadoras-por-ciudad?desde=2026-08-01&hasta=2026-12-31";
    let antes = get(&e, ruta, &a).await;
    let coordinadora = &antes["ciudades"][0]["transportadoras"][0];
    assert_eq!(
        (
            coordinadora["dias_hasta_entregar"].as_f64(),
            coordinadora["entregas_medidas"].as_u64()
        ),
        (Some(1.5), Some(2)),
        "{antes}"
    );

    assert_eq!(borrar(&e, empresa, false).await.pedidos, 1);
    let despues = get(&e, ruta, &a).await;
    let sin_dias = |mut v: Value| {
        for t in v["ciudades"][0]["transportadoras"].as_array_mut().unwrap() {
            let t = t.as_object_mut().unwrap();
            t.remove("dias_hasta_entregar");
            t.remove("entregas_medidas");
        }
        v
    };
    assert_eq!(sin_dias(despues.clone()), sin_dias(antes));
    let coordinadora = &despues["ciudades"][0]["transportadoras"][0];
    assert_eq!(
        (
            coordinadora["despachados"].as_u64(),
            coordinadora["entregados"].as_u64()
        ),
        (Some(2), Some(2))
    );
    assert_eq!(
        (
            coordinadora["dias_hasta_entregar"].as_f64(),
            coordinadora["entregas_medidas"].as_u64()
        ),
        (Some(1.0), Some(1)),
        "solo el de diciembre"
    );
    e.terminar().await;
}

/// REP-06 · Un pedido de agosto (se borra) y uno de diciembre (se queda), confirmados con la marca de la dueña: la
/// efectividad real da lo mismo después del borrado, también la de agosto solo (con los totales guardados).
#[tokio::test]
async fn la_efectividad_real_da_lo_mismo_despues_del_borrado() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "dueno.a").await;
    let empresa = a.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta A").await;
    let en = |id: i64, creado: &str, estado: &str, desde: &str| PedidoRecibido {
        estado: estado.into(),
        estado_desde: Some(desde.parse().unwrap()),
        ..pedido(id, creado, "573001112233", "Laura Gómez")
    };
    let agosto = "2026-08-03T15:00:00Z";
    let diciembre = "2026-12-01T15:00:00Z";
    e.registrar(
        &fuente,
        &[
            en(7201, agosto, "PENDIENTE CONFIRMACION", agosto),
            en(7202, diciembre, "PENDIENTE CONFIRMACION", diciembre),
        ],
    )
    .await;
    let de_agosto = e.id_del_pedido(7201, &a).await;
    let de_diciembre = e.id_del_pedido(7202, &a).await;
    gestion(&e, empresa, de_agosto, &a, "confirmado", "2026-08-03", "11:00").await;
    gestion(&e, empresa, de_diciembre, &a, "confirmado", "2026-12-01", "11:00").await;
    e.registrar(
        &fuente,
        &[
            en(7201, agosto, "PENDIENTE", "2026-08-03T17:00:00Z"),
            en(7202, diciembre, "PENDIENTE", "2026-12-01T17:00:00Z"),
        ],
    )
    .await;
    e.registrar(
        &fuente,
        &[
            en(7201, agosto, "ENTREGADO", "2026-08-06T15:00:00Z"),
            en(7202, diciembre, "DEVOLUCION", "2026-12-05T15:00:00Z"),
        ],
    )
    .await;
    let rutas = [
        "/api/v1/desempeno/efectividad?desde=2026-08-01&hasta=2026-08-31",
        "/api/v1/desempeno/efectividad?desde=2026-12-01&hasta=2026-12-31",
    ];
    let mut antes = Vec::new();
    for ruta in rutas {
        antes.push(get(&e, ruta, &a).await);
    }
    assert_eq!(antes[0]["personas"][0]["usuario_id"], a.id, "{}", antes[0]);
    assert_eq!(antes[0]["personas"][0]["cifras"]["entregados"], 1);
    assert_eq!(antes[0]["equipo"]["efectividad"], 1.0);
    assert_eq!(antes[1]["personas"][0]["cifras"]["devueltos"], 1);
    assert_eq!(antes[1]["equipo"]["efectividad"], 0.0);

    assert_eq!(borrar(&e, empresa, false).await.pedidos, 1);
    for (ruta, antes) in rutas.into_iter().zip(antes) {
        assert_eq!(get(&e, ruta, &a).await, antes, "{ruta}");
    }
    let guardados = "SELECT count(*) FROM reportes.efectividad_borrada WHERE empresa_id = $1";
    assert_eq!(contar(&e, guardados, empresa).await, 1);
    e.terminar().await;
}

/// NOV-02 a NOV-05 · Pedidos de agosto (se borran) y de diciembre (se quedan) que pasaron por novedad, con motivos,
/// solución en Dropi y en el seguimiento, y uno entregado sin novedad: el análisis de novedades da lo mismo después del
/// borrado, en todo el periodo, en agosto solo, con un motivo, sin texto y con una transportadora.
#[tokio::test]
async fn el_analisis_de_novedades_da_lo_mismo_despues_del_borrado() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "dueno.a").await;
    let empresa = a.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta A").await;
    let en =
        |id: i64, creado: &str, transportadora: &str, estado: &str, desde: &str, novedad: Option<&str>| {
            PedidoRecibido {
                estado: estado.into(),
                transportadora: transportadora.into(),
                estado_desde: Some(desde.parse().unwrap()),
                novedad: novedad.map(Into::into),
                soluciona_novedad: estado.contains("SOLUCIONADA"),
                ..pedido(id, creado, "573001112233", "Laura Gómez")
            }
        };
    let (agosto, diciembre) = ("2026-08-03T15:00:00Z", "2026-12-01T15:00:00Z");
    e.registrar(
        &fuente,
        &[
            en(
                8101,
                agosto,
                "ENVIA",
                "NOVEDAD",
                "2026-08-05T15:00:00Z",
                Some("No contesta Cliente"),
            ),
            en(8102, agosto, "ENVIA", "NOVEDAD", "2026-08-05T15:00:00Z", None),
            en(
                8103,
                agosto,
                "SERVIENTREGA",
                "ENTREGADO",
                "2026-08-06T15:00:00Z",
                None,
            ),
            en(
                8104,
                diciembre,
                "ENVIA",
                "NOVEDAD",
                "2026-12-03T15:00:00Z",
                Some("Texto libre del mensajero"),
            ),
        ],
    )
    .await;
    let seguir = |id: i64| {
        let e = &e;
        let a = &a;
        async move {
            let pedido = e.id_del_pedido(id, a).await;
            let r = e
                .pedir(
                    Method::POST,
                    &format!("/api/v1/pedidos/{pedido}/seguimientos"),
                    Some(json!({ "proceso": "novedad", "resultado": "solucionado" })),
                    Some(a),
                )
                .await;
            assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
        }
    };
    seguir(8102).await;
    e.registrar(
        &fuente,
        &[
            en(
                8101,
                agosto,
                "ENVIA",
                "NOVEDAD SOLUCIONADA",
                "2026-08-06T15:00:00Z",
                Some("No contesta Cliente"),
            ),
            en(8102, agosto, "ENVIA", "DEVOLUCION", "2026-08-08T15:00:00Z", None),
        ],
    )
    .await;
    e.registrar(
        &fuente,
        &[en(
            8101,
            agosto,
            "ENVIA",
            "ENTREGADO",
            "2026-08-07T15:00:00Z",
            Some("No contesta Cliente"),
        )],
    )
    .await;

    let rutas = [
        "/api/v1/novedades/analisis?desde=2026-08-01&hasta=2026-12-31",
        "/api/v1/novedades/analisis?desde=2026-08-01&hasta=2026-08-31",
        "/api/v1/novedades/analisis?desde=2026-08-01&hasta=2026-12-31&motivo=No%20contesta",
        "/api/v1/novedades/analisis?desde=2026-08-01&hasta=2026-12-31&sin_motivo=sin_texto",
        "/api/v1/novedades/analisis?desde=2026-08-01&hasta=2026-12-31&transportadora=ENVIA",
    ];
    let mut antes = Vec::new();
    for ruta in rutas {
        antes.push(get(&e, ruta, &a).await);
    }
    assert_eq!(antes[0]["enviados"], 4);
    assert_eq!(antes[0]["total"]["pedidos"], 3);
    assert_eq!(antes[1]["total"]["pedidos"], 2, "los de agosto");
    assert_eq!(antes[1]["total"]["con_solucion"]["entregados"], 1);
    assert_eq!(antes[1]["total"]["gestionados"]["devueltos"], 1);

    assert_eq!(borrar(&e, empresa, false).await.pedidos, 3);
    for (ruta, antes) in rutas.into_iter().zip(antes) {
        assert_eq!(get(&e, ruta, &a).await, antes, "{ruta}");
    }
    let guardados = contar(
        &e,
        "SELECT count(*) FROM reportes.motivos_de_novedad_borrados WHERE empresa_id = $1",
        empresa,
    )
    .await;
    assert_eq!(guardados, 2, "un motivo y «sin texto»");
    e.terminar().await;
}

/// LOG-01 a LOG-08 · Pedidos de agosto (se borran) y de diciembre (se quedan), confirmados, despachados y entregados o
/// devueltos: la logística da lo mismo después del borrado, en todo el periodo, en agosto solo y comparando diciembre
/// con agosto (un mes ya borrado), con sus tiempos y su dinero.
#[tokio::test]
async fn la_logistica_da_lo_mismo_despues_del_borrado_y_se_compara_con_un_mes_borrado() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Tienda A", "dueno.a").await;
    let empresa = a.empresa.unwrap();
    let fuente = e.fuente(empresa, "Cuenta A").await;
    let en = |id: i64, creado: &str, estado: &str, desde: &str| PedidoRecibido {
        estado: estado.into(),
        estado_desde: Some(desde.parse().unwrap()),
        flete: 18_000,
        con_recaudo: Some(true),
        ..pedido(id, creado, "573001112233", "Laura Gómez")
    };
    let (agosto, diciembre) = ("2026-08-03T15:00:00Z", "2026-12-03T15:00:00Z");
    e.registrar(
        &fuente,
        &[
            pedido(9101, agosto, "573001112233", "Laura"),
            pedido(9102, diciembre, "573001112233", "Laura"),
        ],
    )
    .await;
    for (estado, dias) in [("PENDIENTE", 4), ("EN TRANSITO", 5), ("ENTREGADO", 7)] {
        e.registrar(
            &fuente,
            &[
                en(9101, agosto, estado, &format!("2026-08-0{dias}T15:00:00Z")),
                en(
                    9102,
                    diciembre,
                    if estado == "ENTREGADO" {
                        "DEVOLUCION"
                    } else {
                        estado
                    },
                    &format!("2026-12-0{dias}T15:00:00Z"),
                ),
            ],
        )
        .await;
    }
    // El de agosto llega completo: sus tiempos son los de su historial en Dropi (salió un día antes de lo que se vio).
    let cambio = |estado: &str, en: &str| EntradaDeHistorial {
        estado: estado.into(),
        en: en.parse().unwrap(),
        novedad: None,
        soluciona_novedad: false,
    };
    e.registrar(
        &fuente,
        &[PedidoRecibido {
            dinero: Some(DineroRecibido::default()),
            historial: Some(vec![
                cambio("PENDIENTE CONFIRMACION", agosto),
                cambio("PENDIENTE", "2026-08-03T18:00:00Z"),
                cambio("EN TRANSITO", "2026-08-04T15:00:00Z"),
                cambio("ENTREGADO", "2026-08-07T15:00:00Z"),
            ]),
            ..en(9101, agosto, "ENTREGADO", "2026-08-07T15:00:00Z")
        }],
    )
    .await;
    let consultas = [
        json!({ "desde": "2026-08-01", "hasta": "2026-12-31", "vista": "producto" }),
        json!({ "desde": "2026-08-01", "hasta": "2026-08-31", "vista": "transportadora", "ruta": ["COORDINADORA"] }),
        json!({ "desde": "2026-12-01", "hasta": "2026-12-05", "vista": "ciudad", "comparar": "2026-08" }),
    ];
    let mut antes = Vec::new();
    for consulta in &consultas {
        let r = e
            .pedir(
                Method::POST,
                "/api/v1/logistica",
                Some(consulta.clone()),
                Some(&a),
            )
            .await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
        antes.push(r.cuerpo);
    }
    assert_eq!(antes[0]["total"]["confirmados"], 2);
    assert_eq!(antes[1]["total"]["entregados"], 1);
    let dias = antes[1]["total"]["dias_hasta_entregar"].as_f64().unwrap();
    assert!((dias - 3.0).abs() < 1e-6, "{dias}");
    assert_eq!(
        antes[2]["total_antes"]["entregados"], 1,
        "agosto, en el mismo rango de días"
    );

    assert_eq!(borrar(&e, empresa, false).await.pedidos, 1);
    for (consulta, antes) in consultas.iter().zip(antes) {
        let despues = e
            .pedir(
                Method::POST,
                "/api/v1/logistica",
                Some(consulta.clone()),
                Some(&a),
            )
            .await
            .cuerpo;
        assert_eq!(despues, antes, "{consulta}");
    }
    e.terminar().await;
}
