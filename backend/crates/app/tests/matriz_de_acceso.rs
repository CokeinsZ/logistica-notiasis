//! Matriz de acceso cruzado (criterio de salida de la fase 2, plan §14): todas las rutas de la API,
//! sin sesión, con la empresa de otro y con recursos de otra empresa. Si se agrega una ruta y no se
//! clasifica aquí, la prueba de cobertura falla.

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{Entorno, Persona};
use serde_json::{Value, json};

const PUBLICAS: &[(&str, &str)] = &[
    ("GET", "/api/salud/viva"),
    ("GET", "/api/salud/lista"),
    // Sin detalles: «bien» o «revisar» (OPS-03).
    ("GET", "/api/salud/operacion"),
    ("POST", "/api/v1/auth/sesion"),
    ("DELETE", "/api/v1/auth/sesion"),
    ("POST", "/api/v1/auth/enlace/consulta"),
    ("POST", "/api/v1/auth/enlace"),
    ("POST", "/api/v1/registro/invitacion/consulta"),
    ("POST", "/api/v1/registro/invitacion"),
    // El enlace firmado de un archivo: la firma ata la empresa, el archivo y el vencimiento (archivos.rs).
    ("GET", "/api/v1/archivos/{empresa}/{id}"),
];

const DE_SESION: &[(&str, &str)] = &[
    ("GET", "/api/v1/auth/sesion"),
    ("PUT", "/api/v1/yo/contrasena"),
    ("GET", "/api/v1/yo/sesiones"),
    ("DELETE", "/api/v1/yo/sesiones/{id}"),
    ("GET", "/api/v1/yo/empresas"),
    ("DELETE", "/api/v1/yo/empresas/{id}"),
    ("GET", "/api/v1/avisos"),
    ("POST", "/api/v1/avisos/{id}/leido"),
    ("GET", "/api/v1/envios/transportadoras"),
    ("GET", "/api/v1/envios/municipios"),
];

