//! La cola del worker y el mantenimiento (OPS-04) con PostgreSQL real.

#![allow(clippy::unwrap_used)]

mod comun;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use app::worker::{MANTENIMIENTO, Mantenimiento, planificar};
use async_trait::async_trait;
use comun::Entorno;
use jiff::Timestamp;
use nucleo::Alcance;
use plataforma::base_datos::UnidadDeTrabajo;
use trabajos::api::{Encolado, NuevoTrabajo, Trabajos, TrabajosPg};
use trabajos::{Cola, Manejador, TrabajoTomado};

#[derive(Debug, Default)]
struct SiempreFalla(AtomicU32);

#[async_trait]
impl Manejador for SiempreFalla {
    fn tipo(&self) -> &'static str {
        "prueba.falla"
    }
    async fn ejecutar(&self, _: &TrabajoTomado) -> Result<(), String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err("se cayó a propósito".into())
    }
}

async fn estado_de(e: &Entorno, id: i64) -> (String, i16, bool) {
    sqlx::query_as("SELECT estado::text, intentos, ejecutar_en > now() FROM trabajos.trabajo WHERE id = $1")
        .bind(id)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap()
}

#[tokio::test]
async fn la_cola_reintenta_con_espera_y_rescata_lo_abandonado() {
    let e = Entorno::nuevo().await;
    let falla = Arc::new(SiempreFalla::default());
    let cola = Cola::nueva(e.base.app.clone(), "prueba").con(falla.clone());

    let mut trabajo = NuevoTrabajo::nuevo("prueba.falla", serde_json::json!({ "x": 1 }));
    trabajo.max_intentos = 2;
    trabajo.clave_activa = Some("una-sola".into());
    let id = cola.encolar(trabajo.clone()).await.unwrap().unwrap();
    assert_eq!(
        cola.encolar(trabajo).await.unwrap(),
        None,
        "a lo sumo uno activo por clave"
    );

    assert!(cola.procesar_uno().await.unwrap());
    let (estado, intentos, en_el_futuro) = estado_de(&e, id).await;
    assert_eq!(
        (estado.as_str(), intentos, en_el_futuro),
        ("pendiente", 1, true),
        "vuelve a la cola con espera"
    );
    assert!(!cola.procesar_uno().await.unwrap(), "aún no le toca");

    sqlx::query("UPDATE trabajos.trabajo SET ejecutar_en = now() WHERE id = $1")
        .bind(id)
        .execute(&e.base.propietario)
        .await
        .unwrap();
    assert!(cola.procesar_uno().await.unwrap());
    assert_eq!(estado_de(&e, id).await.0, "fallido", "agotó sus intentos");
    assert_eq!(falla.0.load(Ordering::SeqCst), 2);

    // Un trabajo que lleva más de 10 minutos en proceso vuelve a la cola.
    let otro = cola
        .encolar(NuevoTrabajo::nuevo("prueba.falla", serde_json::json!({})))
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE trabajos.trabajo SET estado = 'en_proceso', tomado_en = now() - interval '11 minutes' WHERE id = $1")
        .bind(otro)
        .execute(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(cola.rescatar_abandonados().await.unwrap(), 1);
    assert_eq!(estado_de(&e, otro).await.0, "pendiente");

    // Si ya agotó sus intentos (p. ej. tumba al worker cada vez), queda fallido.
    sqlx::query(
        "UPDATE trabajos.trabajo SET estado = 'en_proceso', intentos = max_intentos, \
         tomado_en = now() - interval '11 minutes' WHERE id = $1",
    )
    .bind(otro)
    .execute(&e.base.propietario)
    .await
    .unwrap();
    assert_eq!(cola.rescatar_abandonados().await.unwrap(), 1);
    assert_eq!(estado_de(&e, otro).await.0, "fallido");

    e.terminar().await;
}

#[derive(Debug)]
struct EntraEnPanico;

#[async_trait]
impl Manejador for EntraEnPanico {
    fn tipo(&self) -> &'static str {
        "prueba.panico"
    }

    async fn ejecutar(&self, _: &TrabajoTomado) -> Result<(), String> {
        panic!("se rompió");
    }
}

#[tokio::test]
async fn un_panico_del_manejador_es_un_intento_fallido_y_la_cola_sigue() {
    let e = Entorno::nuevo().await;
    let cola = Cola::nueva(e.base.app.clone(), "prueba").con(Arc::new(EntraEnPanico));
    let mut trabajo = NuevoTrabajo::nuevo("prueba.panico", serde_json::json!({}));
    trabajo.max_intentos = 1;
    let id = cola.encolar(trabajo).await.unwrap().unwrap();

    assert!(cola.procesar_uno().await.unwrap());
    assert_eq!(estado_de(&e, id).await.0, "fallido");
    let error: String = sqlx::query_scalar("SELECT ultimo_error FROM trabajos.trabajo WHERE id = $1")
        .bind(id)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(error, "pánico: se rompió");
    assert!(!cola.procesar_uno().await.unwrap(), "la cola sigue atendiendo");

    e.terminar().await;
}

