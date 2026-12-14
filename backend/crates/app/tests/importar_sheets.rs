//! OPS-01 · El importador del Google Sheets con PostgreSQL real y el rol `notiasis_app` (RLS): un libro como los que
//! dejaba el Apps Script, el simulacro (hace todo, no deja nada y da el mismo informe), la importación (cada pestaña
//! a su lugar) y la repetición (no duplica nada). La otra empresa no se toca.

#![allow(clippy::unwrap_used, clippy::type_complexity)]

mod comun;

use app::importar_sheets::{ConfigLegada, Informe, Libro, Pestana, importar};
use comun::{Entorno, pedido_recibido};
use pedidos::api::PedidoRecibido;
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use sqlx::PgPool;

const CONFIG: &str = r#"{
  "etiquetas": ["No contesta", "Dirección incompleta"],
  "plantillas": [
    {"nombre": "Aviso 1", "producto": "", "mensaje": "Hola {nombre}, te escribimos por tu pedido de {producto}."},
    {"nombre": "Aviso 2 con anticipo", "producto": "Crema", "mensaje": "Hola {nombre}, para enviar tu {producto} necesitamos un anticipo."},
    {"nombre": "", "producto": "", "mensaje": "Sin nombre"}
  ],
  "cortesGestion": ["08:00", "12:00", "18:00"],
  "cortesPlataforma": ["8:00", "23:55"],
  "horarioDia": ["06:30", "21:00"],
  "syncDia": 5
}"#;

const CORTES: [&str; 27] = [
    "Fecha",
    "Hora programada",
    "Hora real",
    "Tipo",
    "Persona",
    "Pendientes",
    "Verde (hoy)",
    "Amarillo (1 día)",
    "Naranja (2 días)",
    "Rojo (+2 días)",
    "Gestionados en el corte",
    "Gestionados en el día",
    "Notas en el día",
    "Etiquetas usadas",
    "Creados en el día",
    "Confirmados (de los creados hoy)",
    "Cancelados (de los creados hoy)",
    "Por despachar",
    "En camino",
    "En oficina",
    "Novedad",
    "Entregados (actualizados hoy)",
    "Devoluciones (actualizadas hoy)",
    "Confirmados en el corte",
    "Cancelados en el corte",
    "Confirmados en el día",
    "Cancelados en el día",
];