const DE_EMPRESA: &[(&str, &str)] = &[
    ("GET", "/api/v1/empresa"),
    ("PUT", "/api/v1/empresa"),
    ("POST", "/api/v1/empresa/propietario"),
    // EMP-19 · Solo el propietario; el ZIP solo trae lo de su empresa (abajo).
    ("GET", "/api/v1/empresa/exportacion"),
    ("GET", "/api/v1/miembros"),
    ("PATCH", "/api/v1/miembros/{usuario}"),
    ("PUT", "/api/v1/miembros/{usuario}/permisos"),
    ("POST", "/api/v1/miembros/{usuario}/enlace-acceso"),
    // EMP-21 · Solo el administrador; otra empresa no ve ni cancela las pausas de esta (`pausas.rs`).
    ("GET", "/api/v1/pausas"),
    ("POST", "/api/v1/pausas"),
    ("DELETE", "/api/v1/pausas/{id}"),
    ("GET", "/api/v1/invitaciones"),
    ("POST", "/api/v1/invitaciones"),
    ("DELETE", "/api/v1/invitaciones/{id}"),
    ("GET", "/api/v1/perfiles"),
    ("POST", "/api/v1/perfiles"),
    ("PUT", "/api/v1/perfiles/{id}"),
    ("DELETE", "/api/v1/perfiles/{id}"),
    ("GET", "/api/v1/configuracion"),
    ("PUT", "/api/v1/configuracion"),
    ("GET", "/api/v1/auditoria"),
    ("GET", "/api/v1/eventos"),
    ("GET", "/api/v1/envios/productos"),
    ("GET", "/api/v1/envios/recomendaciones"),
    ("POST", "/api/v1/envios/recomendaciones"),
    ("PUT", "/api/v1/envios/recomendaciones/{id}"),
    ("DELETE", "/api/v1/envios/recomendaciones/{id}"),
    // ENV-11 · Con `exportar`; el libro solo trae lo de su empresa (`envios.rs`).
    ("GET", "/api/v1/envios/descarga"),
    ("GET", "/api/v1/envios/oficinas"),
    ("POST", "/api/v1/envios/oficinas"),
    ("PUT", "/api/v1/envios/oficinas/{id}"),
    ("GET", "/api/v1/envios/oficinas/propuestas"),
    ("POST", "/api/v1/envios/oficinas/propuestas/revisar"),
    ("POST", "/api/v1/envios/oficinas/propuestas/agregar"),
    ("DELETE", "/api/v1/envios/oficinas/propuestas/{id}"),
    ("GET", "/api/v1/envios/mis-transportadoras"),
    ("PUT", "/api/v1/envios/mis-transportadoras"),
    ("GET", "/api/v1/productos"),
    ("POST", "/api/v1/productos"),
    ("POST", "/api/v1/productos/varios"),
    ("PUT", "/api/v1/productos/{id}"),
    ("GET", "/api/v1/productos/{id}/precios"),
    ("GET", "/api/v1/proveedores"),
    ("POST", "/api/v1/proveedores"),
    ("PUT", "/api/v1/proveedores/{id}"),
    ("GET", "/api/v1/pedidos"),
    ("GET", "/api/v1/pedidos/exportacion.csv"),
    ("GET", "/api/v1/pedidos/exportacion.xlsx"),
    ("GET", "/api/v1/pedidos/{id}"),
    ("GET", "/api/v1/pedidos/productos-sin-catalogo"),
    ("GET", "/api/v1/estados-dropi"),
    ("PUT", "/api/v1/estados-dropi/{id}"),
    // NOV-01 · Los motivos de novedad: solo el administrador; los de otra empresa no se ven ni se tocan (abajo).
    ("GET", "/api/v1/novedades/motivos"),
    ("POST", "/api/v1/novedades/motivos"),
    ("PUT", "/api/v1/novedades/motivos/{id}"),
    ("DELETE", "/api/v1/novedades/motivos/{id}"),
    ("PUT", "/api/v1/novedades/motivos-orden"),
    ("GET", "/api/v1/novedades/textos-sin-motivo"),
    // Las tiendas de la empresa (sus fuentes), para elegir la de trabajo: las de otra no salen (abajo).
    ("GET", "/api/v1/tiendas"),
    ("POST", "/api/v1/pedidos/{id}/refresco"),
    ("GET", "/api/v1/dropi/paises"),
    ("GET", "/api/v1/dropi/cuentas"),
    ("POST", "/api/v1/dropi/cuentas"),
    ("PUT", "/api/v1/dropi/cuentas/{id}"),
    ("POST", "/api/v1/dropi/cuentas/{id}/prueba"),
    ("GET", "/api/v1/dropi/estado"),
    ("GET", "/api/v1/dropi/ejecuciones"),
    ("POST", "/api/v1/dropi/sincronizaciones"),
    ("GET", "/api/v1/plantillas"),
    ("POST", "/api/v1/plantillas"),
    ("PUT", "/api/v1/plantillas/{id}"),
    ("DELETE", "/api/v1/plantillas/{id}"),
    ("POST", "/api/v1/archivos"),
    ("GET", "/api/v1/mi-dia"),
    ("GET", "/api/v1/por-pasar-a-dropi"),
    ("POST", "/api/v1/pedidos/{id}/gestiones"),
    ("DELETE", "/api/v1/gestiones/{id}"),
    ("POST", "/api/v1/pedidos/{id}/anticipos"),
    ("DELETE", "/api/v1/anticipos/{id}"),
    ("GET", "/api/v1/pedidos/{id}/gestion"),
    ("GET", "/api/v1/pedidos/{id}/whatsapp"),
    ("GET", "/api/v1/seguimiento"),
    ("POST", "/api/v1/pedidos/{id}/seguimientos"),
    ("POST", "/api/v1/pedidos/{id}/notas"),
    ("DELETE", "/api/v1/notas/{id}"),
    ("GET", "/api/v1/etiquetas"),
    ("POST", "/api/v1/etiquetas"),
    ("PUT", "/api/v1/etiquetas/{id}"),
    ("DELETE", "/api/v1/etiquetas/{id}"),
    ("GET", "/api/v1/motivos"),
    ("POST", "/api/v1/motivos"),
    ("PUT", "/api/v1/motivos/{id}"),
    ("DELETE", "/api/v1/motivos/{id}"),
    ("GET", "/api/v1/clientes/{id}/marcas"),
    ("POST", "/api/v1/clientes/{id}/marcas"),
    ("DELETE", "/api/v1/clientes/{cliente}/marcas/{id}"),
    ("GET", "/api/v1/reparto"),
    ("POST", "/api/v1/reparto"),
    ("DELETE", "/api/v1/reparto"),
    ("PUT", "/api/v1/reparto/carteras/{usuario}"),
    ("POST", "/api/v1/pedidos/{id}/toma"),
    ("DELETE", "/api/v1/pedidos/{id}/toma"),
    ("PUT", "/api/v1/pedidos/{id}/asignacion"),
    ("GET", "/api/v1/tablero/ahora"),
    ("GET", "/api/v1/tablero/periodo"),
    ("GET", "/api/v1/tablero/transportadoras-por-ciudad"),
    ("GET", "/api/v1/desempeno/hoy"),
    ("GET", "/api/v1/desempeno"),
    ("GET", "/api/v1/desempeno/motivos"),
    ("GET", "/api/v1/desempeno/efectividad"),
    ("GET", "/api/v1/calculadora/cifras"),
    ("GET", "/api/v1/tablero/rentabilidad"),
    // NOV-02 a NOV-05 · El análisis de novedades de A no trae lo de B (abajo).
    ("GET", "/api/v1/novedades/analisis"),
    // LOG-01 a LOG-10 · La logística de A no trae lo de B (abajo).
    ("POST", "/api/v1/logistica"),
    ("GET", "/api/v1/logistica/opciones"),
    ("GET", "/api/v1/logistica/producto"),
    ("POST", "/api/v1/logistica/exportacion.xlsx"),
    // CAJ-01 a CAJ-06 · Los costos del mes y el reporte de A no traen lo de B, ni A escribe los de B (abajo).
    ("GET", "/api/v1/costos-del-mes"),
    ("PUT", "/api/v1/costos-del-mes"),
    ("GET", "/api/v1/reporte"),
    ("GET", "/api/v1/reporte/exportacion.xlsx"),
    ("GET", "/api/v1/cortes"),
    ("POST", "/api/v1/cortes"),
    ("GET", "/api/v1/cortes/horas"),
    ("PUT", "/api/v1/cortes/horas"),
];

const DE_PLATAFORMA: &[(&str, &str)] = &[
    ("GET", "/api/v1/plataforma/empresas"),
    ("POST", "/api/v1/plataforma/empresas"),
    ("PATCH", "/api/v1/plataforma/empresas/{id}"),
    ("GET", "/api/v1/plataforma/auditoria"),
    ("GET", "/api/v1/plataforma/transportadoras"),
    ("POST", "/api/v1/plataforma/transportadoras"),
    ("PUT", "/api/v1/plataforma/transportadoras/{id}"),
    ("GET", "/api/v1/plataforma/municipios/alias"),
    ("PUT", "/api/v1/plataforma/municipios/alias"),
    ("DELETE", "/api/v1/plataforma/municipios/alias"),
    ("GET", "/api/v1/plataforma/municipios/sin-reconocer"),
    ("GET", "/api/v1/plataforma/operacion"),
];

fn metodo(texto: &str) -> Method {
    texto.parse().unwrap()
}

/// La ruta con sus parámetros reemplazados por un número cualquiera.
fn concreta(ruta: &str) -> String {
    ruta.replace("{id}", "1").replace("{usuario}", "1")
}

fn cuerpo_de(m: &str) -> Option<Value> {
    matches!(m, "POST" | "PUT" | "PATCH").then(|| json!({}))
}

