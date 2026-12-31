//! Flujos completos de la fase 2 por HTTP, con PostgreSQL real y el rol de la aplicación (RLS).
//! Necesita `PRUEBAS_DATABASE_URL` (`make backend-pruebas` la toma de `.env`).

#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::{CLAVE, Entorno, Persona};
use serde_json::{Value, json};

fn sin_empresa(persona: &Persona) -> Persona {
    Persona {
        empresa: None,
        ..persona.clone()
    }
}

fn acciones(cuerpo: &Value) -> Vec<String> {
    cuerpo
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["accion"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn el_superadministrador_crea_una_empresa_la_inhabilita_y_la_habilita_y_ella_invita_a_su_equipo() {
    let e = Entorno::nuevo().await;
    let operacion = e.superadministrador("operacion").await;

    // EMP-01 · Solo un superadministrador crea empresas: queda activa y el propietario nuevo recibe
    // su enlace de activación. No hay registro público.
    let nueva = json!({ "nombre": "Tienda Uno", "nit": "900.123.456-7",
                        "propietario": { "usuario": "ana", "nombre": "Ana Pérez" } });
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/plataforma/empresas",
            Some(nueva.clone()),
            None,
        )
        .await;
    assert_eq!(r.estado, StatusCode::UNAUTHORIZED);
    assert_eq!(
        e.pedir(
            Method::POST,
            "/api/v1/registro/empresa",
            Some(nueva.clone()),
            None
        )
        .await
        .estado,
        StatusCode::NOT_FOUND
    );
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/plataforma/empresas",
            Some(nueva),
            Some(&operacion),
        )
        .await;
    assert_eq!(r.estado, StatusCode::CREATED, "{:?}", r.cuerpo);
    let empresa = r.cuerpo["empresa_id"].as_i64().unwrap();
    let cookie = e.activar(r.cuerpo["enlace"]["codigo"].as_str().unwrap()).await;
    let ana = Persona {
        id: e
            .pedir_con(Method::GET, "/api/v1/auth/sesion", None, Some(&cookie), None)
            .await
            .cuerpo["id"]
            .as_i64()
            .unwrap(),
        cookie,
        empresa: Some(empresa),
    };
    let r = e.pedir(Method::GET, "/api/v1/empresa", None, Some(&ana)).await;
    assert_eq!(
        (r.estado, r.cuerpo["nit"].as_str()),
        (StatusCode::OK, Some("900123456-7"))
    );

    // EMP-03 · Inhabilitada (p. ej. por falta de pago), nadie de la empresa entra; habilitada, vuelve.
    let ruta = format!("/api/v1/plataforma/empresas/{empresa}");
    let estado = |accion: Value| e.pedir(Method::PATCH, &ruta, Some(accion), Some(&operacion));
    assert_eq!(
        estado(json!({ "accion": "suspender" })).await.codigo(),
        "datos_invalidos"
    );
    let r = estado(json!({ "accion": "suspender", "motivo": "Falta de pago" })).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/empresa", None, Some(&ana))
            .await
            .codigo(),
        "empresa_no_encontrada"
    );
    let r = e
        .pedir(Method::GET, "/api/v1/yo/empresas", None, Some(&sin_empresa(&ana)))
        .await;
    assert_eq!(
        (
            r.cuerpo[0]["estado_empresa"].as_str(),
            r.cuerpo[0]["disponible"].as_bool(),
            r.cuerpo[0]["motivo_suspension"].as_str()
        ),
        (Some("suspendida"), Some(false), Some("Falta de pago")),
        "la propietaria ve por qué"
    );
    let r = estado(json!({ "accion": "reactivar" })).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/empresa", None, Some(&ana))
            .await
            .estado,
        StatusCode::OK
    );

    // EMP-07 · Invita a Luisa con el perfil Confirmador: entra activa con esos permisos.
    let r = e.pedir(Method::GET, "/api/v1/perfiles", None, Some(&ana)).await;
    assert_eq!(
        r.cuerpo.as_array().unwrap().len(),
        1,
        "un solo perfil inicial: Confirmador"
    );
    let confirmador = r
        .cuerpo
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nombre"] == "Confirmador")
        .unwrap()["id"]
        .as_i64();
    let luisa = e.invitar(&ana, "luisa", "confirmador", confirmador).await;
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/configuracion", None, Some(&luisa))
            .await
            .estado,
        StatusCode::OK
    );
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/miembros", None, Some(&luisa))
            .await
            .codigo(),
        "sin_permiso"
    );
    let r = e.pedir(Method::GET, "/api/v1/miembros", None, Some(&ana)).await;
    let miembro_luisa = r
        .cuerpo
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["usuario"] == "luisa")
        .unwrap()
        .clone();
    assert_eq!(
        miembro_luisa["permisos"],
        json!([
            "gestionar_pedidos",
            "ver_pedidos",
            "ver_clientes",
            "editar_envios",
            "gestionar_seguimiento"
        ])
    );
    assert_eq!(miembro_luisa["estado"], "activo");
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/yo/empresas",
            None,
            Some(&sin_empresa(&luisa)),
        )
        .await;
    assert_eq!(
        r.cuerpo[0]["permisos"],
        json!([
            "gestionar_pedidos",
            "ver_pedidos",
            "ver_clientes",
            "editar_envios",
            "gestionar_seguimiento"
        ])
    );
    assert_eq!(r.cuerpo[0]["disponible"], true);
    assert_eq!(r.cuerpo[0]["motivo_suspension"], Value::Null);

    // Inhabilitada otra vez: Luisa no ve el motivo (habla con la propietaria); activa, nadie lo ve.
    let r = estado(json!({ "accion": "suspender", "motivo": "Falta de pago" })).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    for (persona, motivo) in [(&luisa, Value::Null), (&ana, json!("Falta de pago"))] {
        let r = e
            .pedir(
                Method::GET,
                "/api/v1/yo/empresas",
                None,
                Some(&sin_empresa(persona)),
            )
            .await;
        assert_eq!(
            (
                r.cuerpo[0]["estado_empresa"].clone(),
                r.cuerpo[0]["motivo_suspension"].clone()
            ),
            (json!("suspendida"), motivo)
        );
    }
    let r = estado(json!({ "accion": "reactivar" })).await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    let r = e
        .pedir(Method::GET, "/api/v1/yo/empresas", None, Some(&sin_empresa(&ana)))
        .await;
    assert_eq!(
        r.cuerpo[0]["motivo_suspension"],
        Value::Null,
        "activa: sin motivo"
    );

    // EMP-08 y EMP-09 · Con el enlace abierto, Pedro queda pendiente hasta que Ana lo aprueba.
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/invitaciones",
            Some(json!({ "tipo": "abierta" })),
            Some(&ana),
        )
        .await;
    let codigo = r.cuerpo["codigo"].as_str().unwrap().to_owned();
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/registro/invitacion/consulta",
            Some(json!({ "codigo": codigo })),
            None,
        )
        .await;
    assert_eq!(
        (r.cuerpo["empresa"].as_str(), r.cuerpo["tipo"].as_str()),
        (Some("Tienda Uno"), Some("abierta"))
    );
    let pedro = json!({ "usuario": "pedro", "nombre": "Pedro", "contrasena": CLAVE });
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/registro/invitacion",
            Some(json!({ "codigo": codigo, "persona": pedro })),
            None,
        )
        .await;
    assert_eq!(r.cuerpo["estado"], "pendiente");
    let r = e.entrar("pedro", CLAVE).await;
    let pedro = Persona {
        id: r.cuerpo["id"].as_i64().unwrap(),
        cookie: r.cookie(),
        empresa: Some(empresa),
    };
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/empresa", None, Some(&pedro))
            .await
            .estado,
        StatusCode::NOT_FOUND
    );
    let r = e.pedir(Method::GET, "/api/v1/avisos", None, Some(&ana)).await;
    assert!(
        r.cuerpo
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["tipo"] == "miembro_pendiente")
    );
    let r = e
        .pedir(
            Method::PATCH,
            &format!("/api/v1/miembros/{}", pedro.id),
            Some(json!({ "accion": "aprobar" })),
            Some(&ana),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/empresa", None, Some(&pedro))
            .await
            .estado,
        StatusCode::OK
    );

    // CFG-01 · Ajustes con concurrencia optimista; solo administradores.
    let mut ajustes = e
        .pedir(Method::GET, "/api/v1/configuracion", None, Some(&ana))
        .await
        .cuerpo;
    assert_eq!(ajustes["version"], 0);
    ajustes["monto_anticipo"] = json!(7000);
    // Antes de la primera vez solo vale la versión 0: con otra no se crea la fila.
    for vieja in [-1, 1] {
        let mut otra = ajustes.clone();
        otra["version"] = json!(vieja);
        assert_eq!(
            e.pedir(Method::PUT, "/api/v1/configuracion", Some(otra), Some(&ana))
                .await
                .codigo(),
            "registro_cambiado",
            "versión {vieja} sin fila"
        );
    }
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/configuracion",
            Some(ajustes.clone()),
            Some(&ana),
        )
        .await;
    assert_eq!(
        (r.estado, r.cuerpo["version"].as_i64()),
        (StatusCode::OK, Some(1)),
        "{:?}",
        r.cuerpo
    );
    assert_eq!(
        e.pedir(
            Method::PUT,
            "/api/v1/configuracion",
            Some(ajustes.clone()),
            Some(&ana)
        )
        .await
        .codigo(),
        "registro_cambiado"
    );
    assert_eq!(
        e.pedir(Method::PUT, "/api/v1/configuracion", Some(ajustes), Some(&luisa))
            .await
            .codigo(),
        "sin_permiso"
    );

    // AUD-02 · La auditoría de la empresa tiene todo; un confirmador no la ve.
    let r = e
        .pedir(Method::GET, "/api/v1/auditoria?limite=200", None, Some(&ana))
        .await;
    let hechas = acciones(&r.cuerpo);
    for accion in [
        "empresa.creada",
        "empresa.suspendida",
        "empresa.reactivada",
        "invitacion.creada",
        "miembro.unido",
        "miembro.aprobado",
        "ajustes.cambiados",
    ] {
        assert!(hechas.iter().any(|a| a == accion), "falta {accion} en {hechas:?}");
    }
    assert!(
        r.cuerpo
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["empresa_id"] == empresa)
    );
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/auditoria", None, Some(&luisa))
            .await
            .codigo(),
        "sin_permiso"
    );
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/plataforma/auditoria",
            None,
            Some(&operacion),
        )
        .await;
    assert!(
        acciones(&r.cuerpo).iter().any(|a| a == "sesion.iniciada"),
        "los accesos quedan en la de plataforma"
    );

    e.terminar().await;
}