/// Una fila de un corte de gestión del 2 de diciembre a las 08:00 (tomado 08:01) con las cifras de la empresa.
fn fila_de_corte(
    programada: &str,
    persona: &str,
    pendientes: &str,
    persona_cifras: [&str; 4],
    etiquetas: &str,
    del_corte: [&str; 4],
) -> Vec<String> {
    let [gc, gd, notas, _] = persona_cifras;
    let [cc, xc, cd, xd] = del_corte;
    [
        "2026-12-02",
        programada,
        "08:01",
        "Gestión",
        persona,
        pendientes,
        "1",
        "1",
        "1",
        "0",
        gc,
        gd,
        notas,
        etiquetas,
        "3",
        "1",
        "1",
        "1",
        "0",
        "0",
        "0",
        "0",
        "0",
        cc,
        xc,
        cd,
        xd,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// La copia del Sheets: los encabezados del Apps Script y filas de cada caso. Los números de pedido van como
/// números y una fecha como fecha de Excel, como pueden quedar al descargar la copia.
fn libro_del_sheets() -> Vec<u8> {
    let mut libro = Workbook::new();
    let hojas: Vec<(&str, Vec<&str>, Vec<Vec<String>>)> = vec![
        (
            "Usuarios",
            vec![
                "Usuario o correo",
                "Nombre",
                "Rol",
                "Estado",
                "Clave (cifrada)",
                "Sal",
                "Creado",
                "Último ingreso",
                "Permisos",
            ],
            vec![
                fila(&[
                    "dueno",
                    "Dueño de Tienda Notiasis",
                    "Administrador",
                    "Activo",
                    "h",
                    "s",
                    "2026-01-01",
                    "",
                    "",
                ]),
                fila(&[
                    "Ana",
                    "Ana  Pérez",
                    "Confirmador",
                    "Activo",
                    "h",
                    "s",
                    "2026-01-01",
                    "",
                    "gestionar_pedidos,ver_dropi",
                ]),
                fila(&[
                    "luis",
                    "Luis Gómez",
                    "Confirmador",
                    "Pendiente",
                    "h",
                    "s",
                    "2026-01-01",
                    "",
                    "",
                ]),
                fila(&[
                    "mal usuario",
                    "Mal",
                    "Confirmador",
                    "Activo",
                    "h",
                    "s",
                    "2026-01-01",
                    "",
                    "",
                ]),
            ],
        ),
        (
            "Estados",
            vec!["Estado de Dropi", "Grupo", "Grupo sugerido"],
            vec![
                fila(&[
                    "PENDIENTE CONFIRMACION",
                    "Pendiente confirmación",
                    "Pendiente confirmación",
                ]),
                fila(&["GUIA GENERADA", "Por despachar", "Por despachar"]),
                fila(&["NOVEDAD RARA", "En camino", "Novedad"]),
                fila(&["CANCELADO", "Cancelado", "Cancelado"]),
            ],
        ),
        (
            "Gestiones",
            vec![
                "ID",
                "Fecha",
                "Hora",
                "Pedido",
                "Persona",
                "Resultado",
                "Fecha programada",
                "Anticipo",
                "Nota",
                "Anulada",
            ],
            vec![
                fila(&[
                    "a1b2c3d4",
                    "2026-12-01",
                    "09:00",
                    "1001",
                    "Ana Pérez",
                    "Aviso 1",
                    "",
                    "No",
                    "",
                    "No",
                ]),
                fila(&[
                    "b1b2c3d4",
                    "2026-12-01",
                    "11:00",
                    "1001",
                    "Ana Pérez",
                    "Programado",
                    "2026-12-03",
                    "Sí",
                    "Llamar el miércoles",
                    "No",
                ]),
                fila(&[
                    "c1b2c3d4",
                    "FECHA",
                    "10:00",
                    "1002",
                    "Ana Pérez",
                    "Confirmado",
                    "",
                    "",
                    "",
                    "No",
                ]),
                fila(&[
                    "d1b2c3d4",
                    "2026-12-02",
                    "10:05",
                    "1003",
                    "Pedro Antiguo",
                    "Cancelado",
                    "",
                    "",
                    "Cliente no quiso",
                    "No",
                ]),
                fila(&[
                    "e1b2c3d4",
                    "2026-12-02",
                    "10:06",
                    "1003",
                    "Ana Pérez",
                    "Confirmado",
                    "",
                    "",
                    "",
                    "Sí",
                ]),
                fila(&[
                    "f1b2c3d4",
                    "2026-12-02",
                    "12:00",
                    "9999",
                    "Ana Pérez",
                    "Aviso 2",
                    "",
                    "",
                    "",
                    "No",
                ]),
            ],
        ),
        (
            "Bitácora",
            vec![
                "ID",
                "Fecha",
                "Hora",
                "Pedido",
                "Persona",
                "Etiquetas",
                "Nota",
                "Estado en Dropi",
            ],
            vec![
                fila(&[
                    "c1b2c3d4",
                    "2026-12-02",
                    "10:00",
                    "1002",
                    "Ana Pérez",
                    "",
                    "Confirmado",
                    "GUIA GENERADA",
                ]),
                fila(&[
                    "n1",
                    "2026-12-01",
                    "09:01",
                    "1001",
                    "Ana Pérez",
                    "No contesta, Volver a llamar",
                    "",
                    "PENDIENTE CONFIRMACION",
                ]),
                fila(&[
                    "n2",
                    "2026-12-01",
                    "09:30",
                    "1001",
                    "Luis Gómez",
                    "",
                    "Pidió otro color",
                    "",
                ]),
            ],
        ),
        (
            "Cambios",
            vec![
                "Fecha",
                "Hora",
                "Pedido",
                "Resultado",
                "Estado nuevo",
                "Persona",
                "Creado",
                "Registrado",
            ],
            vec![
                fila(&[
                    "2026-12-02",
                    "10:31",
                    "1002",
                    "Confirmado",
                    "GUIA GENERADA",
                    "Ana Pérez",
                    "2026-12-01",
                    "2026-12-02 10:35",
                ]),
                fila(&[
                    "2026-12-02",
                    "11:00",
                    "1003",
                    "Cancelado",
                    "CANCELADO",
                    "Pedro Antiguo",
                    "2026-12-01",
                    "2026-12-02 11:05",
                ]),
                fila(&[
                    "2026-12-02",
                    "11:00",
                    "1003",
                    "Cancelado",
                    "CANCELADO",
                    "Pedro Antiguo",
                    "2026-12-01",
                    "2026-12-02 11:10",
                ]),
                fila(&[
                    "2026-12-02",
                    "12:00",
                    "1001",
                    "Confirmado",
                    "ESTADO DESCONOCIDO",
                    "Sin marcar",
                    "2026-12-01",
                    "2026-12-02 12:05",
                ]),
            ],
        ),
        (
            "Cortes",
            CORTES.to_vec(),
            vec![
                fila_de_corte(
                    "08:00",
                    "Ana Pérez",
                    "3",
                    ["2", "2", "3", ""],
                    "Aviso 1: 1 | Programado: 1 | Esperando anticipo: 1",
                    ["1", "0", "1", "0"],
                ),
                fila_de_corte(
                    "08:00",
                    "Pedro Antiguo",
                    "3",
                    ["1", "1", "1", ""],
                    "",
                    ["0", "1", "0", "1"],
                ),
                fila_de_corte(
                    "08:00",
                    "Sin marcar",
                    "3",
                    ["0", "0", "0", ""],
                    "",
                    ["0", "0", "0", "0"],
                ),
                fila_de_corte(
                    "08:00",
                    "Equipo",
                    "3",
                    ["3", "3", "4", ""],
                    "Aviso 1: 1 | Programado: 1 | Esperando anticipo: 1",
                    ["1", "1", "1", "1"],
                ),
                fila(&[
                    "2026-12-02",
                    "08:00",
                    "08:01",
                    "Plataforma",
                    "Todos",
                    "3",
                    "1",
                    "1",
                    "1",
                    "0",
                    "",
                    "",
                    "",
                    "",
                    "3",
                    "1",
                    "1",
                    "1",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "",
                    "",
                    "1",
                    "1",
                ]),
                fila_de_corte(
                    "manual",
                    "Equipo",
                    "3",
                    ["0", "0", "0", ""],
                    "",
                    ["0", "0", "0", "0"],
                ),
                fila_de_corte(
                    "12:00",
                    "Equipo",
                    "5",
                    ["0", "0", "0", ""],
                    "",
                    ["0", "0", "0", "0"],
                ),
            ],
        ),
        (
            "Pedidos Dropi",
            vec!["ID", "Creado", "Actualizado", "Estado Dropi"],
            vec![
                fila(&[
                    "1001",
                    "2026-12-01 10:00",
                    "2026-12-01 10:00",
                    "PENDIENTE CONFIRMACION",
                ]),
                fila(&["1002", "2026-12-01 10:00", "2026-12-02 10:30", "GUIA GENERADA"]),
                fila(&["1003", "2026-12-01 10:00", "2026-12-02 11:00", "CANCELADO"]),
            ],
        ),
        (
            "Productos",
            vec![
                "Nombre exacto en Dropi",
                "IDs de Dropi (separados por coma)",
                "Precio x1",
                "Precio x2",
                "Precio x3",
                "Especificaciones",
                "Proveedor",
                "ID proveedor",
            ],
            vec![
                fila(&[
                    "Crema facial",
                    "555, 556",
                    "$79.900",
                    "139900",
                    "",
                    "Crema hidratante de 50 ml",
                    "Proveedor Uno",
                    "P-77",
                ]),
                fila(&["", "777", "10000", "", "", "", "", ""]),
                fila(&["crema  facial", "558", "1", "", "", "", "", ""]),
                fila(&["Serum", "555", "50000", "", "", "", "proveedor uno", ""]),
            ],
        ),
        (
            "Transportadoras",
            vec!["Ciudad", "Transportadora", "Nota"],
            vec![
                fila(&["Armenia", "TCC", ""]),
                fila(&["Barranquilla", "Coordinadora / Envía", ""]),
                fila(&["Pereira", "INTERRAPIDISIMO", "Solo contraentrega"]),
                fila(&["Cali", "Servientrega", ""]),
                fila(&["", "TCC", ""]),
                fila(&["Bogotá", "Envía", ""]),
            ],
        ),
        (
            "Oficinas",
            vec!["Departamento", "Ciudad", "Dirección", "Transportadora", "Nota"],
            vec![
                fila(&[
                    "Antioquia",
                    "Andes",
                    "RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87",
                    "Interrapidísimo",
                    "",
                ]),
                fila(&[
                    "ANTIOQUIA",
                    "ANDES",
                    "OFICINA INTER ANDES/KR 51 50 87",
                    "Interrapidísimo",
                    "",
                ]),
                fila(&[
                    "Antioquia",
                    "Andes",
                    "KR 50 # 49-20 LOCAL 3",
                    "TCC",
                    "Al lado del parque",
                ]),
                fila(&[
                    "Antioquia",
                    "Andes",
                    "CL 49 # 50-10",
                    "Envía",
                    "Llamar al 310 555 1234",
                ]),
                fila(&["", "", "abc", "", ""]),
            ],
        ),
    ];
    let como_fecha = Format::new().set_num_format("yyyy-mm-dd");
    for (nombre, encabezado, filas) in hojas {
        let hoja = libro.add_worksheet();
        hoja.set_name(nombre).unwrap();
        for (columna, titulo) in encabezado.iter().enumerate() {
            hoja.write_string(0, u16::try_from(columna).unwrap(), *titulo)
                .unwrap();
        }
        for (i, fila) in filas.iter().enumerate() {
            let i = u32::try_from(i + 1).unwrap();
            for (columna, texto) in fila.iter().enumerate() {
                let columna = u16::try_from(columna).unwrap();
                if texto == "FECHA" {
                    let fecha = ExcelDateTime::parse_from_str("2026-12-02").unwrap();
                    hoja.write_datetime_with_format(i, columna, &fecha, &como_fecha)
                        .unwrap();
                } else if !texto.is_empty() && texto.len() <= 6 && texto.chars().all(|c| c.is_ascii_digit()) {
                    hoja.write_number(i, columna, texto.parse::<f64>().unwrap())
                        .unwrap();
                } else if !texto.is_empty() {
                    hoja.write_string(i, columna, texto).unwrap();
                }
            }
        }
    }
    libro.save_to_buffer().unwrap()
}

fn fila(celdas: &[&str]) -> Vec<String> {
    celdas.iter().map(|c| (*c).to_owned()).collect()
}

async fn contar(pool: &PgPool, consulta: &'static str, empresa: i64) -> i64 {
    sqlx::query_scalar(consulta)
        .bind(empresa)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Cuántas filas tiene la empresa en cada tabla que el importador toca.
async fn huella(pool: &PgPool, empresa: i64) -> Vec<i64> {
    let mut cuentas = Vec::new();
    for consulta in [
        "SELECT count(*) FROM empresas.miembro WHERE empresa_id = $1",
        "SELECT count(*) FROM empresas.miembro_permiso WHERE empresa_id = $1",
        "SELECT count(*) FROM pedidos.estado_externo WHERE empresa_id = $1",
        "SELECT count(*) FROM pedidos.historial_estado WHERE empresa_id = $1",
        "SELECT count(*) FROM gestion.gestion WHERE empresa_id = $1",
        "SELECT count(*) FROM gestion.nota WHERE empresa_id = $1",
        "SELECT count(*) FROM gestion.nota_etiqueta WHERE empresa_id = $1",
        "SELECT count(*) FROM gestion.etiqueta WHERE empresa_id = $1",
        "SELECT count(*) FROM gestion.atribucion WHERE empresa_id = $1 AND usuario_id IS NOT NULL",
        "SELECT count(*) FROM notificaciones.plantilla WHERE empresa_id = $1",
        "SELECT count(*) FROM cortes.hora_programada WHERE empresa_id = $1",
        "SELECT count(*) FROM cortes.corte WHERE empresa_id = $1",
        "SELECT count(*) FROM cortes.corte_persona WHERE empresa_id = $1",
        "SELECT count(*) FROM configuracion.ajustes WHERE empresa_id = $1",
        "SELECT count(*) FROM productos.proveedor WHERE empresa_id = $1",
        "SELECT count(*) FROM productos.producto WHERE empresa_id = $1",
        "SELECT count(*) FROM productos.id_externo WHERE empresa_id = $1",
        "SELECT count(*) FROM productos.precio WHERE empresa_id = $1",
        "SELECT count(*) FROM pedidos.linea WHERE empresa_id = $1 AND producto_id IS NOT NULL",
        "SELECT count(*) FROM envios.recomendacion WHERE empresa_id = $1",
        "SELECT coalesce(sum(version), 0) FROM envios.recomendacion WHERE empresa_id = $1",
        "SELECT count(*) FROM envios.oficina WHERE empresa_id = $1",
    ] {
        cuentas.push(contar(pool, consulta, empresa).await);
    }
    cuentas
}

fn cuentas(informe: &Informe, pestana: Pestana) -> (usize, usize, usize, usize) {
    let c = &informe.pestanas[&pestana];
    (c.leidas, c.importadas, c.ya_estaban, c.omitidas.values().sum())
}

#[tokio::test]
async fn el_sheets_pasa_a_la_empresa_con_simulacro_informe_y_sin_duplicar() {
    let e = Entorno::nuevo().await;
    let empresa = e
        .empresa_con_propietario("Tienda Notiasis", "dueno")
        .await
        .empresa
        .unwrap();
    let otra = e
        .empresa_con_propietario("Otra tienda", "otra")
        .await
        .empresa
        .unwrap();
    let fuente = e.fuente(empresa, "Cuenta principal").await;
    e.registrar(
        &fuente,
        &[
            pedido_recibido(1001),
            pedido_recibido(1002),
            pedido_recibido(1003),
        ],
    )
    .await;
    // Dropi confirmó el 1002 a las 10:30 del 2 de diciembre y nadie lo marcó en la plataforma: el equipo seguía en
    // el Sheets (marcha en paralelo).
    let confirmado = PedidoRecibido {
        estado: "GUIA GENERADA".into(),
        estado_desde: Some("2026-12-02T15:30:00Z".parse().unwrap()),
        ..pedido_recibido(1002)
    };
    e.registrar(&fuente, &[confirmado]).await;
    let libro = Libro::desde_bytes(libro_del_sheets()).unwrap();
    let config = ConfigLegada::desde_json(CONFIG).unwrap();
    let p = &e.base.propietario;
    // Bogotá ya se editó en la plataforma: lo del Sheets no la cambia.
    sqlx::query("UPDATE envios.recomendacion SET version = 2 WHERE empresa_id = $1 AND ciudad = 'Bogotá'")
        .bind(empresa)
        .execute(p)
        .await
        .unwrap();
    let antes = huella(p, empresa).await;
    let otra_antes = huella(p, otra).await;

    // El simulacro hace todo y lo revierte.
    let simulacro = importar(&e.base.app, empresa, &libro, Some(&config), true)
        .await
        .unwrap();
    assert!(simulacro.simulacro);
    assert_eq!(huella(p, empresa).await, antes);
    assert_eq!(
        contar(
            p,
            "SELECT count(*) FROM auditoria.registro WHERE empresa_id = $1 AND accion = 'sheets.importado'",
            empresa
        )
        .await,
        0
    );

    let informe = importar(&e.base.app, empresa, &libro, Some(&config), false)
        .await
        .unwrap();
    let texto = informe.to_string();
    assert_eq!(
        simulacro
            .to_string()
            .replace("SIMULACRO: no se guardó nada. Así quedaría:\n", ""),
        texto,
        "el simulacro dice lo mismo que la importación"
    );
    assert!(
        texto.starts_with("Importación del Google Sheets a «Tienda Notiasis»"),
        "{texto}"
    );
    assert!(
        !texto.contains("Laura") && !texto.contains("Calle") && !texto.contains("300"),
        "sin datos de clientes: {texto}"
    );

    // Usuarios: el dueño ya estaba; «mal usuario» no es un usuario válido.
    assert_eq!(cuentas(&informe, Pestana::Usuarios), (4, 2, 1, 1));
    assert_eq!(informe.cuentas_nuevas, ["ana", "luis"]);
    assert_eq!(informe.personas_sin_cuenta, ["Pedro Antiguo"]);
    let miembros: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT u.usuario::text, m.nombre_visible, m.rol::text, m.estado::text \
         FROM empresas.miembro m JOIN identidad.usuario u ON u.id = m.usuario_id \
         WHERE m.empresa_id = $1 ORDER BY m.nombre_visible",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    let fila_de = |usuario: &str, nombre: &str, rol: &str, estado: &str| {
        (
            usuario.to_owned(),
            nombre.to_owned(),
            rol.to_owned(),
            estado.to_owned(),
        )
    };
    assert_eq!(
        miembros,
        [
            fila_de("ana", "Ana Pérez", "confirmador", "activo"),
            fila_de("dueno", "Dueño de Tienda Notiasis", "administrador", "activo"),
            fila_de("luis", "Luis Gómez", "confirmador", "pendiente"),
            fila_de(
                &format!("legado.{empresa}.1"),
                "Pedro Antiguo",
                "confirmador",
                "retirado"
            ),
        ]
    );
    let (permisos, sin_contrasena): (Vec<String>, bool) = sqlx::query_as(
        "SELECT array_agg(mp.permiso::text ORDER BY mp.permiso::text), bool_and(u.hash_contrasena IS NULL) \
         FROM empresas.miembro_permiso mp JOIN identidad.usuario u ON u.id = mp.usuario_id \
         WHERE mp.empresa_id = $1 AND u.usuario = 'ana'",
    )
    .bind(empresa)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(permisos, ["gestionar_pedidos", "ver_pedidos"]);
    assert!(sin_contrasena, "entra con su enlace de activación");

    // Estados: los nuevos se crean; si en el Sheets les cambiaron el grupo, esa decisión pasa a la plataforma.
    assert_eq!(cuentas(&informe, Pestana::Estados), (4, 2, 2, 0));
    let grupo: String = sqlx::query_scalar(
        "SELECT grupo::text FROM pedidos.estado_externo WHERE empresa_id = $1 AND nombre = 'NOVEDAD RARA'",
    )
    .bind(empresa)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(grupo, "en_camino");

    // Gestiones: sin la anulada ni la del pedido que no está; la fecha de Excel también se lee.
    assert_eq!(cuentas(&informe, Pestana::Gestiones), (6, 4, 0, 2));
    assert_eq!(
        informe.pedidos_ausentes,
        Some((1, "2026-12-02".to_owned(), "2026-12-02".to_owned()))
    );
    let gestiones: Vec<(String, String, String, Option<String>, bool, Option<String>)> = sqlx::query_as(
        "SELECT g.id_legado, g.resultado::text, to_char(g.registrada_en AT TIME ZONE 'America/Bogota', 'YYYY-MM-DD HH24:MI'), \
                g.programada_para::text, g.esperando_anticipo, g.nota \
         FROM gestion.gestion g WHERE g.empresa_id = $1 ORDER BY g.registrada_en",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    assert_eq!(gestiones.len(), 4);
    assert_eq!(
        gestiones[1],
        (
            "b1b2c3d4|1001|2026-12-01 11:00".to_owned(),
            "programado".to_owned(),
            "2026-12-01 11:00".to_owned(),
            Some("2026-12-03".to_owned()),
            true,
            Some("Llamar el miércoles".to_owned())
        )
    );
    assert_eq!(gestiones[2].0, "c1b2c3d4|1002|2026-12-02 10:00");

    // Bitácora: sin la copia de la gestión; la etiqueta que ya no estaba en CONFIG queda inactiva.
    assert_eq!(cuentas(&informe, Pestana::Bitacora), (3, 2, 0, 1));
    let etiquetas: Vec<(String, bool)> =
        sqlx::query_as("SELECT nombre, activa FROM gestion.etiqueta WHERE empresa_id = $1 ORDER BY nombre")
            .bind(empresa)
            .fetch_all(p)
            .await
            .unwrap();
    assert_eq!(
        etiquetas,
        [
            ("Dirección incompleta".to_owned(), true),
            ("No contesta".to_owned(), true),
            ("Volver a llamar".to_owned(), false)
        ]
    );
    let (con_etiquetas, estado): (i64, String) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM gestion.nota_etiqueta ne WHERE ne.nota_id = n.id), e.nombre \
         FROM gestion.nota n JOIN pedidos.estado_externo e ON e.id = n.estado_externo_id \
         WHERE n.empresa_id = $1 AND n.id_legado LIKE 'n1|%'",
    )
    .bind(empresa)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!((con_etiquetas, estado.as_str()), (2, "PENDIENTE CONFIRMACION"));

    // Cambios: la salida que la plataforma ya tenía sin marcar pasa a Ana; la que no tenía entra como importada.
    assert_eq!(cuentas(&informe, Pestana::Cambios), (4, 1, 1, 2));
    let atribuciones: Vec<(i64, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT p.id_externo, a.resultado::text, u.usuario::text, h.importado \
         FROM gestion.atribucion a JOIN pedidos.pedido p ON p.id = a.pedido_id \
         JOIN pedidos.historial_estado h ON h.id = a.historial_estado_id \
         LEFT JOIN identidad.usuario u ON u.id = a.usuario_id \
         WHERE a.empresa_id = $1 ORDER BY p.id_externo",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    assert_eq!(
        atribuciones,
        [
            (1002, "confirmado".to_owned(), Some("ana".to_owned()), false),
            (
                1003,
                "cancelado".to_owned(),
                Some(format!("legado.{empresa}.1")),
                true
            ),
        ]
    );

    // Cortes: el de gestión con sus cuatro filas y el de plataforma; sin el manual ni el del semáforo que no suma.
    assert_eq!(cuentas(&informe, Pestana::Cortes), (7, 5, 0, 2));
    let resultados: serde_json::Value = sqlx::query_scalar(
        "SELECT cp.resultados FROM cortes.corte_persona cp JOIN identidad.usuario u ON u.id = cp.usuario_id \
         WHERE cp.empresa_id = $1 AND u.usuario = 'ana'",
    )
    .bind(empresa)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(
        resultados,
        serde_json::json!({ "aviso_1": 1, "programado": 1, "esperando_anticipo": 1 })
    );
    assert_eq!(
        contar(
            p,
            "SELECT count(*) FROM cortes.corte_persona WHERE empresa_id = $1",
            empresa
        )
        .await,
        4
    );

    // CONFIG: plantillas con su aviso por el nombre, horas de los cortes y horario de día.
    // El producto del Sheets pasa a los productos del catálogo cuyo nombre lo contiene.
    let plantillas: Vec<(String, Option<i16>, Option<bool>, bool, Vec<String>)> = sqlx::query_as(
        "SELECT p.nombre, p.para_aviso, p.con_anticipo, p.activa, \
                ARRAY(SELECT pr.nombre FROM notificaciones.plantilla_producto pp \
                      JOIN productos.producto pr ON pr.empresa_id = pp.empresa_id AND pr.id = pp.producto_id \
                      WHERE pp.empresa_id = p.empresa_id AND pp.plantilla_id = p.id ORDER BY pr.nombre) \
         FROM notificaciones.plantilla p WHERE p.empresa_id = $1 ORDER BY p.nombre",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    assert_eq!(
        plantillas,
        [
            ("Aviso 1".to_owned(), Some(1), None, true, Vec::new()),
            (
                "Aviso 2 con anticipo".to_owned(),
                Some(2),
                Some(true),
                true,
                vec!["Crema facial".to_owned()]
            ),
        ]
    );
    let horas: Vec<String> = sqlx::query_scalar(
        "SELECT to_char(hora, 'HH24:MI') FROM cortes.hora_programada WHERE empresa_id = $1 AND tipo = 'plataforma' ORDER BY hora",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    assert_eq!(horas, ["08:00", "23:55"]);
    let horario: (String, String) = sqlx::query_as(
        "SELECT to_char(horario_dia_inicio, 'HH24:MI'), to_char(horario_dia_fin, 'HH24:MI') FROM configuracion.ajustes \
         WHERE empresa_id = $1",
    )
    .bind(empresa)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(horario, ("06:30".to_owned(), "21:00".to_owned()));
    assert!(
        texto.contains("Del 2026-12-01 al 2026-12-01: 3 en la hoja, 3 en la plataforma"),
        "{texto}"
    );
    assert_eq!(
        contar(
            p,
            "SELECT count(*) FROM auditoria.registro WHERE empresa_id = $1 AND accion = 'sheets.importado'",
            empresa
        )
        .await,
        1
    );

    // Productos: con sus IDs y sus precios desde el primer día del historial; las líneas de los pedidos quedan con
    // su producto. El ID que ya era de otro producto se queda con ese.
    assert_eq!(cuentas(&informe, Pestana::Productos), (4, 2, 0, 2));
    let precios: Vec<(String, i16, i64, String, Option<String>)> = sqlx::query_as(
        "SELECT p.nombre, pr.cantidad, pr.precio::bigint, lower(pr.vigencia)::text, v.nombre \
         FROM productos.precio pr JOIN productos.producto p ON p.id = pr.producto_id \
         LEFT JOIN productos.proveedor v ON v.id = p.proveedor_id \
         WHERE pr.empresa_id = $1 ORDER BY p.nombre, pr.cantidad",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    let proveedor = Some("Proveedor Uno".to_owned());
    assert_eq!(
        precios,
        [
            (
                "Crema facial".to_owned(),
                1,
                79_900,
                "2026-12-01".to_owned(),
                proveedor.clone()
            ),
            (
                "Crema facial".to_owned(),
                2,
                139_900,
                "2026-12-01".to_owned(),
                proveedor.clone()
            ),
            ("Serum".to_owned(), 1, 50_000, "2026-12-01".to_owned(), proveedor),
        ]
    );
    let ids: Vec<(i64, String)> = sqlx::query_as(
        "SELECT i.id_externo, p.nombre FROM productos.id_externo i JOIN productos.producto p ON p.id = i.producto_id \
         WHERE i.empresa_id = $1 ORDER BY i.id_externo",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    assert_eq!(
        ids,
        [(555, "Crema facial".to_owned()), (556, "Crema facial".to_owned())]
    );
    let proveedores: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT nombre, id_externo FROM productos.proveedor WHERE empresa_id = $1")
            .bind(empresa)
            .fetch_all(p)
            .await
            .unwrap();
    assert_eq!(
        proveedores,
        [("Proveedor Uno".to_owned(), Some("P-77".to_owned()))]
    );
    assert_eq!(
        contar(
            p,
            "SELECT count(*) FROM pedidos.linea l JOIN productos.producto p ON p.id = l.producto_id \
             WHERE l.empresa_id = $1 AND p.nombre = 'Crema facial'",
            empresa
        )
        .await,
        3
    );
    assert!(
        texto.contains(
            "Precios vigentes desde el 2026-12-01. Líneas de pedidos que quedan con su producto: 3"
        ),
        "{texto}"
    );
    assert!(
        texto.contains("IDs de Dropi que ya eran de otro producto (se quedan con ese): 1"),
        "{texto}"
    );

    // Transportadoras: la de ejemplo que nadie ha editado toma lo del Sheets; la que ya se editó se deja.
    assert_eq!(cuentas(&informe, Pestana::Transportadoras), (6, 2, 1, 3));
    let recomendaciones: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT r.ciudad, t.nombre, a.nombre, r.nota FROM envios.recomendacion r \
         JOIN envios.transportadora t ON t.id = r.transportadora_id \
         LEFT JOIN envios.transportadora a ON a.id = r.alterna_id \
         WHERE r.empresa_id = $1 AND r.ciudad IN ('Barranquilla', 'Bogotá', 'Pereira') ORDER BY r.ciudad",
    )
    .bind(empresa)
    .fetch_all(p)
    .await
    .unwrap();
    assert_eq!(
        recomendaciones,
        [
            (
                "Barranquilla".to_owned(),
                "Coordinadora".to_owned(),
                Some("Envía".to_owned()),
                None
            ),
            (
                "Bogotá".to_owned(),
                "TCC".to_owned(),
                None,
                Some("Derocha Express solo si la bodega es de Bogotá".to_owned())
            ),
            (
                "Pereira".to_owned(),
                "Interrapidísimo".to_owned(),
                None,
                Some("Solo contraentrega".to_owned())
            ),
        ]
    );
    assert!(
        texto.contains("Ciudades de ejemplo de la plataforma que toman lo del Sheets: 1"),
        "{texto}"
    );

    // Oficinas: la nueva entra; la de ejemplo ya estaba (aunque se escriba distinto) y la del celular no entra.
    assert_eq!(cuentas(&informe, Pestana::Oficinas), (5, 1, 2, 2));
    let oficina: (String, Option<String>, Option<String>, bool) = sqlx::query_as(
        "SELECT o.ciudad, t.nombre, o.nota, o.municipio_id IS NOT NULL FROM envios.oficina o \
         LEFT JOIN envios.transportadora t ON t.id = o.transportadora_id \
         WHERE o.empresa_id = $1 AND o.direccion = 'KR 50 # 49-20 LOCAL 3'",
    )
    .bind(empresa)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(
        oficina,
        (
            "Andes".to_owned(),
            Some("TCC".to_owned()),
            Some("Al lado del parque".to_owned()),
            true
        )
    );
    assert!(
        texto.contains("Nuevas (revíselas en Envíos): Andes: KR 50 # 49-20 LOCAL 3"),
        "{texto}"
    );
    assert!(!texto.contains("310 555"), "{texto}");

    // Otra vez (la importación final del día D): no duplica nada.
    let importado = huella(p, empresa).await;
    let otra_vez = importar(&e.base.app, empresa, &libro, Some(&config), false)
        .await
        .unwrap();
    assert_eq!(huella(p, empresa).await, importado);
    assert_eq!(cuentas(&otra_vez, Pestana::Usuarios), (4, 0, 3, 1));
    assert_eq!(cuentas(&otra_vez, Pestana::Estados), (4, 0, 4, 0));
    assert_eq!(cuentas(&otra_vez, Pestana::Gestiones), (6, 0, 4, 2));
    assert_eq!(cuentas(&otra_vez, Pestana::Bitacora), (3, 0, 2, 1));
    assert_eq!(cuentas(&otra_vez, Pestana::Cambios), (4, 0, 2, 2));
    assert_eq!(cuentas(&otra_vez, Pestana::Cortes), (7, 0, 5, 2));
    assert_eq!(cuentas(&otra_vez, Pestana::Productos), (4, 0, 2, 2));
    assert_eq!(cuentas(&otra_vez, Pestana::Transportadoras), (6, 0, 3, 3));
    assert_eq!(cuentas(&otra_vez, Pestana::Oficinas), (5, 0, 3, 2));
    assert!(otra_vez.cuentas_nuevas.is_empty() && otra_vez.personas_sin_cuenta.is_empty());

    // La otra empresa no cambió.
    assert_eq!(huella(p, otra).await, otra_antes);
    e.terminar().await;
}

#[tokio::test]
async fn sin_la_cuenta_de_dropi_no_se_importa_nada() {
    let e = Entorno::nuevo().await;
    let empresa = e
        .empresa_con_propietario("Tienda nueva", "duena")
        .await
        .empresa
        .unwrap();
    let libro = Libro::desde_bytes(libro_del_sheets()).unwrap();
    let error = importar(&e.base.app, empresa, &libro, None, false)
        .await
        .unwrap_err();
    assert!(error.contains("aún no tiene su cuenta de Dropi"), "{error}");
    assert_eq!(
        contar(
            &e.base.propietario,
            "SELECT count(*) FROM empresas.miembro WHERE empresa_id = $1",
            empresa
        )
        .await,
        1
    );
    e.terminar().await;
}

#[test]
fn un_archivo_que_no_es_la_copia_del_sheets_no_se_lee() {
    let mut libro = Workbook::new();
    let hoja = libro.add_worksheet();
    hoja.set_name("Gestiones").unwrap();
    hoja.write_string(0, 0, "Pedido").unwrap();
    let error = Libro::desde_bytes(libro.save_to_buffer().unwrap()).unwrap_err();
    assert!(
        error.contains("«Gestiones» no tiene las columnas del sistema anterior"),
        "{error}"
    );

    let mut libro = Workbook::new();
    libro.add_worksheet().set_name("Hoja 1").unwrap();
    let error = Libro::desde_bytes(libro.save_to_buffer().unwrap()).unwrap_err();
    assert!(error.contains("ninguna pestaña del sistema anterior"), "{error}");
}