#[test]
fn todas_las_rutas_de_la_api_estan_clasificadas() {
    let documento = app::openapi::documento();
    let mut en_la_api = Vec::new();
    for (ruta, item) in &documento.paths.paths {
        let metodos = [
            ("GET", item.get.is_some()),
            ("POST", item.post.is_some()),
            ("PUT", item.put.is_some()),
            ("PATCH", item.patch.is_some()),
            ("DELETE", item.delete.is_some()),
        ];
        en_la_api.extend(
            metodos
                .iter()
                .filter(|(_, hay)| *hay)
                .map(|(m, _)| ((*m).to_owned(), ruta.clone())),
        );
    }
    let clasificadas: Vec<(String, String)> = [PUBLICAS, DE_SESION, DE_EMPRESA, DE_PLATAFORMA]
        .concat()
        .iter()
        .map(|(m, r)| ((*m).to_owned(), (*r).to_owned()))
        .collect();
    let sin_clasificar: Vec<_> = en_la_api.iter().filter(|r| !clasificadas.contains(r)).collect();
    let que_no_existen: Vec<_> = clasificadas.iter().filter(|r| !en_la_api.contains(r)).collect();
    assert!(
        sin_clasificar.is_empty(),
        "rutas nuevas sin clasificar en la matriz: {sin_clasificar:?}"
    );
    assert!(
        que_no_existen.is_empty(),
        "rutas de la matriz que ya no existen: {que_no_existen:?}"
    );
}