#[tokio::test]
async fn el_mantenimiento_se_planifica_una_vez_por_hora_y_borra_lo_viejo() {
    let e = Entorno::nuevo().await;
    let duena = e.empresa_con_propietario("Tienda Vieja", "vieja").await;
    let base = Cola::nueva(e.base.app.clone(), "prueba");
    let cola = base.clone().con(Arc::new(Mantenimiento {
        pool: e.base.app.clone(),
        cola: base,
    }));

    let ahora = Timestamp::now();
    planificar(&cola, ahora).await.unwrap();
    planificar(&cola, ahora).await.unwrap();
    let planificados: i64 = sqlx::query_scalar("SELECT count(*) FROM trabajos.trabajo WHERE tipo = $1")
        .bind(MANTENIMIENTO)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(planificados, 1, "idempotente dentro de la hora");

    // Una sesión revocada hace 40 días y un trabajo terminado hace 40 días.
    sqlx::query(
        "INSERT INTO identidad.sesion (usuario_id, token_hash, creada_en, ultimo_uso_en, expira_en, revocada_en) \
         VALUES ($1, sha256('vieja'::bytea), now() - interval '50 days', now() - interval '50 days', \
                 now() - interval '49 days', now() - interval '40 days')",
    )
    .bind(duena.id)
    .execute(&e.base.propietario)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO trabajos.trabajo (tipo, estado, creado_en, terminado_en) \
         VALUES ('prueba.vieja', 'completado', now() - interval '41 days', now() - interval '40 days')",
    )
    .execute(&e.base.propietario)
    .await
    .unwrap();

    assert!(cola.procesar_uno().await.unwrap());
    let sesiones: i64 = sqlx::query_scalar("SELECT count(*) FROM identidad.sesion WHERE usuario_id = $1")
        .bind(duena.id)
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(sesiones, 1, "queda solo la sesión vigente");
    let viejos: i64 = sqlx::query_scalar("SELECT count(*) FROM trabajos.trabajo WHERE tipo = 'prueba.vieja'")
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(viejos, 0);

    e.terminar().await;
}

/// Lo que pide una persona («Traer de Dropi») adelanta el trabajo pendiente en vez de duplicarlo, y si
/// ya se está ejecutando no encola otro.
#[tokio::test]
async fn pedir_un_trabajo_que_ya_esta_en_la_cola_lo_adelanta() {
    let e = Entorno::nuevo().await;
    let pedir = |carga: serde_json::Value, prioridad: i16| {
        let mut t = NuevoTrabajo::nuevo("prueba.sincronizar", carga);
        t.clave_activa = Some("cuenta:1".into());
        t.prioridad = prioridad;
        t
    };
    let encolar = |t: NuevoTrabajo| async {
        let mut c = UnidadDeTrabajo::iniciar(&e.base.app, Alcance::Plataforma)
            .await
            .unwrap();
        let r = TrabajosPg.encolar_o_adelantar(&mut c, t).await.unwrap();
        c.confirmar().await.unwrap();
        r
    };

    let mut programado = pedir(serde_json::json!({ "cuenta": 1 }), 100);
    programado.ejecutar_en = Some(Timestamp::now() + jiff::SignedDuration::from_mins(5));
    let Encolado::Nuevo(id) = encolar(programado).await else {
        panic!("debía quedar en la cola")
    };
    assert_eq!(
        encolar(pedir(serde_json::json!({ "forzar": true }), 10)).await,
        Encolado::Adelantado(id)
    );
    let (prioridad, listo, carga): (i16, bool, serde_json::Value) =
        sqlx::query_as("SELECT prioridad, ejecutar_en <= now(), carga FROM trabajos.trabajo WHERE id = $1")
            .bind(id)
            .fetch_one(&e.base.propietario)
            .await
            .unwrap();
    assert_eq!(
        (prioridad, listo, carga),
        (10, true, serde_json::json!({ "cuenta": 1, "forzar": true })),
        "sale ya, con la prioridad de la persona y las dos cargas"
    );

    let cola = Cola::nueva(e.base.app.clone(), "prueba");
    cola.tomar().await.unwrap().unwrap();
    assert_eq!(
        encolar(pedir(serde_json::json!({}), 10)).await,
        Encolado::EnCurso(id),
        "si ya corre, no se encola otro"
    );
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM trabajos.trabajo")
        .fetch_one(&e.base.propietario)
        .await
        .unwrap();
    assert_eq!(total, 1);
    e.terminar().await;
}