#[tokio::test]
async fn intentos_en_paralelo_no_saltan_el_bloqueo() {
    let e = Entorno::nuevo().await;
    let carla = e.empresa_con_propietario("Tienda Dos", "carla").await;

    // Doce contraseñas equivocadas a la vez: solo cinco se evalúan; la quinta bloquea.
    let intentos = (0..12).map(|_| e.entrar("carla", "otra frase equivocada"));
    let respuestas = futures_util::future::join_all(intentos).await;
    let invalidas = respuestas
        .iter()
        .filter(|r| r.codigo() == "credenciales_invalidas")
        .count();
    let bloqueadas = respuestas
        .iter()
        .filter(|r| r.codigo() == "demasiados_intentos")
        .count();
    assert_eq!((invalidas, bloqueadas), (4, 8));
    assert_eq!(
        e.entrar("carla", CLAVE).await.codigo(),
        "demasiados_intentos",
        "bloqueada aunque acierte"
    );

    let fallidas: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auditoria.registro WHERE accion = 'sesion.fallida' AND usuario_id = $1",
    )
    .bind(carla.id)
    .fetch_one(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(fallidas, 5);
    // El bloqueo no cierra la sesión que ya tenía abierta.
    let r = e
        .pedir(Method::GET, "/api/v1/auth/sesion", None, Some(&carla))
        .await;
    assert_eq!(r.estado, StatusCode::OK);

    e.terminar().await;
}