#[tokio::test]
async fn ninguna_empresa_ve_ni_toca_lo_de_otra() {
    let e = Entorno::nuevo().await;
    let a = e.empresa_con_propietario("Empresa A", "dueno.a").await;
    let b = e.empresa_con_propietario("Empresa B", "dueno.b").await;
    let empresa_b = b.empresa.unwrap();

    // Datos de B: un miembro, una invitación, un perfil, un aviso, una sesión, los envíos de ejemplo,
    // un proveedor y un producto.
    let b2 = e.invitar(&b, "miembro.b", "confirmador", None).await;
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/invitaciones",
            Some(json!({ "tipo": "abierta" })),
            Some(&b),
        )
        .await;
    let (invitacion_b, codigo_b) = (
        r.cuerpo["invitacion"]["id"].as_i64().unwrap(),
        r.cuerpo["codigo"].as_str().unwrap().to_owned(),
    );
    let persona = json!({ "usuario": "pendiente.b", "nombre": "Pendiente B", "contrasena": comun::CLAVE });
    e.pedir(
        Method::POST,
        "/api/v1/registro/invitacion",
        Some(json!({ "codigo": codigo_b, "persona": persona })),
        None,
    )
    .await;
    let perfil_b = e
        .pedir(Method::GET, "/api/v1/perfiles", None, Some(&b))
        .await
        .cuerpo[0]["id"]
        .as_i64()
        .unwrap();
    let aviso_b = e
        .pedir(Method::GET, "/api/v1/avisos", None, Some(&b))
        .await
        .cuerpo[0]["id"]
        .as_i64()
        .unwrap();
    let sesion_b = e
        .pedir(Method::GET, "/api/v1/yo/sesiones", None, Some(&b))
        .await
        .cuerpo[0]["id"]
        .as_i64()
        .unwrap();
    let primer_id = |cuerpo: Value| cuerpo[0]["id"].as_i64().unwrap();
    let recomendacion_b = primer_id(
        e.pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&b))
            .await
            .cuerpo,
    );
    let oficina_b = primer_id(
        e.pedir(Method::GET, "/api/v1/envios/oficinas", None, Some(&b))
            .await
            .cuerpo,
    );
    let proveedor_b = e
        .pedir(
            Method::POST,
            "/api/v1/proveedores",
            Some(json!({ "nombre": "Bodega B" })),
            Some(&b),
        )
        .await
        .cuerpo["id"]
        .as_i64()
        .unwrap();
    let producto_b = json!({
        "nombre": "Producto B", "ids_dropi": [555], "proveedor_id": proveedor_b,
        "precios": [{ "cantidad": 1, "precio": 10000 }]
    });
    let producto_b = e
        .pedir(Method::POST, "/api/v1/productos", Some(producto_b), Some(&b))
        .await
        .cuerpo["id"]
        .as_i64()
        .unwrap();

    // Un pedido de B (con un producto que B no tiene en su catálogo) y su estado.
    let fuente_b = e.fuente(empresa_b, "Cuenta B").await;
    e.registrar(
        &fuente_b,
        &[pedidos::api::PedidoRecibido {
            estado: "EN BODEGA DROPI".into(),
            ..comun::pedido_recibido(81_000_001)
        }],
    )
    .await;
    let pedido_b = e
        .pedir(Method::GET, "/api/v1/pedidos?q=81000001", None, Some(&b))
        .await
        .cuerpo["pedidos"][0]["id"]
        .as_i64()
        .unwrap();
    let estado_b = primer_id(
        e.pedir(Method::GET, "/api/v1/estados-dropi", None, Some(&b))
            .await
            .cuerpo,
    );
    // NOV-01 · Los motivos de novedad con que empezó B.
    let motivos_b = e
        .pedir(Method::GET, "/api/v1/novedades/motivos", None, Some(&b))
        .await
        .cuerpo;
    let motivo_de_novedad_b = primer_id(motivos_b.clone());
    let ids_de_motivos_b: Vec<i64> = motivos_b
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect();
    // Una cuenta de Dropi de B (su token nunca sale de B).
    let cuenta_b = json!({ "nombre": "Tienda B", "pais": "CO", "token": "sim-empresa-b-0000001" });
    let cuenta_b = e
        .pedir(Method::POST, "/api/v1/dropi/cuentas", Some(cuenta_b), Some(&b))
        .await
        .cuerpo["id"]
        .as_i64()
        .unwrap();

    // Lo de gestión de B: un pedido pendiente con un aviso, una nota con etiqueta, un anticipo y una
    // plantilla.
    e.registrar(&fuente_b, &[comun::pedido_recibido(81_000_002)])
        .await;
    let pendiente_b = e
        .pedir(Method::GET, "/api/v1/pedidos?q=81000002", None, Some(&b))
        .await
        .cuerpo["pedidos"][0]["id"]
        .as_i64()
        .unwrap();
    let crear = |ruta: String, cuerpo: Value| {
        let e = &e;
        let b = &b;
        async move {
            let r = e.pedir(Method::POST, &ruta, Some(cuerpo), Some(b)).await;
            assert_eq!(r.estado, StatusCode::CREATED, "{ruta}: {:?}", r.cuerpo);
            r.cuerpo
        }
    };
    let gestion_b = crear(
        format!("/api/v1/pedidos/{pendiente_b}/gestiones"),
        json!({ "resultado": "aviso_1" }),
    )
    .await["gestion"]["id"]
        .as_i64()
        .unwrap();
    let etiqueta_b = crear("/api/v1/etiquetas".into(), json!({ "nombre": "No contesta" })).await["id"]
        .as_i64()
        .unwrap();
    // Inactivo: así B sigue cancelando sin motivo en el resto de la prueba.
    let motivo_b = crear(
        "/api/v1/motivos".into(),
        json!({ "nombre": "Ya no lo quiere", "activo": false }),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let nota_b = crear(
        format!("/api/v1/pedidos/{pendiente_b}/notas"),
        json!({ "texto": "Llamar mañana", "etiquetas": [etiqueta_b] }),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let anticipo_b = crear(
        format!("/api/v1/pedidos/{pendiente_b}/anticipos"),
        json!({ "monto": 20000, "medio": "nequi" }),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    let plantilla_b = crear(
        "/api/v1/plantillas".into(),
        json!({ "nombre": "Aviso B", "mensaje": "Hola {nombre}", "para_aviso": 1 }),
    )
    .await["id"]
        .as_i64()
        .unwrap();
    // El cliente de ese pedido, con una marca (CLI-04).
    let cliente_b = e
        .pedir(
            Method::GET,
            &format!("/api/v1/pedidos/{pendiente_b}/gestion"),
            None,
            Some(&b),
        )
        .await
        .cuerpo["pedido"]["cliente_id"]
        .as_i64()
        .unwrap();
    let marca_b = crear(
        format!("/api/v1/clientes/{cliente_b}/marcas"),
        json!({ "tipo": "preferente", "motivo": "Siempre recibe" }),
    )
    .await["id"]
        .as_i64()
        .unwrap();

    // Un corte de B (de gestión y de plataforma) y sus horas cambiadas.
    let r = e.pedir(Method::POST, "/api/v1/cortes", None, Some(&b)).await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let horas_b = e
        .pedir(Method::GET, "/api/v1/cortes/horas", None, Some(&b))
        .await
        .cuerpo;
    let horas = json!({ "gestion": ["09:00"], "plataforma": ["09:30"], "version": horas_b["version"] });
    let r = e
        .pedir(Method::PUT, "/api/v1/cortes/horas", Some(horas), Some(&b))
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);

    // 1. Sin sesión, toda ruta protegida responde 401.
    for (m, ruta) in [DE_SESION, DE_EMPRESA, DE_PLATAFORMA].concat() {
        let r = e
            .pedir_con(metodo(m), &concreta(ruta), cuerpo_de(m), None, Some(empresa_b))
            .await;
        assert_eq!(
            r.estado,
            StatusCode::UNAUTHORIZED,
            "{m} {ruta} sin sesión: {:?}",
            r.cuerpo
        );
    }

    // 2. El administrador de A pidiendo con la empresa B: 404 en toda ruta de empresa.
    let a_en_b = Persona {
        empresa: Some(empresa_b),
        ..a.clone()
    };
    for (m, ruta) in DE_EMPRESA {
        let r = e
            .pedir(metodo(m), &concreta(ruta), cuerpo_de(m), Some(&a_en_b))
            .await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::NOT_FOUND, "empresa_no_encontrada"),
            "{m} {ruta} con la empresa de otro"
        );
    }

    // 3. Sin ser superadministrador, la superadministración no existe.
    for (m, ruta) in DE_PLATAFORMA {
        let r = e.pedir(metodo(m), &concreta(ruta), cuerpo_de(m), Some(&a)).await;
        assert_eq!(
            r.estado,
            StatusCode::NOT_FOUND,
            "{m} {ruta} sin ser superadministrador"
        );
    }

    // B está gestionando su pedido pendiente (GES-15).
    let r = e
        .pedir(
            Method::POST,
            &format!("/api/v1/pedidos/{pendiente_b}/toma"),
            None,
            Some(&b),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);

    // 4. Con su propia empresa pero recursos de B: 404 (no se revela que existen).
    let ajenos: Vec<(Method, String, Option<Value>, &str)> = vec![
        (
            Method::PATCH,
            format!("/api/v1/miembros/{}", b2.id),
            Some(json!({ "accion": "bloquear" })),
            "miembro_no_encontrado",
        ),
        (
            Method::PUT,
            format!("/api/v1/miembros/{}/permisos", b2.id),
            Some(json!({ "permisos": ["ver_valores"] })),
            "miembro_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/miembros/{}/enlace-acceso", b2.id),
            None,
            "miembro_no_encontrado",
        ),
        (
            Method::POST,
            "/api/v1/empresa/propietario".into(),
            Some(json!({ "usuario_id": b2.id })),
            "miembro_no_encontrado",
        ),
        (
            Method::DELETE,
            format!("/api/v1/invitaciones/{invitacion_b}"),
            None,
            "invitacion_invalida",
        ),
        (
            Method::PUT,
            format!("/api/v1/perfiles/{perfil_b}"),
            Some(json!({ "nombre": "Robado", "permisos": [] })),
            "perfil_no_encontrado",
        ),
        (
            Method::DELETE,
            format!("/api/v1/perfiles/{perfil_b}"),
            None,
            "perfil_no_encontrado",
        ),
        (
            Method::PUT,
            "/api/v1/miembros/0/permisos".into(),
            Some(json!({ "perfil": perfil_b })),
            "miembro_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/avisos/{aviso_b}/leido"),
            None,
            "aviso_no_encontrado",
        ),
        (
            Method::DELETE,
            format!("/api/v1/yo/sesiones/{sesion_b}"),
            None,
            "sesion_no_encontrada",
        ),
        (
            Method::DELETE,
            format!("/api/v1/yo/empresas/{empresa_b}"),
            None,
            "empresa_no_encontrada",
        ),
        (
            Method::PUT,
            format!("/api/v1/envios/recomendaciones/{recomendacion_b}"),
            Some(json!({ "version": 1, "ciudad": "Robada", "transportadora_id": 1 })),
            "recomendacion_no_encontrada",
        ),
        (
            Method::DELETE,
            format!("/api/v1/envios/recomendaciones/{recomendacion_b}"),
            None,
            "recomendacion_no_encontrada",
        ),
        (
            Method::PUT,
            format!("/api/v1/envios/oficinas/{oficina_b}"),
            Some(json!({ "version": 1, "ciudad": "Robada", "direccion": "Calle robada 1", "activa": false })),
            "oficina_no_encontrada",
        ),
        (
            Method::PUT,
            format!("/api/v1/productos/{producto_b}"),
            Some(json!({ "version": 1, "nombre": "Robado", "ids_dropi": [], "precios": [] })),
            "producto_no_encontrado",
        ),
        (
            Method::GET,
            format!("/api/v1/productos/{producto_b}/precios"),
            None,
            "producto_no_encontrado",
        ),
        (
            Method::PUT,
            format!("/api/v1/proveedores/{proveedor_b}"),
            Some(json!({ "version": 1, "nombre": "Robado", "activo": false })),
            "proveedor_no_encontrado",
        ),
        (
            Method::GET,
            format!("/api/v1/pedidos/{pedido_b}"),
            None,
            "pedido_no_encontrado",
        ),
        (
            Method::PUT,
            format!("/api/v1/estados-dropi/{estado_b}"),
            Some(json!({ "version": 1, "grupo_asignado": "cancelado" })),
            "estado_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/pedidos/{pedido_b}/refresco"),
            None,
            "pedido_no_encontrado",
        ),
        (
            Method::PUT,
            format!("/api/v1/dropi/cuentas/{cuenta_b}"),
            Some(json!({
                "version": 1, "nombre": "Robada", "token": "sim-robado-000000001", "activa": false,
                "configuracion": {
                    "nuevos_dia_min": 2, "nuevos_noche_min": 15, "cambios_dia_min": 5, "cambios_noche_min": 30,
                    "pendientes_dia_min": 2, "dia_desde": 7, "dia_hasta": 21
                }
            })),
            "cuenta_no_encontrada",
        ),
        (
            Method::POST,
            format!("/api/v1/dropi/cuentas/{cuenta_b}/prueba"),
            None,
            "cuenta_no_encontrada",
        ),
        (
            Method::POST,
            "/api/v1/dropi/sincronizaciones".into(),
            Some(json!({ "tipo": "rapida", "cuenta": cuenta_b })),
            "cuenta_no_encontrada",
        ),
        (
            Method::GET,
            format!("/api/v1/pedidos/{pendiente_b}/gestion"),
            None,
            "pedido_no_encontrado",
        ),
        (
            Method::GET,
            format!("/api/v1/pedidos/{pendiente_b}/whatsapp"),
            None,
            "pedido_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/pedidos/{pendiente_b}/gestiones"),
            Some(json!({ "resultado": "confirmado" })),
            "pedido_no_encontrado",
        ),
        (
            Method::GET,
            format!("/api/v1/pedidos/{pendiente_b}/whatsapp?proceso=oficina"),
            None,
            "pedido_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/pedidos/{pendiente_b}/seguimientos"),
            Some(json!({ "proceso": "novedad", "resultado": "contactado" })),
            "pedido_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/pedidos/{pendiente_b}/notas"),
            Some(json!({ "texto": "Robada" })),
            "pedido_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/pedidos/{pendiente_b}/anticipos"),
            Some(json!({ "monto": 1000, "medio": "efectivo" })),
            "pedido_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/pedidos/{pendiente_b}/toma"),
            None,
            "pedido_no_encontrado",
        ),
        (
            Method::PUT,
            format!("/api/v1/pedidos/{pendiente_b}/asignacion"),
            Some(json!({ "usuario_id": null })),
            "pedido_no_encontrado",
        ),
        (
            Method::DELETE,
            format!("/api/v1/gestiones/{gestion_b}"),
            None,
            "gestion_no_encontrada",
        ),
        (
            Method::DELETE,
            format!("/api/v1/notas/{nota_b}"),
            None,
            "nota_no_encontrada",
        ),
        (
            Method::DELETE,
            format!("/api/v1/anticipos/{anticipo_b}"),
            None,
            "anticipo_no_encontrado",
        ),
        (
            Method::PUT,
            format!("/api/v1/etiquetas/{etiqueta_b}"),
            Some(json!({ "version": 1, "nombre": "Robada" })),
            "etiqueta_no_encontrada",
        ),
        (
            Method::DELETE,
            format!("/api/v1/etiquetas/{etiqueta_b}"),
            None,
            "etiqueta_no_encontrada",
        ),
        (
            Method::PUT,
            format!("/api/v1/motivos/{motivo_b}"),
            Some(json!({ "version": 1, "nombre": "Robado" })),
            "motivo_no_encontrado",
        ),
        (
            Method::DELETE,
            format!("/api/v1/motivos/{motivo_b}"),
            None,
            "motivo_no_encontrado",
        ),
        (
            Method::PUT,
            format!("/api/v1/novedades/motivos/{motivo_de_novedad_b}"),
            Some(json!({ "version": 1, "nombre": "Robado", "palabras": ["robado"] })),
            "motivo_no_encontrado",
        ),
        (
            Method::DELETE,
            format!("/api/v1/novedades/motivos/{motivo_de_novedad_b}"),
            None,
            "motivo_no_encontrado",
        ),
        (
            Method::GET,
            format!("/api/v1/clientes/{cliente_b}/marcas"),
            None,
            "cliente_no_encontrado",
        ),
        (
            Method::POST,
            format!("/api/v1/clientes/{cliente_b}/marcas"),
            Some(json!({ "tipo": "fraude", "motivo": "Desde otra empresa" })),
            "cliente_no_encontrado",
        ),
        (
            Method::DELETE,
            format!("/api/v1/clientes/{cliente_b}/marcas/{marca_b}"),
            None,
            "marca_no_encontrada",
        ),
        (
            Method::PUT,
            format!("/api/v1/plantillas/{plantilla_b}"),
            Some(json!({ "version": 1, "nombre": "Robada", "mensaje": "x" })),
            "plantilla_no_encontrada",
        ),
        (
            Method::DELETE,
            format!("/api/v1/plantillas/{plantilla_b}"),
            None,
            "plantilla_no_encontrada",
        ),
    ];
    for (m, ruta, cuerpo, codigo) in ajenos {
        let r = e.pedir(m.clone(), &ruta, cuerpo, Some(&a)).await;
        assert_eq!(
            (r.estado, r.codigo()),
            (StatusCode::NOT_FOUND, codigo),
            "{m} {ruta} con recursos de otra empresa"
        );
    }

    // A no elige un producto de B para una ciudad, ni lo ve entre los que puede elegir.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/envios/recomendaciones",
            Some(json!({
                "ciudad": "Robada", "transportadora_id": 1,
                "por_producto": [{ "productos": [producto_b], "transportadora_id": 2 }]
            })),
            Some(&a),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );
    assert_eq!(r.cuerpo["errores"][0]["campo"], "por_producto.0.productos");
    let para_elegir_a = e
        .pedir(Method::GET, "/api/v1/envios/productos", None, Some(&a))
        .await;
    assert_eq!(para_elegir_a.estado, StatusCode::OK);
    assert!(
        para_elegir_a
            .cuerpo
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["id"] != producto_b)
    );

    // Soltar la toma de un pedido de B no hace nada; una persona de B no puede tener cartera en A.
    let r = e
        .pedir(
            Method::DELETE,
            &format!("/api/v1/pedidos/{pendiente_b}/toma"),
            None,
            Some(&a),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    let reparto_a = e
        .pedir(Method::GET, "/api/v1/reparto", None, Some(&a))
        .await
        .cuerpo;
    let r = e
        .pedir(
            Method::PUT,
            &format!("/api/v1/reparto/carteras/{}", b2.id),
            Some(json!({ "paises": ["CO"], "version": reparto_a["version"] })),
            Some(&a),
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos")
    );

    // 5. Los listados de A no traen nada de B.
    assert_eq!(
        (
            &reparto_a["cuentas"],
            &reparto_a["personas"],
            &reparto_a["libres"]
        ),
        (&json!([]), &json!([]), &json!(0)),
        "el reparto de A no trae lo de B"
    );
    let miembros_a = e
        .pedir(Method::GET, "/api/v1/miembros", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(
        miembros_a.as_array().unwrap().len(),
        1,
        "solo su propietario: {miembros_a:?}"
    );
    assert!(
        e.pedir(Method::GET, "/api/v1/invitaciones", None, Some(&a))
            .await
            .cuerpo
            .as_array()
            .unwrap()
            .is_empty()
    );
    let perfiles_a = e
        .pedir(Method::GET, "/api/v1/perfiles", None, Some(&a))
        .await
        .cuerpo;
    assert!(perfiles_a.as_array().unwrap().iter().all(|p| p["id"] != perfil_b));
    let auditoria_a = e
        .pedir(Method::GET, "/api/v1/auditoria?limite=200", None, Some(&a))
        .await
        .cuerpo;
    assert!(
        auditoria_a
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["empresa_id"] == json!(a.empresa))
    );
    let avisos_a = e
        .pedir(Method::GET, "/api/v1/avisos", None, Some(&a))
        .await
        .cuerpo;
    assert!(avisos_a.as_array().unwrap().is_empty());
    let empresas_a = e
        .pedir(Method::GET, "/api/v1/yo/empresas", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(empresas_a.as_array().unwrap().len(), 1);
    for (ruta, id_b) in [
        ("/api/v1/envios/recomendaciones", recomendacion_b),
        ("/api/v1/envios/oficinas?incluir_inactivas=true", oficina_b),
        ("/api/v1/productos?incluir_inactivos=true", producto_b),
        ("/api/v1/proveedores?incluir_inactivos=true", proveedor_b),
    ] {
        let de_a = e.pedir(Method::GET, ruta, None, Some(&a)).await.cuerpo;
        assert!(
            de_a.as_array().unwrap().iter().all(|x| x["id"] != id_b),
            "{ruta} de A no trae lo de B"
        );
    }

    for ruta in [
        "/api/v1/pedidos?q=81000001",
        "/api/v1/pedidos?q=laura",
        "/api/v1/pedidos",
        "/api/v1/pedidos?grupos=pendiente_confirmacion,en_camino&q=laura",
    ] {
        let de_a = e.pedir(Method::GET, ruta, None, Some(&a)).await.cuerpo;
        assert_eq!(de_a["pedidos"], json!([]), "{ruta} de A no trae lo de B");
    }
    for ruta in [
        "/api/v1/pedidos/exportacion.csv",
        "/api/v1/pedidos/exportacion.csv?q=laura",
    ] {
        let (estado, _, csv) = e.descargar(ruta, &a).await;
        assert_eq!(estado, StatusCode::OK);
        let csv = String::from_utf8(csv).unwrap();
        assert_eq!(
            csv.lines().count(),
            1,
            "{ruta} de A trae solo los encabezados: {csv}"
        );
    }
    // El tablero, el desempeño y los cortes de A, sin nada de B (sus pedidos son del 1 de diciembre de 2026, su
    // gestión y su corte de hoy).
    let tablero_a = e
        .pedir(Method::GET, "/api/v1/tablero/ahora", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(tablero_a["grupos"]["total"], 0, "{tablero_a:?}");
    let periodo_a = e
        .pedir(
            Method::GET,
            "/api/v1/tablero/periodo?desde=2026-11-01&hasta=2026-12-31",
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(periodo_a["total"]["total"], 0, "{periodo_a:?}");
    for lista in [
        "dias",
        "transportadoras",
        "ciudades",
        "estados",
        "valor_entregado",
    ] {
        assert_eq!(periodo_a[lista], json!([]), "{lista} de A no trae lo de B");
    }
    assert_eq!(periodo_a["duplicados"]["lista"], json!([]));
    let rendimiento_a = e
        .pedir(
            Method::GET,
            "/api/v1/tablero/transportadoras-por-ciudad?desde=2026-11-01&hasta=2026-12-31",
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(rendimiento_a["ciudades"], json!([]), "{rendimiento_a:?}");
    let calculadora_a = e
        .pedir(
            Method::GET,
            "/api/v1/calculadora/cifras?desde=2026-11-01&hasta=2026-12-31",
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(calculadora_a["monedas"], json!([]), "{calculadora_a:?}");
    let rentabilidad_a = e
        .pedir(
            Method::GET,
            "/api/v1/tablero/rentabilidad?desde=2026-11-01&hasta=2026-12-31",
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(rentabilidad_a["productos"], json!([]), "{rentabilidad_a:?}");
    let novedades_a = e
        .pedir(
            Method::GET,
            "/api/v1/novedades/analisis?desde=2026-11-01&hasta=2026-12-31",
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(novedades_a["transportadoras"], json!([]), "{novedades_a:?}");
    assert_eq!(
        novedades_a["transportadoras_disponibles"],
        json!([]),
        "{novedades_a:?}"
    );
    let motivos_a = e
        .pedir(Method::GET, "/api/v1/novedades/motivos", None, Some(&a))
        .await
        .cuerpo;
    assert!(
        motivos_a
            .as_array()
            .unwrap()
            .iter()
            .all(|m| !ids_de_motivos_b.contains(&m["id"].as_i64().unwrap())),
        "los motivos de novedad de A no traen los de B"
    );
    let logistica_a = e
        .pedir(
            Method::POST,
            "/api/v1/logistica",
            Some(json!({ "desde": "2026-11-01", "hasta": "2026-12-31", "vista": "producto" })),
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(logistica_a["filas"], json!([]), "{logistica_a:?}");
    assert_eq!(logistica_a["monedas"], json!([]), "{logistica_a:?}");
    let opciones_a = e
        .pedir(
            Method::GET,
            "/api/v1/logistica/opciones?desde=2026-11-01&hasta=2026-12-31",
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(opciones_a["productos"], json!([]), "{opciones_a:?}");
    let detalle_de_b = e
        .pedir(
            Method::GET,
            "/api/v1/logistica/producto?desde=2026-11-01&hasta=2026-12-31&producto=555",
            None,
            Some(&a),
        )
        .await;
    assert_eq!(
        detalle_de_b.estado,
        StatusCode::NOT_FOUND,
        "el producto de B no está en la logística de A"
    );
    let costos_de_b =
        json!({ "tienda_id": fuente_b.id, "mes": "2026-11", "administrativos": 5_000, "publicidad": 0 });
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/costos-del-mes",
            Some(costos_de_b.clone()),
            Some(&b),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let r = e
        .pedir(Method::PUT, "/api/v1/costos-del-mes", Some(costos_de_b), Some(&a))
        .await;
    assert_eq!(r.estado, StatusCode::NOT_FOUND, "la tienda de B no es de A");
    let costos_a = e
        .pedir(Method::GET, "/api/v1/costos-del-mes?mes=2026-11", None, Some(&a))
        .await
        .cuerpo;
    assert!(
        costos_a["tiendas"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["tienda_id"] != fuente_b.id && t["administrativos"].is_null()),
        "{costos_a:?}"
    );
    let reporte_a = e
        .pedir(
            Method::GET,
            "/api/v1/reporte?desde=2026-11-01&hasta=2026-12-31",
            None,
            Some(&a),
        )
        .await
        .cuerpo;
    assert_eq!(
        (&reporte_a["total"]["total"], &reporte_a["dinero"]),
        (&json!(0), &json!([])),
        "ni los pedidos ni los costos de B"
    );
    let textos_a = e
        .pedir(Method::GET, "/api/v1/novedades/textos-sin-motivo", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(textos_a, json!([]));
    // Ordenar con los motivos de B no son los de A: 409, sin decir si existen, y los de B quedan como estaban.
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/novedades/motivos-orden",
            Some(json!({ "ids": ids_de_motivos_b.iter().rev().collect::<Vec<_>>() })),
            Some(&a),
        )
        .await;
    assert_eq!(
        (r.estado, r.cuerpo["codigo"].as_str()),
        (StatusCode::CONFLICT, Some("registro_cambiado"))
    );
    let motivos_b_despues = e
        .pedir(Method::GET, "/api/v1/novedades/motivos", None, Some(&b))
        .await
        .cuerpo;
    assert_eq!(motivos_b_despues, motivos_b);
    for ruta in [
        "/api/v1/tablero/ahora",
        "/api/v1/tablero/periodo?desde=2026-11-01&hasta=2026-12-31",
    ] {
        let dinero = e.pedir(Method::GET, ruta, None, Some(&a)).await.cuerpo;
        assert_eq!(dinero["dinero"], json!([]), "{ruta}: {dinero:?}");
    }
    let efectividad_a = e
        .pedir(Method::GET, "/api/v1/desempeno/efectividad", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(efectividad_a["personas"], json!([]), "{efectividad_a:?}");
    assert_eq!(efectividad_a["equipo"]["confirmados"], 0, "{efectividad_a:?}");
    // EMP-19 · La exportación de A no trae nada de B.
    let (estado, _, zip) = e.descargar("/api/v1/empresa/exportacion", &a).await;
    assert_eq!(estado, StatusCode::OK);
    for (nombre, contenido) in comun::leer_zip(&zip) {
        let contenido = String::from_utf8_lossy(&contenido);
        for ajeno in [
            "Empresa B",
            "Persona miembro.b",
            "Pendiente B",
            "Bodega B",
            "Producto B",
            "Tienda B",
            "81000001",
            "81000002",
        ] {
            assert!(
                !contenido.contains(ajeno),
                "la exportación de A trae «{ajeno}» en {nombre}"
            );
        }
    }
    let hoy_a = e
        .pedir(Method::GET, "/api/v1/desempeno/hoy", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(hoy_a["equipo"]["total"], 0, "{hoy_a:?}");
    assert!(
        hoy_a["personas"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["id"] != b.id && p["id"] != b2.id),
        "{hoy_a:?}"
    );
    let desempeno_a = e
        .pedir(Method::GET, "/api/v1/desempeno", None, Some(&a))
        .await
        .cuerpo;
    assert!(
        desempeno_a["dias"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["equipo"]["total"] == 0 && d["sin_marcar"]["confirmados"] == 0),
        "{desempeno_a:?}"
    );
    let cortes_a = e
        .pedir(Method::GET, "/api/v1/cortes", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(cortes_a["cortes"], json!([]), "los cortes de A no traen los de B");
    let horas_a = e
        .pedir(Method::GET, "/api/v1/cortes/horas", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(
        (&horas_a["gestion"], &horas_a["plataforma"]),
        (
            &json!(["08:00", "12:00", "18:00"]),
            &json!(["08:00", "12:00", "18:00", "23:55"])
        ),
        "las horas de A no cambiaron"
    );
    let ejecuciones_de_b = format!("/api/v1/dropi/ejecuciones?cuenta={cuenta_b}");
    for ruta in [
        "/api/v1/estados-dropi",
        "/api/v1/tiendas",
        "/api/v1/pedidos/productos-sin-catalogo",
        "/api/v1/dropi/cuentas",
        &ejecuciones_de_b,
    ] {
        let de_a = e.pedir(Method::GET, ruta, None, Some(&a)).await.cuerpo;
        assert_eq!(de_a, json!([]), "{ruta} de A no trae lo de B");
    }
    let mi_dia_a = e
        .pedir(Method::GET, "/api/v1/mi-dia", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(mi_dia_a["tarjetas"], json!([]), "Mi día de A no trae lo de B");
    assert_eq!(mi_dia_a["hoy_resultados"]["total"], 0);
    for ruta in [
        "/api/v1/etiquetas",
        "/api/v1/motivos",
        "/api/v1/por-pasar-a-dropi",
    ] {
        let de_a = e.pedir(Method::GET, ruta, None, Some(&a)).await.cuerpo;
        let lista = de_a.get("pedidos").unwrap_or(&de_a);
        assert_eq!(lista, &json!([]), "{ruta} de A no trae lo de B");
    }
    let plantillas_a = e
        .pedir(Method::GET, "/api/v1/plantillas", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(plantillas_a["plantillas"], json!([]));
    let estado_a = e
        .pedir(Method::GET, "/api/v1/dropi/estado", None, Some(&a))
        .await
        .cuerpo;
    assert_eq!(estado_a, json!({ "cuentas": [], "conciliaciones": [] }));

    // 6. B quedó intacta.
    let ficha_b = e
        .pedir(
            Method::GET,
            &format!("/api/v1/pedidos/{pendiente_b}/gestion"),
            None,
            Some(&b),
        )
        .await
        .cuerpo;
    assert_eq!(
        (
            &ficha_b["asignacion"]["usuario_id"],
            &ficha_b["asignacion"]["origen"]
        ),
        (&json!(b.id), &json!("toma")),
        "B sigue gestionando su pedido"
    );
    let miembros_b = e
        .pedir(Method::GET, "/api/v1/miembros", None, Some(&b))
        .await
        .cuerpo;
    let b2_ahora = miembros_b
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["usuario_id"] == b2.id)
        .unwrap()
        .clone();
    assert_eq!(
        (
            b2_ahora["estado"].as_str(),
            b2_ahora["permisos"].as_array().unwrap().len()
        ),
        (Some("activo"), 0)
    );
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/registro/invitacion/consulta",
            Some(json!({ "codigo": codigo_b })),
            None,
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "la invitación de B sigue vigente");
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/auth/sesion", None, Some(&b))
            .await
            .estado,
        StatusCode::OK
    );
    let perfiles_b = e
        .pedir(Method::GET, "/api/v1/perfiles", None, Some(&b))
        .await
        .cuerpo;
    assert!(
        perfiles_b
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == perfil_b && p["nombre"] != "Robado")
    );
    let recomendaciones_b = e
        .pedir(Method::GET, "/api/v1/envios/recomendaciones", None, Some(&b))
        .await
        .cuerpo;
    assert!(
        recomendaciones_b
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == recomendacion_b && r["version"] == 1)
    );
    let oficinas_b = e
        .pedir(Method::GET, "/api/v1/envios/oficinas", None, Some(&b))
        .await
        .cuerpo;
    assert!(
        oficinas_b
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["id"] == oficina_b && o["activa"] == true)
    );
    let productos_b = e
        .pedir(Method::GET, "/api/v1/productos", None, Some(&b))
        .await
        .cuerpo;
    assert_eq!(productos_b[0]["id"], producto_b);
    assert_eq!(
        (
            &productos_b[0]["nombre"],
            &productos_b[0]["version"],
            &productos_b[0]["precios"][0]["precio"]
        ),
        (&json!("Producto B"), &json!(1), &json!(10000))
    );
    let estados_b = e
        .pedir(Method::GET, "/api/v1/estados-dropi", None, Some(&b))
        .await
        .cuerpo;
    assert_eq!(
        (
            &estados_b[0]["id"],
            &estados_b[0]["version"],
            &estados_b[0]["grupo"]
        ),
        (&json!(estado_b), &json!(1), &json!("en_camino"))
    );
    let cuentas_b = e
        .pedir(Method::GET, "/api/v1/dropi/cuentas", None, Some(&b))
        .await
        .cuerpo;
    assert_eq!(
        (
            &cuentas_b[0]["id"],
            &cuentas_b[0]["nombre"],
            &cuentas_b[0]["version"],
            &cuentas_b[0]["activa"]
        ),
        (&json!(cuenta_b), &json!("Tienda B"), &json!(1), &json!(true))
    );
    let proveedores_b = e
        .pedir(Method::GET, "/api/v1/proveedores", None, Some(&b))
        .await
        .cuerpo;
    assert_eq!(
        (&proveedores_b[0]["id"], &proveedores_b[0]["activo"]),
        (&json!(proveedor_b), &json!(true))
    );

    e.terminar().await;
}