#[tokio::test]
async fn cerrar_sesion_y_cambiar_la_contrasena_revocan_en_el_servidor() {
    let e = Entorno::nuevo().await;
    let duena = e.empresa_con_propietario("Tienda Tres", "dora").await;
    let otra = e.entrar("dora", CLAVE).await.cookie();

    // IDN-04 · Cambiar la contraseña cierra las demás sesiones (no la actual).
    let r = e
        .pedir(
            Method::PUT,
            "/api/v1/yo/contrasena",
            Some(json!({ "actual": CLAVE, "nueva": "otra.clave2" })),
            Some(&duena),
        )
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT, "{:?}", r.cuerpo);
    assert_eq!(
        e.pedir_con(Method::GET, "/api/v1/auth/sesion", None, Some(&otra), None)
            .await
            .estado,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/auth/sesion", None, Some(&duena))
            .await
            .estado,
        StatusCode::OK
    );

    // IDN-08 · Sus sesiones abiertas: solo la actual.
    let r = e
        .pedir(Method::GET, "/api/v1/yo/sesiones", None, Some(&duena))
        .await;
    assert_eq!(r.cuerpo.as_array().unwrap().len(), 1);
    assert_eq!(r.cuerpo[0]["actual"], true);

    // ASVS 7.2.4 · Entrar con la cookie de una sesión abierta la cierra: la nueva tiene su propio token.
    let vieja = e.entrar("dora", "otra.clave2").await.cookie();
    let r = e
        .pedir_con(
            Method::POST,
            "/api/v1/auth/sesion",
            Some(json!({ "usuario": "dora", "contrasena": "otra.clave2" })),
            Some(&vieja),
            None,
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    let nueva = r.cookie();
    assert_ne!(nueva, vieja);
    for (cookie, estado) in [(&vieja, StatusCode::UNAUTHORIZED), (&nueva, StatusCode::OK)] {
        let r = e
            .pedir_con(Method::GET, "/api/v1/auth/sesion", None, Some(cookie), None)
            .await;
        assert_eq!(r.estado, estado);
    }

    // IDN-02 · Salir revoca la sesión: la misma cookie ya no sirve.
    let r = e
        .pedir(Method::DELETE, "/api/v1/auth/sesion", None, Some(&duena))
        .await;
    assert_eq!(r.estado, StatusCode::NO_CONTENT);
    assert!(r.cabeceras["set-cookie"].to_str().unwrap().contains("Max-Age=0"));
    // ASVS 14.3.1 · El navegador vacía su caché del sitio (los comprobantes que se vieron).
    assert_eq!(r.cabeceras["clear-site-data"], "\"cache\"");
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/auth/sesion", None, Some(&duena))
            .await
            .estado,
        StatusCode::UNAUTHORIZED
    );

    e.terminar().await;
}

#[tokio::test]
async fn bloquear_una_cuenta_revoca_sus_sesiones_aunque_la_desbloqueen() {
    let e = Entorno::nuevo().await;
    let duena = e.empresa_con_propietario("Tienda Cuatro", "berta").await;
    // ASVS 7.4.2 · Operación la bloquea a mano en la base y después la desbloquea: la sesión no revive.
    for estado in ["bloqueada", "activa"] {
        sqlx::query(
            "UPDATE identidad.usuario SET estado = $1::identidad.estado_cuenta WHERE usuario = 'berta'",
        )
        .bind(estado)
        .execute(&e.base.propietario)
        .await
        .unwrap();
    }
    let r = e
        .pedir(Method::GET, "/api/v1/auth/sesion", None, Some(&duena))
        .await;
    assert_eq!(r.estado, StatusCode::UNAUTHORIZED);
    // Ya desbloqueada, vuelve a entrar con su contraseña.
    assert_eq!(e.entrar("berta", CLAVE).await.estado, StatusCode::OK);

    e.terminar().await;
}

#[tokio::test]
async fn bloquear_a_alguien_del_equipo_le_cierra_la_sesion_en_todos_sus_dispositivos() {
    let e = Entorno::nuevo().await;
    let duena = e.empresa_con_propietario("Tienda Cinco", "carla").await;
    let perfil = e.perfil_confirmador(&duena).await;
    let celular = e.invitar(&duena, "dalia", "confirmador", Some(perfil)).await;
    let eva = e.invitar(&duena, "eva", "confirmador", Some(perfil)).await;
    let con_sesion_nueva = async || Persona {
        cookie: e.entrar("dalia", CLAVE).await.cookie(),
        ..celular.clone()
    };
    let computador = con_sesion_nueva().await;
    let cambiar = async |accion: &str| {
        let ruta = format!("/api/v1/miembros/{}", celular.id);
        let r = e
            .pedir(
                Method::PATCH,
                &ruta,
                Some(json!({ "accion": accion })),
                Some(&duena),
            )
            .await;
        assert_eq!(r.estado, StatusCode::NO_CONTENT, "{accion}: {:?}", r.cuerpo);
    };
    for quien in [&celular, &computador, &eva] {
        let r = e.pedir(Method::GET, "/api/v1/empresa", None, Some(quien)).await;
        assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);
    }

    cambiar("bloquear").await;
    for quien in [&celular, &computador] {
        for ruta in ["/api/v1/empresa", "/api/v1/auth/sesion", "/api/v1/yo/empresas"] {
            let r = e.pedir(Method::GET, ruta, None, Some(quien)).await;
            assert_eq!(
                (r.estado, r.codigo()),
                (StatusCode::UNAUTHORIZED, "sesion_requerida"),
                "{ruta}"
            );
        }
    }
    let r = e.pedir(Method::GET, "/api/v1/empresa", None, Some(&eva)).await;
    assert_eq!(r.estado, StatusCode::OK, "a las demás no las toca");

    // Si vuelve a entrar, solo sabe que está bloqueada: la empresa no le responde nada.
    let de_nuevo = con_sesion_nueva().await;
    let r = e
        .pedir(Method::GET, "/api/v1/empresa", None, Some(&de_nuevo))
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::NOT_FOUND, "empresa_no_encontrada")
    );
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/yo/empresas",
            None,
            Some(&sin_empresa(&de_nuevo)),
        )
        .await;
    assert_eq!(
        (
            r.cuerpo[0]["estado_miembro"].as_str(),
            r.cuerpo[0]["disponible"].as_bool()
        ),
        (Some("bloqueado"), Some(false))
    );

    // Al reactivarla, las sesiones de antes no reviven.
    cambiar("reactivar").await;
    let r = e
        .pedir(Method::GET, "/api/v1/empresa", None, Some(&celular))
        .await;
    assert_eq!(r.estado, StatusCode::UNAUTHORIZED);
    let r = e
        .pedir(
            Method::GET,
            "/api/v1/empresa",
            None,
            Some(&con_sesion_nueva().await),
        )
        .await;
    assert_eq!(r.estado, StatusCode::OK, "{:?}", r.cuerpo);

    e.terminar().await;
}

#[tokio::test]
async fn las_rutas_publicas_tienen_limite_por_ip() {
    let e = Entorno::nuevo().await;
    let codigo = "a".repeat(43);
    for _ in 0..30 {
        let r = e
            .pedir(
                Method::POST,
                "/api/v1/registro/invitacion/consulta",
                Some(json!({ "codigo": codigo })),
                None,
            )
            .await;
        assert_eq!(r.codigo(), "invitacion_invalida");
    }
    let r = e
        .pedir(
            Method::POST,
            "/api/v1/registro/invitacion/consulta",
            Some(json!({ "codigo": codigo })),
            None,
        )
        .await;
    assert_eq!(
        (r.estado, r.codigo()),
        (StatusCode::TOO_MANY_REQUESTS, "demasiadas_solicitudes")
    );
    // Las demás rutas siguen respondiendo.
    assert_eq!(
        e.pedir(Method::GET, "/api/v1/auth/sesion", None, None)
            .await
            .estado,
        StatusCode::UNAUTHORIZED
    );
    e.terminar().await;
}
